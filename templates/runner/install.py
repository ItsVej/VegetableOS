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
    opencode = archive.with_name('opencode.tar.gz')
    with opencode.open('rb') as f:
        assert hashlib.file_digest(f, 'sha256').hexdigest() == lock['opencode']['sha256'], 'OpenCode checksum mismatch'
    with tarfile.open(opencode) as tar:
        member, = [m for m in tar.getmembers() if m.name.removeprefix('./') == 'opencode' and m.isfile()]
        with tar.extractfile(member) as source, (root / 'usr/local/bin/opencode').open('wb') as output:
            shutil.copyfileobj(source, output)
    (root / 'usr/local/bin/opencode').chmod(0o755)
    notices = root / 'usr/share/licenses/opencode'
    notices.mkdir(parents=True)
    shutil.copyfile(HERE / 'opencode.LICENSE', notices / 'LICENSE')
    shutil.copyfile(HERE / 'opencode.NOTICE', notices / 'NOTICE')
    # OpenCode skips config dependency installation when this directory is not
    # writable (Npm.install in v1.14.19). Dynamic broker config uses OPENCODE_CONFIG.
    config = root / 'etc/vegetableos/review-config/opencode'
    config.mkdir(parents=True)
    config.chmod(0o755)
    (config / '.gitignore').write_text('node_modules\n')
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
