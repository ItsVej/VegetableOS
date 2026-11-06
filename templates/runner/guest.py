#!/usr/bin/python3
"""Root boot service; JIT payload never enters a unit, log, or instance config."""
import os
from pathlib import Path
import subprocess
import time

payload = Path('/run/veg-runner-jit')
for _ in range(120):
    if payload.is_file():
        break
    time.sleep(1)
else:
    raise SystemExit('host JIT delivery timed out')
jit = payload.read_text().strip()
payload.unlink()
if not jit or len(jit) > 262144:
    raise SystemExit('invalid JIT payload')
# No shell, no environment capability, no interactive login. The runner runs as
# ubuntu; only this per-job registration capability is present in the guest.
os.chdir('/opt/actions-runner')
os.setgroups([])
os.setgid(1000)
os.setuid(1000)
os.environ.update(HOME='/home/ubuntu', USER='ubuntu', LOGNAME='ubuntu')
os.execv('./run.sh', ['./run.sh', '--jitconfig', jit])
