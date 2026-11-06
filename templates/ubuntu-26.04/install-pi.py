#!/usr/bin/env python3
"""Extract the complete integrity-locked npm tree offline, without lifecycle scripts."""
import base64
import hashlib
import json
from pathlib import Path, PurePosixPath
import shutil
import sys
import tarfile


def install(root, cache, manifest):
    artifacts = [a for a in json.loads(manifest.read_text())['artifacts'] if 'pi_path' in a]
    if not artifacts:
        raise ValueError('missing Pi dependency closure')
    # Verify the entire closure before writing any package.
    for artifact in artifacts:
        data = (cache / artifact['name']).read_bytes()
        if (hashlib.sha256(data).hexdigest() != artifact['sha256'] or
                'sha512-' + base64.b64encode(hashlib.sha512(data).digest()).decode() != artifact['integrity']):
            raise ValueError('Pi package integrity mismatch')
        path = PurePosixPath(artifact['pi_path'])
        if path.is_absolute() or '..' in path.parts or path.parts[0] != 'node_modules':
            raise ValueError('unsafe Pi package path')
    for artifact in artifacts:
        target = root / 'opt/pi' / artifact['pi_path']
        target.mkdir(parents=True, exist_ok=True)
        with tarfile.open(cache / artifact['name']) as archive:
            for member in archive:
                parts = PurePosixPath(member.name).parts
                if len(parts) < 2:
                    continue
                if '..' in parts or member.name.startswith('/') or not (member.isfile() or member.isdir()):
                    raise ValueError('unsafe Pi archive member')
                member.name = str(PurePosixPath(*parts[1:]))
                archive.extract(member, target, filter='data')
    wrapper = root / 'usr/local/bin/pi'
    wrapper.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(Path(__file__).with_name('pi-launch.py'), wrapper)
    wrapper.chmod(0o755)
    notices = root / 'usr/share/doc/vegetableos/pi'
    notices.mkdir(parents=True, exist_ok=True)
    (notices / 'packages.json').write_text(json.dumps(artifacts, indent=2) + '\n')
    # All upstream package files, including nested licence/notice files, remain in /opt/pi.


if __name__ == '__main__':
    install(*map(Path, sys.argv[1:]))
