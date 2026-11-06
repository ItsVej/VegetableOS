#!/usr/bin/python3
"""Fixed CI proxy/broker endpoints, host only. Reuse the public-IP policy guard."""
import importlib.machinery
import importlib.util
import ipaddress
import json
from pathlib import Path
import socket
import socketserver
import sys

loader = importlib.machinery.SourceFileLoader('guard', '/usr/libexec/vegetableos-egress-guard')
spec = importlib.util.spec_from_loader(loader.name, loader)
guard = importlib.util.module_from_spec(spec)
loader.exec_module(guard)


class Endpoint(socketserver.BaseRequestHandler):
    def handle(self):
        try:
            ip = ipaddress.IPv4Address(self.client_address[0])
            if ip not in ipaddress.IPv4Network('10.233.0.0/24') or int(ip) % 256 not in range(2, 255):
                raise ValueError('CI peers only')
            if self.server.server_address[1] == 8444:
                # Fixed broker only; cannot route to hub/fleet MCP or inject auth.
                with socket.create_connection(('10.231.0.1', 8444), 10) as upstream:
                    guard.tunnel(self.request, upstream)
                return
            data = guard.headers(self.request)
            method, target, version = data.split(b'\r\n', 1)[0].decode('ascii').split(' ')
            if method != 'CONNECT' or version not in ('HTTP/1.0', 'HTTP/1.1'):
                raise ValueError('CONNECT only')
            allowed = json.loads(Path('/etc/vegetableos/runner-endpoints.json').read_text())
            host = guard.destination(target, allowed)
            addresses = guard.resolve(host)
            with socket.create_connection(('127.0.0.1', 4751), 10) as upstream:
                upstream.sendall(f'CONNECT {addresses[0]}:443 HTTP/1.1\r\nHost: {addresses[0]}:443\r\n\r\n'.encode())
                if guard.headers(upstream).split(b' ', 2)[1:2] != [b'200']:
                    raise ValueError('smokescreen denied')
                self.request.sendall(b'HTTP/1.1 200 Connection Established\r\n\r\n')
                guard.tunnel(self.request, upstream)
        except (OSError, ValueError, KeyError, UnicodeError, TypeError, IndexError):
            try:
                self.request.sendall(b'HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n')
            except OSError:
                pass


if __name__ == '__main__':
    port = int(sys.argv[1])
    assert port in (4750, 8444)
    with guard.Server(('10.233.0.1', port), Endpoint) as server:
        server.serve_forever()
