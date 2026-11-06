#!/usr/bin/python3
"""T3's CLI gets only a workspace capability; no upstream login is needed."""
import json
import os
from pathlib import Path
import sys


def environment(token, config):
    if not token or len(token) > 4096 or any(c not in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.' for c in token):
        raise ValueError('invalid workspace capability')
    config['providers']['vegetableos']['settings']['apiKey'] = token
    # Keep inherited runtime/T3 variables, discard provider and OpenCode overrides.
    env = {k: v for k, v in os.environ.items() if not k.startswith(('OPENCODE_', 'OPENAI_', 'ANTHROPIC_', 'CODEX_', 'GOOGLE_', 'GEMINI_'))}
    for key in ('OPENCODE_PASSWORD', 'OPENCODE_SERVER_PASSWORD'):
        if key in os.environ:
            env[key] = os.environ[key]
    env.update(VEG_TASK_TOKEN=token, OPENCODE_CONFIG_CONTENT=json.dumps(config),
               OPENCODE_DISABLE_MODELS_FETCH='true', OPENCODE_DISABLE_PROJECT_CONFIG='true',
               OPENCODE_DISABLE_CLAUDE_CODE='true', OPENCODE_DISABLE_AUTOUPDATE='true',
               NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


def validate(args):
    for arg in args:
        if arg == '--':
            break
        if arg == 'auth' or arg.split('=', 1)[0] == '--login':
            raise ValueError('Provider accounts are managed by Canopy on the hub')


if __name__ == '__main__':
    validate(sys.argv[1:])
    try:
        token = os.environ.get('VEG_TASK_TOKEN') or Path('/run/veg-task-token').read_text().strip()
    except OSError:
        sys.exit('Task token unavailable; start the task through the node')
    config = json.loads(Path('/etc/vegetableos/workspace-opencode.json').read_text())
    os.execve('/usr/local/libexec/opencode', ['opencode', *sys.argv[1:]], environment(token, config))
