#!/usr/bin/env python3
"""No network: prove verified-cache reuse and fail-closed corruption handling."""
import hashlib
import json
import pathlib
import tempfile
import unittest
from unittest.mock import patch

from build import DEFINITION, fetch, install_debs, verify_cloud_signature, verify_root_growth


class CacheTest(unittest.TestCase):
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

    def test_every_distro_tool_has_an_exact_package_hash_lock(self):
        tools = json.loads((DEFINITION / 'template.json').read_text())['tools']
        debs = {a['package']: a for a in
                json.loads((DEFINITION / 'downloads.json').read_text())['artifacts']
                if a.get('kind') == 'deb'}
        for tool in tools:
            if 'package' in tool:
                artifact = debs[tool['package']]
                self.assertEqual(artifact['version'], tool['package_version'])
                self.assertRegex(artifact['sha256'], '^[0-9a-f]{64}$')

    def test_upstream_release_tags_match_inventory_versions(self):
        tools = {t['name']: t['version'] for t in
                 json.loads((DEFINITION / 'template.json').read_text())['tools'] if 'package' not in t}
        artifacts = json.loads((DEFINITION / 'downloads.json').read_text())['artifacts']
        upstreams = {a['tool']: a for a in artifacts if 'tool' in a}
        self.assertEqual(tools.keys(), upstreams.keys())
        for name, artifact in upstreams.items():
            tag = artifact['url'].split('/releases/download/')[1].split('/')[0]
            self.assertEqual(tag.removeprefix('v'), tools[name])
            self.assertEqual(artifact['version'], tools[name])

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
