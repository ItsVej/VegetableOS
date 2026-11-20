#!/usr/bin/python3
"""Pi uses only a workspace capability; the VM firewall remains authoritative."""
import http.client
import json
import re
import urllib.request
import os
from pathlib import Path
import sys
import stat
import tempfile
import shutil

MODELS = ('gpt-6.1-sol', 'claude-sonnet-4-5-20250929')
NODE = shutil.which('node') or '/home/ubuntu/.volta/tools/image/node/24.19.0/bin/node'
BROKER_URL = 'http://10.231.0.1:8444'
CLI = '/opt/pi/node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js'


def discover_models(token):
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    try:
        request = urllib.request.Request(BROKER_URL + '/v1/models', headers={'Authorization': 'Bearer ' + token})
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        with opener.open(request, timeout=2) as response:
            raw = response.read(65537)
        if len(raw) > 65536:
            return MODELS
        claude = [item['id'] for item in json.loads(raw)['data']
                  if isinstance(item, dict) and isinstance(item.get('id'), str)
                  and len(item['id']) <= 128 and re.fullmatch(r'claude-[a-z0-9]+(?:[.-][a-z0-9]+)*', item['id'])]
        return (MODELS[0], *claude)
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException):
        return MODELS


def capability():
    token = os.environ.get('VEG_TASK_TOKEN') or Path('/run/veg-task-token').read_text().strip()
    if not token or len(token) > 4096 or any(c not in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.' for c in token):
        raise ValueError('invalid workspace capability')
    return token


def arguments(args):
    # Preserve T3's mode, session and explicit extension arguments byte-for-byte.
    if args == ['auth', 'check', '--provider', 'vegetableos', '--json', '--no-refresh']:
        return args
    value_options = {'--mode', '--session', '--session-id', '--fork', '--session-dir',
                     '--system-prompt', '--append-system-prompt', '--name', '-n',
                     '--tools', '-t', '--exclude-tools', '-xt', '--thinking', '--export',
                     '--extension', '-e', '--skill', '--prompt-template', '--theme', '--tui-mode'}
    skip = False
    for i, arg in enumerate(args):
        if skip:
            skip = False
            continue
        if arg == '--':
            break
        key = arg.split('=', 1)[0]
        if key in ('login', 'logout', '--api-key', '--login', '--logout', '--models', '--approve', '-a', 'auth', 'config'):
            raise ValueError('Provider accounts are managed by Canopy')
        if key in ('--provider', '--model'):
            value = arg.split('=', 1)[1] if '=' in arg else (args[i + 1] if i + 1 < len(args) else '')
            if key == '--provider' and value != 'vegetableos':
                raise ValueError('Only the workspace broker provider is allowed')
            if key == '--model' and value.removeprefix('vegetableos/').split(':')[0] not in MODELS:
                raise ValueError('Model is not in the workspace broker catalog')
        skip = '=' not in arg and (key in value_options or key in ('--provider', '--model'))
        if key in ('-p', '--print') and i + 1 < len(args):
            skip = not args[i + 1].startswith(('-', '@')) or args[i + 1].startswith('---')
    options = args[:args.index('--')] if '--' in args else args
    defaults = []
    if not any(a.split('=', 1)[0] == '--provider' for a in options):
        defaults += ['--provider', 'vegetableos']
    if not any(a.split('=', 1)[0] == '--model' for a in options):
        defaults += ['--model', MODELS[0]]
    return ['--no-approve', *defaults, *args]


def environment(token, directory):
    env = {k: v for k, v in os.environ.items()
           if k != 'GH_TOKEN' and not k.startswith(('PI_', 'OPENAI_', 'ANTHROPIC_', 'GOOGLE_', 'GEMINI_', 'AWS_', 'AZURE_', 'XAI_', 'GROQ_', 'MISTRAL_', 'OPENROUTER_', 'DEEPSEEK_', 'CEREBRAS_', 'ZAI_', 'COPILOT_', 'GITHUB_', 'NODE_', 'FIREWORKS_', 'TOGETHER_', 'AI_GATEWAY_', 'NVIDIA_', 'KIMI_', 'BEDROCK_', 'VERTEX_', 'ANT_LING_', 'QWEN_', 'RADIUS_', 'MINIMAX_', 'MOONSHOT_', 'HF_', 'BASETEN_', 'OPENCODE_', 'CLOUDFLARE_', 'XIAOMI_'))}
    env.update(VEG_TASK_TOKEN=token, PI_CODING_AGENT_DIR=str(directory),
               PI_TELEMETRY='0', VOLTA_HOME=str(Path.home() / '.volta'),
               NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


def configure(directory):
    models = [{'id': model, 'name': model, 'reasoning': model.startswith('gpt-'),
               'input': ['text'], 'contextWindow': 500000 if model.startswith('gpt-') else 200000,
               'maxTokens': 128000 if model.startswith('gpt-') else 64000,
               'cost': dict(input=0, output=0, cacheRead=0, cacheWrite=0),
               'baseUrl': BROKER_URL + '/v1' if model.startswith('gpt-') else BROKER_URL,
               'api': 'openai-responses' if model.startswith('gpt-') else 'anthropic-messages'}
              for model in MODELS]
    write_config(directory, 'models.json', json.dumps({'providers': {'vegetableos': {
        'baseUrl': BROKER_URL + '/v1', 'apiKey': '$VEG_TASK_TOKEN',
        'authHeader': True, 'models': models}}}))
    settings_file = directory / 'settings.json'
    settings = json.loads(settings_file.read_text()) if settings_file.is_file() else {}
    if not isinstance(settings, dict):
        raise ValueError('Pi settings must be an object')
    settings.update({
        'defaultProvider': 'vegetableos', 'defaultModel': MODELS[0],
        'enabledModels': ['vegetableos/' + m for m in MODELS],
        'compaction': {'enabled': True, 'reserveTokens': 8192, 'keepRecentTokens': 8192}})
    write_config(directory, 'settings.json', json.dumps(settings))
    write_config(directory, 'auth.json', '{}')


def profile():
    directory = Path.home() / '.veg-pi'
    directory.mkdir(mode=0o700, exist_ok=True)
    info = directory.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
        raise ValueError('Pi profile must be an owned private directory, without symlinks')
    return directory


def write_config(directory, name, content):
    target = directory / name
    if target.is_symlink():
        raise ValueError('Pi config must not be a symlink')
    # Atomic replacement keeps simultaneous probes from seeing partial JSON.
    fd, temporary = tempfile.mkstemp(dir=directory, prefix='.' + name)
    try:
        with os.fdopen(fd, 'w') as output:
            output.write(content)
        os.replace(temporary, target)
    finally:
        Path(temporary).unlink(missing_ok=True)


def execute(args, env):
    for native in (Path.home() / '.volta/bin/pi', Path.home() / '.local/bin/pi'):
        if os.access(native, os.X_OK):
            os.execve(str(native), ['pi', *args], env)
    os.execve(NODE, [NODE, CLI, *args], env)


def main():
    global MODELS
    try:
        if sys.argv[1:2] in (['--version'], ['--help']):
            execute(sys.argv[1:], environment('', '/nonexistent'))
            return
        directory = profile()
        if sys.argv[1:2] in (['install'], ['update'], ['remove'], ['uninstall'], ['list']):
            execute(sys.argv[1:], environment('', directory))
            return
        token = capability()
        MODELS = discover_models(token)
        args = arguments(sys.argv[1:])
        configure(directory)
        execute(args, environment(token, directory))
    except (OSError, ValueError) as error:
        sys.exit(str(error))


if __name__ == '__main__':
    main()
