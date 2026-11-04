#!/usr/bin/env python3
"""Install a host-validated revision. Fixed code, JSON on stdin; no guest paths from the owner.

Locations and offline verification limits: docs/runbooks/skills-instructions.md.
All filesystem traversal uses directory descriptors and O_NOFOLLOW: a hostile guest
cannot redirect privileged writes through symlinked home directories.
"""
import json
import os
import pathlib
import sys
import shutil
import stat
import time
import pwd

HOME = "/home/ubuntu"


def home_owner():
    user = pwd.getpwnam("ubuntu")
    return user.pw_uid, user.pw_gid


def directory(path):
    fd = os.open('/', os.O_RDONLY | os.O_DIRECTORY)
    current = ""
    try:
        for part in pathlib.PurePosixPath(path).parts[1:]:
            current += "/" + part
            created = False
            try:
                os.mkdir(part, 0o755, dir_fd=fd)
                created = True
            except FileExistsError:
                pass
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=fd)
            if created:
                os.fchmod(child, 0o755)
                if current == HOME or current.startswith(HOME + "/"):
                    os.fchown(child, *home_owner())
            os.close(fd)
            fd = child
        return fd
    except BaseException:
        os.close(fd)
        raise


def write(path, content):
    parent, name = path.rsplit('/', 1)
    fd = directory(parent)
    try:
        # Unlink before create; never follow a pre-existing symlink or hard link.
        try:
            os.unlink(name, dir_fd=fd)
        except FileNotFoundError:
            pass
        out = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644, dir_fd=fd)
        os.fchmod(out, 0o644)
        with os.fdopen(out, 'w') as stream:
            stream.write(content)
    finally:
        os.close(fd)


def remove_or_displace(fd, name):
    try:
        info = os.stat(name, dir_fd=fd, follow_symlinks=False)
        if stat.S_ISLNK(info.st_mode):
            os.unlink(name, dir_fd=fd)
        else:
            os.rename(name, '.veg-displaced-' + str(time.time_ns()) + '-' + name,
                      src_dir_fd=fd, dst_dir_fd=fd)
    except FileNotFoundError:
        pass


def link(path, target):
    parent, name = path.rsplit('/', 1)
    fd = directory(parent)
    try:
        remove_or_displace(fd, name)
        os.symlink(target, name, dir_fd=fd)
    finally:
        os.close(fd)


def optional_link(path, target, warnings):
    try:
        link(path, target)
    except OSError:
        warnings.append('home or workspace link unavailable')


def install(config):
    warnings = []
    root = '/etc/vegetableos/fleet-instructions'
    # Built-in guidance is immutable template content, always included verbatim.
    builtin = pathlib.Path('/usr/share/vegetableos/AGENTS.md').read_text()
    write(root + '/AGENTS.md', builtin + '\n\n## Owner fleet instructions\n\n' + config['agents'])
    optional_link('/workspace/AGENTS.md', root + '/AGENTS.md', warnings)
    optional_link('/workspace/CLAUDE.md', root + '/AGENTS.md', warnings)
    clients = [('/usr/local/bin/codex', '/home/ubuntu/.codex/AGENTS.md', '/home/ubuntu/.agents/skills'),
               ('/usr/local/bin/claude', '/home/ubuntu/.claude/CLAUDE.md', '/home/ubuntu/.claude/skills'),
               ('/usr/local/bin/opencode', '/home/ubuntu/.config/opencode/AGENTS.md', '/home/ubuntu/.config/opencode/skills')]
    destinations = ['/etc/vegetableos/skills']
    for binary, instructions, skills in clients:
        if pathlib.Path(binary).exists():
            optional_link(instructions, root + '/AGENTS.md', warnings)
            destinations.append(skills)
            if binary == '/usr/local/bin/codex':
                destinations.append('/home/ubuntu/.codex/skills')
    # Dedicated managed namespace; never delete unrelated local or catalog skills.
    for destination in destinations:
        try:
            fd = directory(destination)
        except OSError:
            if destination.startswith('/etc/'):
                raise
            warnings.append('home skills directory unavailable')
            continue
        try:
            for name in os.listdir(fd):
                if name.startswith('fleet-'):
                    remove_or_displace(fd, name)
        except OSError:
            if destination.startswith('/etc/'):
                raise
            warnings.append('home skills cleanup unavailable')
        finally:
            os.close(fd)
    fd = directory(root)
    try:
        try:
            shutil.rmtree('content', dir_fd=fd)
        except FileNotFoundError:
            pass
    finally:
        os.close(fd)
    for skill in config['skills']:
        if not skill['enabled']:
            continue
        # Commit paths are immutable, bounded, and validated on the host.
        target = root + '/content/' + skill['name'] + '/' + skill['commit']
        for name, content in skill['files'].items():
            write(target + '/' + name, content)
        for destination in destinations:
            if destination.startswith('/etc/'):
                link(destination + '/fleet-' + skill['name'], target)
            else:
                optional_link(destination + '/fleet-' + skill['name'], target, warnings)
    print(json.dumps({'warnings': sorted(set(warnings))}))


if __name__ == '__main__':
    install(json.load(sys.stdin))
