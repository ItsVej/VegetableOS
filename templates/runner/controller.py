#!/usr/bin/python3
"""Root host controller; all GARM HTTP credentials remain on the hub."""
import base64
import http.client
from http.server import BaseHTTPRequestHandler
import json
import os
from pathlib import Path
import re
import select
import signal
import socket
import socketserver
import struct
import subprocess
import sys
import threading

import lifecycle

HERE = Path(__file__).resolve().parent
SOCKET = '/run/vegetableos/garm-runner/socket'
TEARDOWN_WAIT = 300  # 240s destroy plus worker status callback and scheduling margin.


class GarmRefused(ValueError):
    pass


def peer_allowed(connection):
    _pid, uid, _gid = struct.unpack('3i', connection.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
    return uid == 0


def garm(request, suffix, payload=None):
    # Fixed destination, no proxies, redirects, caller-controlled host or retries.
    base = request['callback-url'] if payload is not None else request['metadata-url']
    expected = '/api/v1/callbacks' if payload is not None else '/api/v1/metadata'
    if base.rstrip('/') != 'http://127.0.0.1:9997' + expected:
        raise ValueError('GARM endpoint refused')
    connection = http.client.HTTPConnection('127.0.0.1', 9997, timeout=15)
    try:
        body = None if payload is None else json.dumps(payload)
        connection.request('GET' if payload is None else 'POST', expected + '/' + suffix,
                           body=body, headers={'Authorization': 'Bearer ' + request['instance-token'],
                                              'Content-Type': 'application/json'})
        response = connection.getresponse()
        if response.status != 200:
            raise GarmRefused('GARM authorization or request failed')
        data = response.read(262145)
        if len(data) > 262144:
            raise ValueError('GARM response too large')
        return data
    finally:
        connection.close()


def bootstrap(raw):
    # Allowlist host inputs. Drop ALL extra_specs, including the rendered wrapper.
    request = {key: raw[key] for key in ('name', 'repo_url', 'image', 'instance-token',
                                       'metadata-url', 'callback-url', 'pool_id')}
    if (raw.get('jit_config_enabled') is not True or raw.get('ssh-keys')
            or raw.get('flavor') != 'vegetableos-ci'
            or not re.fullmatch(r'ItsVej/[A-Za-z0-9_.-]+', request['repo_url'].removeprefix('https://github.com/'))
            or not request['repo_url'].startswith('https://github.com/')
            or not re.fullmatch('[0-9a-f]{64}', request['image'])
            or not re.fullmatch('[A-Za-z0-9_.-]{1,128}', request['name'])
            or not re.fullmatch('[A-Za-z0-9_.-]{1,16384}', request['instance-token'])):
        raise ValueError('invalid runner bootstrap')
    return request


def fetch_jit(request):
    files = {'.' + name: base64.b64encode(garm(request, 'credentials/' + name)).decode()
             for name in ('runner', 'credentials', 'credentials_rsaparams')}
    settings = json.loads(base64.b64decode(files['.runner']))
    if settings.get('agentName') != request['name']:
        raise ValueError('runner identity mismatch')
    jit = base64.b64encode(json.dumps(files).encode()).decode()
    lifecycle.validate_jit(jit, request['repo_url'][19:])
    return jit


def status(request, state):
    garm(request, 'status', {'status': state, 'message': 'host runner ' + state})


def worker():
    request = json.loads(sys.stdin.readline())
    def cancel(_signal, _frame):
        raise SystemExit(143)
    signal.signal(signal.SIGTERM, cancel)
    signal.signal(signal.SIGHUP, cancel)
    try:
        jit = fetch_jit(request)  # Any 401/403 fails before admission or VM creation.
        repository = request['repo_url'][19:]
        record = lifecycle.command(['/usr/bin/python3', str(HERE / 'hub-check.py'), repository], data=jit)
        digest = lifecycle.hashlib.sha256(jit.encode()).hexdigest()
        path = lifecycle.ADMISSIONS / (digest + '.json')
        temporary = path.with_suffix('.' + str(os.getpid()))
        try:
            with open(os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), 'w') as output:
                output.write(record)
            os.replace(temporary, path)
        finally:
            temporary.unlink(missing_ok=True)
        status(request, 'installing')
        def ready(name, address):
            print(json.dumps({'provider_id': name, 'name': request['name'], 'os_type': 'linux',
                              'os_arch': 'amd64', 'status': 'running',
                              'addresses': [{'address': address, 'type': 'private'}]}), flush=True)
            if sys.stdin.readline() != 'go\n':
                raise SystemExit(143)
        lifecycle.run(repository, request['image'], jit, ready=ready, name=request['provider_id'])
        status(request, 'terminated')
    except BaseException as error:
        try:
            if not isinstance(error, GarmRefused):
                status(request, 'terminated' if isinstance(error, SystemExit) else 'failed')
        except Exception:
            pass
        # Never print request, response body, exception or guest output.
        raise SystemExit('runner refused or failed') from None


class Controller:
    def __init__(self):
        self.lock = threading.Lock()
        self.jobs = {}

    def cancel(self, key):
        process, instance = self.jobs[key]
        try:
            if process.poll() is None:
                process.terminate()  # Worker SIGTERM unwinds lifecycle's teardown.
            try:
                process.wait(timeout=TEARDOWN_WAIT)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=60)
        finally:
            try:
                # Independently confirm absence even when waiting/reaping fails.
                lifecycle._destroy(instance['provider_id'])
                del self.jobs[key]
            finally:
                if process.stdin and not process.stdin.closed:
                    process.stdin.close()

    def dispatch(self, command, controller, pool, instance, raw, disconnected=lambda: False):
        if not re.fullmatch('[A-Za-z0-9_.:-]{1,128}', controller):
            raise ValueError('invalid controller')
        if command == 'CreateInstance':
            request = bootstrap(raw)
            if request['pool_id'] != pool or not pool:
                raise ValueError('pool mismatch')
            # Reserve the host-generated name before the worker can create a VM.
            # Pending jobs remain cancellable; boot never holds the registry lock.
            name = 'ci-' + lifecycle.uuid.uuid4().hex[:12]
            request['provider_id'] = name
            key = (controller, pool, name)
            with self.lock:
                process = subprocess.Popen(['/usr/bin/python3', str(HERE / 'controller.py'), 'worker'],
                                           stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                           stderr=subprocess.DEVNULL, text=True)
                self.jobs[key] = (process, {'provider_id': name, 'name': request['name'], 'status': 'creating'})
            try:
                process.stdin.write(json.dumps(request) + '\n')
                process.stdin.flush()
                deadline = lifecycle.time.monotonic() + 240
                while not select.select([process.stdout], [], [], 0.25)[0]:
                    if disconnected() or lifecycle.time.monotonic() >= deadline:
                        raise TimeoutError('runner create cancelled or expired')
                result = json.loads(process.stdout.readline())
                if result['provider_id'] != name:
                    raise ValueError('runner identity mismatch')
                with self.lock:
                    if key not in self.jobs or process.poll() is not None:
                        raise RuntimeError('runner exited during create')
                    self.jobs[key] = (process, result)
                return result
            except BaseException:
                with self.lock:
                    if key in self.jobs:
                        self.cancel(key)
                raise
            finally:
                process.stdout.close()
        # Registry mutations and cancellation remain serialized. Address allocation
        # uses lifecycle's separate cross-process flock.
        with self.lock:
            selected = [key for key in self.jobs if key[0] == controller
                        and (not pool or key[1] == pool)
                        and (not instance or key[2] == instance)]
            if command == 'ListInstances':
                if not pool:
                    raise ValueError('missing pool')
                return [self.jobs[key][1] | {'status': self.jobs[key][1]['status'] if self.jobs[key][0].poll() is None else 'deleted'}
                        for key in selected if self.jobs[key][0].poll() is None]
            if command == 'GetInstance':
                if len(selected) != 1 or not instance:
                    raise ValueError('unknown runner')
                process, result = self.jobs[selected[0]]
                return result | {'status': result['status'] if process.poll() is None else 'deleted'}
            if command in ('DeleteInstance', 'Stop', 'RemoveAllInstances'):
                if command != 'RemoveAllInstances' and not instance:
                    raise ValueError('missing runner')
                for key in selected:
                    self.cancel(key)
                return None
            raise ValueError('unsupported runner operation')


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def disconnected(self):
        readable = select.select([self.connection], [], [], 0)[0]
        return bool(readable) and not self.connection.recv(1, socket.MSG_PEEK)

    def do_POST(self):
        try:
            if not peer_allowed(self.connection) or self.path != '/provider':
                raise ValueError('host peer refused')
            size = int(self.headers.get('Content-Length', '0'))
            if not 0 <= size <= 65536:
                raise ValueError('request too large')
            data = self.rfile.read(size)
            result = self.server.controller.dispatch(
                *(self.headers.get('X-' + key, '') for key in ('Command', 'Controller', 'Pool', 'Instance')),
                json.loads(data) if data else {}, self.disconnected)
            body = b'' if result is None else json.dumps(result).encode()
            self.send_response(200)
        except Exception:
            body = b'runner refused or failed'
            self.send_response(403)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
            self.wfile.flush()
        except OSError:
            if self.headers.get('X-Command') == 'CreateInstance' and isinstance(locals().get('result'), dict):
                self.finish_create(result, False)
            raise
        if self.headers.get('X-Command') == 'CreateInstance' and isinstance(locals().get('result'), dict):
            self.finish_create(result, True)

    def finish_create(self, result, delivered):
        controller = self.server.controller
        key = (self.headers.get('X-Controller', ''), self.headers.get('X-Pool', ''), result['provider_id'])
        with controller.lock:
            if key not in controller.jobs:
                return  # A concurrent Delete/RemoveAll already cancelled it.
            if not delivered:
                controller.cancel(key)
                return
            process = controller.jobs[key][0]
            try:
                process.stdin.write('go\n')
                process.stdin.close()
            except OSError:
                controller.cancel(key)


class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True


def serve():
    controller = Controller()
    # Previous daemon's children share its systemd cgroup. After a crash, refuse
    # activation until the ordinary orphan sweeper has removed outstanding VMs.
    if any(vm.get('name', '').startswith('ci-') for vm in json.loads(lifecycle.incus('list', '--format=json'))):
        raise RuntimeError('outstanding runners require cleanup before activation')
    Path(SOCKET).unlink(missing_ok=True)
    with Server(SOCKET, Handler) as server:
        os.chmod(SOCKET, 0o600)
        server.controller = controller
        server.serve_forever()


if __name__ == '__main__':
    try:
        worker() if sys.argv[1:] == ['worker'] else serve()
    except Exception:
        raise SystemExit('runner refused or failed') from None
