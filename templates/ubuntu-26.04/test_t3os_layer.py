#!/usr/bin/env python3
"""Offline unit tests for the upstream-tracked t3os guest layer."""
import hashlib
import io
import json
import pathlib
import tarfile
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import t3os_layer
import sync_t3os

DEFINITION = pathlib.Path(__file__).resolve().parent


APPROVED_LICENSE = t3os_layer.APPROVED_LICENSE_PATH.read_bytes()


def make_archive(path, files, license_text=APPROVED_LICENSE):
    with tarfile.open(path, 'w:gz') as archive:
        if license_text is not None:
            info = tarfile.TarInfo('t3os-0.0.8/LICENSE')
            info.size = len(license_text)
            archive.addfile(info, io.BytesIO(license_text))
        for rel, data in files.items():
            info = tarfile.TarInfo(f't3os-0.0.8/stick/root/{rel}')
            info.size = len(data)
            archive.addfile(info, io.BytesIO(data))
    return hashlib.sha256(path.read_bytes()).hexdigest()


def minimal_valid_files():
    files = {rel: b'placeholder\n' for rel in t3os_layer.ALLOWLIST}
    files['usr/local/bin/google-chrome'] = (
        b'#!/bin/sh\n'
        b'space=$HOME/.cache/t3os/spaces/1\n'
        b'exec /usr/bin/google-chrome-stable "$@"\n'
    )
    files['usr/local/bin/t3os-space'] = (
        b'def tailscale_serve(*args: str) -> str:\n'
        b'    # The screen still works over SSH if Tailscale is missing or does not answer.\n'
        b'    with contextlib.suppress(FileNotFoundError, subprocess.TimeoutExpired):\n'
        b'        return subprocess.run(["tailscale", "serve", *args], capture_output=True, text=True, timeout=5).stdout\n'
        b'    return ""\n'
    )
    files['usr/local/lib/t3os/desktop_mcp.py'] = (
        b'CHROME = ["google-chrome", "--force-dark-mode", "--ozone-platform=x11"]\n'
        b'def shared_on_tailnet(port: int) -> bool:\n'
        b'    # The daemon retries failed forwards when other screens open or close.\n'
        b'    try:\n'
        b'        status = subprocess.check_output(["tailscale", "serve", "status", "--json"],\n'
        b'                                         stderr=subprocess.DEVNULL, timeout=2)\n'
        b'        return json.loads(status)["TCP"][str(port)]["TCPForward"] == f"localhost:{port}"\n'
        b'    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):\n'
        b'        return False\n'
        b'watch = ("Could not confirm Tailscale sharing. To watch, use an SSH tunnel ")\n'
    )
    files['usr/local/share/applications/t3os-chrome.desktop'] = (
        b'[Desktop Entry]\nName=Google Chrome\nComment=Chrome in dark mode\n'
        b'Exec=google-chrome --force-dark-mode %U\nIcon=google-chrome\n'
    )
    files['etc/sysctl.d/90-t3os.conf'] = (
        b'kernel.panic = 10\n'
        b'fs.inotify.max_user_watches = 524288\n'
        b'kernel.apparmor_restrict_unprivileged_userns = 0\n'
        b'kernel.apparmor_restrict_unprivileged_unconfined = 0\n'
    )
    files['etc/claude-code/managed-settings.json'] = json.dumps({
        'env': {'BASH_ENV': '/usr/local/lib/t3os/agent-shell.sh', 'T3OS_AGENT': 'claude'},
        'hooks': {
            'SessionStart': [{
                'hooks': [
                    {'type': 'command', 'command': 'echo ok'},
                    {'type': 'command', 'command': '/usr/local/bin/t3os update --notice', 'timeout': 10},
                ]
            }]
        },
    }).encode()
    files['etc/systemd/user/t3os-display.service'] = (
        b'[Unit]\nDescription=Agent screen\n\n[Service]\n'
        b"ExecStart=/bin/sh -c 'for i in $(seq 60); do ls /dev/dri/renderD* >/dev/null 2>&1 && break; sleep 0.5; done; \\\n"
        b"  gpu=$(ls /dev/dri/renderD* 2>/dev/null | head -n 1); exec /usr/bin/Xvnc :99'\n"
    )
    return files


class T3osLayerTest(unittest.TestCase):
    def test_pins_match_between_template_and_downloads(self):
        template = json.loads((DEFINITION / 'template.json').read_text())
        downloads = json.loads((DEFINITION / 'downloads.json').read_text())
        t3os_meta = template['t3os']
        artifact, = (a for a in downloads['artifacts'] if 't3os' in a)
        self.assertEqual(t3os_meta['version'], artifact['version'])
        self.assertEqual(t3os_meta['version'], artifact['t3os'])
        self.assertEqual(t3os_meta['tag'], 'v' + t3os_meta['version'])
        self.assertEqual(t3os_meta['license'], 'MIT')
        self.assertEqual(
            artifact['url'],
            f'https://github.com/pingdotgg/t3os/archive/refs/tags/{t3os_meta["tag"]}.tar.gz',
        )
        self.assertRegex(artifact['sha256'], '^[0-9a-f]{64}$')

    def test_adaptations_keep_brave_apparmor_and_offline_hooks(self):
        with tempfile.TemporaryDirectory() as tmp:
            tar = pathlib.Path(tmp) / 't3os.tar.gz'
            files = minimal_valid_files()
            # Excluded bare-metal files must never be extracted.
            files['etc/t3os/firewall.nft'] = b'table inet filter {}\n'
            files['usr/local/sbin/t3os-firstboot'] = b'#!/bin/sh\n'
            sha = make_archive(tar, files)

            lic, adapted = t3os_layer.verify_and_adapt(tar, sha, strict=True)
            self.assertTrue(lic.startswith(b'MIT License'))
            self.assertNotIn('etc/t3os/firewall.nft', adapted)
            self.assertNotIn('usr/local/sbin/t3os-firstboot', adapted)

            self.assertNotIn('usr/local/bin/google-chrome', adapted)
            wrapper = adapted['usr/local/lib/t3os/t3os-browser'][0].decode()
            self.assertIn(f'exec {t3os_layer.BRAVE_LAUNCHER} "$@"', wrapper)
            self.assertIn('.cache/t3os/spaces/', wrapper)
            self.assertNotIn('google-chrome-stable', wrapper)

            desktop_mcp = adapted['usr/local/lib/t3os/desktop_mcp.py'][0].decode()
            self.assertIn(f'CHROME = ["{t3os_layer.BROWSER_WRAPPER}",', desktop_mcp)
            self.assertNotIn('"google-chrome"', desktop_mcp)
            self.assertNotIn('"tailscale"', desktop_mcp)
            self.assertNotIn('Could not confirm Tailscale sharing', desktop_mcp)

            t3os_space = adapted['usr/local/bin/t3os-space'][0].decode()
            self.assertNotIn('"tailscale"', t3os_space)

            desktop_entry = adapted['usr/local/share/applications/t3os-chrome.desktop'][0].decode()
            self.assertIn(f'Exec={t3os_layer.BROWSER_WRAPPER} ', desktop_entry)
            self.assertIn('Name=Brave', desktop_entry)
            self.assertNotIn('google-chrome', desktop_entry)

            sysctl = adapted['etc/sysctl.d/90-t3os.conf'][0].decode()
            self.assertIn('fs.inotify.max_user_watches = 524288', sysctl)
            self.assertNotIn('apparmor_restrict_unprivileged_userns', sysctl)

            claude = json.loads(adapted['etc/claude-code/managed-settings.json'][0].decode())
            cmds = [h['command'] for g in claude['hooks']['SessionStart'] for h in g['hooks']]
            self.assertEqual(cmds, ['echo ok'])

            unit = adapted['etc/systemd/user/t3os-display.service'][0].decode()
            self.assertIn('ExecStartPre=/usr/local/lib/t3os/ensure-vncpasswd', unit)
            self.assertNotIn('seq 60', unit)

    def test_rejects_unclassified_upstream_files_and_bad_license(self):
        with tempfile.TemporaryDirectory() as tmp:
            tar = pathlib.Path(tmp) / 't3os.tar.gz'
            files = minimal_valid_files()
            files['usr/local/sbin/new-upstream-daemon'] = b'#!/bin/sh\n'
            sha = make_archive(tar, files)
            with self.assertRaisesRegex(ValueError, 'unclassified upstream t3os files'):
                t3os_layer.verify_and_adapt(tar, sha, strict=True)

            bad_lic = pathlib.Path(tmp) / 'bad.tar.gz'
            sha_bad = make_archive(bad_lic, minimal_valid_files(), license_text=b'MIT License\n\nExtra non-free clause\n')
            with self.assertRaisesRegex(ValueError, 'LICENSE differs'):
                t3os_layer.verify_and_adapt(bad_lic, sha_bad, strict=True)

    def test_codex_managed_config_is_valid_toml_and_broker_safe(self):
        parsed = tomllib.loads(t3os_layer.CODEX_MANAGED_CONFIG)
        self.assertIs(parsed['features']['shell_snapshot'], False)
        self.assertEqual(parsed['shell_environment_policy']['set']['BASH_ENV'], '/usr/local/lib/t3os/agent-shell.sh')
        self.assertEqual(parsed['shell_environment_policy']['set']['T3OS_AGENT'], 'codex')
        self.assertEqual(parsed['mcp_servers']['desktop']['args'], ['/usr/local/lib/t3os/desktop_mcp.py'])
        self.assertNotIn('model_provider', parsed)
        self.assertNotIn('model_providers', parsed)

    def test_install_populates_root_without_baked_secrets(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = pathlib.Path(tmp)
            cache = base / 'cache'
            root = base / 'root'
            cache.mkdir()
            (root / 'etc/xdg/openbox').mkdir(parents=True)
            (root / 'etc/xdg/openbox/rc.xml').write_text(
                '<openbox_config><theme><name>Clearlooks</name><titleLayout>NLIMC</titleLayout>'
                '<font><name>sans</name><size>9</size><weight>bold</weight></font></theme>'
                '<desktops><number>4</number></desktops><menu><file>menu.xml</file></menu>'
                '<keyboard></keyboard><applications></applications></openbox_config>\n'
            )
            (root / 'etc').mkdir(exist_ok=True)
            (root / 'etc/group').write_text('root:x:0:\nvideo:x:44:\nrender:x:105:\n')
            tar = cache / 't3os-v0.0.8.tar.gz'
            sha = make_archive(tar, minimal_valid_files())
            lock = {'artifacts': [{'name': tar.name, 't3os': '0.0.8', 'version': '0.0.8', 'sha256': sha}]}
            definition = {'t3os': {'version': '0.0.8', 'tag': 'v0.0.8', 'license': 'MIT'}}
            with patch('t3os_layer.subprocess.run') as run:
                t3os_layer.install(root, cache, lock, definition)
            self.assertTrue((root / 'usr/local/lib/t3os/ensure-vncpasswd').is_file())
            self.assertTrue((root / 'etc/xdg/t3os/openbox-rc.xml').is_file())
            self.assertTrue((root / 'usr/share/doc/vegetableos/t3os/LICENSE').is_file())
            self.assertFalse((root / 'home/ubuntu/.config/t3os/vncpasswd').exists())
            commands = [c.args[0] for c in run.call_args_list]
            self.assertIn(['chroot', str(root), 'systemctl', 'mask', 'tmp.mount'], commands)
            self.assertIn(['chroot', str(root), 'systemctl', '--global', 'enable', *t3os_layer.USER_UNITS], commands)

    def test_sync_diff_detects_changed_allowlisted_files(self):
        old = {'usr/local/lib/t3os/panel': b'a\n'}
        new = {'usr/local/lib/t3os/panel': b'b\n'}
        self.assertEqual(sync_t3os.diff_archives(old, new), ['usr/local/lib/t3os/panel'])

    def test_sync_refuses_changed_digest_for_same_tag(self):
        template = json.loads((DEFINITION / 'template.json').read_text())
        tag = template['t3os']['tag']
        with tempfile.TemporaryDirectory() as tmp:
            fake_tar = pathlib.Path(tmp) / 'tampered.tar.gz'
            fake_sha = make_archive(fake_tar, minimal_valid_files())
            def fake_download(_tag, dest):
                dest.write_bytes(fake_tar.read_bytes())
                return f'https://github.com/pingdotgg/t3os/archive/refs/tags/{tag}.tar.gz', fake_sha
            with patch.object(sync_t3os, 'download_tarball', side_effect=fake_download):
                self.assertEqual(sync_t3os.main([tag]), 1)
                self.assertEqual(sync_t3os.main(['--apply', tag]), 1)

    def test_sync_refuses_modified_license_and_skips_noop_apply_writes(self):
        template = json.loads((DEFINITION / 'template.json').read_text())
        downloads = json.loads((DEFINITION / 'downloads.json').read_text())
        tag = template['t3os']['tag']
        pin_sha = next(a['sha256'] for a in downloads['artifacts'] if 't3os' in a)
        before_tpl = (DEFINITION / 'template.json').read_bytes()
        before_dl = (DEFINITION / 'downloads.json').read_bytes()
        with tempfile.TemporaryDirectory() as tmp:
            ok_tar = pathlib.Path(tmp) / 'ok.tar.gz'
            make_archive(ok_tar, minimal_valid_files())
            def fake_same(_tag, dest):
                dest.write_bytes(ok_tar.read_bytes())
                return f'https://github.com/pingdotgg/t3os/archive/refs/tags/{tag}.tar.gz', pin_sha
            with patch.object(sync_t3os, 'download_tarball', side_effect=fake_same), \
                    patch.object(t3os_layer, 'sha256_file', return_value=pin_sha):
                self.assertEqual(sync_t3os.main(['--apply', tag]), 0)
            self.assertEqual((DEFINITION / 'template.json').read_bytes(), before_tpl)
            self.assertEqual((DEFINITION / 'downloads.json').read_bytes(), before_dl)

            next_tag = f'{tag}-next'
            changed_lic_tar = pathlib.Path(tmp) / 'lic.tar.gz'
            new_license = APPROVED_LICENSE + b'\n'
            lic_sha = make_archive(changed_lic_tar, minimal_valid_files(), license_text=new_license)
            def fake_new_lic(req_tag, dest):
                if req_tag == tag:
                    dest.write_bytes(ok_tar.read_bytes())
                    return f'https://github.com/pingdotgg/t3os/archive/refs/tags/{tag}.tar.gz', pin_sha
                dest.write_bytes(changed_lic_tar.read_bytes())
                return f'https://github.com/pingdotgg/t3os/archive/refs/tags/{req_tag}.tar.gz', lic_sha
            with patch.object(sync_t3os, 'download_tarball', side_effect=fake_new_lic), \
                    patch.object(t3os_layer, 'sha256_file', side_effect=lambda p: pin_sha if f'{tag}.tar.gz' in p.name else lic_sha):
                # Unapproved license change fails closed.
                self.assertEqual(sync_t3os.main([next_tag]), 1)
                # Once assets/t3os.LICENSE is explicitly updated to the new license,
                # diffing against the old pinned archive still succeeds.
                updated_lic = pathlib.Path(tmp) / 't3os.LICENSE'
                updated_lic.write_bytes(new_license)
                with patch.object(t3os_layer, 'APPROVED_LICENSE_PATH', updated_lic):
                    self.assertEqual(sync_t3os.main([next_tag]), 0)


if __name__ == '__main__':
    unittest.main()
