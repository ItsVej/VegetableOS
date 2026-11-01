#!/usr/bin/env python3
"""Host-only fetch/stage for the default recipe. Executes only the Rust verifier.

Network is optional: cached tarballs are accepted only with the pinned SHA-256.
The trusted pin is repository state, never a value read from a fetched manifest.
"""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
RECIPE = ROOT / 'recipes/codex'

def stage(cache, output):
    raw = (RECIPE / 'manifest.json').read_bytes()
    pin = (RECIPE / 'manifest.sha256').read_text().strip()
    assert hashlib.sha256(raw).hexdigest() == pin, 'manifest SHA-256 mismatch'
    manifest = json.loads(raw)
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='recipe-', dir=cache) as temporary:
        inputs = Path(temporary)
        (inputs / 'manifest.json').write_bytes(raw)
        for artifact in manifest['artifacts']:
            name = artifact['name']
            assert Path(name).name == name and name not in ('.', '..')
            source = RECIPE / name
            if artifact['url']:
                source = cache / name
                if not source.exists():
                    download = inputs / ('download-' + name)
                    subprocess.run(['curl', '-q', '--fail', '--location', '--proto', '=https',
                                    '--proto-redir', '=https', '--output', str(download), artifact['url']], check=True)
                    assert hashlib.sha256(download.read_bytes()).hexdigest() == artifact['sha256'], name
                    shutil.copyfile(download, source)
            assert hashlib.sha256(source.read_bytes()).hexdigest() == artifact['sha256'], name
            shutil.copyfile(source, inputs / name)
        subprocess.run(['cargo', 'run', '--locked', '--offline', '-p', 'veg-node', '--',
                        'recipe-stage', str(inputs), pin, str(output)], cwd=ROOT, check=True)

if __name__ == '__main__':
    stage(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
