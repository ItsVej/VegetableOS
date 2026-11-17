"""Root-only shared SSH setup; descriptor-relative writes resist guest path swaps."""
import json
import os
from pathlib import Path
import pwd
import secrets
import stat
import sys


def directory(path):
    fd = os.open('/', os.O_RDONLY | os.O_DIRECTORY)
    try:
        for part in path.parts[1:]:
            try:
                os.mkdir(part, 0o755, dir_fd=fd)
            except FileExistsError:
                pass
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=fd)
            os.close(fd)
            fd = child
        return fd
    except BaseException:
        os.close(fd)
        raise


def write(fd, name, text, mode, uid, gid):
    try:
        existing = os.stat(name, dir_fd=fd, follow_symlinks=False)
        if not stat.S_ISREG(existing.st_mode) or existing.st_uid != uid or existing.st_nlink != 1:
            raise ValueError('Unsafe managed SSH file')
    except FileNotFoundError:
        pass
    temporary = '.vegetableos-ssh-' + secrets.token_hex(12)
    out = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, mode, dir_fd=fd)
    try:
        with os.fdopen(out, 'w') as file:
            file.write(text)
            file.flush()
            os.fchmod(file.fileno(), mode)
            os.fchown(file.fileno(), uid, gid)
            os.fsync(file.fileno())
        os.replace(temporary, name, src_dir_fd=fd, dst_dir_fd=fd)
        os.fsync(fd)
    finally:
        try:
            os.unlink(temporary, dir_fd=fd)
        except FileNotFoundError:
            pass


def install(payload, root=Path('/'), owner=None, administrator=0):
    user = pwd.getpwnam('ubuntu') if owner is None else None
    uid, gid = (user.pw_uid, user.pw_gid) if user else (owner, os.getgid())
    home = directory(root / 'home/ubuntu')
    try:
        if os.fstat(home).st_uid != uid:
            raise ValueError('Unsafe workspace home')
        created = False
        try:
            os.mkdir('.ssh', 0o700, dir_fd=home)
            created = True
        except FileExistsError:
            pass
        ssh = os.open('.ssh', os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=home)
        try:
            if created:
                os.fchown(ssh, uid, gid)
            if os.fstat(ssh).st_uid != uid:
                raise ValueError('Unsafe workspace SSH directory')
            os.fchmod(ssh, 0o700)
            write(ssh, 'vegetableos_ed25519', payload['private_key'], 0o600, uid, gid)
            write(ssh, 'vegetableos_ed25519.pub', payload['public_key'], 0o644, uid, gid)
        finally:
            os.close(ssh)
    finally:
        os.close(home)
    config = '''# Managed fleet identity; personal SSH configuration is preserved.
Host github.com
    Hostname ssh.github.com
    Port 443
    User git
    IdentitiesOnly yes
    StrictHostKeyChecking yes
    UserKnownHostsFile /etc/vegetableos/github_known_hosts
    ProxyCommand /usr/local/libexec/vegetableos-ssh-connect %h %p
# Decision 79: `ssh ws-NAME` reaches another workspace on any reachable node.
Host ws-*
    User ubuntu
    Port 22
    IdentitiesOnly yes
    IdentityFile /home/ubuntu/.ssh/vegetableos_ed25519
    StrictHostKeyChecking accept-new
    UserKnownHostsFile ~/.ssh/known_hosts_vegetableos
    ProxyCommand /usr/local/libexec/vegetableos-ssh-connect %h %p
Host *
    IdentityFile /home/ubuntu/.ssh/vegetableos_ed25519
    IdentityFile ~/.ssh/id_rsa
    IdentityFile ~/.ssh/id_ecdsa
    IdentityFile ~/.ssh/id_ecdsa_sk
    IdentityFile ~/.ssh/id_ed25519
    IdentityFile ~/.ssh/id_ed25519_sk
'''
    for parent, name, text, mode in [
        ('usr/local/libexec', 'vegetableos-ssh-connect', payload['proxy'], 0o755),
        ('etc/vegetableos', 'github_known_hosts', payload['known_hosts'], 0o644),
        ('etc/ssh/ssh_config.d', '50-vegetableos-git.conf', config, 0o644),
    ]:
        fd = directory(root / parent)
        try:
            info = os.fstat(fd)
            if info.st_uid != administrator or info.st_mode & 0o022:
                raise ValueError('Unsafe system SSH directory')
            write(fd, name, text, mode, administrator, os.getgid())
        finally:
            os.close(fd)


if __name__ == '__main__':
    install(json.load(sys.stdin))
