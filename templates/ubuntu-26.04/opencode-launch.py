#!/usr/bin/python3
"""T3's CLI gets only a workspace capability; no upstream login is needed.

OpenCode's installer and `opencode upgrade` own ~/.opencode/bin; the template
copy is the fallback until that native install exists.
"""
import json
import os
from pathlib import Path
import sys
import urllib.request


def catalog(token):
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    request = urllib.request.Request('http://10.231.0.1:8444/v1/models', headers={'Authorization': 'Bearer ' + token})
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
    try:
        with opener.open(request, timeout=5) as response:
            return [row['id'] for row in json.load(response)['data'] if isinstance(row.get('id'), str)]
    except (OSError, ValueError, KeyError, TypeError):
        return []


def environment(token, config):
    if not token or len(token) > 4096 or any(c not in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.' for c in token):
        raise ValueError('invalid workspace capability')
    # CLIProxyAPI owns the available model list. Provider aliases keep Go and
    # Console credentials separate, including when both offer the same model.
    providers = {}
    available = catalog(token)
    for provider in ('opencode', 'opencode-go'):
        models = {}
        for model in available:
            prefix = provider + '/'
            if model.startswith(prefix):
                name = model[len(prefix):]
                models[name] = {'modelID': model}
                if provider == 'opencode' and name == 'big-pickle':
                    models[name]['name'] = 'Big Pickle (Free)'
        if models:
            providers[provider + '-host'] = {'name': 'OpenCode Go' if provider.endswith('-go') else 'OpenCode Free / Console', 'canonical': provider, 'package': '@opencode/ai/providers/openai-compatible', 'settings': {'baseURL': 'http://10.231.0.1:8444/v1', 'apiKey': token}, 'models': models}
    config['providers'] = providers
    config['policies'] = [{'action': 'provider.use', 'resource': '*', 'effect': 'deny'}, *[{'action': 'provider.use', 'resource': provider, 'effect': 'allow'} for provider in providers], {'action': 'plugin.use', 'resource': '*', 'effect': 'deny'}]
    config.pop('agents', None)
    if providers:
        first = 'opencode-go-host' if 'opencode-go-host' in providers else next(iter(providers))
        preferred = 'glm-5.3-flash' if first == 'opencode-go-host' else 'big-pickle'
        chosen = preferred if preferred in providers[first]['models'] else sorted(providers[first]['models'])[0]
        config['model'] = first + '/' + chosen
    else:
        config.pop('model', None)
    # Keep inherited runtime/T3 variables, discard provider and OpenCode overrides.
    env = {k: v for k, v in os.environ.items() if not k.startswith(('OPENCODE_', 'OPENAI_', 'ANTHROPIC_', 'CODEX_', 'GOOGLE_', 'GEMINI_'))}
    for key in ('OPENCODE_PASSWORD', 'OPENCODE_SERVER_PASSWORD'):
        if key in os.environ:
            env[key] = os.environ[key]
    env.update(VEG_TASK_TOKEN=token, OPENCODE_CONFIG_CONTENT=json.dumps(config),
               OPENCODE_DISABLE_MODELS_FETCH='true', OPENCODE_DISABLE_PROJECT_CONFIG='true',
               OPENCODE_DISABLE_CLAUDE_CODE='true',
               NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


def validate(args):
    for arg in args:
        if arg == '--':
            break
        if arg == 'auth' or arg.split('=', 1)[0] == '--login':
            raise ValueError('Provider accounts are managed by Canopy on the hub')


if __name__ == '__main__':
    native = Path.home()/'.opencode/bin/opencode'
    binary = str(native) if os.access(native, os.X_OK) else '/usr/local/libexec/opencode'
    if sys.argv[1:2] in (['upgrade'], ['--version'], ['--help']):
        os.execv(binary, ['opencode', *sys.argv[1:]])
    validate(sys.argv[1:])
    try:
        token = os.environ.get('VEG_TASK_TOKEN') or Path('/run/veg-task-token').read_text().strip()
    except OSError:
        sys.exit('Task token unavailable; start the task through the node')
    config = json.loads(Path('/etc/vegetableos/workspace-opencode.json').read_text())
    os.execve(binary, ['opencode', *sys.argv[1:]], environment(token, config))
