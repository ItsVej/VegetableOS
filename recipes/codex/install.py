#!/usr/bin/env python3
"""Offline installation from the host-verified payload, into a guest or image root."""
from pathlib import Path
import sys
import tarfile

root = Path(sys.argv[1]) if len(sys.argv) == 2 else Path('/')
source = Path(__file__).parent
with tarfile.open(source / 'codex-0.166.0-linux-x64.tgz') as archive:
    binaries = [m for m in archive if m.isfile() and Path(m.name).name == 'codex']
    assert len(binaries) == 1, 'expected exactly one Codex binary'
    target = root / 'usr/local/libexec/codex'
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(archive.extractfile(binaries[0]).read())
    target.chmod(0o755)
    # Codex runs every tool call, including MCP tools, through its code-mode host.
    hosts = [m for m in archive if m.isfile() and Path(m.name).name == 'codex-code-mode-host']
    assert len(hosts) == 1, 'expected exactly one Codex code-mode host'
    target = root / 'usr/local/libexec/codex-code-mode-host'
    target.write_bytes(archive.extractfile(hosts[0]).read())
    target.chmod(0o755)
    for member in archive:
        name = Path(member.name)
        if member.isfile() and any(word in part.lower() for part in name.parts for word in ('license', 'licence', 'notice', 'copyright')):
            assert not name.is_absolute() and '..' not in name.parts
            target = root / 'usr/share/doc/vegetableos/codex/npm' / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(archive.extractfile(member).read())
for name, destination, mode in (
    ('codex-launch.py', 'usr/local/bin/codex', 0o755),
    ('codex.toml', 'etc/vegetableos/codex.toml', 0o644),
    ('codex.LICENSE', 'usr/share/doc/vegetableos/codex/LICENSE', 0o644),
    ('codex.NOTICE', 'usr/share/doc/vegetableos/codex/NOTICE', 0o644),
):
    target = root / destination
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes((source / name).read_bytes())
    target.chmod(mode)
for home in ('etc/skel', 'home/ubuntu', 'root'):
    target = root / home / '.codex/config.toml'
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes((source / 'codex.toml').read_bytes())
