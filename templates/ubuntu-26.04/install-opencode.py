#!/usr/bin/env python3
"""Offline workspace harness only; never install the operator server or fleet MCP."""
from pathlib import Path
import sys
import hashlib
import json
import tarfile

root, archive, manifest = map(Path, sys.argv[1:])
artifact = next(a for a in json.loads(manifest.read_text())['artifacts'] if a['name'] == archive.name)
with archive.open('rb') as stream:
    if hashlib.file_digest(stream, 'sha256').hexdigest() != artifact['sha256']:
        raise ValueError('OpenCode archive checksum')
with tarfile.open(archive) as source:
    member = source.getmember('package/bin/opencode')
    if not member.isfile():
        raise ValueError('OpenCode binary must be a regular file')
    target = root / 'usr/local/libexec/opencode'
    target.write_bytes(source.extractfile(member).read())
    target.chmod(0o755)
for name, destination in [('opencode-launch.py', 'usr/local/bin/opencode'),
                          ('opencode.json', 'etc/vegetableos/workspace-opencode.json')]:
    target = root / destination
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes((Path(__file__).parent / name).read_bytes())
    target.chmod(0o755 if name.endswith('.py') else 0o644)
