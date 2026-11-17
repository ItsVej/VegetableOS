#!/usr/bin/python3
"""Host-only template policy guard for smokescreen. No guest role headers.

Resolve once, reject ALL non-public answers, CONNECT to the selected numeric IP
through smokescreen, then tunnel bytes. No second hostname lookup can rebind.
TLS remains end-to-end; an allowed destination can receive uploaded data.
"""
import ipaddress
import json
import pathlib
import re
import select
import socket
import socketserver
import sys
import os
import time
import threading
from urllib.parse import urlsplit

HOST = '10.231.0.1'
PORT = 4750
STATE = pathlib.Path('/var/lib/vegetableos-egress')
HEADER_SECONDS = 10
SOURCE_LIMIT = int(os.environ.get('EGRESS_SOURCE_LIMIT', '8'))
TUNNEL_SECONDS = float(os.environ.get('EGRESS_TUNNEL_SECONDS', '3600'))

POLICIES = pathlib.Path('/etc/vegetableos/egress')
GIT_HOSTS = ['ssh.github.com']


def backend_config():
    return 'ip: 127.0.0.1\nport: 4751\n'


def destination(target, allowed, internet=False):
    if internet:
        target = target.lower()
    if not isinstance(allowed, list) or not all(isinstance(h, str) for h in allowed):
        raise ValueError('policy must be a list of strings')
    match = re.fullmatch(r'([a-z0-9-]+(?:\.[a-z0-9-]+)+):([1-9][0-9]{0,4})', target)
    if not match or int(match[2]) > 65535 or (not internet and (match[2] != '443' or match[1] not in allowed)):
        raise ValueError('destination not allowed')
    host = match[1]
    if len(host) > 253 or any(len(p) > 63 or p.startswith('-') or p.endswith('-') for p in host.split('.')):
        raise ValueError('invalid hostname')
    if internet:
        try:
            ipaddress.ip_address(host)
        except ValueError:
            pass
        else:
            return host
    if re.fullmatch(r'(?:[0-9]+|0x[0-9a-f]+)', host.rsplit('.', 1)[-1]):
        raise ValueError('numeric final label denied')
    try:
        ipaddress.ip_address(host)
    except ValueError:
        return host
    raise ValueError('IP literals denied')


def workspace_policy(identity, allowed, address):
    workspace = identity['workspace']
    if not re.fullmatch(r'[a-z][a-z0-9-]{0,39}', workspace):
        raise ValueError('invalid workspace')
    # Decision 75: native GitHub SSH clones use the shared identity over CONNECT 443.
    allowed = allowed + GIT_HOSTS
    grants_path = POLICIES / 'workspaces' / f'{workspace}.json'
    if grants_path.exists():
        grants = json.loads(grants_path.read_text())
        if not isinstance(grants, dict) or not all(isinstance(h, str) and type(expiry) is int for h, expiry in grants.items()):
            raise ValueError('invalid workspace grants')
        allowed = allowed + [h for h, expiry in grants.items() if expiry > time.time()]
    connect_path = POLICIES / 'workspaces' / 't3-connect' / f'{workspace}.json'
    if connect_path.exists():
        grant = json.loads(connect_path.read_text())
        if grant.get('address') != address or type(grant.get('install_until')) is not int or grant['install_until'] < 0:
            raise ValueError('invalid T3 workspace grant')
        # Decision 79: no expiring install window; updates keep working.
        allowed = allowed + ['clerk.t3.codes', 'relay.t3.codes', 'github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com', 'api.github.com', 'registry.npmjs.org', 't3.codes']
    return allowed


def network_access(identity):
    # This non-secret, root-written policy is readable by the DynamicUser guard.
    path = POLICIES / 'workspaces' / 'network' / f"{identity['workspace']}.json"
    protected = POLICIES / 'workspaces' / 'network-controls' / 'addresses.json'
    try:
        fenced = json.loads(protected.read_text())
    except (FileNotFoundError, PermissionError):
        fenced = []
    try:
        grant = json.loads(path.read_text())
    except (FileNotFoundError, PermissionError):
        # Decision 79: no saved setting means open. LAN waits for the hub's
        # protected control list so host/control addresses stay fenced.
        controls = [str(ipaddress.IPv4Address(ip)) for ip in fenced]
        return True, bool(controls), controls
    controls = grant['control_addresses']
    if not isinstance(controls, list) or not all(isinstance(ip, str) for ip in controls):
        raise ValueError('missing protected controls')
    controls = [str(ipaddress.IPv4Address(ip)) for ip in controls + fenced]
    if grant['policy'].get('local_network') is True and not controls:
        raise ValueError('missing protected controls')
    return grant['policy'].get('internet') is True, grant['policy'].get('local_network') is True, controls


def local_controls():
    addresses = set()
    previous = None
    for line in pathlib.Path('/proc/net/fib_trie').read_text().splitlines():
        match = re.search(r'(\d+(?:\.\d+){3})$', line)
        if match:
            previous = str(ipaddress.IPv4Address(match[1]))
        elif '/32 host LOCAL' in line and previous:
            addresses.add(previous)
    if not addresses:
        raise ValueError('local control addresses unavailable')
    return addresses


def checked_addresses(addresses, local_network=False, controls=()):
    if not addresses:
        raise ValueError('no DNS answers')
    for address in addresses:
        ip = ipaddress.ip_address(address)
        lan = any(ip in ipaddress.ip_network(n) for n in ('10.0.0.0/8','172.16.0.0/12','192.168.0.0/16'))
        guest = ip in ipaddress.ip_network('10.231.0.0/16') or ip in ipaddress.ip_network('10.232.0.0/14')
        if ip.version != 4 or ip.is_multicast or ip.is_reserved or address in controls or guest or not (ip.is_global or local_network and lan):
            raise ValueError('destination outside owner network scope')
    return sorted(set(addresses))


def resolve(host, local_network=False, controls=()):
    return checked_addresses([r[4][0] for r in socket.getaddrinfo(
        host, 443, family=socket.AF_INET, type=socket.SOCK_STREAM) if r[0] == socket.AF_INET], local_network, controls)


def headers(stream):
    deadline = time.monotonic() + HEADER_SECONDS
    data = b''
    while b'\r\n\r\n' not in data:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise ValueError('header deadline')
        stream.settimeout(remaining)
        chunk = stream.recv(1)
        if not chunk or len(data) >= 8192:
            raise ValueError('invalid headers')
        data += chunk
    return data


def tunnel(client, upstream):
    deadline = time.monotonic() + TUNNEL_SECONDS
    while True:
        remaining = min(60, deadline - time.monotonic())
        if remaining <= 0:
            return
        ready, _, _ = select.select([client, upstream], [], [], remaining)
        if not ready:
            return
        for source in ready:
            source.settimeout(max(0.001, min(60, deadline - time.monotonic())))
            chunk = source.recv(65536)
            if not chunk:
                return
            dest = upstream if source is client else client
            dest.settimeout(max(0.001, min(60, deadline - time.monotonic())))
            dest.sendall(chunk)


class Guard(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(10)
        try:
            # Bound threads, headers and time. Ignore every guest proxy header.
            data = headers(self.request)
            method, target, version = data.split(b'\r\n', 1)[0].decode('ascii').split(' ')
            if not re.fullmatch('[A-Z]+', method) or version not in ('HTTP/1.0','HTTP/1.1'):
                raise ValueError('invalid request line')
            identity = json.loads((STATE / f'{self.client_address[0]}.json').read_text())
            template = identity['template']
            if not re.fullmatch(r'[a-z0-9.-]+', template):
                raise ValueError('invalid template')
            allowed = json.loads((POLICIES / f'{template}.json').read_text())
            allowed = workspace_policy(identity, allowed, self.client_address[0])
            internet, local_network, controls = network_access(identity)
            forwarded = None
            if method != 'CONNECT':
                url = urlsplit(target)
                if not (internet or local_network) or url.scheme != 'http' or not url.hostname or url.username or url.password or url.fragment:
                    raise ValueError('HTTP forwarding requires internet permission')
                target = f'{url.hostname}:{url.port or 80}'
                path = (url.path or '/') + ('?' + url.query if url.query else '')
                fields = [line for line in data.split(b'\r\n')[1:-2] if line.split(b':', 1)[0].lower() not in (b'connection', b'proxy-connection', b'proxy-authorization')]
                forwarded = f'{method} {path} {version}\r\n'.encode() + b'\r\n'.join(fields) + b'\r\nConnection: close\r\n\r\n'
            host = destination(target, allowed, internet or local_network)
            port = int(target.rsplit(':', 1)[1])
            addresses = resolve(host, local_network, set(controls) | local_controls())
            private = not ipaddress.ip_address(addresses[0]).is_global
            if not internet and not (host in allowed and port == 443) and not all(not ipaddress.ip_address(ip).is_global for ip in addresses):
                raise ValueError('internet access disabled')
            with socket.create_connection((addresses[0],port) if private else ('127.0.0.1',4751),10) as upstream:
                # Numeric CONNECT pins the checked answer. Smokescreen applies
                # its own private-range checks too. Never pass role/auth headers.
                if not private:
                    upstream.sendall(f'CONNECT {addresses[0]}:{port} HTTP/1.1\r\nHost: {addresses[0]}:{port}\r\n\r\n'.encode())
                    response = headers(upstream)
                    if response.split(b' ',2)[1:2] != [b'200']:
                        raise ValueError('smokescreen denied destination')
                if forwarded is None:
                    self.request.sendall(b'HTTP/1.1 200 Connection Established\r\n\r\n')
                else:
                    upstream.sendall(forwarded)
                tunnel(self.request, upstream)
        except (OSError, ValueError, KeyError, UnicodeError, TypeError, IndexError):
            try:
                self.request.sendall(b'HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n')
            except OSError:
                pass


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True
    # Reserve a slot before creating a thread; one source cannot fill TasksMax.
    def __init__(self, *args, **kwargs):
        self.sources = {}
        self.source_lock = threading.Lock()
        super().__init__(*args, **kwargs)

    def server_bind(self):
        self.socket.setsockopt(socket.SOL_IP, socket.IP_FREEBIND, 1)
        super().server_bind()

    def process_request(self, request, address):
        with self.source_lock:
            if self.sources.get(address[0], 0) >= SOURCE_LIMIT:
                self.shutdown_request(request)
                return
            self.sources[address[0]] = self.sources.get(address[0], 0) + 1
        try:
            super().process_request(request, address)
        except Exception:
            self.release_source(address[0])
            raise

    def release_source(self, source):
        with self.source_lock:
            self.sources[source] -= 1
            if not self.sources[source]:
                del self.sources[source]

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.release_source(address[0])

    request_queue_size = 32


if __name__ == '__main__':
    if sys.argv[1:] == ['--backend-config']:
        print(backend_config(), end='')
    else:
        with Server((HOST, PORT), Guard) as server:
            server.serve_forever()
