#!/usr/bin/python3
"""Always apply root-owned broker defaults, including for non-login execs."""
import json
import os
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
        if arg in ('-c', '--config', '-p', '--profile', '--oss', '--enable', '--local-provider') or arg.startswith(('--config=', '--profile=', '--enable=', '--local-provider=', '-c', '-p')):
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
    validate(args)
    task_token()
    for name in ('OPENAI_API_KEY', 'OPENAI_BASE_URL', 'CHATGPT_BASE_URL', 'CODEX_API_KEY'):
        os.environ.pop(name, None)
    os.environ['NO_PROXY'] = os.environ['no_proxy'] = '10.231.0.1,127.0.0.1,localhost'
    os.environ['CODEX_HOME'] = str(Path.home() / '.codex')
    config = tomllib.loads(Path('/etc/vegetableos/codex.toml').read_text())
    os.execv('/usr/local/libexec/codex', ['codex', *arguments(config), *args])


if __name__ == '__main__':
    main()
