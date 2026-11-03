#!/usr/bin/python3
"""Host-only authenticated ingress to the fixed operator guest loopback API."""
import base64
import hmac
import http.server
import json
import os
import re
import select
import subprocess
import threading
from pathlib import Path

# This program runs only on the host. The guest receives no ingress password.
GUEST = """
import sys, urllib.request, urllib.error
class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args): return None
path = sys.argv[2] + ('?limit=50' if sys.argv[2].endswith('/message') else '')
request = urllib.request.Request('http://127.0.0.1:4096' + path,
    data=sys.stdin.buffer.read() if sys.argv[1] == 'POST' else None,
    headers={'Content-Type':'application/json'}, method=sys.argv[1])
try:
    response = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect()).open(request, timeout=90)
    print(response.status, flush=True)
    while chunk := response.read1(8192):
        sys.stdout.buffer.write(chunk)
        sys.stdout.buffer.flush()
except Exception:
    sys.exit(1)
"""
SLOTS = threading.BoundedSemaphore(8)


def allowed(method, path):
    return ((method in ('GET', 'POST') and path == '/session')
            or (method == 'GET' and path == '/event')
            or (method == 'GET' and re.fullmatch(r'/session/ses_[A-Za-z0-9_]{1,124}/message', path))
            or (method == 'POST' and re.fullmatch(r'/session/ses_[A-Za-z0-9_]{1,124}/(prompt_async|abort)', path)))


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.0'

    def log_message(self, *args):
        pass  # Never log prompts, responses or authentication headers.

    def do_GET(self):
        self.relay()

    def do_POST(self):
        self.relay()

    def relay(self):
        self.connection.settimeout(5)
        if (not hmac.compare_digest(self.headers.get('Authorization', ''), self.server.authorization)
                or not allowed(self.command, self.path)):
            self.send_error(403)
            return
        if self.headers.get('Transfer-Encoding') or len(self.headers.get_all('Content-Length', [])) > 1:
            self.send_error(400)
            return
        try:
            length = int(self.headers.get('Content-Length', '0'))
            if not 0 <= length <= 32768 or (self.command == 'GET' and length):
                raise ValueError()
            body = self.rfile.read(length)
            if len(body) != length:
                raise ValueError()
            if self.command == 'POST':
                value = json.loads(body)
                if self.path.endswith('/prompt_async'):
                    if (not isinstance(value, dict) or set(value) != {'parts'}
                            or not isinstance(value['parts'], list) or not 1 <= len(value['parts']) <= 16
                            or not all(isinstance(p, dict) and set(p) == {'type', 'text'}
                                       and p['type'] == 'text' and isinstance(p['text'], str) and p['text']
                                       for p in value['parts'])):
                        raise ValueError()
                elif value != {}:
                    raise ValueError()
        except (ValueError, OSError):
            self.send_error(400)
            return
        if not SLOTS.acquire(blocking=False):
            self.send_error(429)
            return
        process = None
        timer = None
        try:
            process = subprocess.Popen(
                ['/usr/bin/incus', 'exec', 'op-operator', '--', '/usr/bin/python3',
                 '-c', GUEST, self.command, self.path],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=0)
            timer = threading.Timer(240, process.kill)
            timer.start()
            process.stdin.write(body)
            process.stdin.close()
            status = bytearray()
            while len(status) < 16 and not status.endswith(b'\n'):
                readable, _, _ = select.select([self.connection, process.stdout], [], [], 0.25)
                if self.connection in readable:
                    return
                if process.stdout in readable:
                    byte = process.stdout.read(1)
                    if not byte:
                        break
                    status.extend(byte)
            status = bytes(status).strip()
            if status not in (b'200', b'204'):
                self.send_error(502)
                return
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream' if self.path == '/event' else 'application/json')
            self.send_header('Cache-Control', 'no-store')
            self.end_headers()
            remaining = 4 * 1024 * 1024
            while remaining:
                # Watch downstream even when the guest has no bytes to send.
                readable, _, _ = select.select([self.connection, process.stdout], [], [], 0.25)
                if self.connection in readable:
                    break
                if process.stdout not in readable:
                    continue
                chunk = process.stdout.read(min(8192, remaining))
                if not chunk:
                    break
                remaining -= len(chunk)
                self.wfile.write(chunk)
                self.wfile.flush()
        except OSError:
            self.close_connection = True
        finally:
            if timer:
                timer.cancel()
            if process:
                if process.poll() is None:
                    process.kill()
                process.wait()
                process.stdout.close()
            SLOTS.release()


def main():
    secret = Path(os.environ['CREDENTIALS_DIRECTORY']) / 'password'
    password = secret.read_text().strip()
    if not 32 <= len(password) <= 256:
        raise ValueError('invalid host ingress password')
    server = http.server.ThreadingHTTPServer(('127.0.0.1', 4097), Handler)
    server.daemon_threads = True
    server.authorization = 'Basic ' + base64.b64encode(('opencode:' + password).encode()).decode()
    server.serve_forever()


if __name__ == '__main__':
    main()
