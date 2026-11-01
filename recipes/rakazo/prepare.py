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
import tempfile
from runtime import deployment


def prepare(config, image, token, output):
    if not re.fullmatch(r'[A-Za-z0-9._~-]{16,4096}',token):
        raise ValueError('invalid broker task capability')
    files = deployment(config,image)
    output = Path(output)
    binding = json.dumps({'config':config,'image':image},sort_keys=True)
    if output.exists():
        # An interrupted preparation is refused, never silently regenerate DB/auth
        # secrets for a potentially initialized database.
        for name in [*files, 'db-password', 'task-token', 'runtime.json', 'origin.json',
                     'start.cjs', 'api-guard.cjs', 'preparation.json', 'data/public/phone.html',
                     'data/public/connect-phone.js', 'postgres']:
            if name in ('phone.html','connect-phone.js'):
                continue
            path = output / name
            if path.is_symlink() or not path.exists():
                raise ValueError('incomplete or unsafe preparation')
        if output.is_symlink() or (output / 'preparation.json').read_text() != binding:
            raise ValueError('prepared configuration/image drift')
        for name in ('compose.json','daemon.json','deployment.json'):
            if (output / name).read_text() != files[name]:
                raise ValueError('prepared runtime drift')
        expected = {'api-guard.cjs':Path(__file__).with_name('api-guard.cjs').read_text(), 'start.cjs':Path(__file__).with_name('start.cjs').read_text(),
                    'origin.json':json.dumps({'origin':'https://' + config['guest_hostname']}),
                    'data/public/phone.html':files['phone.html'],
                    'data/public/connect-phone.js':files['connect-phone.js']}
        if any((output / name).read_text() != value for name,value in expected.items()):
            raise ValueError('prepared public/launcher drift')
        password = (output / 'db-password').read_text()
        runtime = json.loads((output / 'runtime.json').read_text())
        if not re.fullmatch(r'[0-9a-f]{64}',password) or runtime.get('database_url') != 'postgres://rakazo:' + password + '@postgres:5432/rakazo' or not re.fullmatch(r'[0-9a-f]{64}',runtime.get('auth_secret','')):
            raise ValueError('prepared secrets damaged')
        # Rotation uses the same private file channel and preserves generated secrets.
        with tempfile.NamedTemporaryFile(mode='w', dir=output, delete=False) as stream:
            path = Path(stream.name)
            try:
                os.fchmod(stream.fileno(),0o600)
                if os.geteuid() == 0:
                    os.fchown(stream.fileno(),1000,1000)
                stream.write(token)
                stream.flush()
                os.fsync(stream.fileno())
                os.replace(path,output / 'task-token')
            finally:
                path.unlink(missing_ok=True)
        return
    output.mkdir(mode=0o700,parents=False,exist_ok=False)
    password = secrets.token_hex(32)
    files['db-password'] = password
    files['task-token'] = token
    files['runtime.json'] = json.dumps({'origin':'https://' + config['guest_hostname'],
        'database_url':'postgres://rakazo:' + password + '@postgres:5432/rakazo',
        'auth_secret':secrets.token_hex(32)})
    files['origin.json'] = json.dumps({'origin':'https://' + config['guest_hostname']})
    files['api-guard.cjs'] = Path(__file__).with_name('api-guard.cjs').read_text()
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
        # Write the completion binding last. A crash before this requires private
        # recovery instead of guessing whether data/secrets were initialized.
        for path in output.rglob('*'):
            descriptor = os.open(path,os.O_RDONLY)
            try: os.fsync(descriptor)
            finally: os.close(descriptor)
        with (output / 'preparation.json').open('x') as stream:
            stream.write(binding)
            stream.flush()
            os.fsync(stream.fileno())
        descriptor = os.open(output,os.O_RDONLY | os.O_DIRECTORY)
        try: os.fsync(descriptor)
        finally: os.close(descriptor)
    finally:
        os.umask(old_umask)


if __name__ == '__main__':
    prepare(json.loads(Path(sys.argv[1]).read_text()),sys.argv[2],sys.stdin.read(4097).strip(),sys.argv[3])
