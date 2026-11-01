#!/usr/bin/python3
"""Guest entrypoint. The only credential here is the scoped broker capability."""
import json
import os
from pathlib import Path


def environment(token):
    if not token or len(token) > 4096 or any(c not in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.' for c in token):
        raise ValueError('invalid task capability')
    config = json.loads(Path('/etc/vegetableos/opencode.json').read_text())
    config['provider']['openai']['options']['apiKey'] = token
    return {
        'PATH': '/usr/local/bin:/usr/bin:/bin', 'HOME': '/home/ubuntu',
        'OPENCODE_CONFIG_CONTENT': json.dumps(config),
        'OPENCODE_DISABLE_MODELS_FETCH': 'true',
        'OPENCODE_DISABLE_PROJECT_CONFIG': 'true',
        'OPENCODE_DISABLE_DEFAULT_PLUGINS': 'true',
        'OPENCODE_DISABLE_AUTOUPDATE': 'true',
    }


if __name__ == '__main__':
    env = environment(Path('/run/veg-task-token').read_text().strip())
    os.chdir('/home/ubuntu')
    # Private guest-local server: the host reaches it through Incus exec/vsock.
    # UI basic auth is enforced at the host session proxy, never in this VM.
    os.execve('/usr/local/libexec/opencode', ['opencode', 'serve', '--hostname', '127.0.0.1', '--port', '4096'], env)
