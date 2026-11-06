#!/usr/bin/env python3
"""Digest exceptions must never exempt changed bytes, other paths or login state."""
import contextlib
import hashlib
import io
import json
from pathlib import Path
import runpy
import sys
import tempfile
from unittest.mock import patch

SCANNER = 'xtask/itest/t3-credential-scan.py'


def scan(paths, pins):
    output = io.StringIO()
    with patch.object(Path, 'rglob', side_effect=[iter(paths), iter(()), iter(()), iter(())]), \
            patch.object(sys, 'argv', [SCANNER, str(pins)]), contextlib.redirect_stdout(output):
        try:
            runpy.run_path(SCANNER, run_name='__main__')
            passed = True
        except AssertionError:
            passed = False
    assert 'Z' * 30 not in output.getvalue(), 'candidate bytes exposed'
    return passed, output.getvalue()


def template_scan(paths, pins):
    import os
    import re
    source = Path('templates/ubuntu-26.04/smoke.py').read_text()
    block = source[source.index('release_bins ='):source.index("for directory in ('/home/ubuntu', '/root'):", source.index('release_bins ='))]
    output = io.StringIO()
    original_read = Path.read_text
    def read(path, *args, **kwargs):
        return original_read(pins if str(path) == '/run/public-credential-artifacts.json' else path, *args, **kwargs)
    walks = [[(str(paths[0].parent), [], [path.name for path in paths])]] + [[]] * 5
    with patch('os.walk', side_effect=walks), patch.object(Path, 'read_text', read), contextlib.redirect_stdout(output):
        try:
            exec(compile(block, '<actual template credential scan>', 'exec'),
                 dict(pathlib=__import__('pathlib'), os=os, re=re, json=json, hashlib=hashlib,
                      manifest={'tools': []}, real_browser='/nonexistent-browser'))
            passed = True
        except AssertionError:
            passed = False
    assert 'Z' * 30 not in output.getvalue(), 'candidate bytes exposed'
    return passed, output.getvalue()


for scanner in (scan, template_scan):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        public = root / 'public-artifact'
        candidate = b'\x7fELFsk-' + b'Z' * 30
        public.write_bytes(candidate)
        pins = root / 'pins.json'
        pins.write_text(json.dumps([{'path': str(public), 'sha256': hashlib.sha256(candidate).hexdigest()}]))
        assert scanner([public], pins)[0], 'exact pinned public bytes rejected'
        public.write_bytes(candidate + b' changed')
        passed, output = scanner([public], pins)
        assert not passed and str(public) in output, 'changed bytes exempted or path missing'
        other = root / 'other'
        other.write_bytes(candidate)
        passed, output = scanner([public, other], pins)
        assert not passed and all(str(p) in output for p in (public, other)), 'candidate paths missing'
        account = root / 'account.json'
        account.write_text('{"api_key":"synthetic-test"}')
        if scanner is scan:
            assert not scanner([account], pins)[0], 'account JSON accepted'
        forbidden = root / 'auth.json'
        forbidden.write_bytes(b'public')
        pins.write_text(json.dumps([{'path': str(forbidden), 'sha256': hashlib.sha256(b'public').hexdigest()}]))
        assert not scanner([forbidden], pins)[0], 'pinned forbidden credential filename accepted'

# Every committed exception names an archive pinned in an existing manifest,
# plus its upstream URL and member. No path/directory-only exception is allowed.
records = json.loads(Path('xtask/itest/public-credential-artifacts.json').read_text())
assert len({row['path'] for row in records}) == len(records)
for row in records:
    assert len(row['sha256']) == 64 and set(row['sha256']) <= set('0123456789abcdef')
    source = row['source']
    artifact = next(a for a in json.loads(Path(source['manifest']).read_text())['artifacts'] if a['name'] == source['archive'])
    assert source['url'] == artifact['url'] and source['sha256'] == artifact['sha256']
    assert source['member'] and not source['member'].startswith('/') and '..' not in Path(source['member']).parts
print('BENCH-CREDENTIAL-SCAN PASS: exact bytes only; changed/unlisted candidates and account JSON rejected; all paths printed; pinned upstream provenance checked')
