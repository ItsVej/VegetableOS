#!/usr/bin/python3
"""Grok ACP with native xAI models through the workspace broker only."""
import http.client
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
import urllib.request

BROKER = 'http://10.231.0.1:8444'
BINARY = '/usr/local/libexec/grok'
MODEL = 'grok-4.7'


def capability():
    token = Path('/run/veg-task-token').read_text().strip()
    if not token or len(token) > 4096 or not re.fullmatch(r'[a-zA-Z0-9_.-]+', token):
        raise ValueError('Workspace capability unavailable; start the workspace')
    return token


def discover(token):
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    try:
        request = urllib.request.Request(BROKER+'/v1/models', headers={'Authorization':'Bearer '+token})
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        with opener.open(request, timeout=2) as response:
            data = response.read(65537)
        if len(data) > 65536:
            raise ValueError('oversized catalog')
        # Mirrors route::grok_model. Exact host policy and live inventory authorize.
        models = tuple(dict.fromkeys(item['id'] for item in json.loads(data)['data']
            if isinstance(item, dict) and isinstance(item.get('id'), str)
            and len(item['id']) <= 128 and re.fullmatch(r'grok-[a-z0-9]+(?:[.-][a-z0-9]+)*', item['id'])))
        if models:
            return models
    except (OSError, ValueError, KeyError, TypeError, AttributeError, http.client.HTTPException):
        pass
    raise ValueError('Grok unavailable: sign in to xAI in Canopy and approve the Grok model route with your passkey; then retry')


def arguments(args, models):
    values = {'-p','--prompt','--permission-mode','--reasoning-effort','--effort','--model','-m','--session-id'}
    refused = {'login','logout','auth','update','upgrade','install','uninstall','config','settings',
               'leader','headless','serve','--reauth','--reauthenticate','--api-key','--leader','--leader-socket',
               '--xai-api-base-url','--cli-chat-proxy-base-url','--grok-ws-origin','--grok-ws-url','--config','--config-path'}
    skip = False
    for i,arg in enumerate(args):
        if skip:
            skip=False
            continue
        if arg == '--':
            break
        key=arg.split('=',1)[0]
        if key in refused:
            raise ValueError('Grok accounts and endpoints are managed by Canopy on the hub')
        if key in ('--model','-m'):
            model=arg.split('=',1)[1] if '=' in arg else (args[i+1] if i+1<len(args) else '')
            if model not in models:
                raise ValueError('Model is not in the approved workspace Grok catalog')
        skip='=' not in arg and key in values
    return args


def environment(token, profile):
    env={k:v for k,v in os.environ.items() if not k.startswith(('GROK_','XAI_','OPENAI_','ANTHROPIC_','CLAUDE_','GOOGLE_','GEMINI_','META_','MUSE_','AWS_','AZURE_','OTEL_'))}
    env.update(GROK_HOME=str(profile), GROK_DISABLE_AUTOUPDATER='1', GROK_DISABLE_EXPERIMENTS='1',
        GROK_TELEMETRY_ENABLED='0', XAI_API_KEY=token, VEG_TASK_TOKEN=token,
        NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


def configure(profile, models):
    profile.mkdir(mode=0o700,exist_ok=True)
    info=profile.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid!=os.getuid() or stat.S_IMODE(info.st_mode)!=0o700:
        raise ValueError('Grok profile must be an owned private directory without symlinks')
    default=MODEL if MODEL in models else models[0]
    # These controls reduce traffic; node isolation and broker policy enforce access.
    config='''[cli]
auto_update = false
use_leader = false
[features]
telemetry = false
remote_fetch = false
managed_config = false
campaigns = false
codebase_indexing = false
feedback = false
feedback_trace_card = false
send_feedback_tool = false
image_gen = false
[telemetry]
trace_upload = false
otel_enabled = false
[experiments]
enabled = false
[models]
'''
    config+='default = '+json.dumps(default)+'\nallowed_models = '+json.dumps(models)+'\n'
    for model in models:
        config+='\n[model.'+json.dumps(model)+']\nmodel = '+json.dumps(model)+'\nname = '+json.dumps(model+' (VegetableOS broker)')+'\nbase_url = '+json.dumps(BROKER+'/v1')+'\nenv_key = "VEG_TASK_TOKEN"\napi_backend = "responses"\nmax_completion_tokens = 8192\ncontext_window = 131072\n'
    for name in ('config.toml','requirements.toml'):
        target=profile/name
        if target.is_symlink():
            raise ValueError('Unsafe Grok configuration file')
        fd,temporary=tempfile.mkstemp(dir=profile,prefix='.'+name)
        try:
            with os.fdopen(fd,'w') as output:
                output.write(config)
            os.replace(temporary,target)
        finally:
            Path(temporary).unlink(missing_ok=True)


def main():
    try:
        profile=Path.home()/'.veg-grok'
        if sys.argv[1:]==['--version']:
            os.execve(BINARY,['grok','--version'],environment('',profile))
        token=capability()
        models=discover(token)
        args=arguments(sys.argv[1:],models)
        configure(profile,models)
        os.execve(BINARY,['grok',*args],environment(token,profile))
    except (OSError,ValueError):
        sys.exit('Grok unavailable: sign in to xAI and approve its model route in Canopy, or check the workspace runtime and retry')


if __name__=='__main__':
    main()
