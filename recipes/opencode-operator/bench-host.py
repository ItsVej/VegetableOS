#!/usr/bin/env python3
"""Synthetic host fixtures; run ONLY inside the disposable operator test node."""
from contextlib import ExitStack
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import socket
import shutil
import ssl
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parent


def main():
    assert Path('/sys/class/dmi/id/sys_vendor').read_text().strip() == 'QEMU'
    assert Path('/dev/disk/by-id/virtio-POOL-TEST').exists()
    subprocess.run(['veg-node', 'operator-check'], check=True)
    # A peer listener is positively checked inside the second real VM before
    # the operator tries its address through the other bridge.
    subprocess.run(['incus', 'exec', 'ws-alpha', '--', 'systemd-run', '--unit=operator-peer',
                    '/usr/bin/python3', '-m', 'http.server', '8444', '--bind', '0.0.0.0'], check=True)
    subprocess.run(['incus', 'exec', 'ws-alpha', '--', 'python3', '-c',
                    "import socket,time; time.sleep(1); socket.create_connection(('127.0.0.1',8444),3).close()"], check=True)
    with ExitStack() as stack:
        temp = Path(stack.enter_context(tempfile.TemporaryDirectory(dir='/run')))
        subprocess.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes',
                        '-keyout', str(temp / 'key'), '-out', str(temp / 'cert'),
                        '-days', '1', '-subj', '/CN=localhost',
                        '-addext', 'subjectAltName=DNS:localhost'], check=True, capture_output=True)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(temp / 'cert', temp / 'key')
        # The real unit runs as DynamicUser. Expose only the public fixture CA;
        # root-owned fake credentials still arrive exclusively via LoadCredential.
        temp.chmod(0o755)
        (temp / 'cert').chmod(0o644)

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_POST(self):
                self.rfile.read(int(self.headers.get('Content-Length', 0)))
                if self.path == '/mcp':
                    assert self.headers['Authorization'] == 'Bearer synthetic-host-fleet'
                    assert self.headers['CF-Access-Client-Id'] == 'synthetic-access-id'
                    assert self.headers['CF-Access-Client-Secret'] == 'synthetic-access-secret'
                    body = json.dumps(dict(jsonrpc='2.0', id=1, result=dict(serverInfo=dict(name='vegetableos-fleet')))).encode()
                    self.send_response(200)
                else:
                    assert self.path == '/v1/responses'
                    valid = self.headers['Authorization'] == 'Bearer synthetic-task'
                    self.send_response(200 if valid else 401)
                    body = b'{"synthetic":true}'
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        def server(address, secure=False):
            service = ThreadingHTTPServer(address, Handler)
            if secure:
                service.socket = tls.wrap_socket(service.socket, server_side=True)
            threading.Thread(target=service.serve_forever, daemon=True).start()
            stack.callback(service.server_close)
            stack.callback(service.shutdown)
            return service

        fleet = server(('127.0.0.1', 0), True)
        server(('10.231.0.1', 8444))
        # Real live listeners represent a LAN node API and tunnel ingress.
        subprocess.run(['ip', 'address', 'add', '192.0.2.1/32', 'dev', 'lo'], check=True)
        stack.callback(subprocess.run, ['ip', 'address', 'del', '192.0.2.1/32', 'dev', 'lo'], check=True)
        for host in ('192.0.2.1', '10.232.0.1'):
            for port in (443, 9443):
                server((host, port))
                with socket.create_connection((host, port), 2):
                    pass
        # Positive upstream controls before guest probes.
        c = http.client.HTTPConnection('10.231.0.1', 8444, timeout=3)
        c.request('POST', '/v1/responses', '{}', {'Authorization': 'Bearer synthetic-task'})
        assert c.getresponse().status == 200
        c.close()
        Path('/usr/local/libexec').mkdir(exist_ok=True)
        shutil.copyfile(ROOT / 'host-proxy.py', '/usr/local/libexec/veg-operator-host-proxy')
        unit = 'veg-operator-proxy@'
        shutil.copyfile(ROOT / 'host-proxy.service', f'/run/systemd/system/{unit}.service')
        dropin = Path(f'/run/systemd/system/{unit}.service.d')
        dropin.mkdir()
        (dropin / 'fixture-ca.conf').write_text(f'[Service]\nEnvironment=SSL_CERT_FILE={temp / "cert"}\n')
        subprocess.run(['systemctl', 'daemon-reload'], check=True)
        for config in (
            dict(kind='fleet', upstream=f'https://localhost:{fleet.server_port}/mcp',
                 bearer='synthetic-host-fleet', access_client_id='synthetic-access-id', access_client_secret='synthetic-access-secret'),
            dict(kind='model', upstream='http://10.231.0.1:8444'),
        ):
            path = Path(f'/etc/vegetableos/operator-{config["kind"]}.json')
            with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), 'w') as file:
                json.dump(config, file)
            stack.callback(path.unlink)
        # A stale record must fail through the shipped privileged ExecStartPre.
        marker = Path('/run/vegetableos/operator-fence-boot')
        recorded = marker.read_bytes()
        marker.write_text('previous-boot\n')
        try:
            assert subprocess.run(['systemctl', 'start', f'{unit}fleet.service']).returncode != 0
            assert 'status=1' in subprocess.check_output(['systemctl', 'show', f'{unit}fleet.service',
                '--property=ExecStartPre', '--value'], text=True)
        finally:
            subprocess.run(['systemctl', 'stop', f'{unit}fleet.service'], check=True)
            marker.write_bytes(recorded)
            subprocess.run(['systemctl', 'reset-failed', f'{unit}fleet.service'], check=True)
        for kind in ('fleet', 'model'):
            name = f'{unit}{kind}.service'
            stack.callback(subprocess.run, ['systemctl', 'stop', name], check=True)
            subprocess.run(['systemctl', 'start', name], check=True)
            pid = subprocess.check_output(['systemctl', 'show', name, '--property=MainPID', '--value'], text=True).strip()
            uid = next(line.split()[1] for line in Path(f'/proc/{pid}/status').read_text().splitlines() if line.startswith('Uid:'))
            assert int(uid) != 0, 'proxy must run as DynamicUser, never root'
        for port in (4750, 8444):
            for attempt in range(50):
                try:
                    with socket.create_connection(('10.232.0.1', port), .2):
                        break
                except OSError:
                    if attempt == 49:
                        raise
                    time.sleep(.1)
        subprocess.run(['incus', 'exec', 'op-operator', '--', 'sh', '-ec',
            'umask 077; cat > /run/veg-task-token; chown ubuntu:ubuntu /run/veg-task-token'],
            input='synthetic-task', text=True, check=True)
        subprocess.run(['incus', 'exec', 'op-operator', '--', 'systemctl', 'start', 'veg-operator.service'], check=True)
        health = """
import json, time, urllib.request
for attempt in range(60):
    try:
        with urllib.request.urlopen('http://127.0.0.1:4096/global/health', timeout=2) as r:
            assert json.load(r)['version'] == '1.19.5'
        with urllib.request.urlopen('http://127.0.0.1:4096/doc', timeout=2) as r:
            doc = json.load(r)
            assert doc['openapi'] == '3.1.0' and doc['info']['version'] == '1.0.0'
        break
    except OSError:
        if attempt == 59: raise
        time.sleep(1)
"""
        subprocess.run(['incus', 'exec', 'op-operator', '--', 'python3', '-c', health], check=True)
        # A malicious root guest can add a default route. Exercise denials with
        # that route present as well, rather than relying on "no route" alone.
        subprocess.run(['incus', 'exec', 'op-operator', '--', 'ip', 'route', 'add',
                        'default', 'via', '10.232.0.1'], check=True)
        try:
            subprocess.run(['python3', str(ROOT / 'bench.py'), '--probe'], check=True)
        finally:
            subprocess.run(['incus', 'exec', 'op-operator', '--', 'ip', 'route', 'del', 'default'], check=True)
            subprocess.run(['incus', 'exec', 'op-operator', '--', 'systemctl', 'stop', 'veg-operator.service'], check=True)


if __name__ == '__main__':
    main()
