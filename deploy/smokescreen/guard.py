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


def destination(target, allowed):
    if not isinstance(allowed, list) or not all(isinstance(h, str) for h in allowed):
        raise ValueError('policy must be a list of strings')
    match = re.fullmatch(r'([a-z0-9-]+(?:\.[a-z0-9-]+)+):443', target)
    if not match or match[1] not in allowed:
        raise ValueError('destination not allowed')
    host = match[1]
    if len(host) > 253 or any(len(p) > 63 or p.startswith('-') or p.endswith('-') for p in host.split('.')):
        raise ValueError('invalid hostname')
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
        allowed = allowed + ['clerk.t3.codes', 'relay.t3.codes', 'github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com']
        if grant['install_until'] > time.time():
            allowed += ['api.github.com', 'registry.npmjs.org', 't3.codes']
    return allowed


def checked_addresses(addresses):
    if not addresses:
        raise ValueError('no DNS answers')
    for address in addresses:
        ip = ipaddress.ip_address(address)
        if ip.version != 4 or not ip.is_global or ip.is_multicast or ip.is_reserved:
            raise ValueError('non-public IPv4 destination denied')
    return sorted(set(addresses))


def resolve(host):
    return checked_addresses([r[4][0] for r in socket.getaddrinfo(
        host, 443, family=socket.AF_INET, type=socket.SOCK_STREAM) if r[0] == socket.AF_INET])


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
            if method != 'CONNECT' or version not in ('HTTP/1.0','HTTP/1.1'):
                raise ValueError('CONNECT only')
            identity = json.loads((STATE / f'{self.client_address[0]}.json').read_text())
            template = identity['template']
            if not re.fullmatch(r'[a-z0-9.-]+', template):
                raise ValueError('invalid template')
            allowed = json.loads((POLICIES / f'{template}.json').read_text())
            allowed = workspace_policy(identity, allowed, self.client_address[0])
            host = destination(target, allowed)
            addresses = resolve(host)
            with socket.create_connection(('127.0.0.1',4751),10) as upstream:
                # Numeric CONNECT pins the checked answer. Smokescreen applies
                # its own private-range checks too. Never pass role/auth headers.
                upstream.sendall(f'CONNECT {addresses[0]}:443 HTTP/1.1\r\nHost: {addresses[0]}:443\r\n\r\n'.encode())
                response = headers(upstream)
                if response.split(b' ',2)[1:2] != [b'200']:
                    raise ValueError('smokescreen denied destination')
                self.request.sendall(b'HTTP/1.1 200 Connection Established\r\n\r\n')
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
