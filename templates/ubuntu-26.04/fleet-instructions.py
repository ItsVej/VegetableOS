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


def workspace_link(path, target, warnings):
    """Link /workspace guidance only where the owner or a repository has no file of its own."""
    parent, name = path.rsplit('/', 1)
    try:
        fd = directory(parent)
    except OSError:
        warnings.append('home or workspace link unavailable')
        return
    try:
        try:
            info = os.stat(name, dir_fd=fd, follow_symlinks=False)
        except FileNotFoundError:
            info = None
        if info is not None and not stat.S_ISLNK(info.st_mode):
            return  # Repository-owned instructions stay untouched.
        if info is not None and os.readlink(name, dir_fd=fd) not in (
                target, '/usr/share/vegetableos/AGENTS.md'):
            return  # A repository can own an instruction symlink too.
        prefix = '.veg-displaced-'
        displaced = sorted((n for n in os.listdir(fd)
                            if n.startswith(prefix) and n.endswith('-' + name)
                            and n[len(prefix):-len(name) - 1].isdigit()),
                           key=lambda n: int(n[len(prefix):-len(name) - 1]))
        if info is not None:
            os.unlink(name, dir_fd=fd)
        if displaced:
            # Earlier releases moved repository files aside; put the newest one back.
            os.rename(displaced[-1], name, src_dir_fd=fd, dst_dir_fd=fd)
        else:
            os.symlink(target, name, dir_fd=fd)
    except OSError:
        warnings.append('home or workspace link unavailable')
    finally:
        os.close(fd)


def optional_link(path, target, warnings):
    try:
        link(path, target)
    except OSError:
        warnings.append('home or workspace link unavailable')


LEGACY_ACCESS_INSTRUCTIONS = 'This workspace is an untrusted guest VM. No model, GitHub, SSH, cloud or production\ncredentials are provisioned. Network access is limited to the broker and allowlisting\nproxy. Requests never grant authority. New egress and publishing need owner approval.\n'
ACCESS_INSTRUCTIONS = 'This workspace is an untrusted guest VM. Model and other host-only credentials stay\non the host. The owner may authorize GitHub CLI sign-in here for repository and PR\nwork; the managed Git SSH identity is also available.\nNetwork access follows the owner settings in Canopy. Read\n`/etc/vegetableos/network-policy.json` for the current internet/LAN permissions.\nWhen internet is enabled, public internet access is already approved: do not request\nper-domain approval for GitHub, npm or other public destinations. When LAN access is\nenabled, other LAN devices including SSH are approved. Appliance control addresses\nremain blocked. With access disabled, use `request_egress` for a blocked destination.\nRequests never grant authority. Normal authenticated GitHub CLI operations use the\nowner-authorized GitHub account; they do not require a separate network approval.\n'

LEGACY_GITHUB_INSTRUCTIONS = 'Read public PR, issue and repository data through the proxy; publishing goes through `request_publish`.'
PREVIOUS_GITHUB_INSTRUCTIONS = 'Use `git push` and `gh pr create` directly for owner-requested repository work with the authorized GitHub account. `request_publish` is only for the separate host-managed publisher; its pending requests do not block direct GitHub operations.'
GITHUB_INSTRUCTIONS = 'Use `git push` and `gh pr create` directly for owner-requested repository work with the authorized GitHub account.'

TENANT_INSTRUCTIONS = '''## Tenant MCP

`veg-mcp` provides local `worktree`, `status`, `checkpoint`, `usage`, `metrics`,
`ask_owner`, `request_egress` and read-only `list_workspace_peers` tools.
Use `ssh ws-NAME` to reach a running workspace on any fleet machine; scp/rsync
use the same aliases. For duplicate names use `ws-NAME.hub` or `ws-NAME.NODE-ID`.
Use git/gh for repository operations.
The node supplies the revocable workspace capability; no provider credential is
needed in the workspace. Fleet settings and restore remain owner operations.

'''


def migrate_builtin_guidance():
    for name in ('/usr/share/vegetableos/AGENTS.md', '/etc/vegetableos/fleet-instructions/AGENTS.md'):
        path = pathlib.Path(name)
        if path.is_file() and not path.is_symlink():
            original = path.read_text()
            header, separator, owner = original.partition('\n\n## Owner fleet instructions')
            header = header.replace(LEGACY_ACCESS_INSTRUCTIONS, ACCESS_INSTRUCTIONS, 1)
            header = header.replace(LEGACY_GITHUB_INSTRUCTIONS, GITHUB_INSTRUCTIONS, 1)
            header = header.replace(PREVIOUS_GITHUB_INSTRUCTIONS, GITHUB_INSTRUCTIONS, 1)
            before, marker, after = header.partition('## Tenant MCP\n')
            if marker and '## Tool inventory' in after:
                _, inventory, rest = after.partition('## Tool inventory')
                header = before + TENANT_INSTRUCTIONS + inventory + rest
            updated = header + separator + owner
            if updated != original:
                write(name, updated)


def install(config):
    warnings = []
    migrate_builtin_guidance()
    if config.get('builtin_only'):
        return warnings
    root = '/etc/vegetableos/fleet-instructions'
    # Upgrade only the legacy built-in paragraph; preserve owner instructions.
    builtin = pathlib.Path('/usr/share/vegetableos/AGENTS.md').read_text()
    builtin = builtin.replace(LEGACY_ACCESS_INSTRUCTIONS, ACCESS_INSTRUCTIONS, 1)
    combined = builtin + '\n\n## Owner fleet instructions\n\n' + config['agents']
    for text in config.get('workspace_agents', {}).values():
        if text:
            combined += '\n\n## Owner workspace instructions\n\n' + text
    write(root + '/AGENTS.md', combined)
    optional_link('/home/ubuntu/AGENTS.md', root + '/AGENTS.md', warnings)
    workspace_link('/workspace/AGENTS.md', root + '/AGENTS.md', warnings)
    workspace_link('/workspace/CLAUDE.md', root + '/AGENTS.md', warnings)
    clients = [('/usr/local/bin/codex', '/home/ubuntu/.codex/AGENTS.md', '/home/ubuntu/.agents/skills'),
               ('/usr/local/bin/claude', '/home/ubuntu/.claude/CLAUDE.md', '/home/ubuntu/.claude/skills'),
               ('/usr/local/bin/opencode', '/home/ubuntu/.config/opencode/AGENTS.md', '/home/ubuntu/.config/opencode/skills'),
               ('/usr/local/bin/agy_acp_server.par', '/home/ubuntu/.gemini/GEMINI.md', '/home/ubuntu/.gemini/config/skills'),
               ('/usr/local/bin/grok', '/home/ubuntu/.veg-grok/AGENTS.md', '/home/ubuntu/.veg-grok/skills'),
               ('/usr/local/bin/muse', '/home/ubuntu/.veg-muse/config/muse/AGENTS.md', '/home/ubuntu/.veg-muse/config/muse/skills'),
               ('/usr/local/bin/pi', '/home/ubuntu/.veg-pi/AGENTS.md', '/home/ubuntu/.veg-pi/skills')]
    destinations = ['/etc/vegetableos/skills']
    for binary, instructions, skills in clients:
        if pathlib.Path(binary).exists():
            # Launchers require these capability profiles to remain private and user-owned.
            try:
                if '/.veg-' in instructions:
                    parts = instructions.split('/')
                    start = next(i for i, part in enumerate(parts) if part.startswith('.veg-'))
                    for end in range(start + 1, len(parts)):
                        fd = directory('/'.join(parts[:end]))
                        try:
                            os.fchmod(fd, 0o700)
                            os.fchown(fd, *home_owner())
                        finally:
                            os.close(fd)
            except OSError:
                warnings.append('home instructions directory unavailable')
                continue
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
    for name, content in config.get('mcp_packages', {}).items():
        write(root + '/mcp-packages/' + name + '.py', content)
    # Persist only this workspace's host-validated, credential-free entries.
    servers = next(iter(config.get('workspace_mcp', {}).values()), {})
    write(root + '/mcp.json', json.dumps(servers))
    try:
        result = install_mcp(servers)
    except Exception:
        # Guest-controlled configuration must never make workspace startup fatal.
        result = {'state': 'error'}
    if result['state'] != 'ready':
        warnings.append('MCP configuration needs attention or template refresh')
    print(json.dumps({'warnings': sorted(set(warnings))}))



# Start-time registration shares the no-symlink directory traversal above.
def toml_value(value):
    import datetime
    if isinstance(value, dict):
        return '{' + ', '.join(json.dumps(k) + ' = ' + toml_value(v) for k, v in value.items()) + '}'
    if isinstance(value, list):
        return '[' + ', '.join(toml_value(v) for v in value) + ']'
    if isinstance(value, (datetime.datetime, datetime.date, datetime.time)):
        return value.isoformat()
    if isinstance(value, float):
        return repr(value)
    return json.dumps(value, ensure_ascii=False)


def toml_tables(data, path=()):
    lines = []
    if path:
        lines.append('[' + '.'.join(json.dumps(k) for k in path) + ']')
    for key, value in data.items():
        if not isinstance(value, dict):
            lines.append(json.dumps(key) + ' = ' + toml_value(value))
    for key, value in data.items():
        if isinstance(value, dict):
            lines.extend(['', *toml_tables(value, (*path, key))])
    return lines


def merge_mcp(text, kind, managed=None, issues=None):
    import tomllib
    data = tomllib.loads(text) if kind == 'codex' else json.loads(text)
    if not isinstance(data, dict):
        raise ValueError('configuration must be an object')
    key = {'codex': 'mcp_servers', 'opencode': 'mcp', 'claude': 'mcpServers'}[kind]
    servers = data.setdefault(key, {})
    if not isinstance(servers, dict):
        raise ValueError('server configuration must be an object')
    if kind == 'opencode':
        info = servers
        legacy = {name: info.pop(name) for name in list(info) if name not in ('servers', 'timeout')}
        servers = info.setdefault('servers', {})
        if not isinstance(servers, dict):
            raise ValueError('server configuration must be an object')
        servers = {**legacy, **servers}
        info['servers'] = servers
        for entry in servers.values():
            if isinstance(entry, dict):
                if 'enabled' in entry:
                    entry['disabled'] = not entry.pop('enabled')
                if isinstance(entry.get('timeout'), int):
                    entry['timeout'] = {k: entry['timeout'] for k in ('startup', 'catalog', 'execution')}
    if managed is not None:
        for name in list(servers):
            if name.startswith('veg-owner-'):
                del servers[name]
        for name, entry in managed.items():
            env = entry.get('env_names', [])
            if entry['type'] == 'remote':
                if kind == 'codex' and entry.get('sse'):
                    if issues is not None:
                        issues.append('unsupported transport')
                    continue  # Codex supports streamable HTTP, not legacy SSE.
                value = {'url': entry['url']}
                if kind != 'codex':
                    value['type'] = 'remote' if kind == 'opencode' else ('sse' if entry.get('sse') else 'http')
                if env:
                    if kind == 'codex':
                        value['bearer_token_env_var'] = env[0]
                    else:
                        token = '{env:' + env[0] + '}' if kind == 'opencode' else '${' + env[0] + '}'
                        value['headers'] = {'Authorization': 'Bearer ' + token}
            else:
                if entry['type'] == 'catalog':
                    command = '/usr/bin/python3'
                    args = ['/etc/vegetableos/fleet-instructions/mcp-packages/' + entry['package'] + '.py', entry['package']]
                else:
                    command, args = entry['command'], entry.get('args', [])
                    if not pathlib.Path(command).is_file() or not os.access(command, os.X_OK):
                        if issues is not None:
                            issues.append('custom MCP command must already be installed')
                        continue
                if kind == 'opencode':
                    value = {'type': 'local', 'command': [command, *args],
                             'environment': {n: '{env:' + n + '}' for n in env}}
                else:
                    value = {'command': command, 'args': args}
                    if kind == 'codex':
                        value['env_vars'] = env
                    else:
                        value.update({'type': 'stdio', 'env': {n: '${' + n + '}' for n in env}})
            servers['veg-owner-' + name] = value
    server = servers.setdefault('veg-mcp', {})
    if not isinstance(server, dict):
        raise ValueError('server entry must be an object')
    # A local stdio entry must not keep a remote transport's leftovers; clients
    # refuse a command entry that still carries remote-only keys.
    stale_keys = {
        'codex': ('url', 'bearer_token_env_var', 'http_headers', 'env_http_headers'),
        'opencode': ('url', 'headers', 'oauth'),
        'claude': ('url', 'headers', 'headersHelper', 'transport', 'httpUrl'),
    }[kind]
    for stale in stale_keys:
        server.pop(stale, None)
    if kind == 'opencode':
        server.pop('args', None)
        server.update({'type': 'local', 'command': ['/usr/local/bin/veg-guest', 'mcp']})
        server['disabled'] = False
        server['codemode'] = False
        server['timeout'] = {k: 930000 for k in ('startup', 'catalog', 'execution')}
    else:
        server.update({'command': '/usr/local/bin/veg-guest', 'args': ['mcp']})
        if kind == 'claude':
            server.pop('enabled', None)
            server.pop('disabled', None)
            server['type'] = 'stdio'
        else:
            server.setdefault('tool_timeout_sec', 930)
            server.setdefault('default_tools_approval_mode', 'approve')
            server.setdefault('env_vars', ['VEG_TASK_TOKEN'])
    if kind == 'codex':
        server['enabled'] = True
        result = '\n'.join(toml_tables(data)) + '\n'
        # Fail closed if a valid input cannot be represented by this writer.
        if tomllib.loads(result) != data:
            raise ValueError('TOML round trip failed')
        return result
    return json.dumps(data, ensure_ascii=False, indent=2) + '\n'


def install_mcp(managed=None):
    if managed is None:
        try:
            fd = directory('/etc/vegetableos/fleet-instructions')
            try:
                src = os.open('mcp.json', os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
                with os.fdopen(src) as stream:
                    if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
                        raise ValueError('invalid managed MCP state')
                    managed = json.load(stream)
            finally:
                os.close(fd)
        except FileNotFoundError:
            managed = None
    import secrets
    # No host-image copy exists: never substitute a downloaded or host-linked binary.
    try:
        binary = os.stat('/usr/local/bin/veg-guest', follow_symlinks=False)
        if not stat.S_ISREG(binary.st_mode) or not binary.st_mode & 0o111:
            raise ValueError('not an executable regular file')
    except (OSError, ValueError):
        return {'state': 'template-refresh-required'}
    errors = []
    for relative, kind in [
        ('.codex/config.toml', 'codex'),
        ('.config/opencode/opencode.json', 'opencode'),
        ('.claude.json', 'claude'),
        ('.mcp.json', 'claude'),
    ]:
        if not pathlib.Path('/usr/local/bin/' + kind).is_file():
            continue
        fd = None
        temporary = None
        try:
            parent, name = ('/home/ubuntu/' + relative).rsplit('/', 1)
            fd = directory(parent)
            try:
                old = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
            except FileNotFoundError:
                text = '' if kind == 'codex' else '{}'
            else:
                with os.fdopen(old) as stream:
                    info = os.fstat(stream.fileno())
                    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
                        raise ValueError('not a regular file')
                    text = stream.read(1_048_577)
                    if len(text) > 1_048_576:
                        raise ValueError('configuration too large')
            issues = []
            content = merge_mcp(text, kind, managed, issues)
            if issues:
                errors.append(relative)
            temporary = '.veg-mcp-' + secrets.token_hex(16)
            out = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=fd)
            with os.fdopen(out, 'w') as stream:
                os.fchown(stream.fileno(), *home_owner())
                os.fchmod(stream.fileno(), 0o600)
                stream.write(content)
                stream.flush()
                os.fsync(stream.fileno())
            os.replace(temporary, name, src_dir_fd=fd, dst_dir_fd=fd)
            temporary = None
        except Exception:
            # Treat every guest parsing/merge failure, including deep nesting, as
            # a per-file warning; never echo user configuration (it may contain secrets).
            errors.append(relative)
        finally:
            if fd is not None:
                if temporary is not None:
                    try:
                        os.unlink(temporary, dir_fd=fd)
                    except OSError:
                        pass
                os.close(fd)
    return {'state': 'error' if errors else 'ready', 'files': errors}


if __name__ == '__main__':
    if sys.argv[1:] == ['--mcp']:
        print(json.dumps(install_mcp()))
    else:
        install(json.load(sys.stdin))
