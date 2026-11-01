#!/usr/bin/env python3
"""Owner-local build from verified source. No upload or redistribution."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tarfile
from harden import harden


def build(payload, output):
    payload, output = Path(payload), Path(output)
    manifest = json.loads((payload / 'manifest.json').read_text())
    archive = payload / 'rakazo-v0.3.5.tar.gz'
    pin = next(a['sha256'] for a in manifest['artifacts'] if a['name'] == archive.name)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != pin:
        raise ValueError('source digest mismatch')
    output.mkdir(parents=False, exist_ok=False)
    with tarfile.open(archive) as tar:
        tar.extractall(output, filter='data')
    roots = list(output.iterdir())
    if len(roots) != 1 or not roots[0].is_dir():
        raise ValueError('unexpected source layout')
    root = roots[0]
    harden(root)
    subprocess.run(['docker','build','--pull=false','--iidfile',str(output / 'app.iid'),
                    '-f',str(root / 'infra/compose/Dockerfile'),str(root)],check=True)
    return (output / 'app.iid').read_text().strip()


if __name__ == '__main__':
    print(build(*sys.argv[1:]))
