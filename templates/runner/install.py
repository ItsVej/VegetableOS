#!/usr/bin/env python3
"""Offline overlay of the locked, assembled Ubuntu template root (Docker only)."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

HERE = Path(__file__).resolve().parent


def install(root, archive):
    lock = json.loads((HERE / 'runner.json').read_text())
    assert json.loads((HERE.parent / 'ubuntu-26.04/template.json').read_text())['version'] == lock['base_version']
    with archive.open('rb') as f:
        assert hashlib.file_digest(f, 'sha256').hexdigest() == lock['sha256'], 'runner checksum mismatch'
    target = root / 'opt/actions-runner'
    target.mkdir(parents=True, exist_ok=False)
    with tarfile.open(archive) as tar:
        tar.extractall(target, filter='data')
    assert not any(target.glob('.credentials*')), 'credentials in distribution'
    shutil.copyfile(HERE / 'guest.py', root / 'usr/local/libexec/veg-runner')
    (root / 'usr/local/libexec/veg-runner').chmod(0o755)
    shutil.copyfile(HERE / 'veg-runner.service', root / 'etc/systemd/system/veg-runner.service')
    # CI uses the root disk; workspace mounting and task daemons must not run.
    for unit in ['veg-workspace-volume.service', 'veg-guest.service']:
        (root / 'etc/systemd/system' / unit).unlink(missing_ok=True)
        subprocess.run(['chroot', str(root), 'systemctl', 'mask', unit], check=True)
    subprocess.run(['chroot', str(root), 'chown', '-R', '1000:1000', '/opt/actions-runner'], check=True)
    subprocess.run(['chroot', str(root), 'systemctl', 'enable', 'veg-runner.service'], check=True)


if __name__ == '__main__':
    assert Path('/.dockerenv').exists(), 'assembly requires disposable Docker builder'
    install(Path(sys.argv[1]), Path(sys.argv[2]))
