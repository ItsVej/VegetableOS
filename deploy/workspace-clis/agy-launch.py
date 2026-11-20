#!/usr/bin/python3
"""Native Antigravity CLI pointed at the broker gateway.

Google's installer and `agy update` own ~/.local/bin/agy; this only supplies
the workspace capability and served Gemini models through agy's gateway
environment. Maintenance commands run unchanged.

T3 Code 0.1.10+ runs this file as its Antigravity executable:
`agy acp --gemini-dir DIR --app-data-dir antigravity-acp`. ACP mode uses a
private gateway profile, maps T3's eager OAuth request to gateway sign-in and
appends the fleet instructions to new and resumed sessions. agy accepts a plain
HTTP gateway only on loopback, so a loopback relay forwards to the broker.
"""
import http.client
import json
import os
from pathlib import Path
import re
import select
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import urllib.request

BROKER_HOST, BROKER_PORT = '10.231.0.1', 8444
BROKER = f'http://{BROKER_HOST}:{BROKER_PORT}'
MODEL = 'gemini-3.8-flash-high'
MAX_FRAME = 16 * 1024 * 1024
INSTRUCTIONS = Path('/etc/vegetableos/fleet-instructions/AGENTS.md')
MAINTENANCE = (['update'], ['upgrade'], ['install'], ['changelog'], ['help'], ['--help'], ['--version'])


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
        request = urllib.request.Request(BROKER + '/v1/models', headers={'Authorization': 'Bearer ' + token})
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
        with opener.open(request, timeout=2) as response:
            models = tuple(dict.fromkeys(item['id'] for item in json.load(response)['data']
                if isinstance(item, dict) and isinstance(item.get('id'), str)
                and re.fullmatch(r'gemini-[a-z0-9]+(?:[.-][a-z0-9]+)*', item['id'])))
        return models or (MODEL,)
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException):
        return (MODEL,)


def environment(token, profile, models=(MODEL,), gateway=BROKER):
    env = {k: v for k, v in os.environ.items() if not k.startswith((
        'AGY_', 'ANTIGRAVITY_', 'GOOGLE_', 'GEMINI_', 'GCLOUD_', 'CLOUDSDK_',
        'OPENAI_', 'ANTHROPIC_', 'CLAUDE_', 'XAI_', 'GROK_', 'META_', 'MUSE_',
        'AWS_', 'AZURE_', 'OTEL_', 'PYTHON'))}
    env.update(GEMINI_HOME=str(profile), AGY_ACP_FORCE_FILE_STORAGE='1',
        AGY_ACP_ENABLE_GATEWAY_AUTH='1', AGY_CLI_DISABLE_AUTO_UPDATE='1',
        AGY_LLM_GATEWAY_URL=gateway, AGY_LLM_GATEWAY_API_KEY=token,
        AGY_LLM_GATEWAY_MODELS=','.join(models), BROWSER='/usr/bin/false',
        NO_PROXY='10.231.0.1,127.0.0.1,localhost', no_proxy='10.231.0.1,127.0.0.1,localhost')
    return env


def configure(profile):
    for directory in (profile, profile / 'antigravity-acp'):
        directory.mkdir(mode=0o700, exist_ok=True)
        info = directory.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
            raise ValueError('private Antigravity profile required')
    settings = profile / 'antigravity-acp/settings.json'
    if settings.is_symlink():
        raise ValueError('unsafe Antigravity settings')
    fd, temporary = tempfile.mkstemp(dir=settings.parent, prefix='.gateway-')
    try:
        with os.fdopen(fd, 'w') as output:
            json.dump({'auth': {'type': 'gateway'}}, output)
        os.replace(temporary, settings)
    finally:
        Path(temporary).unlink(missing_ok=True)
    # Link only skills and instructions, never the owner's OAuth/MCP settings.
    source = Path.home() / '.gemini'
    for name in ('skills', 'GEMINI.md'):
        if (source / name).exists() and not os.path.lexists(profile / name):
            (profile / name).symlink_to(source / name)
    fleet = Path('/etc/vegetableos/fleet-instructions')
    if not os.path.lexists(profile / 'GEMINI.md') and (fleet / 'AGENTS.md').exists():
        (profile / 'GEMINI.md').symlink_to(fleet / 'AGENTS.md')
    if not os.path.lexists(profile / 'skills') and Path('/etc/vegetableos/skills').is_dir():
        (profile / 'skills').symlink_to('/etc/vegetableos/skills')


def request_frame(line):
    # Keep the client's prompt and MCP data; only sign-in and instructions change.
    if not any(method in line for method in (b'authenticate', b'session/new', b'session/load', b'session/resume')):
        return line
    value = json.loads(line)
    if not isinstance(value, dict):
        return line
    method = value.get('method')
    if method == 'authenticate':
        value['params'] = {'methodId': 'gateway'}
    elif method in ('session/new', 'session/load', 'session/resume'):
        instructions = INSTRUCTIONS if INSTRUCTIONS.is_file() else Path('/usr/share/vegetableos/AGENTS.md')
        if not instructions.is_file():
            return line
        meta = value['params'].setdefault('_meta', {}).setdefault('antigravity', {})
        existing = meta.get('systemPrompt', {}).get('append', '')
        if not isinstance(existing, str):
            raise ValueError('invalid session instructions')
        meta['systemPrompt'] = {'append': instructions.read_text() + ('\n\n' + existing if existing else '')}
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
            child.stdin.write(request_frame(line) + b'\n')
            child.stdin.flush()
        if len(pending) > MAX_FRAME:
            raise ValueError('ACP frame limit')
    return child.returncode


def _pipe(source, target):
    try:
        while data := source.recv(65536):
            target.sendall(data)
    except OSError:
        pass
    finally:
        for end in (source, target):
            try:
                end.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def loopback_gateway():
    """Forward a private loopback port to the broker; returns its http URL."""
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.bind(('127.0.0.1', 0))
    server.listen(16)

    def serve():
        while True:
            client, _ = server.accept()
            try:
                upstream = socket.create_connection((BROKER_HOST, BROKER_PORT), timeout=10)
                upstream.settimeout(None)
            except OSError:
                client.close()
                continue
            for pair in ((client, upstream), (upstream, client)):
                threading.Thread(target=_pipe, args=pair, daemon=True).start()
    threading.Thread(target=serve, daemon=True).start()
    return f'http://127.0.0.1:{server.getsockname()[1]}'


def gateway_profile(args):
    # T3's --gemini-dir is its private provider directory; the gateway profile sits inside it.
    if '--gemini-dir' in args:
        index = args.index('--gemini-dir')
        if index + 1 >= len(args):
            raise ValueError('missing Antigravity profile directory')
        base = Path(args[index + 1])
    elif os.environ.get('GEMINI_HOME'):
        base = Path(os.environ['GEMINI_HOME'])
    else:
        return Path.home() / '.veg-antigravity'
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    return base / 'vegetableos-gateway'


def acp_arguments(args, profile):
    result = list(args)
    if '--gemini-dir' in result:
        result[result.index('--gemini-dir') + 1] = str(profile)
    else:
        result += ['--gemini-dir', str(profile)]
    return result


def acp(binary, args):
    child = None
    try:
        token = capability()
        profile = gateway_profile(args)
        configure(profile)
        env = environment(token, profile, discover(token), loopback_gateway())
        child = subprocess.Popen([binary, *acp_arguments(args, profile)], stdin=subprocess.PIPE,
            stdout=None, stderr=subprocess.DEVNULL, env=env)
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
        sys.stderr.write('Antigravity unavailable: check its runtime and the hub model connection.\n')
        return 1


def main():
    binary = str(Path.home() / '.local/bin/agy')
    args = sys.argv[1:]
    if args[:1] in MAINTENANCE:
        os.execv(binary, ['agy', *args])
    if args[:1] == ['acp']:
        sys.exit(acp(binary, args))
    try:
        token = capability()
        env = environment(token, Path.home() / '.gemini', discover(token))
        # Interactive agy keeps its own home; only the gateway settings are supplied.
        for key in ('GEMINI_HOME', 'AGY_ACP_FORCE_FILE_STORAGE', 'AGY_ACP_ENABLE_GATEWAY_AUTH'):
            env.pop(key, None)
        os.execve(binary, ['agy', *args], env)
    except (OSError, ValueError):
        sys.exit('Antigravity unavailable: start the workspace, check its runtime and the hub model connection')


if __name__ == '__main__':
    main()
