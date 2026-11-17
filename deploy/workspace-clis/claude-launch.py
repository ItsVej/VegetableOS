#!/usr/bin/python3
"""Native Claude Code through the broker: a workspace capability, never a vendor credential.

Claude's own installer and updater own the binary under ~/.local; this only
supplies broker settings. Older workspaces fall back to the earlier pinned copy.
"""
import http.client
import os
import json
import re
import urllib.request
from pathlib import Path
import sys

MODEL = 'claude-sonnet-4-5-20250929'
LEGACY = '/usr/local/libexec/claude'


def binary():
    native = Path.home()/'.local/bin/claude'
    return str(native) if os.access(native, os.X_OK) or not os.access(LEGACY, os.X_OK) else LEGACY


def validate_token(token):
    if not token or len(token) > 4096 or any(c not in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.' for c in token):
        raise ValueError('invalid workspace capability')


def discover_models(token):
    validate_token(token)
    # The adapter supplies availability; keep only Claude models for this harness. Never follow redirects with capability.
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    try:
        request = urllib.request.Request('http://10.231.0.1:8444/v1/models',
                                         headers={'Authorization': 'Bearer ' + token})
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        with opener.open(request, timeout=2) as response:
            raw = response.read()
        models = tuple(item['id'] for item in json.loads(raw)['data']
                       if isinstance(item, dict) and isinstance(item.get('id'), str)
                       and len(item['id']) <= 128 and re.fullmatch(r'claude-[a-z0-9]+(?:[.-][a-z0-9]+)*', item['id']))
        return models or (MODEL,)
    except (OSError, ValueError, KeyError, TypeError, AttributeError, http.client.HTTPException):
        pass
    return (MODEL,)


def environment(token, models=(MODEL,)):
    validate_token(token)
    model = models[0]
    tiers = ('opus', 'fable', 'sonnet', 'haiku')
    newest = {tier: next((m for m in models if tier in m.split('-')), None) for tier in tiers}
    defaults = {}
    for i, tier in enumerate(tiers):
        # Nearest served tier; prefer the stronger tier on equal distance.
        nearest = sorted(range(len(tiers)), key=lambda j: (abs(i - j), j))
        defaults[tier] = next((newest[tiers[j]] for j in nearest if newest[tiers[j]]), model)
    env = {k: v for k, v in os.environ.items() if not k.startswith(('ANTHROPIC_', 'CLAUDE_', 'OPENAI_', 'GOOGLE_', 'AWS_', 'AZURE_'))}
    env.update(ANTHROPIC_BASE_URL='http://10.231.0.1:8444', ANTHROPIC_AUTH_TOKEN=token,
               ANTHROPIC_MODEL=model, ANTHROPIC_DEFAULT_SONNET_MODEL=defaults['sonnet'],
               ANTHROPIC_DEFAULT_OPUS_MODEL=defaults['opus'], ANTHROPIC_DEFAULT_HAIKU_MODEL=defaults['haiku'],
               CLAUDE_CODE_SUBAGENT_MODEL=newest['sonnet'] or model, CLAUDE_CODE_SUBAGENT_MODEL_FORCE='1',
               ANTHROPIC_DEFAULT_FABLE_MODEL=defaults['fable'], VEG_TASK_TOKEN=token,
               CLAUDE_CODE_DISABLE_AUTO_MEMORY='1',
               NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


if __name__ == '__main__':
    if sys.argv[1:2] in (['update'], ['install'], ['--version'], ['--help']):
        os.execv(binary(), ['claude', *sys.argv[1:]])
    if sys.argv[1:2] in (['login'], ['auth']):
        sys.exit('Provider accounts are managed by Canopy on the hub')
    try:
        token = Path('/run/veg-task-token').read_text().strip()
        env = environment(token, discover_models(token))
    except (OSError, ValueError):
        sys.exit('Workspace capability unavailable; start the workspace')
    os.execve(binary(), ['claude', *sys.argv[1:]], env)
