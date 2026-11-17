#!/usr/bin/env python3
"""Build credential-free agent instructions and pre-register the stdio MCP."""
import json
import pathlib
import sys
import runpy


def install(root, toolkit):
    definition = pathlib.Path(__file__).parent
    tools = json.loads((definition / 'tools.json').read_text())['tools']
    libraries = []
    conditional = []
    for line in toolkit.read_text().splitlines():
        cells = [c.strip() for c in line.split('|')[1:-1]]
        if len(cells) == 4 and cells[2] in ('library', 'conditional'):
            (libraries if cells[2] == 'library' else conditional).append(f'- {cells[0]}: {cells[1]}')
    guidance = runpy.run_path(str(definition / 'fleet-instructions.py'))
    access = guidance['ACCESS_INSTRUCTIONS']
    text = '''# Workspace instructions

''' + access + '''Snapshots restore local disk only; they cannot undo pushes, messages or spend.

''' + guidance['TENANT_INSTRUCTIONS'] + '''## Tool inventory

'''
    text += '\n'.join(f'- {t["name"]} {t["version"]}: {t["purpose"]}' for t in tools)
    text += '\n\n## Preferred project-local libraries\n\n' + '\n'.join(libraries)
    text += '\n\n## Conditional tools\n\n' + '\n'.join(conditional) + '\n'
    share = root / 'usr/share/vegetableos'
    share.mkdir(parents=True, exist_ok=True)
    (share / 'AGENTS.md').write_text(text)
    for home in ('etc/skel', 'home/ubuntu', 'root'):
        directory = root / home
        for relative, content in {
            '.config/opencode/opencode.json': json.dumps({'mcp': {'servers': {'veg-mcp': {'type': 'local', 'command': ['/usr/local/bin/veg-guest', 'mcp'], 'disabled': False, 'codemode': False, 'timeout': {k: 930000 for k in ('startup', 'catalog', 'execution')}}}}}, indent=2) + '\n',
            '.claude.json': json.dumps({'mcpServers': {'veg-mcp': {'command': '/usr/local/bin/veg-guest', 'args': ['mcp']}}}, indent=2) + '\n',
            '.mcp.json': json.dumps({'mcpServers': {'veg-mcp': {'command': '/usr/local/bin/veg-guest', 'args': ['mcp']}}}, indent=2) + '\n',
        }.items():
            path = directory / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
        for name, target in (('AGENTS.md', '/usr/share/vegetableos/AGENTS.md'), ('CLAUDE.md', 'AGENTS.md')):
            (directory / name).symlink_to(target)


if __name__ == '__main__':
    install(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
