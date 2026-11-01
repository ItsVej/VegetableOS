#!/usr/bin/env python3
"""Prepare private guest files for the Phase 6 executor; starts/publishes nothing.

Task token is supplied over stdin by the host's Incus exec pipe, like Codex.
The node must approve the manifest/configuration before calling this in a VM.
"""
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import sys
from runtime import deployment


def prepare(config, image, token, output):
    if not re.fullmatch(r'[A-Za-z0-9._~-]{16,4096}',token):
        raise ValueError('invalid broker task capability')
    files = deployment(config,image)
    output = Path(output)
    output.mkdir(mode=0o700,parents=False,exist_ok=False)
    password = secrets.token_hex(32)
    files['db-password'] = password
    files['task-token'] = token
    files['runtime.json'] = json.dumps({'origin':'https://' + config['guest_hostname'],
        'database_url':'postgres://rakazo:' + password + '@postgres:5432/rakazo',
        'auth_secret':secrets.token_hex(32)})
    files['origin.json'] = json.dumps({'origin':'https://' + config['guest_hostname']})
    files['start.cjs'] = Path(__file__).with_name('start.cjs').read_text()
    old_umask = os.umask(0o077)
    try:
        for name, content in files.items():
            (output / name).write_text(content)
        (output / 'data/public').mkdir(parents=True,mode=0o700)
        for name in ('phone.html','connect-phone.js'):
            shutil.move(output / name,output / 'data/public' / name)
        # Runtime containers use the upstream node UID. Keep the task file
        # private while making it readable to that UID inside the bind mount.
        if os.geteuid() == 0:
            for path in [output, *output.rglob('*')]:
                os.chown(path, 1000, 1000)
        (output / 'postgres').mkdir(mode=0o700)
    finally:
        os.umask(old_umask)


if __name__ == '__main__':
    prepare(json.loads(Path(sys.argv[1]).read_text()),sys.argv[2],sys.stdin.read(4097).strip(),sys.argv[3])
