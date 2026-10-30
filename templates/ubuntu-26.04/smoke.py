#!/usr/bin/env python3
"""Run inside the NIC-less workspace through incus exec, with no SSH access."""
import errno
import json
import os
import pathlib
import re
import socket
import subprocess

manifest = json.load(open('/usr/share/vegetableos/tools.json'))
errors = []
for tool in manifest['tools']:
    if 'package' in tool:
        installed = subprocess.check_output(['dpkg-query', '--show', '--showformat=${Version}',
                                             tool['package']], text=True)
        if installed != tool['package_version']:
            errors.append((tool['name'], 'package revision', installed))
    result = subprocess.run(tool['command'], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            text=True, timeout=30, check=False)
    if result.returncode or not re.search(tool['pattern'], result.stdout, re.MULTILINE):
        errors.append((tool['name'], result.returncode, result.stdout))
        continue
    print(f"TOOL PASS {tool['name']} {tool['version']}", flush=True)
assert not errors, errors
# Absolute paths must use Ubuntu's default too, not just a PATH alias.
ls_target = pathlib.Path('/usr/bin/ls').resolve(strict=True)
assert ls_target == pathlib.Path('/usr/lib/cargo/bin/coreutils/ls'), ls_target
uutils_package = subprocess.check_output(
    ['dpkg-query', '--show', '--showformat=${Version}', 'rust-coreutils'], text=True)
assert uutils_package == '0.10.0-1ubuntu2~26.04.1', uutils_package
print(f'TEMPLATE-COREUTILS PASS: /usr/bin/ls -> {ls_target}; rust-coreutils {uutils_package}', flush=True)
# Check the kernel view as well as Incus's device configuration outside the VM.
assert os.listdir('/sys/class/net') == ['lo'], os.listdir('/sys/class/net')
for target in ('192.0.2.1', '198.51.100.1', '203.0.113.1', '2001:db8::1',
               '10.0.2.2', '169.254.169.254', '::1', 'fd00::1'):
    family = socket.AF_INET6 if ':' in target else socket.AF_INET
    with socket.socket(family, socket.SOCK_STREAM) as connection:
        connection.settimeout(1)
        assert connection.connect_ex((target, 22)) != 0, target
with socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM) as connection:
    connection.settimeout(1)
    result = connection.connect_ex((2, 22))
    print(f'TEMPLATE-VSOCK errno={result} ({errno.errorcode.get(result, "unknown")})', flush=True)
    assert result in (errno.ECONNREFUSED, errno.ECONNRESET), result
print('TEMPLATE-VSOCK PASS: host CID 2 port 22 refused/reset', flush=True)
assert not pathlib.Path('/run/incus/unix.socket').exists()
assert not pathlib.Path('/var/run/docker.sock').exists()
print('TEMPLATE-NETWORK PASS: loopback only; SSH probes refused/unroutable', flush=True)
# Check every installed updater unit, including services reachable by sockets/D-Bus.
units = subprocess.check_output(['systemctl', 'list-unit-files', '--no-legend', '--no-pager'], text=True)
updater_pattern = pathlib.Path('/usr/share/vegetableos/updater-pattern.txt').read_text().strip()
updaters = {line.split()[0] for line in units.splitlines()
            if re.fullmatch(updater_pattern, line.split()[0])}
assert {'apt-daily.timer', 'apt-daily-upgrade.timer', 'motd-news.timer',
        'ua-timer.timer', 'fwupd-refresh.timer', 'snapd.service', 'snapd.socket',
        'unattended-upgrades.service', 'apt-news.service', 'update-notifier-download.timer',
        'update-notifier-motd.timer'} <= updaters, updaters
for unit in sorted(updaters):
    state = subprocess.run(['systemctl', 'is-enabled', unit], capture_output=True, text=True, check=False)
    assert state.stdout.strip() == 'masked', (unit, state.stdout)
    state = subprocess.check_output(['systemctl', 'show', '--value', '--property=ActiveState', unit], text=True)
    assert state.strip() == 'inactive', (unit, state)
assert not pathlib.Path('/etc/apt/sources.list').exists()
assert not list(pathlib.Path('/etc/apt/sources.list.d').glob('*.list'))
assert not list(pathlib.Path('/etc/apt/sources.list.d').glob('*.sources'))
print(f'TEMPLATE-UPDATERS PASS: {len(updaters)} masked and inactive units; no apt sources', flush=True)
# Scan mutable configuration/account/state files, including hidden files, without
# printing candidate contents. Incus's runtime vsock agent identity is platform
# transport, not an installed SSH/model/cloud/user credential; it lives in /run.
# Release ELF executables contain embedded token examples and PEM parser markers.
# Their inputs are checksum-locked; scan configuration/data, including all other
# files in /usr/local and /opt, rather than treating parser constants as keys.
release_bins = {pathlib.Path('/usr/local/bin') / t['name'] for t in manifest['tools'] if 'package' not in t}
secret = re.compile(rb'-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----|(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{20,}|AKIA[A-Z0-9]{16})')
for directory in ('/etc', '/root', '/home', '/var/lib', '/opt', '/usr/local'):
    for current, dirs, files in os.walk(directory):
        for name in files:
            path = pathlib.Path(current) / name
            if path.is_symlink() or not path.is_file():
                continue
            assert not (name in ('authorized_keys', 'auth.json', 'credentials', 'id_rsa', 'id_ed25519')
                        and path.stat().st_size), str(path)
            with path.open('rb') as stream:
                if path in release_bins and stream.read(4) == b'\x7fELF':
                    continue
                stream.seek(0)
                # Carry overlap so a key marker across chunks cannot escape.
                tail = b''
                while data := stream.read(1024 * 1024):
                    assert not secret.search(tail + data), str(path)
                    tail = data[-512:]
for directory in ('/home/ubuntu', '/root'):
    for relative in ('.config/gh/hosts.yml', '.aws/credentials', '.codex/auth.json', '.ssh/authorized_keys'):
        path = pathlib.Path(directory) / relative
        assert not path.exists() or path.stat().st_size == 0, str(path)
assert not subprocess.run(['systemctl', 'is-active', '--quiet', 'ssh.service']).returncode == 0
assert not pathlib.Path('/usr/local/bin/claude').exists()
print('TEMPLATE-CREDENTIALS PASS: no provisioned keys/tokens or account credentials', flush=True)
print(f"TEMPLATE-TOOLS PASS: {len(manifest['tools'])} offline version checks", flush=True)
