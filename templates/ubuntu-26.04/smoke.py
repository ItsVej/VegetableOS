#!/usr/bin/env python3
"""Run inside the NIC-less workspace through incus exec, with no SSH access."""
import errno
import hashlib
import json
import os
import pathlib
import re
import shlex
import socket
import stat
import tarfile
import subprocess
import sys
import tempfile


# Invoked directly through incus exec + systemd-run, without a shell. System
# services must opt into EnvironmentFile; environment.d covers user managers.
if sys.argv[1:] == ['--environment-only']:
    expected = dict(line.split('=', 1) for line in pathlib.Path('/etc/environment').read_text().splitlines())
    assert pathlib.Path('/etc/environment.d/60-vegetableos-runtimes.conf').read_text() == pathlib.Path('/etc/environment').read_text()
    for key in ('VOLTA_HOME', 'DOTNET_CLI_TELEMETRY_OPTOUT', 'DOTNET_NOLOGO', 'DO_NOT_TRACK',
                'DOTNET_SKIP_FIRST_TIME_EXPERIENCE', 'DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE',
                'DOTNET_GENERATE_ASPNET_CERTIFICATE', 'MISE_OFFLINE', 'MISE_DISABLE_UPDATE_WARNING',
                'PNPM_CONFIG_MANAGE_PACKAGE_MANAGER_VERSIONS', 'PATH'):
        assert os.environ.get(key) == expected[key], (key, os.environ.get(key))
    assert os.getuid() != 0
    assert os.environ['PATH'].split(':')[:3] == [
        '/usr/local/bin', '/home/ubuntu/.volta/bin', '/home/ubuntu/.cargo/bin']
    for name in ('node', 'npm', 'pnpm'):
        tool = next(t for t in json.load(open('/usr/share/vegetableos/tools.json'))['tools'] if t['name'] == name)
        result = subprocess.run(tool['command'], capture_output=True, text=True, check=True)
        assert result.stdout == ('v' if name == 'node' else '') + tool['version'] + '\n'
        assert result.stderr == '', (name, result.stderr)
    print('TEMPLATE-NO-SHELL-ENV PASS: systemd EnvironmentFile, workspace uid, runtime PATH and clean Node/npm/pnpm versions', flush=True)
    sys.exit(0)


def login(command, shell='fish', cwd='/home/ubuntu'):
    return subprocess.run(['runuser', '-u', 'ubuntu', '--', 'env', '-i',
                           'HOME=/home/ubuntu', 'USER=ubuntu', 'LOGNAME=ubuntu',
                           'PATH=/usr/bin:/bin', '/usr/bin/' + shell, '--login',
                           '-c', shlex.join(command)], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True, cwd=cwd, timeout=60, check=False)


def socket_fds(pid):
    sockets = set()
    for fd in pathlib.Path(f'/proc/{pid}/fd').iterdir():
        try:
            target = str(fd.readlink())
        except FileNotFoundError:
            continue  # A transient connection can close during enumeration.
        if target.startswith('socket:['):
            sockets.add(target)
    return sockets


def assert_local_docker_socket(pid):
    # Resolve listening kernel sockets by path, not the filesystem inode (which
    # is a different namespace). Duplicate/stale paths must fail closed too.
    inodes = set()
    for line in pathlib.Path('/proc/net/unix').read_text().splitlines()[1:]:
        fields = line.split()
        if len(fields) == 8 and fields[7] == '/run/docker.sock' and fields[3:6] == ['00010000', '0001', '01']:
            inodes.add(f'socket:[{fields[6]}]')
    owned = socket_fds(1) & socket_fds(pid)
    assert len(inodes) == 1 and inodes <= owned, f'Docker socket inode ownership mismatch: path={sorted(inodes)} systemd/dockerd={sorted(owned)}'
    print(f'TEMPLATE-DOCKER-SOCKET-INODE PASS: /run/docker.sock {sorted(inodes)} held by systemd and dockerd', flush=True)


manifest = json.load(open('/usr/share/vegetableos/tools.json'))
errors = []
for tool in manifest['tools']:
    if 'package' in tool:
        installed = subprocess.check_output(['dpkg-query', '--show', '--showformat=${Version}',
                                             tool['package']], text=True)
        if installed != tool['package_version']:
            errors.append((tool['name'], 'package revision', installed))
    result = login(tool['command'])
    output = result.stdout + result.stderr
    matches = re.search(tool['pattern'], output, re.MULTILINE)
    if tool['name'] in ('npm', 'pnpm'):
        matches = result.stdout == tool['version'] + '\n' and result.stderr == ''
        if matches:
            print(f"TEMPLATE-VERSION-CLEAN PASS: {tool['name']} stdout={tool['version']} stderr=empty", flush=True)
    if result.returncode or not matches:
        errors.append((tool['name'], result.returncode, result.stdout, result.stderr))
        continue
    print(f"TOOL PASS {tool['name']} {tool['version']}", flush=True)
assert not errors, errors
# Both supported login shells start from a clean environment, outside a project.
expected_paths = {'node': '/home/ubuntu/.volta/bin/node',
                  'npm': '/home/ubuntu/.volta/bin/npm', 'pnpm': '/usr/local/bin/pnpm',
                  'python': '/usr/bin/python', 'uv': '/usr/local/bin/uv',
                  'cargo': '/usr/bin/cargo'}
for shell in ('fish', 'bash'):
    for name, expected in expected_paths.items():
        result = login(['command', '-v', name], shell)
        assert result.returncode == 0 and result.stdout.strip() == expected, (shell, name, result.stdout)
        print(f'TEMPLATE-PATH PASS: {shell} {name} -> {expected}', flush=True)
    for name, expected in [('node', '/home/ubuntu/.volta/tools/image/node/24.19.0/bin/node'),
                           ('npm', '/home/ubuntu/.volta/tools/image/node/24.19.0/bin/npm')]:
        result = login(['volta', 'which', name], shell)
        assert result.returncode == 0 and result.stdout.strip() == expected, (shell, name, result.stdout)
    result = login(['pnpm', 'config', 'get', 'package-import-method'], shell)
    assert result.returncode == 0 and result.stdout.strip() == 'clone' and result.stderr == '', result
    result = login(['pnpm', 'config', 'get', 'pmOnFail'], shell)
    assert (result.returncode, result.stdout, result.stderr) == (0, 'ignore\n', ''), result
for shell in ('fish', 'bash'):
    for name in ('npm', 'pnpm'):
        version = next(t['version'] for t in manifest['tools'] if t['name'] == name)
        result = login([name, '--version'], shell)
        assert (result.returncode, result.stdout, result.stderr) == (0, version + '\n', ''), (shell, name, result)
result = login(['fish', '-c', 'printf "%s\\n" $PATH'])
paths = result.stdout.splitlines()
for path in ('/usr/local/bin', '/home/ubuntu/.volta/bin', '/home/ubuntu/.cargo/bin'):
    assert paths.count(path) == 1, paths
assert pathlib.Path('/home/ubuntu/.npmrc').read_text() == 'update-notifier=false\n'
assert pathlib.Path('/home/ubuntu/.config/uv/uv.toml').read_text() == 'link-mode = "clone"\npython-downloads = "never"\n'
assert 'rustc-wrapper' not in pathlib.Path('/home/ubuntu/.cargo/config.toml').read_text()
result = login(['mise', 'settings', 'get', 'auto_install'])
assert result.returncode == 0 and result.stdout.strip() == 'false', result.stdout
result = login(['rustup', 'component', 'list', '--installed'])
assert result.returncode == 0, result.stdout
assert set(result.stdout.splitlines()) == {
    name + '-x86_64-unknown-linux-gnu' for name in
    ('cargo', 'clippy', 'rust-std', 'rustc', 'rustfmt', 'rust-analyzer')}, result.stdout
result = login(['rustup', 'which', 'cargo'])
assert result.returncode == 0 and result.stdout.strip() == (
    '/home/ubuntu/.rustup/toolchains/1.98.0-x86_64-unknown-linux-gnu/bin/cargo'), result.stdout
print('TEMPLATE-RUSTUP-COMPONENTS PASS: six installed components and preloaded cargo', flush=True)
print('TEMPLATE-RUNTIME-CONFIG PASS: pnpm/uv clone; no global sccache wrapper', flush=True)
# Real offline operations catch unseeded managers, missing Python and Rust linkers.
for command in (['uv', 'venv', '--offline', '/home/ubuntu/runtime-smoke-venv'],
                ['rustup', 'show', 'active-toolchain']):
    result = login(command)
    assert result.returncode == 0, (command, result.stdout)
with tempfile.TemporaryDirectory(prefix='runtime-smoke-', dir='/home/ubuntu') as directory:
    project = pathlib.Path(directory)
    (project / 'src').mkdir()
    (project / 'Cargo.toml').write_text('[package]\nname = "offline-smoke"\nversion = "0.1.0"\nedition = "2024"\n')
    (project / 'rust-toolchain.toml').write_text('[toolchain]\nchannel = "1.98.0"\ncomponents = ["rustfmt", "clippy"]\nprofile = "minimal"\n')
    (project / 'src/main.rs').write_text('fn main() { println!("offline-rust-ok"); }\n')
    subprocess.run(['chown', '-R', 'ubuntu:ubuntu', directory], check=True)
    result = login(['cargo', 'run', '--offline', '--manifest-path', str(project / 'Cargo.toml')], cwd=directory)
    assert result.returncode == 0 and result.stdout == 'offline-rust-ok\n', (result.stdout, result.stderr)
subprocess.run(['rm', '-rf', '/home/ubuntu/runtime-smoke-venv'], check=True)
print('TEMPLATE-RUNTIME-OFFLINE PASS: uv venv and cargo compile/run without network', flush=True)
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
# At boot only docker.socket listens; neither daemon has started.
for unit in ('docker.service', 'containerd.service'):
    enabled = subprocess.run(['systemctl', 'is-enabled', unit], capture_output=True, text=True)
    assert enabled.returncode == 1 and enabled.stdout.strip() == 'disabled', (unit, enabled)
    state = subprocess.run(['systemctl', 'is-active', unit], capture_output=True, text=True)
    assert state.returncode == 3 and state.stdout.strip() == 'inactive', (unit, state)
    assert subprocess.check_output(['systemctl', 'show', unit, '--property=MainPID', '--value'], text=True).strip() == '0', unit
assert subprocess.check_output(['systemctl', 'is-enabled', 'docker.socket'], text=True).strip() == 'enabled'
assert subprocess.check_output(['systemctl', 'is-active', 'docker.socket'], text=True).strip() == 'active'
print('TEMPLATE-DOCKER-BOOT PASS: docker.socket active; docker.service and containerd.service disabled and inactive', flush=True)
endpoint = pathlib.Path('/run/docker.sock')
assert stat.S_ISSOCK(endpoint.stat().st_mode)
assert stat.S_IMODE(endpoint.stat().st_mode) == 0o660
assert 'docker' in subprocess.check_output(['id', '-nG', 'ubuntu'], text=True).split()
assert subprocess.check_output(['systemctl', 'show', 'docker.socket', '--property=Listen', '--value'], text=True).strip() == '/run/docker.sock (Stream)'
daemon = json.load(open('/etc/docker/daemon.json'))
assert daemon == {'bridge': 'none', 'iptables': False, 'ip6tables': False,
                  'ip-forward': False, 'ip-masq': False, 'userland-proxy': False}
# This first daemon request must socket-activate both services without an explicit start.
result = login(['docker', 'info', '--format', '{{.ServerVersion}}'])
assert result.returncode == 0 and result.stdout.strip() == '29.1.3', result
for unit in ('docker.service', 'containerd.service'):
    assert subprocess.check_output(['systemctl', 'is-active', unit], text=True).strip() == 'active', unit
print('TEMPLATE-DOCKER-ACTIVATION PASS: first docker info starts dockerd and containerd through docker.socket', flush=True)
pid = int(subprocess.check_output(['systemctl', 'show', 'docker.service', '--property=MainPID', '--value'], text=True))
argv = pathlib.Path(f'/proc/{pid}/cmdline').read_bytes().split(b'\0')
assert argv[:-1] == [b'/usr/bin/dockerd', b'-H', b'fd://', b'--containerd=/run/containerd/containerd.sock'], argv
# Match kernel listener inodes against every socket fd actually held by dockerd.
# This catches a listener on any address/port, including an inherited one.
assert_local_docker_socket(pid)
daemon_sockets = socket_fds(pid)
for table in ('tcp', 'tcp6'):
    for line in pathlib.Path('/proc/net/' + table).read_text().splitlines()[1:]:
        fields = line.split()
        if fields[3] == '0A':
            assert f'socket:[{fields[9]}]' not in daemon_sockets, line
            assert int(fields[1].split(':')[1], 16) not in (2375, 2376), line
listeners = subprocess.check_output(['ss', '-H', '-lntp'], text=True)
assert not re.search(r'dockerd|docker-proxy', listeners), listeners
print('TEMPLATE-DOCKER-SOCKET PASS: guest-local Unix socket mode 0660; ubuntu docker group; no Docker TCP listener on any port', flush=True)
asset = json.load(open('/usr/share/vegetableos/hello-world.json'))
with open('/usr/share/vegetableos/hello-world.tar', 'rb') as stream:
    assert hashlib.file_digest(stream, 'sha256').hexdigest() == asset['sha256']
result = login(['docker', 'load', '--input', '/usr/share/vegetableos/hello-world.tar'])
assert result.returncode == 0, (result.stdout, result.stderr)
result = login(['docker', 'image', 'inspect', 'hello-world:template'])
assert result.returncode == 0, (result.stdout, result.stderr)
image, = json.loads(result.stdout)
with tarfile.open('/usr/share/vegetableos/hello-world.tar') as archive:
    config = json.load(archive.extractfile('blobs/sha256/' + asset['image_id'].split(':')[1]))
    index = json.load(archive.extractfile('index.json'))
    index_digest = index['manifests'][0]['digest']
# Docker's classic store reports the config ID; containerd stores can report
# the manifest/index ID. Each permitted ID is pinned by this verified tar.
assert image['Id'] in (asset['image_id'], asset['manifest_digest'], index_digest), image['Id']
assert image['RootFS']['Layers'] == config['rootfs']['diff_ids'], image['RootFS']
assert image['Architecture'] == 'amd64' and image['Os'] == 'linux'
print(f"TEMPLATE-DOCKER-IMAGE PASS: loaded {image['Id']} with pinned rootfs layers", flush=True)
result = login(['docker', 'run', '--rm', '--pull=never', '--network=none',
                '--read-only', '--cap-drop=ALL', '--security-opt=no-new-privileges', 'hello-world:template'])
assert result.returncode == 0 and 'Hello from Docker!' in result.stdout, (result.stdout, result.stderr)
print(result.stdout, flush=True)
assert os.listdir('/sys/class/net') == ['lo'], os.listdir('/sys/class/net')
print('TEMPLATE-DOCKER-OFFLINE PASS: SHA-256 tar and image ID verified; hello-world with pull=never, network=none, guest has no NIC', flush=True)
# Empty DB must fail closed without an automatic DB, Java DB, checks or VEX fetch.
assert not pathlib.Path('/home/ubuntu/.cache/trivy/db').exists()
with tempfile.TemporaryDirectory(prefix='trivy-smoke-', dir='/home/ubuntu') as directory:
    subprocess.run(['chown', 'ubuntu:ubuntu', directory], check=True)
    result = login(['trivy', 'filesystem', '--scanners=vuln', directory])
    assert result.returncode != 0 and 'skip' in result.stderr.lower(), (result.stdout, result.stderr)
    assert '--skip-db-update cannot be specified on the first run' in result.stderr, result.stderr
assert not pathlib.Path('/home/ubuntu/.cache/trivy/db/trivy.db').exists()
print('TEMPLATE-TRIVY-OFFLINE PASS: missing DB fails closed; no database provisioned or fetched', flush=True)
for home in ('/home/ubuntu', '/root'):
    for name in ('.kube/config', '.aws/credentials', '.terraform.d/credentials.tfrc.json',
                 '.config/sops/age/keys.txt', '.config/age/keys.txt', '.terraform.d/plugin-cache'):
        assert not (pathlib.Path(home) / name).exists(), (home, name)
    assert not json.load(open(pathlib.Path(home) / '.docker/config.json')).get('auths')
for tool in manifest['tools']:
    if 'package' in tool:
        assert (pathlib.Path('/usr/share/doc') / tool['package'] / 'copyright').is_file(), tool['name']
for project in ('ast-grep', 'yq', 'duckdb', 'watchexec', 'uv', 'mise', 'volta',
                'node', 'pnpm', 'bun', 'ruff', 'rust', 'tofu', 'terraform',
                'kubectl', 'helm', 'kubeconform', 'gitleaks', 'trivy', 'sops', 'hello-world'):
    directory = pathlib.Path('/usr/share/doc/vegetableos') / project
    assert directory.is_dir() and any(directory.iterdir()), project
terraform_licenses = list(pathlib.Path('/usr/share/doc/vegetableos/terraform').glob('*LICENSE.txt'))
assert len(terraform_licenses) == 1
license_text = terraform_licenses[0].read_text()
assert 'Additional Use Grant:' in license_text and 'Change Date:' in license_text
assert 'Licensor:             International Business Machines Corporation (IBM)' in license_text.splitlines()
assert not pathlib.Path('/etc/terraform.tfrc').exists()
notices = pathlib.Path('/usr/share/vegetableos/THIRD_PARTY_NOTICES.md').read_text()
assert '| terraform | 1.15.9 | BUSL-1.1 |' in notices
print('TEMPLATE-LICENSES PASS: generated T2-T4 inventory and unmodified Terraform vendor licence installed', flush=True)
print('TEMPLATE-INFRA-CONFIG PASS: no kubeconfig, provider credential/cache, SOPS/age key or Docker auth', flush=True)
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
release_bins = {(pathlib.Path('/usr/local/bin') / t['name']).resolve()
                for t in manifest['tools'] if 'package' not in t}
release_bins.update(pathlib.Path('/usr/local/libexec') / name for name in ('terraform', 'tofu', 'sops', 'trivy'))
# These four public npm reference files contain the same XXXX key placeholder.
# Exempt only the exact bytes extracted from the checksum-locked Node archive;
# a modified file must still pass the normal scan. No directory is exempted.
public_references = {
    "/home/ubuntu/.volta/tools/image/node/24.19.0/lib/node_modules/npm/node_modules/@npmcli/config/lib/definitions/definitions.js": "175bdd91097f3c04273b0492455d62b1bd8bce705ddd3cc46e41c2c929a537e3",
    "/home/ubuntu/.volta/tools/image/node/24.19.0/lib/node_modules/npm/man/man7/config.7": "c2af7a6be7360d7b2a889dcf85409b6f3531d775baf607ed1fd7cce91f639c89",
    "/home/ubuntu/.volta/tools/image/node/24.19.0/lib/node_modules/npm/docs/content/using-npm/config.md": "8098f0448d103e7a959665689661023509fc1367d4425913b4a43aad91aa597e",
    "/home/ubuntu/.volta/tools/image/node/24.19.0/lib/node_modules/npm/docs/output/using-npm/config.html": "31c4eb228602871ede0126a9f573db0e343887c671ccc6f7681593798379df78"
}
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
                if (path in release_bins or path.is_relative_to('/home/ubuntu/.rustup/toolchains')
                        or path.is_relative_to('/home/ubuntu/.volta')) and stream.read(4) == b'\x7fELF':
                    continue
                stream.seek(0)
                if str(path) in public_references:
                    actual = hashlib.file_digest(stream, 'sha256').hexdigest()
                    if actual == public_references[str(path)]:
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
