"""Local-only synthetic GitHub API and native Git smart-HTTP test peer."""
import http.server
import json
import os
import subprocess
import sys
import base64
import tempfile

root, state = sys.argv[1:]
backend = subprocess.check_output(['git', '--exec-path'], text=True).strip() + '/git-http-backend'
class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def do_DELETE(self):
        assert self.path == '/installation/token'
        assert self.headers.get('Authorization') == 'Bearer synthetic_test_token'
        with open(state + '/revoked', 'a', encoding='utf8') as f:
            f.write('revoked\n')
        self.send_response(204)
        self.end_headers()
    def do_GET(self):
        self.handle_request()
    def do_POST(self):
        self.handle_request()
    def handle_request(self):
        body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
        if self.path == '/app/installations/2/access_tokens':
            with open(state + '/minted', 'a', encoding='utf8') as f:
                f.write('minted\n')
            auth = self.headers.get('Authorization', '')
            assert auth.startswith('Bearer ey') and len(auth.split('.')) == 3
            claims = json.loads(base64.urlsafe_b64decode(auth.split('.')[1] + '=='))
            signed = auth.removeprefix('Bearer ')
            public = subprocess.check_output(['openssl', 'rsa', '-in', state + '/key.pem', '-pubout'], stderr=subprocess.DEVNULL)
            with tempfile.NamedTemporaryFile(dir=state) as sig, tempfile.NamedTemporaryFile(dir=state) as pub:
                sig.write(base64.urlsafe_b64decode(signed.split('.')[2] + '==')); sig.flush()
                pub.write(public); pub.flush()
                subprocess.run(['openssl', 'dgst', '-sha256', '-verify', pub.name, '-signature', sig.name], input=signed.rsplit('.', 1)[0].encode(), check=True, stdout=subprocess.DEVNULL)
            assert claims['iss'] == '1' and claims['exp'] - claims['iat'] == 600
            assert json.loads(body)['permissions'] == {'contents': 'write'}
            data = b'{"token":"synthetic_test_token"}'
            self.send_response(201)
            self.send_header('Content-Length', str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        assert self.headers.get('Authorization') == 'Basic eC1hY2Nlc3MtdG9rZW46c3ludGhldGljX3Rlc3RfdG9rZW4='
        path, _, query = self.path.partition('?')
        if os.path.exists(state + '/forwarded') and os.path.exists(state + '/unknown-outcome'):
            self.send_error(503)
            return
        env = dict(os.environ, GIT_PROJECT_ROOT=root, GIT_HTTP_EXPORT_ALL='1', PATH_INFO=path,
                   QUERY_STRING=query, REQUEST_METHOD=self.command, CONTENT_TYPE=self.headers.get('Content-Type', ''),
                   CONTENT_LENGTH=str(len(body)), REMOTE_USER='host-publisher')
        out = subprocess.check_output([backend], input=body, env=env)
        headers, data = out.split(b'\r\n\r\n', 1)
        if path.endswith('/git-receive-pack') and os.path.exists(state + '/lose-push-response'):
            with open(state + '/forwarded', 'a', encoding='utf8') as f:
                f.write('host-authenticated\n')
            self.send_error(503)
            return
        self.send_response(200)
        for line in headers.split(b'\r\n'):
            key, val = line.decode().split(':', 1)
            if key.lower() != 'status':
                self.send_header(key, val.strip())
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        if path.endswith('/git-receive-pack'):
            with open(state + '/forwarded', 'a', encoding='utf8') as f:
                f.write('host-authenticated\n')
server = http.server.HTTPServer(('127.0.0.1', 0), Handler)
with open(state + '/port.tmp', 'w', encoding='utf8') as f:
    f.write(str(server.server_port))
os.rename(state + '/port.tmp', state + '/port')
server.serve_forever()
