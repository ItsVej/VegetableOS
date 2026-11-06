#!/usr/bin/env python3
"""Build on the ProBook: reuse the versioned Ubuntu artifact, offline overlay."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--dry-run', action='store_true')
args = parser.parse_args()
lock = json.loads((HERE / 'runner.json').read_text())
assert json.loads((HERE.parent / 'ubuntu-26.04/template.json').read_text())['version'] == lock['base_version']
if args.dry_run:
    print('runner build DRY RUN: verify Ubuntu 26.04 ' + lock['base_version'] +
          ' artifacts.json; fetch runner ' + lock['runner_version'] +
          ' sha256=' + lock['sha256'] + '; OpenCode ' + lock['opencode']['version'] + ' sha256=' + lock['opencode']['sha256'] + '; offline Docker overlay; export Incus image pair')
    raise SystemExit(0)
base = ROOT / 'target/template'
record = json.loads((base / 'artifacts.json').read_text())
assert record['template_version'] == lock['base_version']
filename = 'ubuntu-26.04-' + lock['base_version'] + '.qcow2'
artifact, = [a for a in record['artifacts'] if a['file'] == filename]
with (base / filename).open('rb') as f:
    assert hashlib.file_digest(f, 'sha256').hexdigest() == artifact['sha256']
out = ROOT / 'target/runner'
out.mkdir(parents=True, exist_ok=True)
shutil.copyfile(base / filename, out / 'base.qcow2')
(out / 'base.sha256').write_text(artifact['sha256'] + '  base.qcow2\n')
archive = out / 'runner.tar.gz'
subprocess.run(['curl', '-q', '--fail', '--location', '--proto', '=https', '--proto-redir', '=https', '--output', str(archive), lock['url']], check=True)
with archive.open('rb') as f:
    assert hashlib.file_digest(f, 'sha256').hexdigest() == lock['sha256']
tool = lock['opencode']
opencode = out / 'opencode.tar.gz'
subprocess.run(['curl', '-q', '--fail', '--location', '--proto', '=https', '--proto-redir', '=https',
                '--output', str(opencode), tool['url']], check=True)
with opencode.open('rb') as f:
    assert hashlib.file_digest(f, 'sha256').hexdigest() == tool['sha256']
subprocess.run(['docker', 'run', '--rm', '--pull=never', '--privileged', '--network', 'none',
                '--mount', f'type=bind,src={ROOT},dst=/repo,readonly',
                '--mount', f'type=bind,src={out},dst=/work',
                '--env', f'OWNER={os.getuid()}:{os.getgid()}',
                'vegetableos-itest:t14', 'bash', '/repo/templates/runner/build.sh'], check=True)
