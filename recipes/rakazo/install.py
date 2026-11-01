#!/usr/bin/env python3
"""Offline payload installation into a bot VM root. Does not enable or publish it."""
from pathlib import Path
import shutil
import sys

source = Path(__file__).parent
root = Path(sys.argv[1]) if len(sys.argv) == 2 else Path('/')
target = root / 'opt/vegetableos/rakazo'
target.mkdir(parents=True, exist_ok=False)
for name in ('runtime.py','configure.py','start.cjs','publish.py','harden.py','build.py','prepare.py'):
    shutil.copyfile(source / name, target / name)
# The node's Phase 6 adapter must provision 4 vCPU / 8 GiB and feed the private
# task-token file via Incus file push/exec stdin. No cloud-init or config keys.
