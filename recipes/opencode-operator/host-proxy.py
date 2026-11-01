#!/usr/bin/python3
"""Host-only fixed-destination adapter. Never install this file in the guest.

One process per endpoint. Root-owned JSON arrives via systemd LoadCredential.
Only the fleet endpoint injects host credentials; the model endpoint forwards
only the guest's broker task capability. No redirects, cookies or arbitrary URLs.
"""
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
import threading
from urllib.parse import urlsplit


def request_headers(kind, config, incoming):
    headers = {k: incoming[k] for k in ('Content-Type', 'Accept', 'Mcp-Session-Id', 'Mcp-Protocol-Version', 'Last-Event-ID') if k in incoming}
    if kind == 'fleet':
        headers.update({'Authorization': 'Bearer ' + config['bearer'],
                        'CF-Access-Client-Id': config['access_client_id'],
                        'CF-Access-Client-Secret': config['access_client_secret']})
    else:
        auth = incoming.get('Authorization', '')
        if not auth.startswith('Bearer ') or len(auth) > 4103:
            raise ValueError('missing task capability')
        headers['Authorization'] = auth
    return headers


def allowed_request(kind, peer, method, path):
    return peer == '10.232.0.2' and (
        (kind == 'fleet' and path == '/mcp' and method in ('GET', 'POST', 'DELETE'))
        or (kind == 'model' and path == '/v1/responses' and method == 'POST'))


def serve(config):
    kind = config['kind']
    upstream = urlsplit(config['upstream'])
    if kind == 'fleet':
        assert upstream.scheme == 'https' and upstream.path == '/mcp'
        port = 4750
    else:
        assert kind == 'model' and upstream.scheme == 'http' and upstream.hostname == '10.231.0.1' and upstream.port == 8444 and upstream.path == ''
        port = 8444
    assert not upstream.username and not upstream.password and not upstream.query and not upstream.fragment

    class Handler(BaseHTTPRequestHandler):
        def setup(self):
            super().setup()
            self.connection.settimeout(30)

        def log_message(self, *_):
            pass  # No headers, bodies, capabilities or MCP output in logs.

        def do_GET(self):
            self.relay()

        def do_POST(self):
            self.relay()

        def do_DELETE(self):
            self.relay()

        def relay(self):
            if not allowed_request(kind, self.client_address[0], self.command, self.path):
                self.send_error(403)
                return
            connection = None
            try:
                if self.headers.get('Transfer-Encoding') or len(self.headers.get_all('Content-Length', [])) > 1:
                    raise ValueError('ambiguous framing')
                length = int(self.headers.get('Content-Length', '0'))
                if not 0 <= length <= 2**20:
                    raise ValueError('body too large')
                self.connection.settimeout(30)
                body = self.rfile.read(length)
                if len(body) != length:
                    raise ValueError('truncated body')
                headers = request_headers(kind, config, self.headers)
                cls = http.client.HTTPSConnection if upstream.scheme == 'https' else http.client.HTTPConnection
                connection = cls(upstream.hostname, upstream.port, timeout=60)
                connection.request(self.command, upstream.path if kind == 'fleet' else self.path, body, headers)
                response = connection.getresponse()
                # No redirect may take credentials elsewhere or expose Access login URLs.
                if 300 <= response.status < 400:
                    raise ValueError('upstream redirect refused')
                self.send_response(response.status)
                for key in ('Content-Type', 'Mcp-Session-Id', 'Mcp-Protocol-Version'):
                    if response.getheader(key):
                        self.send_header(key, response.getheader(key))
                self.end_headers()
                while chunk := response.read1(65536):
                    self.wfile.write(chunk)
                    self.wfile.flush()
            except (ValueError, OSError, http.client.HTTPException):
                self.close_connection = True
            finally:
                if connection:
                    connection.close()

    class Server(ThreadingHTTPServer):
        slots = threading.BoundedSemaphore(32)

        def process_request(self, request, client_address):
            if not self.slots.acquire(blocking=False):
                self.shutdown_request(request)
                return
            try:
                super().process_request(request, client_address)
            except BaseException:
                self.slots.release()
                raise

        def process_request_thread(self, request, client_address):
            try:
                super().process_request_thread(request, client_address)
            finally:
                self.slots.release()

    server = Server(('10.232.0.1', port), Handler)
    server.daemon_threads = True
    server.serve_forever()


if __name__ == '__main__':
    serve(json.loads(Path(sys.argv[1]).read_text()))
