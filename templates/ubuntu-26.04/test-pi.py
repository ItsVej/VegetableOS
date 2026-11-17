#!/usr/bin/env python3
import base64
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, HERE / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


launcher = load('pi-launch')
installer = load('install-pi')


class Pi(unittest.TestCase):
    def test_capability_and_environment(self):
        with patch.dict(os.environ, {'VEG_TASK_TOKEN': 'capability', 'OPENAI_API_KEY': 'secret',
                                     'GH_TOKEN': 'copilot-token', 'XAI_API_KEY': 'secret', 'HF_TOKEN': 'vendor-token', 'MINIMAX_API_KEY': 'vendor-key',
                                     'T3_MCP_URL': 'http://localhost:1234', 'T3_MCP_BEARER_TOKEN': 't3-bearer',
                                     'T3_PI_RUNTIME_MODE': 'approval-required', 'T3_PI_MCP_EXTENSION_PATH': '/t3.ts', 'AWS_PROFILE': 'vendor',
                                     'PI_CODING_AGENT_DIR': '/vendor', 'NODE_OPTIONS': 'unsafe',
                                     'T3_PI_MCP_CONFIG': 'extension-data', 'MCP_API_KEY': 't3-mcp-secret', 'HTTP_PROXY': 'proxy'}, clear=True):
            self.assertEqual(launcher.capability(), 'capability')
            env = launcher.environment(launcher.capability(), '/private')
            self.assertEqual(env['T3_PI_MCP_CONFIG'], 'extension-data')
            self.assertEqual(env['HTTP_PROXY'], 'proxy')
            self.assertNotIn('PI_OFFLINE', env)
            self.assertNotIn('PI_SKIP_VERSION_CHECK', env)
            self.assertEqual(env['PI_CODING_AGENT_DIR'], '/private')
            self.assertIn('10.231.0.1', env['NO_PROXY'])
            self.assertNotIn('OPENAI_API_KEY', env)
            self.assertNotIn('XAI_API_KEY', env)
            self.assertNotIn('GH_TOKEN', env)
            self.assertEqual(env['MCP_API_KEY'], 't3-mcp-secret')
            self.assertNotIn('NODE_OPTIONS', env)
            self.assertNotIn('AWS_PROFILE', env)
            self.assertNotIn('HF_TOKEN', env)
            self.assertNotIn('MINIMAX_API_KEY', env)
            for key in ('T3_MCP_URL', 'T3_MCP_BEARER_TOKEN', 'T3_PI_RUNTIME_MODE', 'T3_PI_MCP_EXTENSION_PATH'):
                self.assertEqual(env[key], os.environ[key])
        with patch.dict(os.environ, {}, clear=True), patch.object(Path, 'read_text', return_value='file-capability\n'):
            self.assertEqual(launcher.capability(), 'file-capability')
        for token in ('', 'bad\nvalue', 'x' * 4097):
            with patch.dict(os.environ, {'VEG_TASK_TOKEN': token}, clear=True), patch.object(Path, 'read_text', return_value=''):
                with self.assertRaises(ValueError):
                    launcher.capability()

    def test_t3_argv(self):
        args = ['--mode', 'rpc', '--session', '/tmp/t3 session.jsonl', '-e', '/tmp/t3 extension.ts',
                '--provider', 'vegetableos', '--model', 'gpt-6.1-sol']
        self.assertEqual(launcher.arguments(args), ['--no-approve', *args])
        self.assertEqual(launcher.arguments(['--no-session'])[-1], '--no-session')
        for args in (['-p', 'install'], ['--session', 'login'], ['-e', 'auth']):
            self.assertEqual(launcher.arguments(args)[-len(args):], args)
        auth = ['auth', 'check', '--provider', 'vegetableos', '--json', '--no-refresh']
        self.assertEqual(launcher.arguments(auth), auth)
        with patch.object(launcher.sys, 'argv', ['pi', 'update']), \
                patch.object(launcher, 'profile', return_value=Path('/private')), \
                patch.object(launcher, 'capability', side_effect=AssertionError('maintenance requested a token')), \
                patch.object(launcher, 'execute') as execute:
            launcher.main()
            self.assertEqual(execute.call_args.args[0], ['update'])
        with patch.object(launcher.sys, 'argv', ['pi', '--version']), \
                patch.object(launcher, 'profile', side_effect=AssertionError('version created a profile')), \
                patch.object(launcher, 'execute') as execute:
            launcher.main()
            self.assertEqual(execute.call_args.args[0], ['--version'])
        for args in (['--login'], ['login'], ['auth', 'login'], ['auth', 'print-api-key'],
                     ['--api-key=secret'], ['--provider', 'openai'], ['--model', 'openai/gpt-6.1-sol'],
                     ['--model', 'grok-4'], ['--models', '*']):
            with self.assertRaises(ValueError):
                launcher.arguments(args)

    def test_config(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            launcher.configure(directory)
            provider = json.loads((directory / 'models.json').read_text())['providers']['vegetableos']
            self.assertEqual(provider['baseUrl'], 'http://10.231.0.1:8444/v1')
            self.assertEqual(provider['apiKey'], '$VEG_TASK_TOKEN')
            self.assertTrue(provider['authHeader'])
            self.assertEqual([(m['contextWindow'], m['maxTokens']) for m in provider['models']],
                             [(500000, 128000), (200000, 64000)])
            self.assertEqual([m['api'] for m in provider['models']], ['openai-responses', 'anthropic-messages'])
            settings = json.loads((directory / 'settings.json').read_text())
            self.assertEqual(settings['defaultModel'], 'gpt-6.1-sol')
            self.assertNotIn('packages', settings)
            settings['packages'] = ['npm:owner-package']
            settings['extensions'] = ['./owner-extension.ts']
            (directory / 'settings.json').write_text(json.dumps(settings))
            launcher.configure(directory)
            updated = json.loads((directory / 'settings.json').read_text())
            self.assertEqual(updated['packages'], settings['packages'])
            self.assertEqual(updated['extensions'], settings['extensions'])
            self.assertEqual((directory / 'auth.json').read_text(), '{}')
            self.assertTrue(all(p.stat().st_mode & 0o777 == 0o600 for p in directory.iterdir()))

    def test_private_stable_profile(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(Path, 'home', return_value=Path(tmp)):
            directory = launcher.profile()
            self.assertEqual(directory, launcher.profile())
            launcher.configure(directory)
            sessions = directory / 'sessions'
            sessions.mkdir()
            (sessions / 'previous.jsonl').write_text('session')
            launcher.configure(directory)
            self.assertEqual((sessions / 'previous.jsonl').read_text(), 'session')
            (directory / 'auth.json').unlink()
            target = Path(tmp) / 'untouched'
            target.write_text('untouched')
            (directory / 'auth.json').symlink_to(target)
            with self.assertRaises(ValueError):
                launcher.configure(directory)
            self.assertEqual(target.read_text(), 'untouched')
            directory.chmod(0o755)
            with self.assertRaises(ValueError):
                launcher.profile()
            directory.chmod(0o700)
            with patch.object(launcher.os, 'getuid', return_value=os.getuid() + 1):
                with self.assertRaises(ValueError):
                    launcher.profile()
        with tempfile.TemporaryDirectory() as tmp, patch.object(Path, 'home', return_value=Path(tmp)):
            target = Path(tmp) / 'target'
            target.mkdir(mode=0o700)
            (Path(tmp) / '.veg-pi').symlink_to(target)
            with self.assertRaises(ValueError):
                launcher.profile()

    def test_offline_install(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            archive = root / 'pi.tgz'
            with tarfile.open(archive, 'w:gz') as tar:
                member = tarfile.TarInfo('package/LICENSE')
                member.size = 3
                tar.addfile(member, io.BytesIO(b'MIT'))
            data = archive.read_bytes()
            artifact = dict(name='pi.tgz', pi_path='node_modules/pi',
                            sha256=hashlib.sha256(data).hexdigest(),
                            integrity='sha512-' + base64.b64encode(hashlib.sha512(data).digest()).decode())
            manifest = root / 'lock.json'
            manifest.write_text(json.dumps({'artifacts': [artifact]}))
            installer.install(root / 'guest', root, manifest)
            self.assertEqual((root / 'guest/opt/pi/node_modules/pi/LICENSE').read_text(), 'MIT')
            self.assertTrue((root / 'guest/usr/local/bin/pi').stat().st_mode & 0o111)
            archive.write_bytes(b'corrupt')
            with self.assertRaises(ValueError):
                installer.install(root / 'guest', root, manifest)


if __name__ == '__main__':
    unittest.main()
