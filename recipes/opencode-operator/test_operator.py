#!/usr/bin/env python3
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('proxy', ROOT / 'host-proxy.py')
proxy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(proxy)


class OperatorTest(unittest.TestCase):
    def test_live_harness_syntax(self):
        for script in ('bench.py', 'bench-host.py'):
            compile((ROOT / script).read_text(), str(ROOT / script), 'exec')
        subprocess.run(['bash', '-n', str(ROOT.parents[1] / 'xtask/itest/operator.sh')], check=True)


    def test_spoof_counter_requires_exact_bridge_drop(self):
        spec = importlib.util.spec_from_file_location('bench', ROOT / 'bench.py')
        bench = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(bench)
        fixture = json.loads((ROOT.parents[1] / 'crates/veg-node/tests/operator-nft.json').read_text())
        rules = [item for item in fixture['nftables'] if item.get('rule', {}).get('family') == 'bridge'
                 and item['rule']['chain'] == 'prerouting']
        drop = rules[-1]
        drop['rule']['expr'][1]['counter']['packets'] = 7
        with patch.object(bench, 'run', return_value=json.dumps({'nftables': rules})):
            self.assertEqual(bench.spoof_drop_packets(), 7)
        for bad in (rules[:-1], rules + [drop]):
            with patch.object(bench, 'run', return_value=json.dumps({'nftables': bad})):
                with self.assertRaises(AssertionError):
                    bench.spoof_drop_packets()

    def test_pins_and_config(self):
        raw = (ROOT / 'manifest.json').read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(), (ROOT / 'manifest.sha256').read_text().strip())
        manifest = json.loads(raw)
        self.assertEqual(manifest['ports'], [4096])
        self.assertTrue(manifest['credential_types'])
        for artifact in manifest['artifacts']:
            if artifact['url'] is None:
                self.assertEqual(hashlib.sha256((ROOT / artifact['name']).read_bytes()).hexdigest(), artifact['sha256'])
        config = json.loads((ROOT / 'opencode.json').read_text())
        self.assertEqual(config['enabled_providers'], ['openai'])
        self.assertEqual(config['model'], 'openai/gpt-6.1-sol')
        self.assertEqual(config['small_model'], 'openai/gpt-6.1-sol')
        self.assertEqual(set(config['provider']['openai']['models']), {'gpt-6.1-sol'})
        self.assertEqual(config['provider']['openai']['options']['baseURL'], 'http://10.232.0.1:8444/v1')
        self.assertEqual(config['mcp'], {'fleet': {'type': 'remote', 'url': 'http://10.232.0.1:4750/mcp', 'enabled': True, 'oauth': False}})
        self.assertNotIn('apiKey', config['provider']['openai']['options'])
        self.assertEqual(config['share'], 'disabled')
        self.assertEqual(config['permission'], {'*': 'deny', 'fleet_*': 'allow'})

    def test_host_credentials_overwrite_untrusted_headers(self):
        incoming = {'Authorization': 'Bearer attacker', 'CF-Access-Client-Secret': 'attacker', 'Cookie': 'secret', 'Host': 'evil', 'Content-Type': 'application/json'}
        config = dict(bearer='host-bearer', access_client_id='host-id', access_client_secret='host-secret')
        headers = proxy.request_headers('fleet', config, incoming)
        self.assertEqual(headers['Authorization'], 'Bearer host-bearer')
        self.assertEqual(headers['CF-Access-Client-Secret'], 'host-secret')
        self.assertNotIn('Cookie', headers)
        self.assertNotIn('Host', headers)
        model = proxy.request_headers('model', {}, incoming)
        self.assertEqual(model['Authorization'], 'Bearer attacker')
        self.assertNotIn('CF-Access-Client-Secret', model)

    def test_proxy_routes_are_exact(self):
        self.assertTrue(proxy.allowed_request('fleet', '10.232.0.2', 'POST', '/mcp'))
        self.assertTrue(proxy.allowed_request('model', '10.232.0.2', 'POST', '/v1/responses'))
        for peer in ('127.0.0.1', '10.231.0.2', '10.232.0.3'):
            self.assertFalse(proxy.allowed_request('fleet', peer, 'POST', '/mcp'))
        for path in ('/mcp/', '/mcp?url=evil', 'https://evil/mcp', '/%6dcp', '/v1/models', '/node', '/auth'):
            for kind in ('fleet', 'model'):
                self.assertFalse(proxy.allowed_request(kind, '10.232.0.2', 'POST', path))
        self.assertFalse(proxy.allowed_request('model', '10.232.0.2', 'GET', '/v1/responses'))

    def test_offline_install_copies_no_host_proxy(self):
        import io
        import shutil
        import tarfile
        with tempfile.TemporaryDirectory() as temp:
            source = Path(temp) / 'payload'
            shutil.copytree(ROOT, source)
            # Synthetic archive exercises extraction without redistributing upstream.
            with tarfile.open(source / 'opencode-linux-x64-1.19.5.tgz', 'w:gz') as archive:
                member = tarfile.TarInfo('package/bin/opencode')
                member.size = 4
                archive.addfile(member, io.BytesIO(b'test'))
            root = Path(temp) / 'root'
            subprocess.run(['python3', str(source / 'install.py'), str(root)], check=True)
            self.assertEqual((root / 'usr/local/libexec/opencode').read_bytes(), b'test')
            self.assertFalse(list(root.rglob('host-proxy*')))
            self.assertNotIn('OPENCODE_SERVER_PASSWORD', (root / 'usr/local/bin/veg-operator').read_text().split("if __name__")[1])


if __name__ == '__main__':
    unittest.main()
