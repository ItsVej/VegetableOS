#!/usr/bin/env python3
"""Generator test without an image build, network, or credentials."""
import importlib.util
import json
import pathlib
import tempfile
import tomllib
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
                codex = tomllib.loads((base / '.codex/config.toml').read_text())
                self.assertEqual(codex['model_provider'], 'vegetableos')
                self.assertEqual(codex['model_providers']['vegetableos']['env_key'], 'VEG_TASK_TOKEN')
                self.assertEqual(codex['mcp_servers']['veg-mcp']['args'], ['mcp'])
                opencode = json.loads((base / '.config/opencode/opencode.json').read_text())
                self.assertEqual(opencode['mcp']['veg-mcp']['command'], ['/usr/local/bin/veg-guest', 'mcp'])
                generic = json.loads((base / '.mcp.json').read_text())
                self.assertIn('veg-mcp', generic['mcpServers'])
                self.assertEqual(codex['mcp_servers']['veg-mcp']['env_vars'], ['VEG_TASK_TOKEN'])
                self.assertEqual(opencode['mcp']['veg-mcp']['environment']['VEG_TASK_TOKEN'], '{env:VEG_TASK_TOKEN}')
                self.assertEqual(generic['mcpServers']['veg-mcp']['env']['VEG_TASK_TOKEN'], '${VEG_TASK_TOKEN}')
                self.assertEqual((base / 'CLAUDE.md').readlink(), pathlib.Path('AGENTS.md'))
            self.assertNotIn('VEG_TASK_TOKEN', text)


if __name__ == '__main__':
    unittest.main()
