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
            module.install(root, HERE / 'agent-toolkit.md')
            text = (root / 'usr/share/vegetableos/AGENTS.md').read_text()
            for tool in json.loads((HERE / 'tools.json').read_text())['tools']:
                self.assertIn(f'{tool["name"]} {tool["version"]}: {tool["purpose"]}', text)
            for name in ('Pydantic', 'HTTPX', 'orjson', 'Serde', 'serde_json', 'regex', 'ignore', 'reqwest', 'Tokio', 'Rayon'):
                self.assertIn(name, text)
            for home in ('etc/skel', 'root', 'home/ubuntu'):
                base = root / home
                opencode = json.loads((base / '.config/opencode/opencode.json').read_text())
                self.assertEqual(opencode['mcp']['servers']['veg-mcp']['command'], ['/usr/local/bin/veg-guest', 'mcp'])
                self.assertNotIn('desktop', opencode['mcp']['servers'])
                claude = json.loads((base / '.claude.json').read_text())
                self.assertEqual(claude['mcpServers']['veg-mcp']['command'], '/usr/local/bin/veg-guest')
                self.assertEqual(claude['mcpServers']['desktop']['args'], ['/usr/local/lib/t3os/desktop_mcp.py'])
                generic = json.loads((base / '.mcp.json').read_text())
                self.assertIn('veg-mcp', generic['mcpServers'])
                self.assertIn('desktop', generic['mcpServers'])
                self.assertNotIn('environment', opencode['mcp']['servers']['veg-mcp'])
                self.assertNotIn('env', generic['mcpServers']['veg-mcp'])
                self.assertEqual((base / 'CLAUDE.md').readlink(), pathlib.Path('AGENTS.md'))
            self.assertIn('## Agent screens (t3os guest layer)', text)
            self.assertNotIn('publishing goes through `request_publish`', text)
            self.assertIn('git push', text)
            self.assertIn('gh pr create', text)
            self.assertNotIn('VEG_TASK_TOKEN', text)

    def test_existing_inventory_migrates_without_changing_owner_text(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            source = (HERE / 'fleet-instructions.py').read_text().replace("'/etc/", "'" + str(root) + "/etc/").replace("'/usr/", "'" + str(root) + "/usr/")
            scope = {'__name__':'instruction_migration_test'}
            exec(compile(source, 'fleet-instructions.py', 'exec'), scope)
            legacy = 'Read public PR, issue and repository data through the proxy; publishing goes through `request_publish`.'
            owner = '\n\n## Owner fleet instructions\n\nOWNER CUSTOM: ' + legacy
            builtin = '# Builtins\n- gh 2.46.0: ' + legacy + '\n'
            for name in ('usr/share/vegetableos/AGENTS.md','etc/vegetableos/fleet-instructions/AGENTS.md'):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(builtin + owner)
            for _ in range(2):
                scope['migrate_builtin_guidance']()
                for name in ('usr/share/vegetableos/AGENTS.md','etc/vegetableos/fleet-instructions/AGENTS.md'):
                    text = (root / name).read_text()
                    header, _, custom = text.partition('\n\n## Owner fleet instructions')
                    self.assertNotIn(legacy, header)
                    self.assertIn('git push', header)
                    self.assertIn('gh pr create', header)
                    self.assertEqual('\n\n## Owner fleet instructions' + custom, owner)

    def test_agent_screens_guidance_survives_startup_migration(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            module.install(root, HERE / 'agent-toolkit.md')
            source = (HERE / 'fleet-instructions.py').read_text().replace("'/etc/", "'" + str(root) + "/etc/").replace("'/usr/", "'" + str(root) + "/usr/")
            scope = {'__name__': 'instruction_migration_test'}
            exec(compile(source, 'fleet-instructions.py', 'exec'), scope)
            scope['migrate_builtin_guidance']()
            migrated = (root / 'usr/share/vegetableos/AGENTS.md').read_text()
            self.assertIn('## Agent screens (t3os guest layer)', migrated)
            self.assertIn('screen_info', migrated)
            self.assertIn('## Tenant MCP', migrated)
            self.assertIn('## Tool inventory', migrated)


if __name__ == '__main__':
    unittest.main()
