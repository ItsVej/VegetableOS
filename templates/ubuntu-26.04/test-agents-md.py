#!/usr/bin/env python3
"""Generator test without an image build, network, or credentials."""
import importlib.util
import json
import pathlib
import tempfile
import unittest

HERE = pathlib.Path(__file__).parent
spec = importlib.util.spec_from_file_location('agents_md', HERE / 'agents-md.py')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class Instructions(unittest.TestCase):
    def test_manifest_libraries_and_registrations(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            module.install(root, HERE.parents[1] / 'plans/agent-toolkit.md')
            text = (root / 'usr/share/vegetableos/AGENTS.md').read_text()
            for tool in json.loads((HERE / 'tools.json').read_text())['tools']:
                self.assertIn(f'{tool["name"]} {tool["version"]}: {tool["purpose"]}', text)
            for name in ('Pydantic', 'HTTPX', 'orjson', 'Serde', 'serde_json', 'regex', 'ignore', 'reqwest', 'Tokio', 'Rayon'):
                self.assertIn(name, text)
            for home in ('etc/skel', 'root', 'home/ubuntu'):
                base = root / home
                opencode = json.loads((base / '.config/opencode/opencode.json').read_text())
                self.assertEqual(opencode['mcp']['servers']['veg-mcp']['command'], ['/usr/local/bin/veg-guest', 'mcp'])
                claude = json.loads((base / '.claude.json').read_text())
                self.assertEqual(claude['mcpServers']['veg-mcp']['command'], '/usr/local/bin/veg-guest')
                generic = json.loads((base / '.mcp.json').read_text())
                self.assertIn('veg-mcp', generic['mcpServers'])
                self.assertNotIn('environment', opencode['mcp']['servers']['veg-mcp'])
                self.assertNotIn('env', generic['mcpServers']['veg-mcp'])
                self.assertEqual((base / 'CLAUDE.md').readlink(), pathlib.Path('AGENTS.md'))
            self.assertNotIn('VEG_TASK_TOKEN', text)


if __name__ == '__main__':
    unittest.main()
