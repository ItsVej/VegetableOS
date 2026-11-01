#!/usr/bin/env python3
"""Offline payload installation into a bot VM root. Does not enable or publish it."""
from pathlib import Path
import shutil
import sys

source = Path(__file__).parent
root = Path(sys.argv[1]) if len(sys.argv) == 2 else Path('/')
target = root / 'opt/vegetableos/rakazo'
if target.is_symlink():
    raise ValueError('unsafe installation directory')
target.mkdir(mode=0o700, parents=True, exist_ok=True)
for name in ('api-guard.cjs','runtime.py','configure.py','start.cjs','publish.py','harden.py','build.py','prepare.py'):
    destination = target / name
    if destination.is_symlink():
        raise ValueError('unsafe installed payload')
    if destination.exists():
        if destination.read_bytes() != (source / name).read_bytes():
            raise ValueError('installed payload drift')
    else:
        shutil.copyfile(source / name, destination)
# The node's Phase 6 adapter must provision 4 vCPU / 8 GiB and feed the private
# task-token file via Incus file push/exec stdin. No cloud-init or config keys.
