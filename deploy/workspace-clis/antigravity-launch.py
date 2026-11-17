#!/usr/bin/python3
"""T3's pinned ACP runtime through the broker gateway, with T3 0.1.6's eager
OAuth request mapped locally. The runtime and its harness sit beside this file."""
import json
import os
from pathlib import Path
import re
import select
import signal
import stat
import subprocess
import sys
import tempfile
import urllib.request
import http.client

BROKER = 'http://10.231.0.1:8444'
MODEL = 'gemini-3.8-flash-high'
RUNTIME = Path(__file__).resolve().parent
BINARY = str(RUNTIME/'server.par')
HARNESS = str(RUNTIME/'localharness_external')
MAX_FRAME = 16 * 1024 * 1024
INSTRUCTIONS = Path('/etc/vegetableos/fleet-instructions/AGENTS.md')


def capability():
    token = Path('/run/veg-task-token').read_text().strip()
    if not token or len(token) > 4096 or not re.fullmatch(r'[a-zA-Z0-9_.-]+', token):
        raise ValueError('workspace capability unavailable')
    return token


def discover(token):
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    try:
        request = urllib.request.Request(BROKER+'/v1/models', headers={'Authorization':'Bearer '+token})
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        with opener.open(request, timeout=2) as response:
            models = tuple(dict.fromkeys(item['id'] for item in json.load(response)['data']
                if isinstance(item, dict) and isinstance(item.get('id'), str)
                and re.fullmatch(r'gemini-[a-z0-9]+(?:[.-][a-z0-9]+)*', item['id'])))
        return models or (MODEL,)
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException):
        return (MODEL,)


def environment(token, profile, models=(MODEL,)):
    env = {k:v for k,v in os.environ.items() if not k.startswith((
        'AGY_', 'ANTIGRAVITY_', 'GOOGLE_', 'GEMINI_', 'GCLOUD_', 'CLOUDSDK_',
        'OPENAI_', 'ANTHROPIC_', 'CLAUDE_', 'XAI_', 'GROK_', 'META_', 'MUSE_',
        'AWS_', 'AZURE_', 'OTEL_', 'PYTHON'))}
    env.update(GEMINI_HOME=str(profile), AGY_ACP_FORCE_FILE_STORAGE='1',
        AGY_ACP_ENABLE_GATEWAY_AUTH='1', AGY_LLM_GATEWAY_URL=BROKER,
        AGY_LLM_GATEWAY_API_KEY=token, AGY_LLM_GATEWAY_MODELS=','.join(models),
        ANTIGRAVITY_HARNESS_PATH=HARNESS, BROWSER='/usr/bin/false',
        NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


def configure(profile):
    for directory in (profile, profile/'antigravity-acp'):
        directory.mkdir(mode=0o700, exist_ok=True)
        info=directory.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid!=os.getuid() or stat.S_IMODE(info.st_mode)!=0o700:
            raise ValueError('private Antigravity profile required')
    settings = profile/'antigravity-acp/settings.json'
    if settings.is_symlink():
        raise ValueError('unsafe Antigravity settings')
    fd,temporary=tempfile.mkstemp(dir=settings.parent,prefix='.gateway-')
    try:
        with os.fdopen(fd,'w') as output:
            json.dump({'auth':{'type':'gateway'}},output)
        os.replace(temporary,settings)
    finally:
        Path(temporary).unlink(missing_ok=True)
    # Link only skills and instructions, never the owner's OAuth/MCP settings.
    source = Path(os.environ.get('GEMINI_HOME', str(Path.home()/'.gemini')))
    for name in ('skills', 'GEMINI.md'):
        if (source/name).exists() and not os.path.lexists(profile/name):
            (profile/name).symlink_to(source/name)
    fleet = Path('/etc/vegetableos/fleet-instructions')
    if not os.path.lexists(profile/'GEMINI.md') and (fleet/'AGENTS.md').exists():
        (profile/'GEMINI.md').symlink_to(fleet/'AGENTS.md')
    if not os.path.lexists(profile/'skills') and Path('/etc/vegetableos/skills').is_dir():
        (profile/'skills').symlink_to('/etc/vegetableos/skills')


def request_frame(line):
    # ACP 1.4.1 does not load the linked global GEMINI.md. Use its native append
    # extension on new/resumed sessions; preserve the client's prompt and MCP data.
    if not any(method in line for method in (b'authenticate', b'session/new', b'session/load', b'session/resume')):
        return line
    value = json.loads(line)
    if not isinstance(value, dict):
        return line
    method = value.get('method')
    if method == 'authenticate':
        value['params'] = {'methodId':'gateway'}
    elif method in ('session/new', 'session/load', 'session/resume'):
        instructions = INSTRUCTIONS if INSTRUCTIONS.is_file() else Path('/usr/share/vegetableos/AGENTS.md')
        if not instructions.is_file():
            return line
        meta = value['params'].setdefault('_meta', {}).setdefault('antigravity', {})
        existing = meta.get('systemPrompt', {}).get('append', '')
        if not isinstance(existing, str):
            raise ValueError('invalid session instructions')
        meta['systemPrompt'] = {'append':instructions.read_text() + ('\n\n' + existing if existing else '')}
    else:
        return line
    return json.dumps(value, separators=(',', ':')).encode()


def relay(child, input_fd):
    pending = b''
    while child.poll() is None:
        if not select.select([input_fd], [], [], 0.1)[0]:
            continue
        block = os.read(input_fd, 65536)
        if not block:
            if pending:
                raise ValueError('incomplete ACP frame')
            child.stdin.close()
            return child.wait(timeout=5)
        pending += block
        while b'\n' in pending:
            line, pending = pending.split(b'\n', 1)
            if len(line) > MAX_FRAME:
                raise ValueError('ACP frame limit')
            child.stdin.write(request_frame(line)+b'\n')
            child.stdin.flush()
        if len(pending) > MAX_FRAME:
            raise ValueError('ACP frame limit')
    return child.returncode


def main():
    child = None
    try:
        token = capability()
        # Keep native session history across T3 child restarts. T3's own private
        # provider directory holds the gateway profile; runtime PAR unpacking
        # still uses T3's disposable TMPDIR and its group cleanup scope.
        base=os.environ.get('GEMINI_HOME')
        profile=Path(base)/'vegetableos-gateway' if base else Path.home()/'.veg-antigravity'
        configure(profile)
        child = subprocess.Popen([BINARY, *sys.argv[1:]], stdin=subprocess.PIPE,
            stdout=None, stderr=subprocess.DEVNULL, env=environment(token, profile, discover(token)))
        signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
        try:
            return relay(child, sys.stdin.fileno())
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
    except (OSError, ValueError, RecursionError, subprocess.SubprocessError):
        sys.stderr.write('Antigravity unavailable: check its runtime, sign in to Google in Canopy and check the hub model connection.\n')
        return 1


if __name__ == '__main__':
    sys.exit(main())
