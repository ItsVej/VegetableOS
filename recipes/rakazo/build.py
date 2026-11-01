#!/usr/bin/env python3
"""Owner-local build from verified source. No upload or redistribution."""
import io
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tarfile
from harden import harden


SOURCE_SHA256 = 'cf5497da66c6dfb7e3907b2a2003e61f526b90b5bbb7ae9c0eec44cc8f118e8e'


def build(payload, output):
    payload, output = Path(payload), Path(output)
    # This script is installed from the verified manifest, so its archive pin is code-bound.
    manifest = {'artifacts': [{'name':'rakazo-v0.3.5.tar.gz','sha256':SOURCE_SHA256}]}
    archive = payload / 'rakazo-v0.3.5.tar.gz'
    pin = next(a['sha256'] for a in manifest['artifacts'] if a['name'] == archive.name)
    source = archive.read_bytes()
    if hashlib.sha256(source).hexdigest() != pin:
        raise ValueError('source digest mismatch')
    output.mkdir(parents=False, exist_ok=False)
    with tarfile.open(fileobj=io.BytesIO(source)) as tar:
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
