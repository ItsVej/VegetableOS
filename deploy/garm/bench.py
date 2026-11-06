"""Provider integration on an explicitly marked disposable hub VM, after P7T2.

GARM_ITEST_BOOTSTRAP names a mode-0600 root-owned file captured from a private
ItsVej test-pool request; it may contain ephemeral bootstrap tokens. Never log it.
"""
import json
import os
from pathlib import Path
import stat
import subprocess
import uuid


def run():
    if os.geteuid() != 0 or not Path('/run/vegetableos-garm-itest').is_file():
        raise SystemExit('requires root in an explicitly marked disposable P7T2 hub VM')
    fixture = Path(os.environ['GARM_ITEST_BOOTSTRAP'])
    meta = fixture.lstat()
    if not stat.S_ISREG(meta.st_mode) or meta.st_uid != 0 or stat.S_IMODE(meta.st_mode) != 0o600:
        raise SystemExit('bootstrap fixture must be a root-owned regular mode-0600 file')
    body = json.loads(fixture.read_bytes())
    if set(body.get('extra_specs', {})) != {'runner_install_template'}:
        raise SystemExit('fixture must contain the real GARM runner_install_template extra spec')
    body['name'] = 'garm-itest-' + uuid.uuid4().hex[:12]
    policy = Path('/etc/vegetableos/garm-policy.json')
    original = policy.read_bytes()
    controller = os.environ['GARM_ITEST_CONTROLLER_ID']
    pool = os.environ['GARM_ITEST_POOL_ID']
    env = ['-e', f'GARM_CONTROLLER_ID={controller}', '-e', f'GARM_POOL_ID={pool}']

    def invoke(payload, command='CreateInstance', instance=None):
        args = ['podman', 'exec', '-i', *env, '-e', f'GARM_COMMAND={command}']
        if instance:
            args.extend(['-e', f'GARM_INSTANCE_ID={instance}'])
        return subprocess.run([*args, 'vegetableos-garm', '/opt/provider.sh'],
                              input=json.dumps(payload).encode(), capture_output=True, timeout=120)

    # No workload or production job is involved: this exercises the same provider
    # request as GARM. Actual job registration/queue evidence is also needed at T4.
    created = None
    try:
        public = dict(body, repo_url='https://github.com/ItsVej/public-test')
        if invoke(public).returncode == 0:
            raise RuntimeError('public repository request was not refused')
        short = json.loads(original)
        short['reserve_bytes'] = next(int(line.split()[1]) * 1024 for line in Path('/proc/meminfo').read_text().splitlines() if line.startswith('MemAvailable:'))
        policy.write_text(json.dumps(short))
        queued = subprocess.run(['curl', '-q', '--silent', '--unix-socket', '/run/vegetableos/garm/socket', '--data-binary', '@-', '--output', '/dev/null', '--write-out', '%{http_code}', 'http://localhost/admit'], input=json.dumps(body).encode(), capture_output=True, timeout=90)
        if queued.returncode or queued.stdout != b'429':
            raise RuntimeError('memory-starved admission did not request retry')
        policy.write_bytes(original)
        result = invoke(body)
        if result.returncode:
            raise RuntimeError('admitted private request failed (inspect host service journal)')
        created = json.loads(result.stdout)['provider_id']
        result = subprocess.run(['incus', 'info', '--project', 'vegetableos-ci', created], capture_output=True)
        if result.returncode:
            raise RuntimeError('provider returned success without an Incus VM')
        print('IT garm: public refused; memory request queued; admitted request created an Incus VM')
    finally:
        policy.write_bytes(original)
        result = invoke({}, 'DeleteInstance', created or body['name'])
        if result.returncode:
            raise RuntimeError('test VM cleanup failed; inspect vegetableos-ci project')


if __name__ == '__main__':
    run()
