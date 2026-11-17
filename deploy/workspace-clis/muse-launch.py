#!/usr/bin/python3
"""Native Muse MSP using a private capability-only broker bearer profile.

Meta's launcher in ~/.local/bin owns the binary and its updates; older
workspaces fall back to the earlier pinned copy.
"""
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile

BROKER='http://10.231.0.1:8444'
LEGACY='/usr/local/libexec/muse'
MODEL='muse-wonder-1.0'


def binary():
    native=Path.home()/'.local/bin/muse'
    return str(native) if os.access(native,os.X_OK) or not os.access(LEGACY,os.X_OK) else LEGACY


def capability():
    token=Path('/run/veg-task-token').read_text().strip()
    if not token or len(token)>4096 or not re.fullmatch(r'[a-zA-Z0-9_.-]+',token):
        raise ValueError('workspace capability unavailable')
    return token


def environment(profile):
    env={k:v for k,v in os.environ.items() if not k.startswith((
        'MUSE_','META_','AGY_','ANTIGRAVITY_','GOOGLE_','GEMINI_','OPENAI_',
        'ANTHROPIC_','CLAUDE_','XAI_','GROK_','AWS_','AZURE_','OTEL_'))}
    env.update(XDG_CONFIG_HOME=str(profile/'config'),XDG_DATA_HOME=str(profile/'data'),
        XDG_CACHE_HOME=str(profile/'cache'),
        NO_PROXY='10.231.0.1,127.0.0.1,localhost',no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


def configure(profile,token):
    for directory in (profile,profile/'config',profile/'config/muse',profile/'data',profile/'cache'):
        directory.mkdir(mode=0o700,exist_ok=True)
        info=directory.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid!=os.getuid() or stat.S_IMODE(info.st_mode)!=0o700:
            raise ValueError('private Muse profile required')
    documents={
        'settings.json':{'schema_version':1,'endpoint_transport':{'base_url':BROKER+'/v1','auth':'bearer'}},
        'auth.json':{'schema_version':1,'providers':{'meta':{'api_key':token}}},
    }
    for name,value in documents.items():
        target=profile/'config/muse'/name
        if target.is_symlink():
            raise ValueError('unsafe Muse profile file')
        fd,temporary=tempfile.mkstemp(dir=target.parent,prefix='.'+name)
        try:
            with os.fdopen(fd,'w') as output:json.dump(value,output)
            os.replace(temporary,target)
        finally:
            Path(temporary).unlink(missing_ok=True)


def arguments(args):
    if args and args[0] in ('login','logout','auth','config'):
        raise ValueError('Muse accounts and endpoints are managed by Canopy')
    # Honest-caller protection only; deterministic broker and node policy enforce.
    for i, arg in enumerate(args):
        key=arg.split('=',1)[0]
        if key == '--model':
            model = arg.split('=',1)[1] if '=' in arg else (args[i+1] if i+1<len(args) else '')
            if not re.fullmatch(r'muse-[a-z0-9]+(?:[.-][a-z0-9]+)*', model):
                raise ValueError('Muse uses Meta subscription models')
        if key in ('--base-url','--config','-c','--provider','--contributor-mode'):
            raise ValueError('Muse model and transport are managed by Canopy')
    return [*args,'--provider','meta','--contributor-mode','off']


def main():
    try:
        if sys.argv[1:2] in (['update'], ['upgrade'], ['install'], ['--help'], ['--version'], ['-V']):
            # Native maintenance uses native settings, never the broker bearer profile.
            os.execv(binary(), ['muse', *sys.argv[1:]])
        profile=Path.home()/'.veg-muse'
        if sys.argv[1:] in (['--version'],['-V']):
            os.execve(binary(),['muse','--version'],environment(profile))
        args=arguments(sys.argv[1:])
        configure(profile,capability())
        os.execve(binary(),['muse',*args],environment(profile))
    except (OSError,ValueError):
        sys.exit('Muse unavailable: check its runtime, sign in to Meta in Canopy and check the hub model connection')


if __name__=='__main__':
    main()
