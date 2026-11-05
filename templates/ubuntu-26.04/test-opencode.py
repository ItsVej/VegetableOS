#!/usr/bin/env python3
import importlib.util
import json
from pathlib import Path
import os
import unittest

ROOT = Path(__file__).parent
spec = importlib.util.spec_from_file_location('launcher', ROOT / 'opencode-launch.py')
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)


class Harness(unittest.TestCase):
    def test_broker_and_tenant_mcp(self):
        os.environ['OPENAI_API_KEY'] = 'provider-secret'
        os.environ['OPENCODE_CONFIG_CONTENT'] = 'untrusted'
        env = launcher.environment('workspace-capability', json.loads((ROOT / 'opencode.json').read_text()))
        self.assertNotIn('OPENAI_API_KEY', env)
        config = json.loads(env['OPENCODE_CONFIG_CONTENT'])
        self.assertEqual(config['provider']['openai']['options'], {'baseURL': 'http://10.231.0.1:8444/v1', 'apiKey': 'workspace-capability'})
        self.assertEqual(config['mcp']['veg-mcp']['command'], ['/usr/local/bin/veg-guest', 'mcp'])
        self.assertEqual(config['mcp']['veg-mcp']['timeout'], 930000)
        self.assertEqual(config['provider']['openai']['whitelist'], ['gpt-6.1-sol'])
        self.assertEqual(config['provider']['openai']['models']['gpt-6.1-sol']['limit'], {'context':32768,'output':8192})
        for args in [['auth', 'login'], ['--print-logs', 'auth', 'login']]:
            with self.assertRaises(ValueError):
                launcher.validate(args)
        launcher.validate(['run', '--', 'auth'])
        self.assertEqual(config['permission']['veg-mcp_*'], 'allow')
        self.assertNotIn('provider-secret', json.dumps(env))
        for token in ['', 'bad\nvalue', 'x' * 4097]:
            with self.assertRaises(ValueError):
                launcher.environment(token, config)


if __name__ == '__main__':
    unittest.main()
