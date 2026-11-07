#!/usr/bin/python3
"""Root-only account metadata. Never emit tokens, emails, paths or upstream errors."""
import json
import os
import re
from pathlib import Path
import stat
import sys
import subprocess
import urllib.request
import tempfile

ROOT = Path('/var/lib/vegetableos/cliproxyapi')
CATALOG = Path('/usr/share/vegetableos/cliproxyapi/opencode-models.json')


def opencode_keys(root):
    path = root / 'opencode-keys.json'
    if not path.exists() and not path.is_symlink():
        return {}
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) != 0o600 or info.st_size > 16384:
        raise ValueError('unsafe OpenCode store')
    keys = json.loads(path.read_text())
    if not isinstance(keys, dict) or any(p not in ('opencode', 'opencode-go') or not valid_key(k) for p, k in keys.items()):
        raise ValueError('invalid OpenCode store')
    return keys


def valid_key(key):
    return isinstance(key, str) and 0 < len(key) <= 4096 and all(32 < ord(c) < 127 for c in key)


def configuration(root, template, catalog):
    template['access']['api-keys'] = [(root / 'broker-key').read_text().strip()]
    groups = []
    keys = opencode_keys(root)
    # Console translates text models across APIs; use its documented OpenAI
    # endpoint for all models: https://opencode.ai/docs/console/models/
    for provider, data in catalog.items():
        key = keys.get(provider)
        models = [{'name': model, 'alias': provider + '/' + model, 'display-name': row['name']} for model, row in data['models'].items() if key or (provider == 'opencode' and row['free'])]
        if models:
            groups.append({'name': provider, 'base-url': 'https://opencode.ai/inference/' + ('go/' if provider == 'opencode-go' else '') + 'openai/v1',
                           'headers': {'User-Agent': '$User-Agent', 'x-opencode-session': '$x-opencode-session'},
                           'keys': [{'api-key': key or 'public'}], 'models': models})
    template.setdefault('api-keys', {})['openai-compatibility'] = groups
    return template


def set_key(root, provider, key):
    if provider not in ('opencode', 'opencode-go') or (key and not valid_key(key)):
        raise ValueError('invalid OpenCode key')
    info = root.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) != 0o700:
        raise ValueError('unsafe adapter store')
    keys = opencode_keys(root)
    if key:
        keys[provider] = key
    else:
        keys.pop(provider, None)
    # The parent is the existing root-only adapter directory. Never put the key
    # in argv, the guest, account metadata, journals or a returned response.
    with tempfile.NamedTemporaryFile(mode='w', dir=root, prefix='.opencode-', delete=False) as file:
        path = Path(file.name)
        try:
            json.dump(keys, file)
            file.flush()
            os.fsync(file.fileno())
            os.replace(path, root / 'opencode-keys.json')
        finally:
            path.unlink(missing_ok=True)
    subprocess.run(['/usr/libexec/vegetableos-cliproxyapi-check'], check=True, timeout=15, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    (root / 'ready').touch(mode=0o600)
    return {'state': 'saved', 'provider': provider, 'configured': bool(key)}


def accounts(root):
    result = []
    directory = root / 'auth'
    if not directory.exists():
        return result
    if directory.is_symlink() or stat.S_IMODE(directory.stat().st_mode) != 0o700:
        raise ValueError('unsafe store')
    for path in sorted(directory.iterdir()):
        info = path.lstat()
        if not stat.S_ISREG(info.st_mode) or stat.S_IMODE(info.st_mode) != 0o600 or info.st_uid != os.geteuid() or info.st_size > 65536:
            raise ValueError('unsafe account')
        if path.name.endswith('.json.lock'):
            if info.st_size:
                raise ValueError('unsafe lock')
            continue
        data = json.loads(path.read_text())
        if data.get('type') not in ('codex','claude','anthropic','antigravity','kimi','kimi-ai','xai','meta'):
            raise ValueError('unsupported provider')
        provider = data['type']
        label = 'ChatGPT' if provider == 'codex' else provider
        result.append({'provider': provider, 'name': label + ' account ' + str(len(result) + 1), 'health': 'not reported', 'quota': 'not reported'})
    return result


def claude_key(model):
    parts = re.split(r'[-.]', model)
    numbers = [min(int(p), 2**64 - 1) for p in parts[1:] if p.isascii() and p.isdecimal()]
    version = [n for n in numbers if n < 10000]
    date = next((n for n in numbers if n >= 10000), 0)
    tier = next((rank for name, rank in [('opus', 4), ('fable', 3), ('sonnet', 2), ('haiku', 1)] if name in parts), 0)
    return (*(version + [0, 0])[:2], tier, date, model)


def ordered_models(models):
    # Preserve other vendors' order; Claude follows newest-first, as in broker.
    return ([m for m in models if not m.startswith('claude-')]
            + sorted({m for m in models if re.fullmatch(r'claude-[a-z0-9]+(?:[.-][a-z0-9]+)*', m) and len(m) <= 128},
                     key=claude_key, reverse=True))


def inventory(root):
    rows = accounts(root)
    rows.extend({'provider': provider, 'name': 'OpenCode Go' if provider == 'opencode-go' else 'OpenCode Console', 'health': 'key saved; entitlement checked by OpenCode', 'quota': 'not reported'} for provider in opencode_keys(root))
    models = []
    available = False
    try:
        key = (root / 'broker-key').read_text().strip()
        if len(key) != 64 or any(c not in '0123456789abcdef' for c in key):
            raise ValueError('invalid key')
        request = urllib.request.Request('http://127.0.0.1:8317/v1/models', headers={'Authorization': 'Bearer ' + key})
        # Never inherit proxy settings or follow a redirect carrying the host key.
        class NoRedirect(urllib.request.HTTPRedirectHandler):
            def redirect_request(self, *args, **kwargs):
                return None
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        with opener.open(request, timeout=2) as response:
            raw = response.read()
        data = json.loads(raw)
        if not isinstance(data, dict) or not isinstance(data.get('data'), list):
            raise ValueError('invalid model list')
        for item in data['data']:
            model = item.get('id') if isinstance(item, dict) else None
            if isinstance(model, str) and 0 < len(model) <= 128 and all(c.isascii() and (c.isalnum() or c in '-_./:') for c in model):
                models.append(model)
        available = True
    except (OSError, ValueError, KeyError, TypeError):
        pass
    return {'accounts': rows, 'models': ordered_models(models), 'models_available': available, 'providers': ['codex','claude','antigravity','kimi','kimi-ai','xai','meta']}


def remove(root):
    accounts(root)  # Validate everything before mutating the route.
    opencode_keys(root)
    (root / 'ready').unlink(missing_ok=True)
    subprocess.run(['/usr/bin/systemctl', 'stop', 'cliproxyapi.service'], check=True,
                   timeout=30, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    directory = root / 'auth'
    if directory.exists():
        for path in directory.iterdir():
            path.unlink()
    (root / 'opencode-keys.json').unlink(missing_ok=True)
    return {'state': 'signed-out'}


if __name__ == '__main__':
    try:
        if sys.argv[1:] == ['list']:
            print(json.dumps(inventory(ROOT)))
        elif sys.argv[1:] == ['remove']:
            print(json.dumps(remove(ROOT)))
        elif sys.argv[1:] == ['configuration']:
            print(json.dumps(configuration(ROOT, json.load(sys.stdin), json.loads(CATALOG.read_text()))))
        elif sys.argv[1:] == ['key']:
            data = json.load(sys.stdin)
            print(json.dumps(set_key(ROOT, data['provider'], data['api_key'])))
        else:
            raise ValueError('invalid action')
    except Exception:
        sys.exit('Account operation unavailable')
