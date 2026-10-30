#!/usr/bin/env python3
"""Configure the guest-local container daemon and offline infrastructure defaults."""
import json
import pathlib
import shutil
import subprocess
import sys

from build import verify_hello_world

# Wrappers also apply to non-shell invocations and root. These are defaults,
# not an isolation boundary: the workspace account controls its whole guest.
OFFLINE_ENV = {
    'terraform': {'CHECKPOINT_DISABLE': '1'},
    'tofu': {'CHECKPOINT_DISABLE': '1'},
    'sops': {'SOPS_DISABLE_VERSION_CHECK': 'true'},
    'trivy': {
        'TRIVY_SKIP_DB_UPDATE': 'true', 'TRIVY_SKIP_JAVA_DB_UPDATE': 'true',
        'TRIVY_OFFLINE_SCAN': 'true', 'TRIVY_SKIP_CHECK_UPDATE': 'true',
        'TRIVY_SKIP_VERSION_CHECK': 'true', 'TRIVY_DISABLE_TELEMETRY': 'true',
        'TRIVY_SKIP_VEX_REPO_UPDATE': 'true',
    },
}
DAEMON = {'bridge': 'none', 'iptables': False, 'ip6tables': False,
          'ip-forward': False, 'ip-masq': False, 'userland-proxy': False}


def install(root, definition):
    def write(relative, content):
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
        return path

    write('etc/docker/daemon.json', json.dumps(DAEMON, indent=2) + '\n')
    # Start only the Unix socket at boot; its first request starts Docker and containerd.
    # Pin both the inherited socket and daemon argv.
    write('etc/systemd/system/docker.socket.d/vegetableos.conf',
          '[Socket]\nListenStream=\nListenStream=/run/docker.sock\nSocketMode=0660\nSocketGroup=docker\n')
    write('etc/systemd/system/docker.service.d/vegetableos.conf',
          '[Service]\nExecStart=\nExecStart=/usr/bin/dockerd -H fd:// --containerd=/run/containerd/containerd.sock\n')
    subprocess.run(['chroot', str(root), 'usermod', '-aG', 'docker', 'ubuntu'], check=True)
    subprocess.run(['chroot', str(root), 'systemctl', 'disable',
                    'docker.service', 'containerd.service'], check=True)
    subprocess.run(['chroot', str(root), 'systemctl', 'enable', 'docker.socket'], check=True)
    for tool, env in OFFLINE_ENV.items():
        binary = root / 'usr/local/bin' / tool
        actual = root / 'usr/local/libexec' / tool
        actual.parent.mkdir(parents=True, exist_ok=True)
        binary.rename(actual)
        content = '#!/bin/sh\n' + ''.join(f'export {key}={value}\n' for key, value in env.items())
        content += f'exec /usr/local/libexec/{tool} "$@"\n'
        binary.write_text(content)
        binary.chmod(0o755)
    # No global provider mirror/cache, credentials, remote Ansible inventory,
    # kubeconfig, Helm repository, SOPS recipient or age identity is provisioned.
    write('etc/ansible/hosts', '# Local playbooks only; no remote inventory is provisioned.\nlocalhost ansible_connection=local\n')
    for home in ('home/ubuntu', 'root', 'etc/skel'):
        write(home + '/.docker/config.json', '{"cliPluginsExtraDirs": [], "plugins": {}}\n')
    verify_hello_world(json.loads((definition / 'template.json').read_text()), definition)
    share = root / 'usr/share/vegetableos'
    share.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(definition / 'assets/hello-world.tar', share / 'hello-world.tar')
    asset = json.loads((definition / 'template.json').read_text())['hello_world']
    write('usr/share/vegetableos/hello-world.json', json.dumps(asset, indent=2) + '\n')
    subprocess.run(['chroot', str(root), 'chown', '-R', 'ubuntu:ubuntu', '/home/ubuntu/.docker'], check=True)


if __name__ == '__main__':
    install(pathlib.Path(sys.argv[1]), pathlib.Path('/definition'))
