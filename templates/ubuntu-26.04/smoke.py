#!/usr/bin/env python3
"""Run inside the NIC-less workspace through incus exec, with no SSH access."""
import errno
import shutil
import concurrent.futures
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
import time


# Invoked directly through incus exec + systemd-run, without a shell. System
# services must opt into EnvironmentFile; environment.d covers user managers.
if sys.argv[1:] == ['--environment-only']:
    expected = dict(line.split('=', 1) for line in pathlib.Path('/etc/environment').read_text().splitlines())
    assert pathlib.Path('/etc/environment.d/60-vegetableos-runtimes.conf').read_text() == pathlib.Path('/etc/environment').read_text()
    for key in ('VOLTA_HOME', 'DOTNET_CLI_TELEMETRY_OPTOUT', 'DOTNET_NOLOGO', 'DO_NOT_TRACK',
                'DOTNET_SKIP_FIRST_TIME_EXPERIENCE', 'DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE',
                'DOTNET_GENERATE_ASPNET_CERTIFICATE', 'MISE_OFFLINE', 'MISE_DISABLE_UPDATE_WARNING',
                'PNPM_CONFIG_MANAGE_PACKAGE_MANAGER_VERSIONS', 'PATH',
                'PLAYWRIGHT_BROWSERS_PATH', 'PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD'):
        assert os.environ.get(key) == expected[key], (key, os.environ.get(key))
    assert os.getuid() != 0
    assert os.environ['PATH'].split(':')[:3] == [
        '/usr/local/bin', '/home/ubuntu/.volta/bin', '/home/ubuntu/.cargo/bin']
    for name in ('node', 'npm', 'pnpm'):
        tool = next(t for t in json.load(open('/usr/share/vegetableos/tools.json'))['tools'] if t['name'] == name)
        result = subprocess.run(tool['command'], capture_output=True, text=True, check=True)
        assert result.stdout == ('v' if name == 'node' else '') + tool['version'] + '\n'
        assert result.stderr == '', (name, result.stderr)
    for expression in ("require('playwright').chromium.name()", "(await import('playwright')).chromium.name()"):
        result = subprocess.run(['node', '--input-type=module' if 'import' in expression else '--input-type=commonjs',
                                 '-e', 'console.log(' + expression + ')'], cwd='/tmp', capture_output=True, text=True, check=True)
        assert result.stdout == 'chromium\n', result
    print('TEMPLATE-NO-SHELL-BROWSER PASS: shared browser path and Node require/import from /tmp', flush=True)
    print('TEMPLATE-NO-SHELL-ENV PASS: systemd EnvironmentFile, workspace uid, runtime PATH and clean Node/npm/pnpm versions', flush=True)
    sys.exit(0)


# A NIC-less template smoke VM intentionally has no workspace disk. Assert the
# same fail-closed state as a broken workspace; smoke tools use /home or /tmp.
assert not pathlib.Path('/dev/disk/by-id/virtio-incus_workspace').exists()
assert subprocess.run(['systemctl', 'start', 'veg-workspace-volume.service'], capture_output=True).returncode != 0
assert not os.path.ismount('/workspace')
assert pathlib.Path('/workspace').stat().st_uid == 0
assert pathlib.Path('/workspace').stat().st_mode & 0o777 == 0o555
assert subprocess.run(['runuser', '-u', 'ubuntu', '--', 'touch', '/workspace/should-fail'], capture_output=True).returncode != 0
print('TEMPLATE-WORKSPACE-DISKLESS PASS: required device fails; agent cannot write root mountpoint; smoke uses /home and /tmp', flush=True)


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
    if tool['name'] in ('codex', 'opencode'):
        # Maintenance commands (--version, --help, update/upgrade) run the native
        # binary directly (decision 79). Real work still needs the node's task
        # token: prove that refusal, then probe the version without any token.
        work = ['codex', 'exec', '--skip-git-repo-check', '-'] if tool['name'] == 'codex' else ['opencode', 'run', 'probe']
        missing = login(work)
        assert (missing.returncode, missing.stdout, missing.stderr) == (1, '', 'Task token unavailable; start the task through the node\n'), (tool['name'], missing.returncode, missing.stderr[-200:])
        assert not pathlib.Path('/run/veg-task-token').exists()
        result = login(tool['command'])
        print(f'TEMPLATE-{tool["name"].upper()}-TASK PASS: work without a task token refused; version probe needs none', flush=True)
    else:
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
# Browser binaries alone receive Ubuntu's narrowly scoped userns exception.
assert pathlib.Path('/proc/sys/kernel/apparmor_restrict_unprivileged_userns').read_text().strip() == '1'
assert pathlib.Path('/sys/module/apparmor/parameters/enabled').read_text().strip() == 'Y'
profiles = pathlib.Path('/sys/kernel/security/apparmor/profiles').read_text().splitlines()
assert 'vegetableos-brave (unconfined)' in profiles, profiles
profile = pathlib.Path('/etc/apparmor.d/vegetableos-brave').read_text()
assert profile.count('userns,') == 1 and '*' not in profile
real_browser = '/opt/brave.com/brave/brave.real'
assert real_browser + ' ' in profile
print('TEMPLATE-APPARMOR PASS: userns restriction=1; exact Brave binary profile loaded', flush=True)
browser_paths = {
    'chromium': '/opt/vegetableos/playwright/chromium-1223/chrome-linux64/chrome',
    'default': '/opt/vegetableos/playwright/chromium_headless_shell-1223/chrome-headless-shell-linux64/chrome-headless-shell',
    'chrome': '/opt/google/chrome/chrome',
}
for binary in (*browser_paths.values(), real_browser, '/opt/brave.com/brave/brave'):
    for path in (pathlib.Path(binary), *pathlib.Path(binary).parents):
        assert path.stat().st_uid == 0 and path.stat().st_mode & 0o022 == 0, path
assert not pathlib.Path('/opt/brave.com/brave/chrome-sandbox').exists()
assert not pathlib.Path('/opt/brave.com/brave/cron').exists()
policy = json.load(open('/etc/brave/policies/managed/vegetableos.json'))
for key in ('BraveRewardsDisabled', 'BraveWalletDisabled', 'BraveVPNDisabled', 'TorDisabled', 'BraveNewsDisabled'):
    assert policy[key] is True, key
for key in ('BraveAIChatEnabled', 'BraveLocalAIEnabled', 'BraveP3AEnabled', 'BraveStatsPingEnabled',
            'BraveWebDiscoveryEnabled', 'MetricsReportingEnabled', 'ComponentUpdatesEnabled'):
    assert policy[key] is False, key
print('TEMPLATE-BRAVE-POLICY PASS: root-managed Brave services/telemetry/component policies; no updater or setuid helper', flush=True)


def browser_check(command, cwd='/home/ubuntu'):
    # Browser/renderer PIDs come from CDP. Hold them alive until root has checked
    # their executable paths and labels, including each renderer's zygote chain.
    # No sampling window: the browser closes only after root acknowledges it.
    seen = set()
    with tempfile.TemporaryDirectory(prefix='browser-inspect-') as directory:
        subprocess.run(['chown', 'ubuntu:ubuntu', directory], check=True)
        ready = pathlib.Path(directory) / 'ready.json'
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as executor:
            trace = pathlib.Path(directory) / 'connect.trace'
            def traced():
                # Trace as root across runuser, browser, sandboxed children and
                # shutdown. An unprivileged tracer would interfere with userns.
                return subprocess.run(['strace', '-f', '-qq', '-s', '256', '-e', 'trace=connect', '-o', str(trace),
                    'runuser', '-u', 'ubuntu', '--', 'env', '-i', 'HOME=/home/ubuntu',
                    'USER=ubuntu', 'LOGNAME=ubuntu', 'PATH=/usr/bin:/bin', '/usr/bin/fish', '--login',
                    '-c', shlex.join([*command, '--inspection-dir=' + directory])],
                    capture_output=True, text=True, cwd=cwd, timeout=120)
            future = executor.submit(traced)
            while not future.done():
                if ready.exists():
                    report = json.loads(ready.read_text())
                    engine = report['engine']
                    browser_pid, = (p['id'] for p in report['processInfo'] if p['type'] == 'browser')
                    pids = {browser_pid, *(p['id'] for p in report['processInfo'] if p['type'] == 'renderer')}
                    expected = 'vegetableos-brave'
                    while pids:
                        pid = pids.pop()
                        proc = pathlib.Path(f'/proc/{pid}')
                        executable = str((proc / 'exe').readlink())
                        # Chromium's setproctitle can flatten argv into one
                        # space-separated title; accept spaces and NULs.
                        args = (proc / 'cmdline').read_bytes()
                        kind_match = re.search(rb'(?:^|[\x00 ])--type=([^\x00 ]+)', args)
                        kind = kind_match[1].decode() if kind_match else 'browser'
                        label = (proc / 'attr/current').read_text().strip()
                        assert executable == real_browser, (pid, kind, executable)
                        assert label in (expected, expected + ' (unconfined)'), (pid, kind, label)
                        seen.add((engine, kind))
                        if pid != browser_pid:
                            parent = int(re.search(r'^PPid:\s+(\d+)$', (proc / 'status').read_text(), re.MULTILINE)[1])
                            assert parent > 1, (pid, parent)
                            pids.add(parent)
                    ready.unlink()
                    (pathlib.Path(directory) / 'checked').touch()
                    print(f'TEMPLATE-BROWSER-REEXEC PASS: {engine} browser/zygote/renderer exe={real_browser} profile={expected}', flush=True)
                time.sleep(0.02)
            result = future.result()
        sys.path.insert(0, '/usr/share/vegetableos')
        from brave_trace import verify_connects
        print(result.stdout, result.stderr, flush=True)
        verify_connects(trace.read_text())
    assert result.returncode == 0, 'sandboxed browser test failed'
    for engine in browser_paths:
        for kind in ('browser', 'zygote', 'renderer'):
            assert (engine, kind) in seen, (engine, kind, seen)


script = pathlib.Path('/usr/share/vegetableos/browser-smoke.cjs')
browser_check(['node', str(script)])
browser_check(['node', str(script), '--disable-sandboxes'])
# Install the independent project copy from the transported, committed locks.
# npm is offline and runs no lifecycle scripts; no NODE_PATH/global fallback.
with tempfile.TemporaryDirectory(prefix='playwright-project-', dir='/home/ubuntu') as directory:
    project = pathlib.Path(directory)
    artifacts = [a for a in json.load(open('/run/downloads.json'))['artifacts']
                 if a.get('browser') in ('playwright', 'playwright-core')]
    assert len(artifacts) == 2
    for artifact in artifacts:
        with open('/run/' + artifact['name'], 'rb') as stream:
            assert hashlib.file_digest(stream, 'sha256').hexdigest() == artifact['sha256']
        with tarfile.open('/run/' + artifact['name']) as archive:
            for member in archive:
                if member.isfile():
                    relative = pathlib.PurePosixPath(member.name).relative_to('package')
                    installed = pathlib.Path('/usr/local/lib/node_modules') / artifact['browser'] / relative
                    assert installed.read_bytes() == archive.extractfile(member).read(), installed
    print('TEMPLATE-PLAYWRIGHT-UNMODIFIED PASS: both global npm packages match the pinned tarballs byte for byte', flush=True)
    (project / 'package.json').write_text('{"private":true}')
    project_script = project / script.name
    project_script.write_text(script.read_text())
    subprocess.run(['chown', '-R', 'ubuntu:ubuntu', directory], check=True)
    result = login(['npm', 'install', '--offline', '--ignore-scripts', '--no-audit', '--no-fund', '--package-lock=false',
                    *('/run/' + a['name'] for a in artifacts)], cwd=directory)
    print(result.stdout, result.stderr, flush=True)
    assert result.returncode == 0, 'project-local offline npm fixture install failed'
    for artifact in artifacts:
        package = project / 'node_modules' / artifact['browser'] / 'package.json'
        assert json.loads(package.read_text())['version'] == artifact['version']
    browser_check(['env', '-u', 'NODE_PATH', 'node', '--no-global-search-paths', str(project_script), '--project-local'], cwd=directory)
    browser_check(['env', '-u', 'NODE_PATH', 'node', '--no-global-search-paths', str(project_script), '--project-local', '--disable-sandboxes'], cwd=directory)
# Scratch-only negative control: Brave must render, then fail the unchanged assertion.
with tempfile.TemporaryDirectory(prefix='browser-red-', dir='/home/ubuntu') as directory:
    subprocess.run(['chown', 'ubuntu:ubuntu', directory], check=True)
    for engine, binary in [('brave', real_browser)]:
        source = script.read_text()
        channel = 'undefined'
        source = source.replace('for (const channel of [undefined, "chromium", "chrome"])', 'for (const channel of [' + channel + '])')
        launch = 'const browser =\n        channel || args.length ? await chromium.launch({ channel, args }) : await chromium.launch();'
        assert source.count(launch) == 1
        source = source.replace(launch, 'const browser = await chromium.launch({ headless: true, executablePath: '
                                + json.dumps(binary) + ', args: ["--no-sandbox"] });')
        scratch = pathlib.Path(directory) / (engine + '.cjs')
        scratch.write_text(source)
        result = login(['node', str(scratch)])
        print(f'TEMPLATE-BROWSER-RED-OUTPUT {engine}\n' + result.stdout + result.stderr, flush=True)
        assert result.returncode != 0 and 'TEMPLATE-BROWSER-RENDER PASS:' in result.stdout
        assert 'SANDBOX ASSERTION FAILED:' in result.stderr
        print(f'TEMPLATE-BROWSER-RED PASS: {engine} real binary --no-sandbox rejected by unchanged namespace assertion after rendering', flush=True)
result = login(['python3', '/usr/share/vegetableos/media-smoke.py'])
print(result.stdout, result.stderr, flush=True)
assert result.returncode == 0, 'offline document/media conversions failed'
backends = list(pathlib.Path('/usr/lib/x86_64-linux-gnu/ggml/backends0').glob('*.so'))
assert backends and all(p.name.startswith('libggml-cpu-') for p in backends), backends
for directory in ('/home', '/root', '/opt', '/usr/share', '/var/lib', '/var/cache'):
    assert not list(pathlib.Path(directory).rglob('*.gguf')), directory
assert subprocess.run(['systemctl', 'is-enabled', 'llama-server.service'], capture_output=True, text=True).stdout.strip() == 'masked'
assert subprocess.check_output(['systemctl', 'show', '--property=ActiveState', '--value', 'llama-server.service'], text=True).strip() == 'inactive'
print('TEMPLATE-LLAMA PASS: snapshot CPU-only backends; no shipped GGUF models; inference service masked and inactive', flush=True)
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
                'kubectl', 'helm', 'kubeconform', 'gitleaks', 'trivy', 'sops', 'hello-world', 'playwright', 'playwright-core',
                'brave'):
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
print('TEMPLATE-LICENSES PASS: generated T2-T5 inventory and unmodified Terraform vendor licence installed', flush=True)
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
release_bins.add(pathlib.Path(real_browser))
release_bins.add(pathlib.Path('/opt/brave.com/brave/chrome_crashpad_handler'))
release_bins.update(pathlib.Path('/usr/local/libexec') / name for name in ('terraform', 'tofu', 'sops', 'trivy', 'opencode'))
# Exact public upstream bytes only; provenance and extracted-member digests
# are committed alongside the bench scanner. Modified files use the normal scan.
public_references = {row['path']: row['sha256'] for row in json.loads(
    pathlib.Path('/run/public-credential-artifacts.json').read_text())}
# Public Brave resources: exemptions require exact verified package bytes.
public_references.update({'/opt/brave.com/brave/libvk_swiftshader.so': '88c41ca153ce54a589886c0c5bb37d7a5397b615e565a036c1790d890d9a6e90', '/opt/brave.com/brave/libvulkan.so.1': 'ff64f0e5aacb711a5932551c2476bbdaa4274e0ad4b9ff444fef3f26c5fe219c', '/opt/brave.com/brave/locales/de.pak': '9eb9a0fe703c1e5a0733d57593bd5055a7d4dc5997c97a277f9f0b3360c46046', '/opt/brave.com/brave/locales/nb.pak': '5a25ddaa84cfa41f49d47d8db3df09863fc8efec4e8f8049b4c8dbacd801f136', '/opt/brave.com/brave/locales/nl.pak': 'c256f6efc91116fb4ea95df65408a054d8047838ea676b9b16a2fe2f139dfb31'})
secret = re.compile(rb'-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----|(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{20,}|AKIA[A-Z0-9]{16})')
credential_findings = []
for directory in ('/etc', '/root', '/home', '/var/lib', '/opt', '/usr/local'):
    for current, dirs, files in os.walk(directory):
        for name in files:
            path = pathlib.Path(current) / name
            if path.is_symlink() or not path.is_file():
                continue
            if name in ('authorized_keys', 'auth.json', 'credentials', 'id_rsa', 'id_ed25519') and path.stat().st_size:
                print(f'TEMPLATE-CREDENTIAL-CANDIDATE {path}: forbidden credential file', flush=True)
                credential_findings.append(str(path))
            with path.open('rb') as stream:
                if (path in release_bins or path.is_relative_to('/home/ubuntu/.rustup/toolchains')
                        or path.is_relative_to('/home/ubuntu/.volta')) and stream.read(4) == b'\x7fELF':
                    continue
                stream.seek(0)
                if str(path) in public_references:
                    actual = hashlib.file_digest(stream, 'sha256').hexdigest()
                    if actual == public_references[str(path)]:
                        print(f'TEMPLATE-CREDENTIAL-PUBLIC SHA256 verified: {path}', flush=True)
                        continue
                    stream.seek(0)
                # Carry overlap so a key marker across chunks cannot escape.
                tail = b''
                while data := stream.read(1024 * 1024):
                    if secret.search(tail + data):
                        print(f'TEMPLATE-CREDENTIAL-CANDIDATE {path}: forbidden credential content', flush=True)
                        credential_findings.append(str(path))
                        break
                    tail = data[-512:]
assert not credential_findings, f'credential candidates: {len(credential_findings)} (paths above)'
for directory in ('/home/ubuntu', '/root'):
    for relative in ('.config/gh/hosts.yml', '.aws/credentials', '.codex/auth.json', '.ssh/authorized_keys'):
        path = pathlib.Path(directory) / relative
        assert not path.exists() or path.stat().st_size == 0, str(path)
assert not subprocess.run(['systemctl', 'is-active', '--quiet', 'ssh.service']).returncode == 0
assert pathlib.Path('/etc/systemd/system-generators/systemd-ssh-generator').readlink() == pathlib.Path('/dev/null')
provenance = json.load(open('/usr/share/vegetableos/veg-guest-provenance.json'))
assert provenance['source_dirty'] is False
assert re.fullmatch('[0-9a-f]{40}', provenance['source_commit'])
with open('/usr/local/bin/veg-guest', 'rb') as stream:
    assert hashlib.file_digest(stream, 'sha256').hexdigest() == provenance['binary_sha256']
print('TEMPLATE-GUEST-PROVENANCE PASS: clean source commit and installed binary hash', flush=True)
listeners = subprocess.run(['ss', '--vsock', '--listen', '--processes', '--no-header'],
                           capture_output=True, text=True, check=True)
assert pathlib.Path('/sys/module/vsock_diag').is_dir(), 'guest vsock diagnostics unavailable'
assert not listeners.stderr, listeners.stderr
agent_listeners = listeners.stdout.splitlines()
assert len(agent_listeners) == 1, ('guest AF_VSOCK listener count', listeners.stdout)
line = agent_listeners[0]
assert re.search(r'\s\*:8443\s+\*:\*\s+', line), ('guest AF_VSOCK port', line)
assert re.findall(r'\("([^"]+)",pid=(\d+),fd=\d+\)', line), line
owners = re.findall(r'\("([^"]+)",pid=(\d+),fd=\d+\)', line)
assert len(owners) == 1 and owners[0][0] == 'incus-agent', ('guest AF_VSOCK owner', line)
assert pathlib.Path(f'/proc/{owners[0][1]}/exe').resolve() == pathlib.Path('/usr/libexec/incus/incus-agent.linux.x86_64'), line
print('TEMPLATE-GUEST-VSOCK PASS: only exact incus-agent executable on port 8443; SSH generator masked', flush=True)
assert not pathlib.Path('/usr/local/bin/claude').exists()
print('TEMPLATE-CREDENTIALS PASS: no provisioned keys/tokens or account credentials', flush=True)
print(f"TEMPLATE-TOOLS PASS: {len(manifest['tools'])} offline version checks", flush=True)

# Desktop-managed T3 is owner-installed; only generic prerequisites ship here.
for tool in ('curl', 'tar', 'sha256sum'):
    assert shutil.which(tool), tool
assert not pathlib.Path('/home/ubuntu/.t3/runtime').exists()

# t3os guest layer: secret-free, Brave-wired, broker-safe, and live Xvnc + desktop MCP screenshot.
assert subprocess.run(['systemctl', 'is-enabled', 'tmp.mount'], capture_output=True, text=True).stdout.strip() == 'masked'
assert int(pathlib.Path('/proc/sys/fs/inotify/max_user_watches').read_text().strip()) >= 524288
assert int(pathlib.Path('/proc/sys/vm/max_map_count').read_text().strip()) >= 1048576
assert pathlib.Path('/usr/share/doc/vegetableos/t3os/LICENSE').read_text().startswith('MIT License')
assert not pathlib.Path('/home/ubuntu/.config/t3os/vncpasswd').exists()
assert not pathlib.Path('/etc/skel/.config/t3os/vncpasswd').exists()
for forbidden_unit in ('t3os-firewall.service', 't3os-tailscale.service', 't3os-firstboot.service', 'hw-watchdog-load.service'):
    assert not pathlib.Path('/etc/systemd/system', forbidden_unit).exists(), forbidden_unit
desktop_mcp_src = pathlib.Path('/usr/local/lib/t3os/desktop_mcp.py').read_text()
assert 'CHROME = ["/usr/local/lib/t3os/t3os-browser",' in desktop_mcp_src
assert '"google-chrome"' not in desktop_mcp_src
assert '"tailscale"' not in desktop_mcp_src
t3os_space_src = pathlib.Path('/usr/local/bin/t3os-space').read_text()
assert '"tailscale"' not in t3os_space_src
browser_wrapper = pathlib.Path('/usr/local/lib/t3os/t3os-browser').read_text()
assert 'exec /opt/brave.com/brave/brave "$@"' in browser_wrapper
assert 'google-chrome-stable' not in browser_wrapper
assert not pathlib.Path('/usr/local/bin/google-chrome').exists()
claude_managed = json.loads(pathlib.Path('/etc/claude-code/managed-settings.json').read_text())
assert claude_managed['env']['BASH_ENV'] == '/usr/local/lib/t3os/agent-shell.sh'
assert 't3os update' not in pathlib.Path('/etc/claude-code/managed-settings.json').read_text()
import tomllib
codex_managed = tomllib.loads(pathlib.Path('/etc/codex/managed_config.toml').read_text())
assert codex_managed['features']['shell_snapshot'] is False
assert codex_managed['shell_environment_policy']['set']['BASH_ENV'] == '/usr/local/lib/t3os/agent-shell.sh'
assert codex_managed['mcp_servers']['desktop']['args'] == ['/usr/local/lib/t3os/desktop_mcp.py']
assert 'model_provider' not in codex_managed and 'model_providers' not in codex_managed
assert pathlib.Path('/etc/xdg/t3os/openbox-rc.xml').is_file()
for unit in ('t3os-display.service', 't3os-wm.service', 't3os-panel.service', 't3os-spaced.service'):
    assert subprocess.run(['systemctl', '--global', 'is-enabled', unit], capture_output=True, text=True).stdout.strip() == 'enabled', unit

# Prove end-to-end that the installed systemd user units start as ubuntu, create a private
# per-session space via screen_info (with T3OS_DISPLAY unset), and capture a real PNG screenshot.
import pwd
import select
uid = pwd.getpwnam('ubuntu').pw_uid
user_unit = f'user@{uid}.service'
user_env = {
    'HOME': '/home/ubuntu',
    'USER': 'ubuntu',
    'LOGNAME': 'ubuntu',
    'PATH': '/usr/local/bin:/usr/bin:/bin',
    'XDG_RUNTIME_DIR': f'/run/user/{uid}',
    'DBUS_SESSION_BUS_ADDRESS': f'unix:path=/run/user/{uid}/bus',
    'CLAUDE_CODE_SESSION_ID': 'smoke-session-1',
}
vncpw = pathlib.Path('/home/ubuntu/.config/t3os/vncpasswd')
subprocess.run(['systemctl', 'start', user_unit], check=True)
try:
    ctl_sock = pathlib.Path('/tmp/t3os-spaces/ctl.sock')
    for _ in range(100):
        if ctl_sock.is_socket() and pathlib.Path('/tmp/.X11-unix/X99').is_socket():
            break
        time.sleep(0.1)
    assert ctl_sock.is_socket(), 't3os-spaced control socket did not appear'
    assert pathlib.Path('/tmp/.X11-unix/X99').is_socket(), 't3os-display :99 socket did not appear'
    assert vncpw.is_file() and vncpw.stat().st_size >= 8 and stat.S_IMODE(vncpw.stat().st_mode) == 0o600
    for unit in ('t3os-display.service', 't3os-wm.service', 't3os-panel.service', 't3os-spaced.service'):
        state = subprocess.check_output(
            ['runuser', '-u', 'ubuntu', '--', 'env', f'XDG_RUNTIME_DIR=/run/user/{uid}',
             f'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus',
             'systemctl', '--user', 'is-active', unit], text=True,
        ).strip()
        assert state == 'active', (unit, state)
    rpc = ('\n'.join([
        json.dumps({'jsonrpc': '2.0', 'id': 1, 'method': 'initialize', 'params': {'protocolVersion': '2024-11-05', 'capabilities': {}, 'clientInfo': {'name': 'smoke', 'version': '1'}}}),
        json.dumps({'jsonrpc': '2.0', 'method': 'notifications/initialized'}),
        json.dumps({'jsonrpc': '2.0', 'id': 2, 'method': 'tools/list'}),
        json.dumps({'jsonrpc': '2.0', 'id': 3, 'method': 'tools/call', 'params': {'name': 'screen_info', 'arguments': {}}}),
        json.dumps({'jsonrpc': '2.0', 'id': 4, 'method': 'tools/call', 'params': {'name': 'screenshot', 'arguments': {}}}),
    ]) + '\n').encode('utf-8')
    # Read unbuffered bytes so select() never misses buffered newline-delimited MCP replies.
    mcp = subprocess.Popen(
        ['runuser', '-u', 'ubuntu', '--', 'env', '-i', *(f'{k}={v}' for k, v in user_env.items()),
         '/usr/bin/python3', '/usr/local/lib/t3os/desktop_mcp.py'],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0,
    )
    try:
        mcp.stdin.write(rpc)
        mcp.stdin.flush()
        replies = {}
        buf = bytearray()
        fd = mcp.stdout.fileno()
        deadline = time.monotonic() + 30
        while len(replies) < 4 and time.monotonic() < deadline:
            ready_r, _, _ = select.select([fd], [], [], max(0.1, deadline - time.monotonic()))
            if not ready_r:
                break
            chunk = os.read(fd, 65536)
            if not chunk:
                break
            buf.extend(chunk)
            while (nl := buf.find(b'\n')) != -1:
                line = bytes(buf[:nl]).decode('utf-8')
                del buf[:nl + 1]
                if line.strip():
                    msg = json.loads(line)
                    if 'id' in msg:
                        replies[msg['id']] = msg
    finally:
        mcp.stdin.close()
        mcp.wait(timeout=10)
    assert mcp.returncode == 0, (mcp.returncode, mcp.stderr.read().decode('utf-8', 'replace'))
    assert {1, 2, 3, 4} <= replies.keys(), (replies.keys(), mcp.stderr.read().decode('utf-8', 'replace'))
    tool_names = {t['name'] for t in replies[2]['result']['tools']}
    assert {'screen_info', 'screenshot', 'click', 'type_text', 'key', 'open_url'} <= tool_names, tool_names
    info = replies[3]['result']
    assert not info.get('isError'), info
    info_text = ' '.join(item.get('text', '') for item in info['content'] if item.get('type') == 'text')
    assert re.search(r'DISPLAY=:1[0-9]{2}\b', info_text), info_text
    shot = replies[4]['result']
    assert not shot.get('isError'), shot
    img = next(item for item in shot['content'] if item.get('type') == 'image')
    assert img['mimeType'] == 'image/png' and len(img['data']) > 500
    print(f'TEMPLATE-T3OS-DESKTOP PASS: installed user units + private space ({info_text.split(".")[0]}) + desktop MCP screenshot ({len(img["data"])} b64 bytes), Brave profile wrapper, broker-safe Codex config', flush=True)
finally:
    subprocess.run(
        ['runuser', '-u', 'ubuntu', '--', 'env', f'XDG_RUNTIME_DIR=/run/user/{uid}',
         f'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus',
         'systemctl', '--user', 'stop', 't3os-space-*.slice', 't3os-spaced.service',
         't3os-panel.service', 't3os-wm.service', 't3os-display.service'],
        capture_output=True, check=False,
    )
    subprocess.run(['systemctl', 'stop', user_unit], capture_output=True, check=False)
    vncpw.unlink(missing_ok=True)
    shutil.rmtree('/tmp/t3os-spaces', ignore_errors=True)
