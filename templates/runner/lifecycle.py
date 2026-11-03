#!/usr/bin/env python3
"""Host VM lifecycle: accepts only per-runner JIT; controller.py retains GARM tokens."""
import argparse
import base64
from datetime import datetime, timezone
import fcntl
import hashlib
import os
import stat
import json
from pathlib import Path
import re
import signal
import socket
import subprocess
import sys
import time
import uuid

MAX_LIFETIME = 21600
POLICY = Path('/etc/vegetableos/runner-repositories.json')
LOCK = Path('/run/vegetableos/runner-admissions/controller.lock')
PENDING_REVOKE = Path('/var/lib/vegetableos/runner-pending-revoke')
ADMISSIONS = Path('/run/vegetableos/runner-admissions')


def command(args, data=None, timeout=60):
    try:
        result = subprocess.run(args, input=data, text=True, capture_output=True, timeout=timeout, check=False)
    except (subprocess.TimeoutExpired, OSError):
        raise RuntimeError('runner host operation unavailable') from None
    if result.returncode:
        # Never echo a JIT config or guest output through an exception.
        raise RuntimeError('runner host operation failed: ' + args[0])
    return result.stdout



def broker(request):
    # Root host control channel, same protocol as veg-node task_token.rs.
    # Neither request/response nor socket/JSON errors may reach diagnostics.
    try:
        config = json.loads(Path('/etc/vegetableos/broker/config.json').read_text())
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
            connection.settimeout(120)
            connection.connect(str(Path(config['state_dir']) / 'control.sock'))
            connection.sendall((json.dumps(request) + '\n').encode())
            with connection.makefile('rb') as stream:
                response = json.loads(stream.readline(4096))
            result = response['result']
            if not isinstance(result, str) or not (re.fullmatch(r'[0-9a-f]{64}', result) if request.get('command') == 'issue_runner' else result == 'ok'):
                raise ValueError()
            return result
    except Exception:
        raise RuntimeError('runner broker operation failed') from None


def incus(*args, data=None, timeout=60):
    return command(['/usr/bin/incus', *args], data, timeout)


def name_ok(name):
    if not re.fullmatch(r'ci-[0-9a-f]{12}', name):
        raise ValueError('invalid runner name')


def root_json(path):
    # Reject symlinks and writable ancestors as well as writable result files.
    for parent in path.parents:
        info = parent.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
            raise ValueError('untrusted admission directory')
    with open(os.open(path, os.O_RDONLY | os.O_NOFOLLOW), 'r') as source:
        info = os.fstat(source.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o077:
            raise ValueError('admission must be root-only')
        return json.load(source)


def repository_allowed(repository, jit):
    if not re.fullmatch(r'ItsVej/[A-Za-z0-9_.-]+', repository):
        raise ValueError('runner repository must belong to ItsVej')
    expected = root_json(POLICY).get(repository)
    if type(expected) is not int:
        raise ValueError('repository has no private runner pool')
    digest = hashlib.sha256(jit.encode()).hexdigest()
    path = ADMISSIONS / (digest + '.json')
    live = root_json(path)
    checked_at = live.get('checked_at')
    if type(checked_at) not in (int, float):
        raise ValueError('invalid hub admission timestamp')
    if (live.get('id') != expected or live.get('private') is not True
            or live.get('visibility') != 'private' or live.get('full_name') != repository
            or live.get('owner', {}).get('login') != 'ItsVej'
            or live.get('jit_sha256') != digest
            or not -5 <= time.time() - checked_at <= 60):
        raise ValueError('missing, stale or mismatched hub admission')
    path.unlink()  # One use, called under the controller lock.


def allocate_address():
    used = set()
    for vm in json.loads(incus('list', '--format=json')):
        if vm.get('name', '').startswith('ci-'):
            for nic in vm.get('expanded_devices', {}).values():
                used.add(nic.get('ipv4.address'))
    for suffix in range(2, 255):
        address = '10.233.0.' + str(suffix)
        if address not in used:
            return address
    raise RuntimeError('CI address pool exhausted')


def destroy(name):
    name_ok(name)
    previous = {sig: signal.signal(sig, signal.SIG_IGN)
                for sig in (signal.SIGTERM, signal.SIGHUP)}
    try:
        _destroy(name)
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)


def _destroy(name):
    name_ok(name)
    try:
        revoke_pending(name)
    finally:
        _delete_vm(name)


def revoke_pending(name):
    # Persist intent before contacting the broker, including across host restarts.
    PENDING_REVOKE.mkdir(mode=0o700, parents=True, exist_ok=True)
    pending = PENDING_REVOKE / name
    fd = os.open(pending, os.O_WRONLY | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    os.fsync(fd)
    os.close(fd)
    directory = os.open(PENDING_REVOKE, os.O_RDONLY | os.O_DIRECTORY)
    os.fsync(directory)
    os.close(directory)
    # Scope is the public VM name, so cancellation/sweeping needs no token record.
    broker({'command': 'invalidate_workspace', 'workspace': name})
    pending.unlink(missing_ok=True)


def _delete_vm(name):
    # Query first: absence is idempotent; an unavailable daemon is not absence.
    live = json.loads(incus('list', '--format=json'))
    if not any(v['name'] == name for v in live):
        return
    incus('delete', '--force', name, timeout=120)
    if any(v['name'] == name for v in json.loads(incus('list', '--format=json'))):
        raise RuntimeError('runner VM survived teardown')


def expired(instance, now):
    name = instance.get('name', '')
    if (not re.fullmatch(r'ci-[0-9a-f]{12}', name)
            or instance.get('type') != 'virtual-machine'
            or instance.get('expanded_devices', {}).get('eth0', {}).get('network') != 'vegbr-ci'
            or instance.get('expanded_devices', {}).get('eth0', {}).get('type') != 'nic'):
        return False
    # Never trust guest state or user-editable expiry metadata. Incus creation
    # time bounds ALL runners, including interrupted create/registration.
    try:
        created = datetime.fromisoformat(instance['created_at'].replace('Z', '+00:00')).timestamp()
    except (KeyError, ValueError, TypeError):
        return True
    # A backward clock step must not terminate a live job. Bound the grace
    # window to one lifetime; larger future timestamps are corrupt state.
    return created - now > MAX_LIFETIME or now - created >= MAX_LIFETIME


def sweep(now=None):
    errors = []
    if PENDING_REVOKE.exists():
        for pending in PENDING_REVOKE.iterdir():
            try:
                name_ok(pending.name)
                broker({'command': 'invalidate_workspace', 'workspace': pending.name})
                pending.unlink()
            except (ValueError, RuntimeError) as error:
                errors.append(str(error))
    for vm in json.loads(incus('list', '--format=json')):
        if expired(vm, time.time() if now is None else now):
            try:
                destroy(vm['name'])
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                errors.append(str(error))
    if errors:
        raise RuntimeError('; '.join(errors))


def validate_jit(jit, repository):
    # Runner.Listener writes each decoded dictionary key as a filename. Constrain
    # that grammar and the one-job/update flags before any guest is created.
    try:
        files = json.loads(base64.b64decode(jit, validate=True))
        if not isinstance(files, dict) or not {'.runner', '.credentials'} <= files.keys():
            raise ValueError('missing runner registration files')
        if not files.keys() <= {'.runner', '.credentials', '.credentials_rsaparams'}:
            raise ValueError('unexpected JIT file')
        settings = json.loads(base64.b64decode(files['.runner'], validate=True))
        settings = {key.lower(): value for key, value in settings.items()}
        if settings.get('ephemeral') is not True or settings.get('disableupdate') is not True:
            raise ValueError('runner must be single-job with updates disabled')
        if settings.get('githuburl') != 'https://github.com/' + repository:
            raise ValueError('JIT repository mismatch')
        for value in files.values():
            base64.b64decode(value, validate=True)
    except Exception:
        raise ValueError('invalid single-job JIT config') from None


def run(repository, image, jit, lifetime=MAX_LIFETIME, probe=None, ready=None, name=None):
    if not re.fullmatch('[0-9a-f]{64}', image):
        raise ValueError('runner image must be an immutable Incus fingerprint')
    if not 1 <= lifetime <= MAX_LIFETIME or not re.fullmatch(r'[A-Za-z0-9+/=_-]{1,262144}', jit):
        raise ValueError('invalid lifetime or JIT payload')
    validate_jit(jit, repository)
    command(['/usr/bin/systemctl', 'is-active', '--quiet', 'veg-runner-sweep.timer',
             'veg-runner-egress@4750.service', 'veg-runner-egress@8444.service'])
    command(['/usr/bin/veg-node', 'runner-network'])
    name = name or 'ci-' + uuid.uuid4().hex[:12]
    name_ok(name)
    # The finally block covers partial init, failed boot/delivery, runner failure
    # and timeout. SIGKILL/host crash is covered by the systemd sweeper.
    admitted = False
    try:
        # Allocation and NIC reservation are one critical section across processes.
        with LOCK.open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            repository_allowed(repository, jit)
            admitted = True  # Also revoke an indeterminate issuance on every exception.
            token = broker({'command': 'issue_runner', 'job': name, 'ttl': min(lifetime, 1200)})
            address = allocate_address()
            incus('init', image, name, '--vm', '--profile', '',
              '--storage', 'workspaces', '--network', 'vegbr-ci', '-c', 'security.guestapi=false',
              '-c', 'boot.autostart=false', '-c', 'limits.cpu=2', '-c', 'limits.memory=4GiB')
            incus('config', 'device', 'set', name, 'eth0', 'name=eth0', 'host_name=' + name,
              'ipv4.address=' + address, 'security.mac_filtering=true',
              'security.ipv4_filtering=true', 'security.ipv6_filtering=true',
              'security.port_isolation=true', 'ipv6.address=none')
        incus('start', name)
        deadline = time.monotonic() + lifetime
        for _ in range(120):
            try:
                incus('exec', name, '--', 'ip', 'address', 'replace', address + '/24', 'dev', 'eth0')
                incus('exec', name, '--', 'ip', 'link', 'set', 'eth0', 'up')
                break
            except RuntimeError:
                if time.monotonic() >= deadline:
                    raise TimeoutError('runner boot deadline')
                time.sleep(1)
        else:
            raise TimeoutError('runner agent unavailable')
        if probe:
            incus('exec', name, '--user', '0', '--', 'ip', 'route', 'replace', 'default', 'via', '10.233.0.1')
            incus('exec', name, '--user', '0', '--', 'ip', '-6', 'route', 'replace', 'default', 'dev', 'eth0')
            probe(name)
        incus('file', 'push', '--uid=1000', '--gid=1000', '--mode=0600', '-',
              name + '/run/veg-task-token', data=token)
        incus('exec', name, '--', 'systemctl', 'start', 'veg-runner.service')
        # Same root-controlled stdin file channel as task_token.rs (#VOBP5T8).
        incus('file', 'push', '--uid=0', '--gid=0', '--mode=0600', '-',
              name + '/run/veg-runner-jit', data=jit)
        if ready:
            ready(name, address)
        # Guest service starts at boot, waits for the JIT file, runs once.
        while time.monotonic() < deadline:
            state = incus('exec', name, '--', 'systemctl', 'show', '--value',
                          '--property=ActiveState', 'veg-runner.service').strip()
            if state in ('inactive', 'failed'):
                result = incus('exec', name, '--', 'systemctl', 'show', '--value',
                               '--property=Result', 'veg-runner.service').strip()
                if state == 'failed' or result != 'success':
                    raise RuntimeError('runner job failed')
                return name
            time.sleep(2)
        raise TimeoutError('runner maximum lifetime exceeded')
    finally:
        if admitted:
            destroy(name)


if __name__ == '__main__':
    def cancelled(signum, _frame):
        raise SystemExit(128 + signum)
    signal.signal(signal.SIGTERM, cancelled)
    signal.signal(signal.SIGHUP, cancelled)
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='action', required=True)
    sub.add_parser('sweep')
    job = sub.add_parser('run')
    job.add_argument('repository')
    job.add_argument('image')
    args = parser.parse_args()
    try:
        if args.action == 'sweep':
            sweep()
        else:
            run(args.repository, args.image, sys.stdin.read(262145).strip())
    except Exception:
        raise SystemExit('runner refused or failed; inspect host lifecycle state (payload redacted)') from None
