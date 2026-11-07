#!/usr/bin/env python3
import importlib.util
import json
from pathlib import Path
import os
import unittest
import tempfile
import tarfile
import io
import hashlib
import subprocess

ROOT = Path(__file__).parent
spec = importlib.util.spec_from_file_location('launcher', ROOT / 'opencode-launch.py')
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)


class Harness(unittest.TestCase):
    def test_v2_install_and_checksum(self):
        lock = json.loads((ROOT / 'downloads.json').read_text())
        artifact = next(a for a in lock['artifacts'] if a.get('provides', {}).get('opencode'))
        self.assertEqual(artifact['version'], '2.2.5')
        self.assertEqual(artifact['sha256'], '09f44302c10fd036912f59c81fd1aef5df45dd06f649197f9dfc9bbe2a79614e')
        self.assertEqual(artifact['url'], 'https://github.com/anomalyco/opencode/releases/download/v2.2.5/opencode-linux-x64.tar.gz')
        # Upstream v2.2.5 LICENSE is identical to the reused MIT notice.
        notice = ROOT / 'opencode.LICENSE'
        self.assertEqual(hashlib.sha256(notice.read_bytes()).hexdigest(), '625f0f619133f89bbbb2abe37369613dfa1885eba1e50d02170deb62bb42cb6b')
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'usr/local/libexec').mkdir(parents=True)
            archive = root / artifact['name']
            with tarfile.open(archive, 'w:gz') as out:
                member = tarfile.TarInfo('opencode')
                member.size = 6
                out.addfile(member, io.BytesIO(b'binary'))
            artifact['sha256'] = hashlib.sha256(archive.read_bytes()).hexdigest()
            manifest = root / 'lock.json'
            manifest.write_text(json.dumps({'artifacts': [artifact]}))
            args = ['python3', str(ROOT / 'install-opencode.py'), str(root), str(archive), str(manifest)]
            subprocess.run(args, check=True)
            self.assertEqual((root / 'usr/local/libexec/opencode').read_bytes(), b'binary')
            archive.write_bytes(b'corrupt')
            self.assertNotEqual(subprocess.run(args, capture_output=True).returncode, 0)
            self.assertEqual((root / 'usr/local/libexec/opencode').read_bytes(), b'binary')

    def test_go_default_prefers_fast_model(self):
        launcher.catalog = lambda token: ['opencode/big-pickle', 'opencode-go/glm-5.3', 'opencode-go/glm-5.3-flash']
        env = launcher.environment('workspace-capability', json.loads((ROOT / 'opencode.json').read_text()))
        config = json.loads(env['OPENCODE_CONFIG_CONTENT'])
        self.assertEqual(config['model'], 'opencode-go-host/glm-5.3-flash')
        self.assertEqual(config['providers']['opencode-host']['models']['big-pickle']['modelID'], 'opencode/big-pickle')

    def test_free_default_without_go(self):
        launcher.catalog = lambda token: ['opencode/big-pickle', 'opencode/iceman-free']
        env = launcher.environment('workspace-capability', json.loads((ROOT / 'opencode.json').read_text()))
        self.assertEqual(json.loads(env['OPENCODE_CONFIG_CONTENT'])['model'], 'opencode-host/big-pickle')

    def test_broker_and_tenant_mcp(self):
        os.environ['OPENAI_API_KEY'] = 'provider-secret'
        os.environ['OPENCODE_CONFIG_CONTENT'] = 'untrusted'
        os.environ['OPENCODE_PASSWORD'] = 't3-local-password'
        os.environ['OPENCODE_SERVER_PASSWORD'] = 'legacy-local-password'
        launcher.catalog = lambda token: ['opencode/big-pickle', 'opencode/new-model', 'opencode-go/glm-5.3', 'gpt-6.1-sol']
        env = launcher.environment('workspace-capability', json.loads((ROOT / 'opencode.json').read_text()))
        self.assertNotIn('OPENAI_API_KEY', env)
        self.assertEqual(env['OPENCODE_PASSWORD'], 't3-local-password')
        self.assertEqual(env['OPENCODE_SERVER_PASSWORD'], 'legacy-local-password')
        self.assertEqual(env['OPENCODE_DISABLE_AUTOUPDATE'], 'true')
        config = json.loads(env['OPENCODE_CONFIG_CONTENT'])
        self.assertEqual(config['providers']['opencode-host']['settings'], {'baseURL': 'http://10.231.0.1:8444/v1', 'apiKey': 'workspace-capability'})
        self.assertEqual(config['mcp']['servers']['veg-mcp']['command'], ['/usr/local/bin/veg-guest', 'mcp'])
        self.assertEqual(config['mcp']['servers']['veg-mcp']['timeout'], {k: 930000 for k in ('startup', 'catalog', 'execution')})
        self.assertEqual(config['providers']['opencode-host']['package'], '@opencode/ai/providers/openai-compatible')
        self.assertEqual(config['policies'][:2], [{'action':'provider.use','resource':'*','effect':'deny'}, {'action':'provider.use','resource':'opencode-host','effect':'allow'}])
        self.assertEqual(set(config['providers']['opencode-host']['models']), {'big-pickle', 'new-model'})
        self.assertEqual(config['providers']['opencode-host']['canonical'], 'opencode')
        self.assertEqual(config['providers']['opencode-go-host']['models']['glm-5.3']['modelID'], 'opencode-go/glm-5.3')
        self.assertEqual(config['model'], 'opencode-go-host/glm-5.3')
        self.assertEqual(config['providers']['opencode-host']['models']['big-pickle']['name'], 'Big Pickle (Free)')
        self.assertNotIn('vegetableos', config['providers'])
        for args in [['auth', 'login'], ['--print-logs', 'auth', 'login'], ['acp', '--login'], ['acp', '--login=openai']]:
            with self.assertRaises(ValueError):
                launcher.validate(args)
        launcher.validate(['run', '--', 'auth'])
        self.assertEqual(config['permissions'], [{'action':'veg-mcp_*','resource':'*','effect':'allow'}])
        self.assertEqual(config['compaction'], {'auto':True, 'buffer':8192})
        self.assertNotIn('provider-secret', json.dumps(env))
        for token in ['', 'bad\nvalue', 'x' * 4097]:
            with self.assertRaises(ValueError):
                launcher.environment(token, config)


if __name__ == '__main__':
    unittest.main()
