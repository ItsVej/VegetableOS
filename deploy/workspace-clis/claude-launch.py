#!/usr/bin/python3
"""T3 SSH-mode Claude CLI: a workspace capability, never a vendor credential."""
import os
from pathlib import Path
import sys

MODEL = 'claude-sonnet-4-5-20250929'


def environment(token):
    if not token or len(token) > 4096 or any(c not in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.' for c in token):
        raise ValueError('invalid workspace capability')
    env = {k: v for k, v in os.environ.items() if not k.startswith(('ANTHROPIC_', 'CLAUDE_', 'OPENAI_', 'GOOGLE_', 'AWS_', 'AZURE_'))}
    env.update(ANTHROPIC_BASE_URL='http://10.231.0.1:8444', ANTHROPIC_AUTH_TOKEN=token,
               ANTHROPIC_MODEL=MODEL, ANTHROPIC_DEFAULT_SONNET_MODEL=MODEL,
               ANTHROPIC_DEFAULT_OPUS_MODEL=MODEL, ANTHROPIC_DEFAULT_HAIKU_MODEL=MODEL,
               CLAUDE_CODE_SUBAGENT_MODEL=MODEL, CLAUDE_CODE_SUBAGENT_MODEL_FORCE='1',
               ANTHROPIC_DEFAULT_FABLE_MODEL=MODEL, VEG_TASK_TOKEN=token,
               CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC='1', DISABLE_AUTOUPDATER='1',
               DISABLE_UPDATES='1', CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL='1',
               CLAUDE_CODE_DISABLE_AUTO_MEMORY='1', CLAUDE_CODE_MAX_OUTPUT_TOKENS='8192',
               CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS='1', MAX_THINKING_TOKENS='0',
               NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


if __name__ == '__main__':
    if sys.argv[1:2] in (['login'], ['auth']):
        sys.exit('Provider accounts are managed by Canopy on the hub')
    try:
        token = Path('/run/veg-task-token').read_text().strip()
        env = environment(token)
    except (OSError, ValueError):
        sys.exit('Workspace capability unavailable; start the workspace')
    os.execve('/usr/local/libexec/claude', ['claude', *sys.argv[1:]], env)
