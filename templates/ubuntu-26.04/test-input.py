#!/usr/bin/env python3
"""Create a read-only transport disk; never forward a socket, key or host path."""
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys

operator = sys.argv[2:] == ['--operator']
if operator:
    sys.argv[2:] = ['--egress']

root = pathlib.Path(__file__).resolve().parents[2]
artifacts = root / 'target/template'
out = pathlib.Path(sys.argv[1])
record = json.loads((artifacts / 'artifacts.json').read_text())
assert record['veg_guest']['source_dirty'] is False
assert record['veg_guest'] == json.loads((artifacts / 'veg-guest-provenance.json').read_text())
assert hashlib.sha256((artifacts / 'veg-guest').read_bytes()).hexdigest() == record['veg_guest']['binary_sha256']
stage = out / 'input-stage'
stage.mkdir()
try:
    for artifact in record['artifacts']:
        source = artifacts / artifact['file']
        with source.open('rb') as stream:
            assert hashlib.file_digest(stream, 'sha256').hexdigest() == artifact['sha256']
        shutil.copyfile(source, stage / artifact['file'])
    shutil.copyfile(artifacts / 'artifacts.json', stage / 'artifacts.json')
    for name in ('smoke.py', 'tools.json', 'THIRD_PARTY_NOTICES.md'):
        shutil.copyfile(root / 'templates/ubuntu-26.04' / name, stage / name)
    shutil.copyfile(root / 'xtask/itest/public-credential-artifacts.json', stage / 'public-credential-artifacts.json')
    assert hashlib.sha256((stage / 'tools.json').read_bytes()).hexdigest() == record['tools_sha256']
    # Project-local fixture comes from the same committed npm locks, never from
    # the installed global modules. Transport only; not shipped in the image.
    lock = root / 'templates/ubuntu-26.04/downloads.json'
    shutil.copyfile(lock, stage / 'downloads.json')
    for artifact in json.loads(lock.read_text())['artifacts']:
        if artifact.get('browser') in ('playwright', 'playwright-core'):
            source = artifacts / 'cache' / artifact['name']
            with source.open('rb') as stream:
                assert hashlib.file_digest(stream, 'sha256').hexdigest() == artifact['sha256']
            shutil.copyfile(source, stage / artifact['name'])
    if (artifacts / 'codex-recipe').is_dir():
        recipe = root / 'recipes/codex'
        shutil.copytree(root / 'target/template/codex-recipe', stage / 'recipe-input')
        shutil.copyfile(recipe / 'manifest.json', stage / 'recipe-input/manifest.json')
        shutil.copyfile(recipe / 'manifest.sha256', stage / 'recipe.sha256')
    if sys.argv[2:] in (['--guest-mcp'], ['--workspace'], ['--restore'], ['--containment'], ['--egress'], ['--owner-plane'], ['--t3-access']):
        shutil.copyfile(root / 'xtask/itest/worktree-guest.sh', stage / 'worktree-guest.sh')
        binaries = {}
        for name in ('veg-node',):
            source = root / 'target/debug' / name
            shutil.copyfile(source, stage / name)
            binaries[name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] in (['--guest-mcp'], ['--owner-plane']):
            for source_name, dest in [('vegetableos-node-tenant.socket', 'node-tenant.socket'), ('vegetableos-node-tenant@.service', 'node-tenant@.service'), ('veg-broker.service', 'broker.service')]:
                source = root / 'image/rootfs/usr/lib/systemd/system' / source_name
                shutil.copyfile(source, stage / dest)
                binaries[dest] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] in (['--egress'], ['--restore'], ['--workspace'], ['--containment'], ['--t3-access']):
            for source in (root / 'target/debug/veg-broker', root / 'xtask/itest/broker-fixture.sh'):
                shutil.copyfile(source, stage / source.name)
                binaries[source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] == ['--guest-mcp']:
            for source in (root / 'target/debug/veg-broker', root / 'xtask/itest/guest-mcp.py'):
                shutil.copyfile(source, stage / source.name)
                binaries[source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] == ['--egress']:
            broker = root / 'target/debug/veg-broker'
            assert broker.is_file(), 'build target/debug/veg-broker before staging the drill'
            shutil.copyfile(broker, stage / 'veg-broker')
            binaries['veg-broker'] = hashlib.sha256(broker.read_bytes()).hexdigest()
            for filename in ('containment-2.sh', 'containment2.py'):
                source = root / 'xtask/itest' / filename
                shutil.copyfile(source, stage / source.name)
                binaries[source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] in (['--egress'], ['--t3-access']):
            for source in (root / 'deploy/smokescreen').iterdir():
                if source.is_file() and not source.name.startswith('.'):
                    shutil.copyfile(source, stage / source.name)
                    binaries[source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] == ['--t3-access']:
            source = root / 'xtask/itest/t3-credential-scan.py'
            shutil.copyfile(source, stage / source.name)
            binaries[source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] == ['--containment']:
            for filename in ('containment.py', 'containment-channels.py'):
                source = root / 'xtask/itest' / filename
                shutil.copyfile(source, stage / source.name)
                binaries[source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] in (['--restore'], ['--owner-plane']):
            for source, name in (
                (root / 'target/debug/veg', 'veg'),
                (root / 'target/debug/restore-authenticator', 'restore-authenticator'),
                (root / 'target/release/veg-node', 'veg-node-release'),
                *[(root / 'image/rootfs/usr/lib/systemd/system' / f'vegetableos-snapshots.{suffix}',
                   f'vegetableos-snapshots.{suffix}') for suffix in ('service', 'timer')],
            ):
                shutil.copyfile(source, stage / name)
                binaries[name] = hashlib.sha256(source.read_bytes()).hexdigest()
        if sys.argv[2:] == ['--owner-plane']:
            for name in ('veg-broker', 'veg-hub'):
                source = root / 'target/debug' / name
                shutil.copyfile(source, stage / name)
                binaries[name] = hashlib.sha256(source.read_bytes()).hexdigest()
            source = root / 'image/rootfs/usr/lib/systemd/system-generators/vegetableos-node-control'
            shutil.copyfile(source, stage / 'node-control-generator')
            binaries['node-control-generator'] = hashlib.sha256(source.read_bytes()).hexdigest()
            source = pathlib.Path((out / 'hub-http-test-path').read_text())
            assert source.is_file() and os.access(source, os.X_OK)
            shutil.copyfile(source, stage / 'hub-http-tests')
            binaries['hub-http-tests'] = hashlib.sha256(source.read_bytes()).hexdigest()
            units = root / 'image/rootfs/usr/lib/systemd/system'
            for name in ('vegetableos-ledger-export.service', 'vegetableos-hub.service', 'vegetableos-hub-prepare.service',
                         'vegetableos-node-control.socket', 'vegetableos-node-control@.service'):
                source = units / name
                shutil.copyfile(source, stage / name)
                binaries[name] = hashlib.sha256(source.read_bytes()).hexdigest()
            source = root / 'image/rootfs/usr/lib/sysusers.d/vegetableos-hub.conf'
            shutil.copyfile(source, stage / source.name)
            binaries[source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
        (stage / 'test-binaries.json').write_text(json.dumps(binaries))
    else:
        assert not sys.argv[2:]
    if operator:
        import tarfile
        recipe = root / 'recipes/opencode-operator'
        payload = root / 'target/template/operator-recipe'
        manifest = json.loads((recipe / 'manifest.json').read_text())
        assert hashlib.sha256((recipe / 'manifest.json').read_bytes()).hexdigest() == (recipe / 'manifest.sha256').read_text().strip()
        # Host-fetched upstream archive stays local, never part of image/releases.
        with tarfile.open(stage / 'operator-input.tar', 'w') as archive:
            for item in manifest['artifacts']:
                source = payload / item['name'] if item['url'] else recipe / item['name']
                assert hashlib.sha256(source.read_bytes()).hexdigest() == item['sha256']
                archive.add(source, arcname=item['name'])
            for name in ('manifest.json', 'manifest.sha256', 'bench.py', 'bench-host.py', 'test_operator.py'):
                archive.add(recipe / name, arcname=name)
    # The runtime image exceeds mke2fs -d's large-file population limit in the
    # pinned suite image. Use a normal filesystem copy inside offline Docker.
    size = sum(f.stat().st_size for f in stage.rglob('*') if f.is_file()) + 256 * 1024 * 1024
    size = (size + 4095) // 4096 * 4096
    with (out / 'template-input.raw').open('xb') as stream:
        stream.truncate(size)
    subprocess.run(['docker', 'run', '--rm', '--pull=never', '--privileged', '--network', 'none',
                    '--mount', f'type=bind,src={out},dst=/work',
                    '--env', f'OWNER={os.getuid()}:{os.getgid()}',
                    'vegetableos-itest:t14', 'bash', '-ec',
                    'mkfs.ext4 -q -F -b 4096 /work/template-input.raw; '
                    'mkdir /transport; loop=$(losetup --find --show /work/template-input.raw); '
                    "trap 'umount /transport 2>/dev/null || :; losetup -d \"$loop\"' EXIT; "
                    'mount "$loop" /transport; cp -a /work/input-stage/. /transport/; '
                    'umount /transport; losetup -d "$loop"; trap - EXIT; '
                    'chown "$OWNER" /work/template-input.raw'], check=True)
finally:
    shutil.rmtree(stage)
