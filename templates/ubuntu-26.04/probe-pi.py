#!/usr/bin/env python3
"""Offline real-Pi header probe. Usage: probe-pi.py VERIFIED_TARBALL_CACHE NODE.

The installer verifies all 123 tarballs before extraction. Test-only Python patches
redirect the production wrapper to a loopback mock and add a Node socket guard;
no guest environment/argv override is added to the installed wrapper.
"""
import http.server
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import threading

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, HERE / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def probe(cache, node):
    received = []

    class Mock(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
            received.append((self.path, self.headers.get('Authorization'), body['model']))
            self.send_response(401)
            self.send_header('Content-Type', 'application/json')
            self.end_headers()
            self.wfile.write(b'{"error":{"type":"authentication_error","message":"probe complete"}}')

        def log_message(self, *args):
            pass

    with tempfile.TemporaryDirectory(prefix='veg-pi-probe-') as tmp:
        root = Path(tmp)
        load('install-pi').install(root, cache, HERE / 'downloads.json')
        cli = root / 'opt/pi/node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js'
        assert json.loads((cli.parents[1] / 'package.json').read_text())['version'] == '1.6.0'
        server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Mock)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        port = server.server_port
        guard = root / 'guard.cjs'
        attempts = root / 'connections.jsonl'
        guard.write_text('''const net = require('node:net');
const fs = require('node:fs');
const original = net.Socket.prototype.connect;
net.Socket.prototype.connect = function(...args) {
  const o = Array.isArray(args[0]) ? args[0][0] : args[0];
  const host = o?.host;
  const port = Number(o?.port);
  fs.appendFileSync(ATTEMPTS, JSON.stringify({host, port}) + '\\n');
  if (host !== '127.0.0.1' || port !== PORT) throw new Error('Unexpected network destination');
  return original.apply(this, args);
};
'''.replace('ATTEMPTS', json.dumps(str(attempts))).replace('PORT', str(port)))
        try:
            for model, path in [('gpt-6.1-sol', '/v1/responses'),
                                ('claude-sonnet-4-5-20250929', '/v1/messages')]:
                # Import the actual wrapper; only test code can patch these constants.
                bootstrap = root / 'launch.py'
                bootstrap.write_text(f'''import importlib.util
import os
import sys
spec = importlib.util.spec_from_file_location('launcher', {str(HERE / 'pi-launch.py')!r})
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
m.NODE = {str(node)!r}
m.CLI = {str(cli)!r}
m.BROKER_URL = 'http://127.0.0.1:{port}'
original = m.environment
def environment(*args):
    env = original(*args)
    env['NODE_OPTIONS'] = '--require={guard}'
    return env
m.environment = environment
m.main()
''')
                process = subprocess.Popen([sys.executable, str(bootstrap), '--model', model,
                                            '--no-session', '-p', 'hi'],
                                           env={'HOME': str(root), 'PATH': os.environ['PATH'],
                                                'VEG_TASK_TOKEN': 'synthetic-pi-capability'},
                                           cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                           stderr=subprocess.PIPE, text=True)
                try:
                    if model.startswith('gpt-'):
                        # Wait until startup completes enough to block on piped input.
                        # Keeping stdin open must not send a prompt prematurely.
                        time.sleep(2)
                        assert process.poll() is None and not received, received
                    stdout, stderr = process.communicate(input='', timeout=30)
                finally:
                    if process.poll() is None:
                        process.kill()
                        process.communicate()
                expected = (path, 'Bearer synthetic-pi-capability', model)
                assert received[-1:] == [expected], (received, stdout, stderr, attempts.read_text() if attempts.exists() else 'no connections')
                assert len(received) == (1 if model.startswith('gpt-') else 2), received
                print(f'Pi 1.6.0 {model}: POST {path} Authorization: {expected[1]} (exact match)')
            connections = [json.loads(line) for line in attempts.read_text().splitlines()]
            assert len(connections) == 2, connections
            assert all(c == {'host': '127.0.0.1', 'port': port} for c in connections), connections
            print('STDIN: open pipe waits; closing it delivers the print prompt')
            print('NETWORK: exactly 2 loopback connections; no other destinations attempted')
            print('PROBE_EXIT=0')
        finally:
            server.shutdown()
            server.server_close()
            thread.join()


if __name__ == '__main__':
    probe(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
