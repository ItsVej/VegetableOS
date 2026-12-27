#!/usr/bin/python3
"""Always apply root-owned broker defaults, including for non-login execs.

The standalone installer and `codex update` own ~/.local/bin/codex; the template
copy is the fallback until that native install exists.
"""
import json
import os
import re
from pathlib import Path
import sys
import tomllib


def arguments(config, prefix=''):
    result = []
    for key, value in config.items():
        key = prefix + key
        if isinstance(value, dict):
            result.extend(arguments(value, key + '.'))
        else:
            result.extend(['-c', key + '=' + json.dumps(value)])
    return result


KNOWN_COMMANDS = {'exec', 'e', 'review', 'resume', 'apply', 'a', 'mcp', 'completion', 'sandbox', 'debug',
                  'help'}


def allowed_config(value):
    # Match only T3's serialized overrides, never general TOML configuration.
    if value in ('features.plugins=false', 'features.apps=false', 'features.connectors=false',
                 'features.codex_hooks=false', 'features.hooks=false', 'thread_unload_delay_secs=0',
                 'daybreak=false'):
        return True
    # T3 0.1.11 also disables each undotted MCP server by name.
    if re.fullmatch(r'mcp_servers\.[A-Za-z0-9_-]+\.enabled=false', value):
        return True
    if re.fullmatch(r'model_reasoning_effort="(minimal|none|low|medium|high|xhigh|max|ultra)"', value):
        return True
    if re.fullmatch(r'service_tier="(default|priority|flex)"', value):
        return True
    entry = r'"[A-Za-z0-9_.-]+"=\{enabled=false\}'
    if not re.fullmatch(r'mcp_servers=\{(?:' + entry + r'(?:,' + entry + r')*)?\}', value):
        return False
    try:
        # Also reject duplicate names: this must be a set, not conflicting entries.
        tomllib.loads(value)
    except tomllib.TOMLDecodeError:
        return False
    return True


def validate(args):
    # Parse command/option positions, never search arbitrary prompt text.
    command = None
    values = {'-m', '--model', '-s', '--sandbox', '-C', '--cd', '-o',
              '--output-last-message', '-i', '--image', '--color', '--output-schema',
              '-a', '--ask-for-approval', '--add-dir'}
    i = 0
    after_unknown_option = False
    while i < len(args):
        arg = args[i]
        if arg == '--':
            break
        if arg == '-':
            # A lone '-' is the stdin prompt, a positional; clap still parses options after it.
            after_unknown_option = False
            i += 1
            continue
        if arg in ('-c', '--config') or arg.startswith('--config='):
            value = arg.split('=', 1)[1] if arg.startswith('--config=') else (
                args[i + 1] if i + 1 < len(args) else '')
            if not allowed_config(value):
                sys.exit('Workspace Codex uses the host task token and fixed broker provider')
            i += 1 if arg.startswith('--config=') else 2
            after_unknown_option = False
            continue
        if arg in ('-p', '--profile', '--oss', '--enable', '--disable', '--local-provider') or arg.startswith(('--profile=', '--enable=', '--disable=', '--local-provider=', '-c', '-p')):
            sys.exit('Workspace Codex uses the host task token and fixed broker provider')
        if arg in values:
            i += 2
            after_unknown_option = False
            continue
        if arg.startswith('-'):
            # An option this list does not know may take the next token as its value.
            after_unknown_option = '=' not in arg
            i += 1
            continue
        if not arg.startswith('-'):
            # Options this list does not know may take values, which shift the subcommand right
            # (`codex --a x --b y login`). Refuse login/logout in any positional slot unless a known subcommand
            # came first; a prompt that is literally one of these words can still be passed after `--`.
            # `codex mcp login` would run a third-party OAuth flow and store its token in the guest.
            if arg in ('login', 'logout') and (command not in KNOWN_COMMANDS or command == 'mcp'):
                sys.exit('Workspace Codex uses the host task token and fixed broker provider')
            # Only a known subcommand name that is not possibly an unknown option's value counts as the command.
            if command is None and arg in KNOWN_COMMANDS and not after_unknown_option:
                command = arg
            after_unknown_option = False
            # Further positionals are prompt text. Keep checking subsequent
            # options: clap accepts flags after a positional prompt too.
        i += 1


def task_token():
    if 'VEG_TASK_TOKEN' not in os.environ:
        try:
            os.environ['VEG_TASK_TOKEN'] = Path('/run/veg-task-token').read_text()
        except OSError:
            sys.exit('Task token unavailable; start the task through the node')
    token = os.environ['VEG_TASK_TOKEN']
    if not token or any(not (c.isascii() and (c.isalnum() or c in '-_.')) for c in token):
        sys.exit('Invalid task token')


def main():
    args = sys.argv[1:]
    native = Path.home() / '.local/bin/codex'
    binary = str(native) if os.access(native, os.X_OK) else '/usr/local/libexec/codex'
    if args[:1] in (['update'], ['--version'], ['--help']):
        os.execv(binary, ['codex', *args])
    validate(args)
    task_token()
    for name in ('OPENAI_API_KEY', 'OPENAI_BASE_URL', 'CHATGPT_BASE_URL', 'CODEX_API_KEY'):
        os.environ.pop(name, None)
    os.environ['NO_PROXY'] = os.environ['no_proxy'] = '10.231.0.1,127.0.0.1,localhost'
    os.environ['CODEX_HOME'] = str(Path.home() / '.codex')
    config = tomllib.loads(Path('/etc/vegetableos/codex.toml').read_text())
    os.execv(binary, ['codex', *arguments(config), *args])


if __name__ == '__main__':
    main()
