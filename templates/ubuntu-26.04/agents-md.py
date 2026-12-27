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

## Agent screens (t3os guest layer)

- Shells start headless. Use Playwright with Brave for headless web checks; Claude Code and Codex pre-register the `desktop` MCP tools for per-session X11 screens.
- Call `screen_info` before starting a GUI app from a shell so your session gets its own isolated Xvnc display (`DISPLAY=:10N`). Check `echo "$DISPLAY"` in the next shell and prefix GUI commands with the returned `DISPLAY` if it differs.
- Keep repositories under `/workspace` and use `cp --reflink=auto` for fast copies on the workspace volume.
- Before heavy builds, check `nproc`, `free -h` and `/proc/pressure/{cpu,memory}` and bound concurrency if memory is tight.
- For processes that should survive after a shell ends, use `systemd-run --user -d -E PATH --expand-environment=no`.

''' + guidance['TENANT_INSTRUCTIONS'] + '''## Tool inventory

'''
    text += '\n'.join(f'- {t["name"]} {t["version"]}: {t["purpose"]}' for t in tools)
    text += '\n\n## Preferred project-local libraries\n\n' + '\n'.join(libraries)
    text += '\n\n## Conditional tools\n\n' + '\n'.join(conditional) + '\n'
    share = root / 'usr/share/vegetableos'
    share.mkdir(parents=True, exist_ok=True)
    (share / 'AGENTS.md').write_text(text)
    desktop_stdio = {'command': '/usr/bin/python3', 'args': ['/usr/local/lib/t3os/desktop_mcp.py']}
    for home in ('etc/skel', 'home/ubuntu', 'root'):
        directory = root / home
        for relative, content in {
            '.config/opencode/opencode.json': json.dumps({'mcp': {'servers': {'veg-mcp': {'type': 'local', 'command': ['/usr/local/bin/veg-guest', 'mcp'], 'disabled': False, 'codemode': False, 'timeout': {k: 930000 for k in ('startup', 'catalog', 'execution')}}}}}, indent=2) + '\n',
            '.claude.json': json.dumps({'mcpServers': {'veg-mcp': {'command': '/usr/local/bin/veg-guest', 'args': ['mcp']}, 'desktop': desktop_stdio}}, indent=2) + '\n',
            '.mcp.json': json.dumps({'mcpServers': {'veg-mcp': {'command': '/usr/local/bin/veg-guest', 'args': ['mcp']}, 'desktop': desktop_stdio}}, indent=2) + '\n',
        }.items():
            path = directory / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
        for name, target in (('AGENTS.md', '/usr/share/vegetableos/AGENTS.md'), ('CLAUDE.md', 'AGENTS.md')):
            (directory / name).symlink_to(target)


if __name__ == '__main__':
    install(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
