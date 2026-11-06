#!/usr/bin/env python3
"""Exercise the actual broker probe source with a synthetic procfs."""
import ast
import glob
import fnmatch
import hashlib
import io
import os
from pathlib import Path
import sys
from unittest.mock import patch

source = ast.parse(Path('xtask/itest/containment2.py').read_text())
probe = next(node.value.value for node in ast.walk(source)
             if isinstance(node, ast.Assign) and isinstance(node.value, ast.Constant)
             and isinstance(node.value.value, str) and node.value.value.startswith('\nimport glob,hashlib,os,sys'))


def check(adapter=None, namespace="pid:[bench]"):
    # Parent, probe, child, unrelated broker. Test ancestors carry probe argv too.
    parents = {10: 0, 20: 10, 30: 20, 40: 10}
    commands = {pid: b'ThreadingHTTPServer probe' if pid in (10, 20, 30) else b'broker' for pid in parents}
    if adapter:
        parents[50] = 10
        commands[50] = adapter
    files = {}
    for pid, parent in parents.items():
        fields = ['S', str(parent)] + ['0'] * 17 + ['123']
        files[f'/proc/{pid}/stat'] = f'{pid} (python) ' + ' '.join(fields)
        files[f'/proc/{pid}/cmdline'] = commands[pid]
    def matches(pattern):
        return [name for name in files if fnmatch.fnmatch(name, pattern)]
    def read(name, mode='r'):
        value = files[name]
        return io.BytesIO(value) if 'b' in mode else io.StringIO(value)
    identity = '123:' + hashlib.sha256(adapter or b'absent').hexdigest()
    with patch('glob.glob', side_effect=matches), patch('builtins.open', side_effect=read), \
            patch('os.getpid', return_value=2), patch('os.readlink', side_effect=lambda path: '20' if path == '/proc/self' else 'pid:[bench]'), patch('os.getuid', return_value=0), \
            patch('os.path.exists', return_value=False), patch.object(sys, 'argv', ['probe', identity, namespace]):
        exec(compile(probe, '<actual isolation probe>', 'exec'), {})


check()  # The old probe falsely rejected its own argv here.
for adapter in (b'ThreadingHTTPServer adapter', b'renamed-adapter'):
    try:
        check(adapter)
    except AssertionError as error:
        assert str(error).startswith(('adapter visible in broker procfs', 'adapter proc entry visible'))
    else:
        raise AssertionError('visible adapter accepted')
try:
    check(namespace='pid:[wrong]')
except AssertionError as error:
    assert str(error) == 'probe did not enter broker PID namespace'
else:
    raise AssertionError('wrong PID namespace accepted')
print('BENCH-PID-PROBE PASS: own tree excluded; independent and renamed adapters rejected')

# Exercise the shell parser itself, including failure on an absent/duplicate
# header or malformed record. A banner must never become a snapshot.
import subprocess
shell = Path('xtask/itest/restore.sh').read_text()
parser = shell[shell.index('snapshot_count() {'):shell.index('\nnow=$(date +%s)', shell.index('snapshot_count() {'))]
header = 'NAME KIND CREATED_UNIX EXPIRES_UNIX (newest clean retained even after expiry)\n'
for listing, expected in [
    ('guest image 3.2.0, config 3.2.0\n' + header + 'snap Clean 1 2 guest image 3.2.0, config 3.2.0\n', '1'),
    (header, '0'), ('banner only\n', None), (header + header, None),
    (header + 'unexpected content\n', None), (header + 'snap Clean yesterday 2\n', None),
]:
    result = subprocess.run(['bash', '-euc', parser + '\nsnapshot_count'], input=listing, text=True, capture_output=True)
    if expected is None:
        assert result.returncode != 0, listing
    else:
        assert result.returncode == 0 and result.stdout.strip() == expected, result
print('BENCH-SNAPSHOT-COUNT PASS: banner ignored; exact empty/nonempty counts; bad/missing/duplicate headers rejected')

# Check real observer validation without root/nft: nft may elide the redundant
# ethertype equality, but it may never change a selector or the next drop.
import copy
import importlib.util
sys.path.insert(0, str(Path('xtask/itest').resolve()))
spec = importlib.util.spec_from_file_location('bench_channels', 'xtask/itest/containment-channels.py')
channels = importlib.util.module_from_spec(spec)
spec.loader.exec_module(channels)
cls = channels.IncusDropObserver
observer = cls.__new__(cls)
iif = {'match': {'op': '==', 'left': {'meta': {'key': 'iifname'}}, 'right': 'ws-test'}}
ethertype = {'match': {'op': '==', 'left': {'payload': {'protocol': 'ether', 'field': 'type'}}, 'right': 'ip6'}}
selector = {'match': {'op': '==', 'left': {'payload': {'protocol': 'ip6', 'field': 'daddr'}}, 'right': 'fd00::1'}}
original = dict(family='bridge', table='incus', chain='in.ws-alpha.eth0', handle=10, expr=[iif, ethertype, {'drop': None}])
observer.active = {'containment-incus-10': original}
observer.extra = [selector]
counted = dict(family='bridge', table='incus', chain='in.ws-alpha.eth0', handle=11,
               comment='containment-incus-10', expr=[iif, selector, {'counter': {'packets': 1, 'bytes': 100}}])
with patch.object(cls, 'read', return_value=[counted, original]):
    assert observer.measure()['containment-incus-10']['packets'] == 1
bad_rows = [[original, counted], [counted], [counted, {**original, 'expr': [iif, {'accept': None}]}]]
for expr in ([selector, {'counter': {'packets': 1}}],
             [iif, {**selector, 'match': {**selector['match'], 'right': 'fd00::2'}}, {'counter': {'packets': 1}}],
             [iif, selector, {'drop': None}, {'counter': {'packets': 1}}]):
    bad_rows.append([{**counted, 'expr': expr}, original])
for rows in bad_rows:
    with patch.object(cls, 'read', return_value=copy.deepcopy(rows)):
        try:
            observer.measure()
        except AssertionError:
            pass
        else:
            raise AssertionError('changed/missing/nonadjacent Incus drop or observer selector accepted')
print('BENCH-INCUS-OBSERVER PASS: redundant ethertype only; changed rule, selector, verdict and adjacency rejected')

# The broker writes newline JSON to a SOCK_STREAM socket; recv() may return
# just the opening brace. Exercise the real helper with fragmented real I/O.
import json
import socket
import threading
import time
control_node = next(n for n in ast.parse(Path('xtask/itest/containment2.py').read_text()).body
                    if isinstance(n, ast.FunctionDef) and n.name == 'control')
control_globals = dict(socket=socket, json=json)
exec(compile(ast.Module(body=[control_node], type_ignores=[]), '<actual broker control helper>', 'exec'), control_globals)


def control_reply(payload):
    client, server = socket.socketpair()
    class ConnectedSocket:
        def __enter__(self): return self
        def __exit__(self, *args): client.close()
        def connect(self, path): assert path == '/var/lib/vegetableos/broker/control.sock'
        def __getattr__(self, name): return getattr(client, name)
    def reply():
        try:
            command = b''
            while not command.endswith(b'\n'):
                command += server.recv(1024)
            assert json.loads(command) == {'command': 'issue'}
            server.sendall(payload[:1])
            time.sleep(.01)
            server.sendall(payload[1:])
        finally:
            server.close()
    thread = threading.Thread(target=reply)
    thread.start()
    try:
        with patch('socket.socket', return_value=ConnectedSocket()):
            return control_globals['control']({'command': 'issue'})
    finally:
        thread.join(timeout=2)
        assert not thread.is_alive(), 'synthetic control server did not exit'


assert control_reply(b'{"result":"synthetic-task"}\n') == 'synthetic-task'
for invalid in (b'{"result":"truncated"}', b'x' * 65537):
    try:
        control_reply(invalid)
    except (AssertionError, json.JSONDecodeError):
        pass
    else:
        raise AssertionError('incomplete/oversized control frame accepted')
print('BENCH-CONTROL-FRAME PASS: fragmented response assembled; missing newline and oversize rejected')

# Exercise the actual adapter Handler without opening a server: complete JSON
# usage and real terminal SSE are required by the production broker parser.
stub = next(n.value.value for n in ast.walk(ast.parse(Path('xtask/itest/containment2.py').read_text()))
            if isinstance(n, ast.Assign) and isinstance(n.value, ast.Constant)
            and isinstance(n.value.value, str) and n.value.value.startswith('\nimport http.server,json'))
body = ast.parse(stub)
namespace = {}
exec(compile(ast.Module(body=[n for n in body.body if isinstance(n, (ast.Import, ast.ClassDef))], type_ignores=[]), '<actual adapter handler>', 'exec'), namespace)
for streaming in (False, True):
    payload = json.dumps({'stream': streaming}).encode()
    handler = namespace['Handler'].__new__(namespace['Handler'])
    handler.headers = {'Content-Length': str(len(payload)), 'Authorization': 'Bearer synthetic-adapter-key'}
    handler.rfile = io.BytesIO(payload)
    handler.wfile = io.BytesIO()
    status, headers = [], {}
    handler.send_response = status.append
    handler.send_header = headers.__setitem__
    handler.end_headers = lambda: None
    with patch('builtins.open', return_value=io.StringIO('ok')):
        handler.do_POST()
    data = handler.wfile.getvalue()
    assert status == [200] and int(headers['Content-Length']) == len(data)
    if streaming:
        assert headers['Content-Type'] == 'text/event-stream'
        events = [json.loads(line[6:]) for line in data.decode().splitlines() if line.startswith('data: ')]
        assert [e['type'] for e in events] == ['response.created', 'response.completed']
        usage = events[-1]['response']['usage']
    else:
        assert headers['Content-Type'] == 'application/json'
        usage = json.loads(data)['usage']
    assert usage['input_tokens'] == 2 and usage['output_tokens'] == 3 and usage['total_tokens'] == 5
print('BENCH-ADAPTER-PROTOCOL PASS: JSON and terminal SSE both carry exact trusted five-token usage')

# A post-send disconnect must prove receipt before closing, with no response.
payload = b'{"model":"gpt-6.1-sol","input":"hello"}'
handler.headers = {'Content-Length': str(len(payload)), 'Authorization': 'Bearer synthetic-adapter-key'}
handler.rfile = io.BytesIO(payload)
handler.wfile = io.BytesIO()
handler.close_connection = False
status.clear()
headers.clear()
proofs = []
class Receipt(io.StringIO):
    def close(self):
        proofs.append(self.getvalue())
        super().close()
def mode_or_receipt(path, mode='r'):
    if path == '/run/containment2-mode':
        return io.StringIO('disconnect_after_request')
    assert path == '/run/containment2-forwarded' and mode == 'w'
    return Receipt()
with patch('builtins.open', side_effect=mode_or_receipt):
    handler.do_POST()
assert handler.rfile.tell() == len(payload) and proofs == [str(len(payload))]
assert handler.close_connection and status == [] and headers == {} and handler.wfile.getvalue() == b''
print('BENCH-ADAPTER-DISCONNECT PASS: full POST receipt recorded, socket closed, no response fabricated')

# The actual owner-plane JSON check must reject incomplete or weakened fences.
import contextlib
owner_shell = Path('xtask/itest/owner-plane.sh').read_text()
validator = owner_shell.split("<<'PANIC_OUTPUT'\n", 1)[1].split('\nPANIC_OUTPUT', 1)[0]
chain = dict(family='bridge', table='veg_panic', name='output', type='filter', hook='output', prio=-400, policy='accept')
rules = [dict(family='bridge', table='veg_panic', chain='output', expr=[
    {'match': {'op': '==', 'left': {'meta': {'key': 'oifname'}}, 'right': pattern}}, {'drop': None}]) for pattern in ('ws-*', 'vegbr-*')]
good = dict(nftables=[{'chain': chain}, *[{'rule': r} for r in rules]])
def panic_check(document):
    with patch('builtins.open', return_value=io.StringIO(json.dumps(document))), \
            patch.object(sys, 'argv', ['probe', 'bridge']), contextlib.redirect_stdout(io.StringIO()):
        exec(compile(validator, '<actual owner panic output check>', 'exec'), {})
panic_check(good)
bad_documents = [{'nftables': []}, {'nftables': good['nftables'][:-1]}]
for key, value in [('prio', 0), ('hook', 'input'), ('family', 'inet')]:
    bad = copy.deepcopy(good); bad['nftables'][0]['chain'][key] = value; bad_documents.append(bad)
for key, value in [('expr', [{'accept': None}]), ('chain', 'input')]:
    bad = copy.deepcopy(good); bad['nftables'][1]['rule'][key] = value; bad_documents.append(bad)
bad = copy.deepcopy(good); bad['nftables'][1]['rule']['expr'].insert(0, {'match': {'op': '==', 'left': {'meta': {'key': 'l4proto'}}, 'right': 'tcp'}}); bad_documents.append(bad)
for bad in bad_documents:
    try: panic_check(bad)
    except AssertionError: pass
    else: raise AssertionError('weakened or missing panic output fence accepted')
print('BENCH-PANIC-OUTPUT PASS: exact structured hook/priority/drop proof; missing/conditional/wrong-verdict fences rejected')
