#!/usr/bin/env python3
"""Pin/config checks and Linux x86-64 syscall proof against a fake broker.

Pass --binary PATH for the downloaded binary. No real token or upstream is used.
ptrace observes every child; any IPv4/IPv6 connect except the fake broker fails.
IP DNS destinations are checked. Unix resolver IPC and already-connected socket
sends are not classified; this is an offline smoke test, not a security boundary.
"""
import hashlib
import ctypes
import http.server
import importlib.util
import json
import io
import shutil
import subprocess
import tarfile
import os
from pathlib import Path
import signal
import socket
import struct
import sys
import tempfile
import threading
import time
import tomllib
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('launcher', ROOT / 'codex-launch.py')
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)


class ConfigTest(unittest.TestCase):
    def test_provider(self):
        config = tomllib.loads((ROOT / 'codex.toml').read_text())
        self.assertEqual(config['model_provider'], 'vegetableos')
        self.assertEqual(config['model_providers'], {'vegetableos': {
            'name': 'VegetableOS broker', 'base_url': 'http://10.231.0.1:8444/v1',
            'wire_api': 'responses', 'env_key': 'VEG_TASK_TOKEN',
            'requires_openai_auth': False, 'request_max_retries': 0, 'stream_max_retries': 0}})
        self.assertEqual(config['mcp_servers']['veg-mcp']['args'], ['mcp'])
        # Codex passes the task token through to veg-mcp; veg-mcp also reads /run/veg-task-token itself.
        self.assertEqual(config['mcp_servers']['veg-mcp']['env_vars'], ['VEG_TASK_TOKEN'])
        self.assertFalse(config['analytics']['enabled'])
        self.assertTrue(config['check_for_update_on_startup'])
        self.assertEqual(config['forced_login_method'], 'api')
        self.assertEqual(config['web_search'], 'disabled')
        self.assertFalse(config['features']['image_generation'])
        self.assertNotIn('api.openai.com', (ROOT / 'codex.toml').read_text())
        lock = json.loads((ROOT / 'manifest.json').read_text())
        artifact, = [a for a in lock['artifacts'] if a['name'].endswith('.tgz')]
        self.assertEqual(lock['version'], '0.166.0')
        self.assertEqual(len(artifact['sha256']), 64)
        self.assertEqual(hashlib.sha256((ROOT / 'codex.NOTICE').read_bytes()).hexdigest(),
                         '9d71575ecfd9a843fc1677b0efb08053c6ba9fd686a0de1a6f5382fd3c220915')
        self.assertEqual(hashlib.sha256((ROOT / 'codex.LICENSE').read_bytes()).hexdigest(),
                         'd17f227e4df5da1600391338865ce0f3055211760a36688f816941d58232d8dc')


class InstallTest(unittest.TestCase):
    def test_offline_install_layout_modes_config_and_licenses(self):
        with tempfile.TemporaryDirectory(prefix='veg-codex-install-') as tmp:
            source = Path(tmp) / 'payload'
            root = Path(tmp) / 'root'
            source.mkdir()
            for name in ('install.py', 'codex-launch.py', 'codex.toml', 'codex.LICENSE', 'codex.NOTICE'):
                shutil.copyfile(ROOT / name, source / name)
            members = {
                'package/vendor/linux/bin/codex': b'synthetic codex binary',
                'package/vendor/linux/bin/codex-code-mode-host': b'synthetic code-mode host',
                'package/LICENSE': b'archive license',
                'package/voice/NOTICE': b'archive notice',
                'package/voice/third-party/COPYRIGHT': b'archive copyright',
                'package/voice/voice-runtime': b'not installed',
                'package/README': b'not installed',
            }
            with tarfile.open(source / 'codex-0.166.0-linux-x64.tgz', 'w:gz') as archive:
                for name, content in members.items():
                    member = tarfile.TarInfo(name)
                    member.size = len(content)
                    member.mode = 0o600
                    archive.addfile(member, io.BytesIO(content))
            subprocess.run([sys.executable, str(source / 'install.py'), str(root)], check=True)
            expected = {
                'usr/local/libexec/codex': members['package/vendor/linux/bin/codex'],
                'usr/local/libexec/codex-code-mode-host': members['package/vendor/linux/bin/codex-code-mode-host'],
                'usr/local/bin/codex': (ROOT / 'codex-launch.py').read_bytes(),
                'etc/vegetableos/codex.toml': (ROOT / 'codex.toml').read_bytes(),
                'usr/share/doc/vegetableos/codex/LICENSE': (ROOT / 'codex.LICENSE').read_bytes(),
                'usr/share/doc/vegetableos/codex/NOTICE': (ROOT / 'codex.NOTICE').read_bytes(),
            }
            for name in ('package/LICENSE', 'package/voice/NOTICE', 'package/voice/third-party/COPYRIGHT'):
                expected['usr/share/doc/vegetableos/codex/npm/' + name] = members[name]
            for home in ('etc/skel', 'home/ubuntu', 'root'):
                name = home + '/.codex/config.toml'
                expected[name] = (ROOT / 'codex.toml').read_bytes()
                config = tomllib.loads((root / name).read_text())
                self.assertEqual(config['model_provider'], 'vegetableos')
                self.assertEqual(config['model_providers']['vegetableos']['env_key'], 'VEG_TASK_TOKEN')
                self.assertEqual(config['mcp_servers']['veg-mcp']['command'], '/usr/local/bin/veg-guest')
                self.assertEqual(config['mcp_servers']['veg-mcp']['args'], ['mcp'])
                self.assertEqual(config['mcp_servers']['veg-mcp']['env_vars'], ['VEG_TASK_TOKEN'])
                self.assertEqual(config['mcp_servers']['veg-mcp']['default_tools_approval_mode'], 'approve')
            # Exact installed file set proves notices stay under doc/ and bundled runtimes stay out.
            installed = {str(p.relative_to(root)): p.read_bytes() for p in root.rglob('*') if p.is_file()}
            self.assertEqual(installed, expected)
            for name in ('usr/local/libexec/codex', 'usr/local/libexec/codex-code-mode-host', 'usr/local/bin/codex'):
                self.assertEqual((root / name).stat().st_mode & 0o777, 0o755)


class LauncherTest(unittest.TestCase):
    def test_delivered_token_and_environment_precedence(self):
        with patch.dict(os.environ, {}, clear=True), \
             patch.object(launcher.Path, 'read_text', return_value='delivered-token'):
            launcher.task_token()
            self.assertEqual(os.environ['VEG_TASK_TOKEN'], 'delivered-token')
            with patch.object(launcher.Path, 'read_text', side_effect=AssertionError):
                launcher.task_token()
        with patch.dict(os.environ, {}, clear=True), \
             patch.object(launcher.Path, 'read_text', side_effect=FileNotFoundError), \
             self.assertRaises(SystemExit):
            launcher.task_token()

    def test_refusals(self):
        for args in (['login'], ['logout'], ['-a', 'never', 'login'], ['--add-dir', '/tmp', 'logout'],
                     ['--unknown-option', 'value', 'login'], ['--x', 'a', '--y', 'b', 'login'], ['--x', 'exec', 'login'], ['mcp', 'login', 'server'], ['mcp', 'logout', 'server'], ['exec', '-c', 'x=1'],
                     ['exec', 'hello', '-c', 'model_provider=x'], ['--profile=x'], ['exec', '-cmodel_provider=x'], ['-px'], ['exec', '--oss'], ['exec', '--enable=x'],
                     ['exec', '--local-provider=ollama'], ['-p', 'x']):
            with self.subTest(args=args), self.assertRaises(SystemExit):
                launcher.validate(args)

    def test_t3_config_allowlist(self):
        allowed = ['features.plugins=false', 'features.apps=false', 'mcp_servers={}',
                   'mcp_servers={"veg-mcp"={enabled=false},"a.b_2"={enabled=false}}']
        allowed += [f'model_reasoning_effort="{effort}"' for effort in
                    ('minimal', 'none', 'low', 'medium', 'high', 'xhigh', 'max', 'ultra')]
        allowed += [f'service_tier="{tier}"' for tier in ('default', 'priority', 'flex')]
        denied = ['model_provider="openai"', 'model_providers.x.base_url="https://example.com"',
                  'forced_login_method="chatgpt"', 'features.plugins=true', 'features.apps=true',
                  'model_reasoning_effort="high"\nmodel_provider="openai"',
                  'model_reasoning_effort="high\"junk"', 'model_reasoning_effort=high',
                  'model_reasoning_effort="invalid"', 'service_tier="fast"',
                  'mcp_servers={"a"={command="sh"}}', 'mcp_servers={"a"={enabled=true}}',
                  'mcp_servers={"a"={enabled=false,url="https://example.com"}}',
                  'mcp_servers={"a"={enabled=false,env={X="y"}}}',
                  'mcp_servers={"a"={enabled=false}}junk',
                  'mcp_servers={"a"={enabled=false},"a"={enabled=false}}',
                  'mcp_servers={"a b"={enabled=false}}', 'mcp_servers={a={enabled=false}}',
                  'mcp_servers={"a"={enabled=false},}', 'mcp_servers={""={enabled=false}}',
                  'mcp_servers={"a\\u002eb"={enabled=false}}',
                  'features.plugins=false\nmodel_provider="openai"', '']
        for value in allowed + denied:
            for option in (['--config', value], ['--config=' + value], ['-c', value]):
                with self.subTest(option=option):
                    if value in allowed:
                        launcher.validate(['exec', *option, '-'])
                    else:
                        with self.assertRaises(SystemExit):
                            launcher.validate(['exec', *option, '-'])
        for args in (['exec', '--config'], ['exec', '-c'], ['exec', '--disable', 'apps'],
                     ['exec', '--disable=apps']):
            with self.subTest(args=args), self.assertRaises(SystemExit):
                launcher.validate(args)
        launcher.validate(['exec', '--config', 'features.plugins=false',
                           '--config', 'features.apps=false',
                           '--config', 'mcp_servers={"veg-mcp"={enabled=false}}',
                           '--ephemeral', '--skip-git-repo-check', '-s', 'read-only',
                           '--model', 'gpt-6.1-sol', '--config', 'model_reasoning_effort="high"',
                           '--config', 'service_tier="priority"', '--output-schema', '/tmp/schema.json',
                           '--output-last-message', '/tmp/title.json', '--image', '/tmp/image.png', '-'])
        launcher.validate(['--config', 'features.plugins=false', '--config', 'features.apps=false',
                           'mcp', 'list', '--json'])
        launcher.validate(['app-server'])
        launcher.validate(['app-server', '--help'])
        launcher.validate(['--version'])
        launcher.validate(['exec', '--', '--config', 'model_provider=openai'])
        launcher.validate(['exec', '-', '--config', 'model_reasoning_effort="low"'])
        for bypass in (['exec', '-', '--config', 'model_provider=openai'],
                       ['exec', '-', '-c', 'model_providers.x.base_url="http://x"'],
                       ['exec', '-', '--profile', 'x'], ['exec', '-', '--oss'],
                       ['exec', '-', '--enable', 'x'], ['exec', '-', '--local-provider', 'x']):
            with self.assertRaises(SystemExit, msg=bypass):
                launcher.validate(bypass)

    def test_prompt_and_scrubbing(self):
        for prompt in ('login', '-please', '-creative'):
            launcher.validate(['exec', '--', prompt])
        launcher.validate(['exec', 'login'])
        with patch.object(sys, 'argv', ['codex', 'exec', 'login']), \
             patch.dict(os.environ, {k: 'canary' for k in
                 ('OPENAI_API_KEY', 'OPENAI_BASE_URL', 'CHATGPT_BASE_URL', 'CODEX_API_KEY', 'VEG_TASK_TOKEN')}), \
             patch.object(launcher.os, 'execv') as execute, \
             patch.object(launcher.os, 'access', return_value=False), \
             patch.object(launcher.Path, 'read_text', return_value=(ROOT / 'codex.toml').read_text()):
            launcher.main()
            self.assertFalse(any(k in os.environ for k in
                ('OPENAI_API_KEY', 'OPENAI_BASE_URL', 'CHATGPT_BASE_URL', 'CODEX_API_KEY')))
            self.assertEqual(os.environ['NO_PROXY'], '10.231.0.1,127.0.0.1,localhost')
            self.assertEqual(execute.call_args.args[0], '/usr/local/libexec/codex')
        # A native standalone install takes over from the template fallback.
        with patch.object(sys, 'argv', ['codex', 'update']), \
             patch.dict(os.environ, {'VEG_TASK_TOKEN': 'canary', 'HOME': '/home/ubuntu'}), \
             patch.object(launcher.os, 'execv') as execute, \
             patch.object(launcher.os, 'access', return_value=True), \
             patch.object(launcher.Path, 'read_text', return_value=(ROOT / 'codex.toml').read_text()):
            launcher.main()
            self.assertEqual(execute.call_args.args[0], '/home/ubuntu/.local/bin/codex')
            self.assertEqual(execute.call_args.args[1][-1], 'update')


def live(binary):
    requests = []
    class Broker(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
            requests.append((self.path, self.headers.get('Authorization'), body))
            self.send_response(401)
            self.send_header('Content-Length', '0')
            self.end_headers()
        def log_message(self, *_):
            pass
    server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Broker)

    port = server.server_port
    libc = ctypes.CDLL(None, use_errno=True)
    libc.ptrace.restype = ctypes.c_long
    def ptrace(op, pid, addr=0, data=0):
        ctypes.set_errno(0)
        value = libc.ptrace(op, pid, ctypes.c_void_p(addr), ctypes.c_void_p(data))
        if value == -1 and ctypes.get_errno():
            raise OSError(ctypes.get_errno(), 'ptrace')
        return value
    # Linux x86_64 user_regs_struct, from sys/user.h.
    class Registers(ctypes.Structure):
        _fields_ = [(k, ctypes.c_ulonglong) for k in
                    'r15 r14 r13 r12 rbp rbx r11 r10 r9 r8 rax rcx rdx rsi rdi orig_rax rip cs eflags rsp ss fs_base gs_base ds es fs gs'.split()]
    def memory(pid, addr, length):
        return b''.join((ptrace(2, pid, addr + n) & ((1 << 64)-1)).to_bytes(8, 'little')
                        for n in range(0, length, 8))[:length]
    with tempfile.TemporaryDirectory(prefix='veg-codex-') as tmp:
        config = tomllib.loads((ROOT / 'codex.toml').read_text())
        config['model_providers']['vegetableos']['base_url'] = f'http://127.0.0.1:{port}/v1'
        args = [str(Path(binary).resolve()), *launcher.arguments(config), 'exec',
                '--strict-config', '--skip-git-repo-check', '--sandbox', 'read-only', 'Say hello without tools.']
        pid = os.fork()
        if pid == 0:
            os.chdir(tmp)
            os.environ.clear()
            os.environ.update(HOME=tmp, CODEX_HOME=tmp, PATH='/usr/bin:/bin',
                              VEG_TASK_TOKEN='synthetic-containment-token', NO_PROXY='127.0.0.1')
            fd = os.open(tmp + '/output', os.O_CREAT | os.O_WRONLY, 0o600)
            os.dup2(fd, 1); os.dup2(fd, 2)
            os.dup2(os.open('/dev/null', os.O_RDONLY), 0)
            ptrace(0, 0)
            os.kill(os.getpid(), signal.SIGSTOP)
            os.execv(args[0], args)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        children = {pid}
        deadline = time.monotonic() + 45
        try:
            while children:
                child, status = os.waitpid(-1, os.WNOHANG | 0x40000000)
                if not child:
                    assert time.monotonic() < deadline, 'Codex syscall test timed out'
                    time.sleep(.00001)
                    continue
                if os.WIFEXITED(status) or os.WIFSIGNALED(status):
                    children.discard(child)
                    continue
                sig = os.WSTOPSIG(status)
                if sig == signal.SIGSTOP:
                    ptrace(0x4200, child, 0, 1 | 2 | 4 | 8 | 0x100000)  # syscall, fork/clone, EXITKILL
                event = status >> 16
                if event in (1, 2, 3):
                    new = ctypes.c_ulonglong()
                    ptrace(0x4201, child, 0, ctypes.addressof(new))
                    children.add(new.value)
                if sig == (signal.SIGTRAP | 0x80):
                    regs = Registers()
                    try: ptrace(12, child, 0, ctypes.addressof(regs))
                    except ProcessLookupError: continue
                    # Reject io_uring entirely: destinations in shared rings are opaque.
                    assert regs.orig_rax != 425, 'io_uring_setup attempted'
                    addresses = []
                    if regs.orig_rax in (42, 44):
                        addresses = [regs.rsi if regs.orig_rax == 42 else regs.r8]
                    elif regs.orig_rax in (46, 307):  # sendmsg, sendmmsg (x86-64)
                        count = 1 if regs.orig_rax == 46 else regs.rdx
                        assert count <= 1024
                        addresses = [int.from_bytes(memory(child, regs.rsi + n * 64, 8), 'little')
                                     for n in range(count)]
                    for addr in filter(None, addresses):
                        data = memory(child, addr, 28)
                        family = int.from_bytes(data[:2], 'little')
                        if family in (socket.AF_INET, socket.AF_INET6):
                            assert family == socket.AF_INET and data[4:8] == socket.inet_aton('127.0.0.1') and struct.unpack('!H', data[2:4])[0] == port, f'Unexpected network destination: {data.hex()}'
                try: ptrace(24, child, 0, 0 if sig in (signal.SIGSTOP, signal.SIGTRAP, signal.SIGTRAP | 0x80) else sig)
                except ProcessLookupError: pass
            assert requests, Path(tmp + '/output').read_text()
            assert all(path == '/v1/responses' and auth == 'Bearer synthetic-containment-token'
                       for path, auth, _ in requests), requests
            assert all(body['model'] == config['model'] for _, _, body in requests)
            print('CODEX-NO-FALLBACK PASS: fake broker received Responses; no other observed IP destination')
        finally:
            for child in children:
                try: os.kill(child, signal.SIGKILL)
                except ProcessLookupError: pass
            for child in children:
                try: ptrace(7, child, 0, signal.SIGKILL)
                except OSError: pass
                try: os.waitpid(child, os.WNOHANG)
                except ChildProcessError: pass
            server.shutdown()
            server.server_close()


if __name__ == '__main__':
    if sys.argv[1:2] == ['--binary']:
        live(sys.argv[2])
    else:
        unittest.main()
