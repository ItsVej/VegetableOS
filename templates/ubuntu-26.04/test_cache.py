#!/usr/bin/env python3
"""No network: prove verified-cache reuse and fail-closed corruption handling."""
import hashlib
import re
import io
import tarfile
from urllib.parse import urlsplit

from runtimes import install
from browser_media import browser_launcher, CHROMIUM, HEADLESS, REVISION
import json
import pathlib
import tempfile
import subprocess
import unittest
from unittest.mock import patch

from build import guest_source, DEFINITION, fetch, install_debs, verify_cloud_signature, verify_root_growth, verify_hello_world, verify_hello_world_license


class CacheTest(unittest.TestCase):
    def test_guest_source_provenance_refuses_all_dirty_source_states(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            def git(*args):
                return subprocess.check_output(['git', '-C', directory, *args], text=True).strip()
            git('init', '-q')
            (root / 'crates/veg-guest').mkdir(parents=True)
            source = root / 'crates/veg-guest/lib.rs'
            source.write_text('original')
            git('add', '.')
            git('-c', 'user.name=Test', '-c', 'user.email=test@example.invalid', 'commit', '-qm', 'fixture')
            self.assertEqual(guest_source(root)['source_commit'], git('rev-parse', 'HEAD'))
            self.assertFalse(guest_source(root)['source_dirty'])
            source.write_text('changed')
            with self.assertRaisesRegex(ValueError, 'dirty veg-guest'):
                guest_source(root)
            git('add', '.')
            with self.assertRaises(ValueError):
                guest_source(root)
            git('reset', '--hard', '-q', 'HEAD')
            (source.parent / 'untracked.rs').write_text('new input')
            with self.assertRaises(ValueError):
                guest_source(root)
            (source.parent / 'untracked.rs').unlink()
            (root / 'unrelated-note').write_text('not a guest source input')
            self.assertFalse(guest_source(root)['source_dirty'])

    def test_notice_source_archives_match_installed_releases(self):
        definition = json.loads((DEFINITION / 'template.json').read_text())
        tools = {t['name']: t for t in definition['tools']}
        for artifact in json.loads((DEFINITION / 'downloads.json').read_text())['artifacts']:
            if 'notice_for' not in artifact:
                continue
            name = artifact['notice_for']
            if name == 'hello-world':
                revision = definition['hello_world']['source_url'].rsplit('/', 1)[1]
                self.assertTrue(artifact['url'].endswith('/' + revision + '.tar.gz'))
            else:
                version = tools[name]['version']
                tag = urlsplit(artifact['url']).path.rsplit('/', 1)[1].removesuffix('.tar.gz')
                self.assertIn(tag, (version, 'v' + version, 'bun-v' + version))
            self.assertRegex(artifact['sha256'], '^[0-9a-f]{64}$')

    def test_browser_launcher_filters_switches_and_preserves_arguments(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            real = root / 'chrome.real'
            real.write_text('#!/usr/bin/python3\nimport json,sys;print(json.dumps(sys.argv[1:]))\n')
            real.chmod(0o755)
            launcher = root / 'chrome'
            launcher.write_text(browser_launcher(str(real)))
            launcher.chmod(0o755)
            stripped = ['--no-sandbox', '--disable-namespace-sandbox',
                        '--disable-seccomp-filter-sandbox', '--disable-setuid-sandbox',
                        '--disable-gpu-sandbox', '--single-process', '--in-process-gpu', '--no-zygote']
            kept = ['--headless', '', 'space in argument', '--user-data-dir=a b', '--no-sandbox-extra',
                    '-no-sandbox-extra', 'no-sandbox', '--disable-features=AgentFeature']
            single = [s[1:] for s in stripped]
            padded = [' --no-sandbox', '--no-sandbox ', '\t-single-process', '--no-zygote\n', '\r\n--in-process-gpu=1']
            args = [*stripped, *(s + '=true' for s in stripped), *single, *(s + '=1' for s in single), *padded, *kept]
            output = json.loads(subprocess.check_output([str(launcher), *args]))
            self.assertEqual(output[:len(kept)], kept)
            self.assertTrue(any(a.startswith('--disable-features=AgentFeature,') for a in output))
            # Hardening switches stay switches when the caller ends switches with a bare '--'.
            output = json.loads(subprocess.check_output([str(launcher), '--headless', '--', 'page.html', '--no-pings']))
            end = output.index('--')
            self.assertEqual(output[0], '--headless')
            self.assertIn('--disable-background-networking', output[:end])
            self.assertEqual(output[end:], ['--', 'page.html', '--no-pings'])
        for binary in (CHROMIUM, HEADLESS):
            self.assertTrue(binary.startswith('/opt/vegetableos/playwright/'))
            self.assertIn(REVISION, binary)
            self.assertNotIn('*', binary)

    def test_brave_trace_rejects_failed_external_and_unparsed_connects(self):
        from brave_trace import verify_connects
        local = '42 connect(3, {sa_family=AF_UNIX, sun_path="/run/dbus/system_bus_socket"}, 110) = 0'
        verify_connects(local)
        verify_connects(local + '\n43 connect(4, {sa_family=AF_INET, sin_port=htons(80), sin_addr=inet_addr("127.0.0.1")}, 16) = 0')
        verify_connects(local + '\n43 connect(4, {sa_family=AF_INET6, sin6_addr=inet_pton(AF_INET6, "::1", &sin6_addr)}, 28) = 0')
        for trace in ('', local + '\n43 connect(4, {sa_family=AF_INET, sin_addr=inet_addr("203.0.113.1")}, 16) = -1 ENETUNREACH',
                      local + '\n43 connect(4, {sa_family=AF_INET6, sin6_addr=inet_pton(AF_INET6, "2001:db8::1", &sin6_addr)}, 28) = -1 ENETUNREACH',
                      local + '\n43 connect(4, 0x1234, 16) = -1 EFAULT'):
            with self.subTest(trace=trace), self.assertRaises(AssertionError):
                verify_connects(trace)

    def test_brave_signed_index_binds_package_bytes_and_signer(self):
        from brave import verify
        with tempfile.TemporaryDirectory() as directory:
            cache = pathlib.Path(directory)
            package = dict(name='brave.deb', browser='brave', version='1.2.3',
                           url='https://brave-browser-apt-release.s3.brave.com/pool/brave.deb')
            (cache / package['name']).write_bytes(b'package')
            package['sha256'] = hashlib.sha256(b'package').hexdigest()
            index = ('Package: brave-browser\nVersion: 1.2.3\nArchitecture: amd64\n'
                     'Filename: pool/brave.deb\nSize: 7\nSHA256: ' + package['sha256'] + '\n')
            (cache / 'brave-Packages').write_text(index)
            release = ('\nSHA256:\n ' + hashlib.sha256(index.encode()).hexdigest() + ' ' +
                       str(len(index)) + ' main/binary-amd64/Packages\nSHA512:\n')
            (cache / 'brave-InRelease').write_text(release)
            (cache / 'brave-browser-archive-keyring.gpg').write_bytes(b'key')
            lock = dict(brave_signer='A' * 40, artifacts=[package])
            for name in ('brave-Packages', 'brave-InRelease', 'brave-browser-archive-keyring.gpg'):
                lock['artifacts'].append(dict(name=name, sha256=hashlib.sha256((cache / name).read_bytes()).hexdigest()))
            signed = subprocess.CompletedProcess([], 0, '[GNUPG:] VALIDSIG ' + 'A' * 40 + ' 2026-10-30', '')
            with patch('brave.subprocess.run', return_value=signed):
                self.assertEqual(verify(cache, lock), package)
                lock['brave_signer'] = 'B' * 40
                with self.assertRaisesRegex(ValueError, 'missing VALIDSIG'):
                    verify(cache, lock)
                lock['brave_signer'] = 'A' * 40
                # Even a reviewed package hash cannot override the signed index.
                (cache / package['name']).write_bytes(b'changed')
                package['sha256'] = hashlib.sha256(b'changed').hexdigest()
                with self.assertRaises(AssertionError):
                    verify(cache, lock)
                (cache / 'brave-Packages').write_text(index + 'changed')
                lock['artifacts'][1]['sha256'] = hashlib.sha256((index + 'changed').encode()).hexdigest()
                with self.assertRaises(AssertionError):
                    verify(cache, lock)

    def test_replaced_upstream_index_comes_from_the_checkout(self):
        artifacts = json.loads((DEFINITION / 'downloads.json').read_text())['artifacts']
        # Brave replaces these at the same URL; only the deb has its version in its name.
        moving = [a for a in artifacts if 'brave-browser-apt-release' in a['url']
                  and not a['name'].endswith('.deb')]
        self.assertEqual([a['name'] for a in moving],
                         ['brave-browser-archive-keyring.gpg', 'brave-InRelease', 'brave-Packages'])
        with tempfile.TemporaryDirectory() as directory, \
                patch('build.subprocess.run', side_effect=AssertionError('network')):
            cache = pathlib.Path(directory)
            for artifact in moving:
                (cache / artifact['name']).write_bytes(b'index of the previous release')
                fetch(cache, artifact)
                self.assertEqual(hashlib.sha256((cache / artifact['name']).read_bytes()).hexdigest(),
                                 artifact['sha256'])
                with self.assertRaisesRegex(ValueError, 'checksum mismatch in checkout'):
                    fetch(cache, {**artifact, 'sha256': '0' * 64})
                with self.assertRaisesRegex(ValueError, 'unsafe download lock'):
                    fetch(cache, {**artifact, 'file': '../' + artifact['name']})
            package, = (a for a in artifacts if a.get('browser') == 'brave')
            index = (cache / 'brave-Packages').read_text()
            entry, = (s for s in index.split('\n\n') if s.startswith('Package: brave-browser\n')
                      and f"\nVersion: {package['version']}\n" in s)
            self.assertIn('SHA256: ' + package['sha256'], entry)
            self.assertIn(hashlib.sha256(index.encode()).hexdigest(), (cache / 'brave-InRelease').read_text())

    def test_brave_package_payload_and_policy_lock(self):
        from brave import payload
        with tempfile.TemporaryDirectory() as directory:
            source = pathlib.Path(directory) / 'test.deb'
            data = io.BytesIO()
            with tarfile.open(fileobj=data, mode='w:xz') as archive:
                member = tarfile.TarInfo('./opt/brave.com/brave/brave')
                member.size = 4
                archive.addfile(member, io.BytesIO(b'ELF!'))
            content = data.getvalue()
            header = f"{'data.tar.xz/':<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{len(content):<10}`\n".encode()
            source.write_bytes(b'!<arch>\n' + header + content + b'\n' * (len(content) % 2))
            with payload(source) as archive:
                self.assertEqual(archive.extractfile('./opt/brave.com/brave/brave').read(), b'ELF!')
        lock = json.loads((DEFINITION / 'downloads.json').read_text())
        self.assertRegex(lock['brave_signer'], '^[0-9A-F]{40}$')
        self.assertEqual([a['browser'] for a in lock['artifacts'] if 'browser' in a],
                         ['playwright', 'playwright-core', 'brave'])
        policy = json.loads((DEFINITION / 'brave-policy.json').read_text())
        self.assertFalse(policy['ComponentUpdatesEnabled'])
        self.assertFalse(policy['BraveP3AEnabled'])

    def test_brave_version_matches_stable_binary_output(self):
        tool = next(t for t in json.loads((DEFINITION / 'template.json').read_text())['tools']
                    if t['name'] == 'brave')
        # Brave combines Chromium's major and Brave's release. Stable's label is blank.
        self.assertRegex('Brave Browser 158.1.100.58 \n', tool['pattern'])
        self.assertIsNone(re.search(tool['pattern'], 'Brave Browser 158.1.100.59 \n'))

    def test_ocrmypdf_version_matches_snapshot_repack_output(self):
        tool = next(t for t in json.loads((DEFINITION / 'template.json').read_text())['tools']
                    if t['name'] == 'ocrmypdf')
        # Captured from the real NIC-less guest, package 16.13.0+dfsg1-1.
        self.assertRegex('16.13.0+dfsg1\n', tool['pattern'])
        self.assertIsNone(re.search(tool['pattern'], '16.13.0\n'))

    def test_hello_world_license_matches_verified_source(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            (root / 'assets').mkdir()
            license_path = root / 'assets/hello-world.LICENSE'
            license_path.write_bytes((DEFINITION / 'assets/hello-world.LICENSE').read_bytes())
            source = root / 'source.tar.gz'
            with tarfile.open(source, 'w:gz') as archive:
                member = tarfile.TarInfo('hello-world-revision/LICENSE')
                member.size = license_path.stat().st_size
                archive.addfile(member, io.BytesIO(license_path.read_bytes()))
            artifact = dict(name=source.name, sha256=hashlib.sha256(source.read_bytes()).hexdigest())
            verify_hello_world_license(root, artifact, root)
            license_path.write_bytes(b'wrong licence')
            with self.assertRaisesRegex(AssertionError, 'hello-world licence differs'):
                verify_hello_world_license(root, artifact, root)
            artifact['sha256'] = '0' * 64
            with self.assertRaisesRegex(AssertionError, 'source checksum'):
                verify_hello_world_license(root, artifact, root)

    def test_oci_import_requires_the_local_image_tag(self):
        definition = json.loads((DEFINITION / 'template.json').read_text())
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            (root / 'assets').mkdir()
            target = root / definition['hello_world']['file']
            with tarfile.open(DEFINITION / definition['hello_world']['file']) as source, tarfile.open(target, 'w') as output:
                for member in source:
                    if not member.isfile():
                        continue
                    data = source.extractfile(member).read()
                    if member.name == 'index.json':
                        index = json.loads(data)
                        del index['manifests'][0]['annotations']['io.containerd.image.name']
                        data = json.dumps(index).encode()
                    member.size = len(data)
                    output.addfile(member, io.BytesIO(data))
            # Isolate the semantic check: a hash-valid tar still needs the OCI tag.
            definition['hello_world']['sha256'] = hashlib.sha256(target.read_bytes()).hexdigest()
            with self.assertRaises(AssertionError):
                verify_hello_world(definition, root)

    def test_hello_world_checksum_and_digest_chain(self):
        definition = json.loads((DEFINITION / 'template.json').read_text())
        verify_hello_world(definition, DEFINITION)
        definition['hello_world']['sha256'] = '0' * 64
        with self.assertRaisesRegex(AssertionError, 'tar checksum'):
            verify_hello_world(definition, DEFINITION)
        definition = json.loads((DEFINITION / 'template.json').read_text())
        definition['hello_world']['image_id'] = 'sha256:' + '0' * 64
        with self.assertRaises(AssertionError):
            verify_hello_world(definition, DEFINITION)

    def test_runtime_fake_archive_and_environment(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory) / 'root'
            cache = pathlib.Path(directory) / 'cache'
            for path in ('usr/local/bin', 'opt', 'etc/profile.d', 'etc/fish/conf.d'):
                (root / path).mkdir(parents=True)
            cache.mkdir()
            with tarfile.open(cache / 'uv.tar.gz', 'w:gz') as archive:
                for name in ('uv', 'uvx'):
                    data = ('fake-' + name).encode()
                    member = tarfile.TarInfo('release/' + name)
                    member.size = len(data)
                    archive.addfile(member, io.BytesIO(data))
            with tarfile.open(cache / 'rust.tar.gz', 'w:gz') as archive:
                member = tarfile.TarInfo('rust-test/install.sh')
                member.size = 4
                archive.addfile(member, io.BytesIO(b'fake'))
            (cache / 'channel-rust-1.2.3.toml').write_text('fake channel manifest')
            lib = root / 'home/ubuntu/.rustup/toolchains/1.2.3-x86_64-unknown-linux-gnu/lib/rustlib'
            def chroot(command, **_):
                if command[2] == 'bash':
                    lib.mkdir(parents=True)
                    (lib / 'components').write_text('rustc\nclippy-preview\nrust-std-x86_64-unknown-linux-gnu\n')
                    for name in (lib / 'components').read_text().splitlines():
                        (lib / ('manifest-' + name)).write_text(name)
            with patch('runtimes.subprocess.run', side_effect=chroot) as run:
                install(root, cache, [dict(name='uv.tar.gz', runtime='uv', version='1.2.3'),
                                      dict(name='rust.tar.gz', runtime='rust', version='1.2.3')])
            self.assertEqual((lib / 'components').read_text().splitlines(), [
                'rustc-x86_64-unknown-linux-gnu', 'clippy-preview-x86_64-unknown-linux-gnu',
                'rust-std-x86_64-unknown-linux-gnu'])
            self.assertEqual((lib / 'manifest-clippy-preview-x86_64-unknown-linux-gnu').read_text(), 'clippy-preview')
            self.assertEqual((lib / 'multirust-channel-manifest.toml').read_text(), 'fake channel manifest')
            self.assertIn('pkg = "rustfmt-preview"', (lib / 'multirust-config.toml').read_text())
            self.assertFalse((lib / 'manifest-rustc').exists())
            self.assertEqual((root / 'usr/local/bin/uvx').read_bytes(), b'fake-uvx')
            self.assertEqual((root / 'usr/local/bin/uv').stat().st_mode & 0o777, 0o755)
            home = root / 'home/ubuntu'
            self.assertTrue((home / '.cargo/bin').is_dir())
            self.assertEqual((home / '.npmrc').read_text(), 'update-notifier=false\n')
            self.assertEqual((home / '.config/pnpm/config.yaml').read_text(),
                             'packageImportMethod: clone\npmOnFail: ignore\nupdateNotifier: false\n')
            env = (root / 'etc/environment').read_text()
            self.assertEqual(env, (root / 'etc/environment.d/60-vegetableos-runtimes.conf').read_text())
            for key in ('DOTNET_CLI_TELEMETRY_OPTOUT=1', 'DOTNET_NOLOGO=1', 'DO_NOT_TRACK=1',
                        'no_proxy=127.0.0.1,localhost,10.231.0.1',
                        'NO_PROXY=127.0.0.1,localhost,10.231.0.1',
                        'MISE_OFFLINE=0', 'MISE_DISABLE_UPDATE_WARNING=1',
                        'PNPM_CONFIG_MANAGE_PACKAGE_MANAGER_VERSIONS=false', 'VOLTA_HOME=/home/ubuntu/.volta'):
                self.assertIn(key + '\n', env)
            self.assertNotIn('$HOME', env)
            fish = (root / 'etc/fish/conf.d/vegetableos-runtimes.fish').read_text()
            self.assertIn('fish_add_path -g -p ', fish)
            self.assertIn('export DO_NOT_TRACK="1"', (root / 'etc/profile.d/vegetableos-runtimes.sh').read_text())
            self.assertEqual(run.call_args_list[-2].args[0][-2:],
                             ['/home/ubuntu/.volta/bin/node', '--version'])

    def test_root_growth_preserves_all_other_partition_fields(self):
        before = dict(partitiontable=dict(label='gpt', id='disk-uuid', device='root.raw',
                      unit='sectors', firstlba=34, lastlba=999, sectorsize=512, partitions=[
                          dict(node='root.raw1', name='cloudimg-rootfs', start=100, size=900,
                               type='linux', uuid='root-uuid'),
                          dict(node='root.raw15', name='esp', start=34, size=66,
                               type='efi', uuid='efi-uuid')]))
        after = json.loads(json.dumps(before))
        after['partitiontable']['lastlba'] = 1999
        after['partitiontable']['partitions'][0]['size'] = 1900
        verify_root_growth(before, after)
        # A changed disk/firmware/root identity, moved start or root that is no
        # longer last must fail even when the expected root size grew.
        for field, value in [('id', 'changed'), ('firstlba', 35)]:
            invalid = json.loads(json.dumps(after))
            invalid['partitiontable'][field] = value
            with self.subTest(field=field), self.assertRaises(AssertionError):
                verify_root_growth(before, invalid)
        for partition, field, value in [(0, 'start', 101), (0, 'uuid', 'changed'),
                                        (0, 'type', 'changed'), (1, 'size', 67),
                                        (1, 'uuid', 'changed'), (1, 'start', 2000)]:
            invalid = json.loads(json.dumps(after))
            invalid['partitiontable']['partitions'][partition][field] = value
            with self.subTest(partition=partition, field=field), self.assertRaises(AssertionError):
                verify_root_growth(before, invalid)

    def test_cloud_signature_requires_pinned_validsig(self):
        signer = json.loads((DEFINITION / 'downloads.json').read_text())['cloud_signer']
        verify_cloud_signature(f'[GNUPG:] VALIDSIG {signer} 2026-10-16 0 0 4 0 1 10 00', signer)
        for status in ('', f'[GNUPG:] GOODSIG {signer} Ubuntu',
                       '[GNUPG:] VALIDSIG ' + '0' * 40 + ' 2026-10-16',
                       f'not-a-status VALIDSIG {signer} 2026-10-16'):
            with self.subTest(status=status), self.assertRaisesRegex(ValueError, 'missing VALIDSIG'):
                verify_cloud_signature(status, signer)

    def test_every_distro_tool_has_a_locked_deb_or_base_image(self):
        tools = json.loads((DEFINITION / 'template.json').read_text())['tools']
        debs = {a['package']: a for a in
                json.loads((DEFINITION / 'downloads.json').read_text())['artifacts']
                if a.get('kind') == 'deb'}
        # btrfs-progs is already in the signed, hash-locked Ubuntu cloud disk.
        base = next(a for a in json.loads((DEFINITION / 'downloads.json').read_text())['artifacts']
                    if a['name'] == 'ubuntu.img')
        for package, version in base.get('packages', {}).items():
            self.assertNotIn(package, debs)
            debs[package] = dict(version=version, sha256=base['sha256'])
        for tool in tools:
            if 'package' in tool:
                artifact = debs[tool['package']]
                self.assertEqual(artifact['version'], tool['package_version'])
                self.assertRegex(artifact['sha256'], '^[0-9a-f]{64}$')

    def test_upstream_release_tags_match_inventory_versions(self):
        tools = {t['name']: t['version'] for t in
                 json.loads((DEFINITION / 'template.json').read_text())['tools'] if 'package' not in t}
        # First-party source build, not an upstream artifact download.
        import tomllib
        guest = tomllib.loads((DEFINITION.parents[1] / 'crates/veg-guest/Cargo.toml').read_text())
        self.assertEqual(tools.pop('veg-guest'), guest['package']['version'])
        artifacts = json.loads((DEFINITION / 'downloads.json').read_text())['artifacts']
        artifacts += [{**a, 'codex': '0.171.0'} for a in json.loads((DEFINITION.parents[1] / 'recipes/codex/manifest.json').read_text())['artifacts'] if a['url']]
        upstreams = {}
        for artifact in artifacts:
            provided = artifact.get('provides', {})
            if 'codex' in artifact:
                upstreams['codex'] = artifact
            if 'tool' in artifact:
                provided = {artifact['tool']: artifact['version']}
            for name, version in provided.items():
                self.assertNotIn(name, upstreams)
                self.assertEqual(tools[name], version)
                url = urlsplit(artifact['url'])
                parts = url.path.split('/')
                if artifact.get('browser') in ('chromium', 'chromium-headless-shell'):
                    self.assertEqual(url.hostname, 'cdn.playwright.dev')
                    self.assertIn('/' + version + '/', url.path)
                    self.assertEqual(artifact['revision'], REVISION)
                elif 'download' in parts:
                    tag = parts[parts.index('download') + 1]
                    self.assertIn(tag, (artifact['version'], 'v' + artifact['version'],
                                        'bun-v' + artifact['version']))
                elif url.hostname == 'nodejs.org':
                    self.assertEqual(parts[2], 'v' + artifact['version'])
                elif url.hostname == 'dl.k8s.io':
                    self.assertEqual(url.path, f"/release/v{artifact['version']}/bin/linux/amd64/kubectl")
                else:
                    self.assertIn(artifact['version'], parts[-1])
                self.assertRegex(artifact['sha256'], '^[0-9a-f]{64}$')
                upstreams[name] = artifact
        self.assertEqual(tools.keys(), upstreams.keys())

    def test_unlocked_deb_prevents_install_from_cache_or_staging(self):
        for location in ('cache', 'root/opt/template-debs'):
            with self.subTest(location=location), tempfile.TemporaryDirectory() as directory:
                base = pathlib.Path(directory)
                unexpected = base / location / 'unlocked.deb'
                unexpected.parent.mkdir(parents=True)
                unexpected.write_bytes(b'unlocked')
                lock = {'artifacts': [dict(name='locked.deb', kind='deb', sha256='0' * 64)]}
                with patch('subprocess.run') as run:
                    with self.assertRaisesRegex(ValueError, 'unlocked debs'):
                        install_debs(base / 'cache', base / 'root', lock)
                    run.assert_not_called()

    def test_installs_explicit_locked_debs_without_keyring(self):
        with tempfile.TemporaryDirectory() as directory:
            base = pathlib.Path(directory)
            cache, root = base / 'cache', base / 'root'
            cache.mkdir()
            (cache / 'locked.deb').write_bytes(b'locked')
            (cache / 'keyring.deb').write_bytes(b'build-only')
            lock = {'artifacts': [dict(name='locked.deb', kind='deb',
                                      sha256=hashlib.sha256(b'locked').hexdigest()),
                                  dict(name='keyring.deb', kind='keyring')]}
            with patch('subprocess.run') as run:
                install_debs(cache, root, lock)
                run.assert_called_once_with(
                    ['chroot', str(root), '/usr/bin/env', 'DEBIAN_FRONTEND=noninteractive',
                     'dpkg', '--install', '/opt/template-debs/locked.deb'], check=True)
            self.assertEqual([p.name for p in (root / 'opt/template-debs').iterdir()], ['locked.deb'])

    def test_configures_locked_predependency_before_consumers(self):
        with tempfile.TemporaryDirectory() as directory:
            base = pathlib.Path(directory)
            cache, root = base / 'cache', base / 'root'
            cache.mkdir()
            artifacts = []
            for name, preinstall in [('consumer.deb', False), ('library.deb', True)]:
                (cache / name).write_bytes(name.encode())
                artifacts.append(dict(name=name, kind='deb', preinstall=preinstall,
                                      sha256=hashlib.sha256(name.encode()).hexdigest()))
            with patch('subprocess.run') as run:
                install_debs(cache, root, {'artifacts': artifacts})
            self.assertEqual([c.args[0][-1] for c in run.call_args_list],
                             ['/opt/template-debs/library.deb', '/opt/template-debs/consumer.deb'])

    def test_defers_libreoffice_until_common_is_configured(self):
        with tempfile.TemporaryDirectory() as directory:
            base = pathlib.Path(directory)
            cache, root = base / 'cache', base / 'root'
            cache.mkdir()
            artifacts = []
            for name, flags in [('frontend.deb', {'deferred': True}),
                                ('systemd-library.deb', {'preinstall': True}),
                                ('common.deb', {})]:
                (cache / name).write_bytes(name.encode())
                artifacts.append(dict(name=name, kind='deb', **flags,
                                      sha256=hashlib.sha256(name.encode()).hexdigest()))
            with patch('subprocess.run') as run:
                install_debs(cache, root, {'artifacts': artifacts})
            self.assertEqual([c.args[0][-1] for c in run.call_args_list],
                             ['/opt/template-debs/systemd-library.deb',
                              '/opt/template-debs/common.deb', '/opt/template-debs/frontend.deb'])

    def test_rejects_unsafe_download_lock(self):
        for name, url in [('..', 'https://example.org/v1'),
                          ('test.bin', 'https://credential@example.org/v1'),
                          ('test.bin', 'http://example.org/v1')]:
            with self.assertRaisesRegex(ValueError, 'unsafe download lock'):
                fetch(pathlib.Path('/nonexistent'), dict(name=name, url=url, sha256='0' * 64))

    def test_verifies_cache_and_rejects_corruption_without_downloading(self):
        with tempfile.TemporaryDirectory() as directory:
            cache = pathlib.Path(directory)
            target = cache / 'test.bin'
            target.write_bytes(b'locked release')
            artifact = dict(name='test.bin', url='https://example.org/v1/test.bin',
                            sha256=hashlib.sha256(target.read_bytes()).hexdigest())
            with patch('subprocess.run', side_effect=AssertionError('network called')):
                fetch(cache, artifact)
                target.write_bytes(b'corrupt')
                with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
                    fetch(cache, artifact)

    def test_rejects_download_checksum_mismatch(self):
        with tempfile.TemporaryDirectory() as directory:
            cache = pathlib.Path(directory)
            artifact = dict(name='test.bin', url='https://example.org/v1/test.bin', sha256='0' * 64)
            def download(command, **_):
                pathlib.Path(command[command.index('--output') + 1]).write_bytes(b'bad release')
            with patch('subprocess.run', side_effect=download):
                with self.assertRaisesRegex(ValueError, 'checksum mismatch downloading'):
                    fetch(cache, artifact)
            self.assertEqual(list(cache.iterdir()), [])


if __name__ == '__main__':
    unittest.main()
