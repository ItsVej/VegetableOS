#!/usr/bin/env python3
"""Fetch only locked public artifacts; all privileged assembly runs offline in Docker."""
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
from urllib.parse import urlsplit

DEFINITION = pathlib.Path(__file__).resolve().parent
ROOT = DEFINITION.parent.parent
OUT = ROOT / 'target/template'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def fetch(cache, artifact):
    name, url, expected = (artifact[k] for k in ('name', 'url', 'sha256'))
    parsed = urlsplit(url)
    if (pathlib.Path(name).name != name or name in ('.', '..') or
            parsed.scheme != 'https' or not parsed.hostname or parsed.username is not None or
            parsed.password is not None or not re.fullmatch('[0-9a-f]{64}', expected)):
        raise ValueError('unsafe download lock')
    target = cache / name
    if target.exists():
        if digest(target) != expected:
            raise ValueError(f'checksum mismatch in cache: {name}')
        print(f'CACHE VERIFIED {url} sha256={expected}', flush=True)
        return
    temporary = target.with_suffix(target.suffix + '.partial')
    subprocess.run(['curl', '-q', '--fail', '--location', '--retry', '3',
                    '--proto', '=https', '--proto-redir', '=https',
                    '--output', str(temporary), url], check=True)
    if digest(temporary) != expected:
        temporary.unlink()
        raise ValueError(f'checksum mismatch downloading: {url}')
    temporary.replace(target)
    print(f'DOWNLOAD VERIFIED {url} sha256={expected}', flush=True)


def verify_cloud_signature(status, signer):
    if not re.fullmatch(r'[0-9A-F]{40}', signer) or not any(
            line.startswith(f'[GNUPG:] VALIDSIG {signer} ') for line in status.splitlines()):
        raise ValueError('missing VALIDSIG from pinned cloud signer')


def verify_root_growth(before, after):
    """Only GPT's usable end and partition 1's size may grow."""
    before, after = (json.loads(json.dumps(t['partitiontable'])) for t in (before, after))
    for table in (before, after):
        root = table['partitions'][0]
        assert root['node'] == table['device'] + '1' and root['name'] == 'cloudimg-rootfs'
        assert root['start'] + root['size'] == max(
            p['start'] + p['size'] for p in table['partitions'])
    root = after['partitions'][0]
    assert root['start'] + root['size'] - 1 == after['lastlba']
    assert after['lastlba'] > before['lastlba']
    assert root['size'] > before['partitions'][0]['size']
    after['lastlba'] = before['lastlba']
    root['size'] = before['partitions'][0]['size']
    assert after == before, 'disk identity or partition fields changed beyond root size'


def install_debs(cache, root, lock):
    # Reject stale/foreign inputs before copying or invoking dpkg. The keyring
    # is a verified build input, explicitly excluded from the install list.
    locked = {a['name'] for a in lock['artifacts'] if a.get('kind') in ('deb', 'keyring')}
    staging = root / 'opt/template-debs'
    for directory in (cache, staging):
        unexpected = {p.name for p in directory.glob('*.deb')} - locked
        if unexpected:
            raise ValueError(f'unlocked debs in {directory}: {sorted(unexpected)}')
    debs = [a for a in lock['artifacts'] if a.get('kind') == 'deb']
    if not debs:
        raise ValueError('empty locked deb list')
    for artifact in debs:
        name = artifact['name']
        if pathlib.Path(name).name != name or not name.endswith('.deb'):
            raise ValueError('unsafe deb name')
        if digest(cache / name) != artifact['sha256']:
            raise ValueError(f'checksum mismatch in cache: {name}')
    staging.mkdir(parents=True, exist_ok=True)
    for artifact in debs:
        shutil.copyfile(cache / artifact['name'], staging / artifact['name'])
    # Configure locked Pre-Depends before unpacking their consumers. Ubuntu 26.04
    # systemd requires the new libsystemd-shared to be configured, not just unpacked.
    for preinstall in (True, False):
        files = ['/opt/template-debs/' + a['name'] for a in debs
                 if bool(a.get('preinstall')) == preinstall]
        if files:
            subprocess.run(['chroot', str(root), '/usr/bin/env', 'DEBIAN_FRONTEND=noninteractive',
                            'dpkg', '--install', *files], check=True)


def main():
    cache = OUT / 'cache'
    cache.mkdir(exist_ok=True)
    lock = json.loads((DEFINITION / 'downloads.json').read_text())
    for artifact in lock['artifacts']:
        fetch(cache, artifact)
    subprocess.run(['docker', 'run', '--rm', '--pull=never', '--privileged',
                    '--network', 'none', '--mount', f'type=bind,src={OUT},dst=/work',
                    '--mount', f'type=bind,src={DEFINITION},dst=/definition,readonly',
                    '--env', f'OWNER={os.getuid()}:{os.getgid()}',
                    'vegetableos-itest:t14', 'bash', '/definition/build.sh'], check=True)
    version = json.loads((DEFINITION / 'template.json').read_text())['version']
    artifacts = []
    for name in (f'ubuntu-26.04-{version}.qcow2', f'ubuntu-26.04-{version}.metadata.tar.xz'):
        path = OUT / name
        artifacts.append(dict(file=name, size_bytes=path.stat().st_size, sha256=digest(path)))
    record = dict(template_version=version, tools_sha256=digest(DEFINITION / 'tools.json'), artifacts=artifacts)
    (OUT / 'artifacts.json').write_text(json.dumps(record, indent=2) + '\n')
    print(json.dumps(record, indent=2), flush=True)


if __name__ == '__main__':
    main()
