#!/usr/bin/env python3
"""Offline payload copy only. Approval, networking and startup belong to the node."""
from pathlib import Path
import sys
import tarfile

source = Path(__file__).parent
root = Path(sys.argv[1]) if len(sys.argv) == 2 else Path('/')
with tarfile.open(source / 'opencode-linux-x64-1.19.5.tgz') as archive:
    binary = archive.getmember('package/bin/opencode')
    assert binary.isfile()
    target = root / 'usr/local/libexec/opencode'
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(archive.extractfile(binary).read())
    target.chmod(0o755)
for name, destination, mode in (
    ('launch.py', 'usr/local/bin/veg-operator', 0o755),
    ('opencode.json', 'etc/vegetableos/opencode.json', 0o644),
    ('opencode.service', 'etc/systemd/system/veg-operator.service', 0o644),
    ('opencode.LICENSE', 'usr/share/doc/vegetableos/opencode/LICENSE', 0o644),
):
    target = root / destination
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes((source / name).read_bytes())
    target.chmod(mode)
