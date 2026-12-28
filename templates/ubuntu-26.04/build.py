#!/usr/bin/env python3
"""Fetch only locked public artifacts; all privileged assembly runs offline in Docker."""
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import tarfile
from urllib.parse import urlsplit

DEFINITION = pathlib.Path(__file__).resolve().parent
ROOT = DEFINITION.parent.parent
OUT = ROOT / 'target/template'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def verify_hello_world(definition, directory):
    asset = definition['hello_world']
    path = directory / asset['file']
    assert digest(path) == asset['sha256'], 'hello-world tar checksum'
    with tarfile.open(path) as archive:
        def blob(expected):
            algorithm, value = expected.split(':')
            assert algorithm == 'sha256'
            data = archive.extractfile('blobs/sha256/' + value).read()
            assert hashlib.sha256(data).hexdigest() == value, 'hello-world blob checksum'
            return data
        descriptor, = json.load(archive.extractfile('index.json'))['manifests']
        assert descriptor['annotations'].get('io.containerd.image.name') == 'docker.io/library/hello-world:template'
        assert descriptor['annotations'].get('org.opencontainers.image.ref.name') == 'template'
        index = json.loads(blob(descriptor['digest']))
        assert any(m['digest'] == asset['manifest_digest'] and
                   m.get('platform') == {'architecture': 'amd64', 'os': 'linux'}
                   for m in index['manifests'])
        manifest = json.loads(blob(asset['manifest_digest']))
        assert manifest['config']['digest'] == asset['image_id']
        config = json.loads(blob(asset['image_id']))
        assert config['architecture'] == 'amd64' and config['os'] == 'linux'
        for layer in manifest['layers']:
            blob(layer['digest'])
        saved, = json.load(archive.extractfile('manifest.json'))
        assert saved['Config'] == 'blobs/sha256/' + asset['image_id'].split(':')[1]
        assert saved['RepoTags'] == ['hello-world:template']
        assert saved['Layers'] == ['blobs/sha256/' + layer['digest'].split(':')[1]
                                   for layer in manifest['layers']]


def verify_hello_world_license(cache, artifact, directory):
    source = cache / artifact['name']
    assert digest(source) == artifact['sha256'], 'hello-world source checksum'
    with tarfile.open(source) as archive:
        member, = (m for m in archive if m.isfile() and
                   pathlib.PurePosixPath(m.name).name == 'LICENSE' and
                   len(pathlib.PurePosixPath(m.name).parts) == 2)
        assert archive.extractfile(member).read() == (directory / 'assets/hello-world.LICENSE').read_bytes(), 'hello-world licence differs from pinned source archive'
    print('TEMPLATE-HELLO-WORLD-LICENSE PASS: committed licence matches verified source archive', flush=True)


def fetch(cache, artifact):
    name, url, expected = (artifact[k] for k in ('name', 'url', 'sha256'))
    parsed = urlsplit(url)
    if (pathlib.Path(name).name != name or name in ('.', '..') or
            parsed.scheme != 'https' or not parsed.hostname or parsed.username is not None or
            parsed.password is not None or not re.fullmatch('[0-9a-f]{64}', expected)):
        raise ValueError('unsafe download lock')
    target = cache / name
    if 'file' in artifact:
        # Upstream replaces this file at its URL, so the locked copy is committed.
        if artifact['file'] != 'assets/' + name:
            raise ValueError('unsafe download lock')
        source = DEFINITION / artifact['file']
        if digest(source) != expected:
            raise ValueError(f'checksum mismatch in checkout: {name}')
        shutil.copyfile(source, target)
        print(f'ASSET VERIFIED {url} sha256={expected}', flush=True)
        return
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
    locked = {a['name'] for a in lock['artifacts'] if a.get('kind') in ('deb', 'keyring') or a.get('browser') == 'brave'}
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
    # LibreOffice frontends Pre-Depend on configured libreoffice-common. Install
    # them after the ordinary closure has been configured, without dpkg force flags.
    for stage in (0, 1, 2):
        files = ['/opt/template-debs/' + a['name'] for a in debs
                 if (0 if a.get('preinstall') else 2 if a.get('deferred') else 1) == stage]
        if files:
            subprocess.run(['chroot', str(root), '/usr/bin/env', 'DEBIAN_FRONTEND=noninteractive',
                            'dpkg', '--install', *files], check=True)


# Include every source input to the static guest binary, not unrelated node/UI
# edits. Both index and working tree changes (including untracked files) refuse.
GUEST_INPUTS = ('crates/veg-guest', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo')
TEMPLATE_INPUTS = (
    'templates/ubuntu-26.04',
    'recipes',
    *GUEST_INPUTS,
    'crates/veg-node/src/recipe.rs',
    'crates/veg-node/src/main.rs',
    'crates/veg-common/src/identity.rs',
    'xtask/itest/installer/Dockerfile',
)


def inputs_sha256(root):
    paths = subprocess.check_output(
        ['git', '-C', str(root), 'ls-files', '-z', '--', *TEMPLATE_INPUTS]
    ).split(b'\0')
    hasher = hashlib.sha256()
    for raw in sorted(p for p in paths if p):
        rel = raw.decode()
        hasher.update(f'{rel}\0{digest(root / rel)}\n'.encode())
    return hasher.hexdigest()


def guest_source(root):
    def git(*args):
        return subprocess.check_output(['git', '-C', str(root), *args], text=True).strip()
    commit = git('rev-parse', 'HEAD')
    dirty = bool(git('status', '--porcelain=v1', '--untracked-files=all', '--', *GUEST_INPUTS))
    if dirty:
        raise ValueError('dirty veg-guest source inputs; commit or restore them before building')
    return dict(source_commit=commit, source_dirty=dirty, source_paths=list(GUEST_INPUTS))


def main():
    provenance = guest_source(ROOT)
    # The builds below are offline. Get every crate they need by its locked checksum.
    subprocess.run(['cargo', 'fetch', '--locked'], cwd=ROOT, check=True)
    # Static GNU target avoids depending on the bench's glibc version. Proc
    # macros still build for the host; only the executable uses crt-static.
    subprocess.run(['cargo', 'build', '--locked', '--offline', '--release',
                    '--target', 'x86_64-unknown-linux-gnu', '-p', 'veg-guest'],
                   cwd=DEFINITION.parents[1], env={**os.environ, 'CARGO_TARGET_DIR': str(OUT / 'guest-build'),
                                  'RUSTFLAGS': '-C target-feature=+crt-static'}, check=True)
    binary = OUT / 'guest-build/x86_64-unknown-linux-gnu/release/veg-guest'
    assert guest_source(ROOT) == provenance, 'veg-guest source changed during build'
    shutil.copyfile(binary, OUT / 'veg-guest')
    provenance['binary_sha256'] = digest(OUT / 'veg-guest')
    (OUT / 'veg-guest-provenance.json').write_text(json.dumps(provenance, indent=2) + '\n')
    (OUT / 'veg-guest.sha256').write_text(digest(OUT / 'veg-guest') + '  veg-guest\n')
    cache = OUT / 'cache'
    cache.mkdir(exist_ok=True)
    lock = json.loads((DEFINITION / 'downloads.json').read_text())
    verify_hello_world(json.loads((DEFINITION / 'template.json').read_text()), DEFINITION)
    for artifact in lock['artifacts']:
        fetch(cache, artifact)
        if artifact.get('notice_for') == 'hello-world':
            verify_hello_world_license(cache, artifact, DEFINITION)
    recipe = OUT / 'codex-recipe'
    if recipe.exists():
        shutil.rmtree(recipe)
    subprocess.run(['python3', str(ROOT / 'recipes/stage.py'), str(cache), str(recipe)], check=True)
    subprocess.run(['docker', 'run', '--rm', '--pull=never', '--privileged',
                    '--network', 'none', '--mount', f'type=bind,src={OUT},dst=/work',
                    '--mount', f'type=bind,src={DEFINITION},dst=/definition,readonly',
                    '--mount', f'type=bind,src={recipe},dst=/recipe,readonly',
                    '--mount', f'type=bind,src={DEFINITION / "agent-toolkit.md"},dst=/toolkit.md,readonly',
                    '--env', f'OWNER={os.getuid()}:{os.getgid()}',
                    'vegetableos-itest:t14', 'bash', '/definition/build.sh'], check=True)
    version = json.loads((DEFINITION / 'template.json').read_text())['version']
    artifacts = []
    for name in (f'ubuntu-26.04-{version}.qcow2', f'ubuntu-26.04-{version}.metadata.tar.xz'):
        path = OUT / name
        artifacts.append(dict(file=name, size_bytes=path.stat().st_size, sha256=digest(path)))
    record = dict(
        template_version=version,
        template_sha256=digest(DEFINITION / 'template.json'),
        downloads_sha256=digest(DEFINITION / 'downloads.json'),
        tools_sha256=digest(DEFINITION / 'tools.json'),
        inputs_sha256=inputs_sha256(ROOT),
        veg_guest=provenance,
        artifacts=artifacts,
    )
    (OUT / 'artifacts.json').write_text(json.dumps(record, indent=2) + '\n')
    print(json.dumps(record, indent=2), flush=True)


if __name__ == '__main__':
    import sys

    if sys.argv[1:] == ['--inputs-sha256']:
        print(inputs_sha256(ROOT))
    else:
        main()
