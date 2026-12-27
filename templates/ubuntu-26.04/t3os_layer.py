#!/usr/bin/env python3
"""Install the pinned upstream pingdotgg/t3os guest layer with VegetableOS adaptations.

Only the explicitly allowlisted guest-UX files (per-session Xvnc screens, desktop MCP,
shell hooks, XDG/Openbox theme, and safe kernel/ulimit tuning) are extracted from the
SHA-256-locked upstream tarball. Bare-metal installer, host firewall, Tailscale, hardware
watchdog, 26.10 edge kernel, Google Chrome, and direct-update files are excluded.
"""
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import tarfile

BRAVE_LAUNCHER = '/opt/brave.com/brave/brave'
BROWSER_WRAPPER = '/usr/local/lib/t3os/t3os-browser'
DEFINITION = pathlib.Path(__file__).resolve().parent
APPROVED_LICENSE_PATH = DEFINITION / 'assets/t3os.LICENSE'

# Every file under stick/root/ in upstream pingdotgg/t3os is classified into either
# ALLOWLIST (installed into VegetableOS workspaces) or EXCLUDED (host/bare-metal/Chrome/updater).
# Unclassified files fail closed so upstream additions are consciously reviewed on sync.
ALLOWLIST = {
    'etc/claude-code/managed-settings.json': 0o644,
    'etc/gtk-3.0/settings.ini': 0o644,
    'etc/gtk-4.0/settings.ini': 0o644,
    'etc/security/limits.d/90-t3os.conf': 0o644,
    'etc/sysctl.d/90-t3os.conf': 0o644,
    'etc/systemd/user.conf.d/90-t3os.conf': 0o644,
    'etc/systemd/user/t3os-display.service': 0o644,
    'etc/systemd/user/t3os-panel.service': 0o644,
    'etc/systemd/user/t3os-space-.slice.d/90-limit.conf': 0o644,
    'etc/systemd/user/t3os-spaced.service': 0o644,
    'etc/systemd/user/t3os-wm.service': 0o644,
    'etc/tmpfiles.d/t3os-spaces.conf': 0o644,
    'etc/xdg/t3os/Xresources': 0o644,
    'etc/xdg/t3os/openbox-menu.xml': 0o644,
    'etc/xdg/t3os/tint2rc': 0o644,
    'usr/local/bin/google-chrome': 0o755,
    'usr/local/bin/t3os-space': 0o755,
    'usr/local/lib/t3os/agent-shell.sh': 0o644,
    'usr/local/lib/t3os/desktop_mcp.py': 0o644,
    'usr/local/lib/t3os/panel': 0o755,
    'usr/local/lib/t3os/release': 0o755,
    'usr/local/lib/t3os/wait_button.py': 0o644,
    'usr/local/share/applications/t3os-chrome.desktop': 0o644,
    'usr/local/share/fonts/t3os/IBMPlexSansCondensed-Medium.ttf': 0o644,
    'usr/local/share/fonts/t3os/OFL-IBMPlexSansCondensed.txt': 0o644,
    'usr/local/share/fonts/t3os/OFL-SpecialGothicExpandedOne.txt': 0o644,
    'usr/local/share/fonts/t3os/SpecialGothicExpandedOne-Regular.ttf': 0o644,
    'usr/local/share/t3os/desktop.png': 0o644,
    'usr/local/share/themes/t3os/openbox-3/close.xbm': 0o644,
    'usr/local/share/themes/t3os/openbox-3/iconify.xbm': 0o644,
    'usr/local/share/themes/t3os/openbox-3/max.xbm': 0o644,
    'usr/local/share/themes/t3os/openbox-3/max_toggled.xbm': 0o644,
    'usr/local/share/themes/t3os/openbox-3/themerc': 0o644,
    'usr/share/glib-2.0/schemas/90_t3os.gschema.override': 0o644,
}

# Install the upstream per-display browser wrapper under /usr/local/lib/t3os/t3os-browser
# instead of shadowing /usr/local/bin/google-chrome.
DEST_OVERRIDES = {
    'usr/local/bin/google-chrome': BROWSER_WRAPPER.lstrip('/'),
}

EXCLUDED = frozenset({
    'etc/apt/apt.conf.d/52t3os-kernel',
    'etc/apt/apt.conf.d/53t3os-apps',
    'etc/apt/preferences.d/no-snapd',
    'etc/apt/preferences.d/t3os-kernel',
    'etc/apt/sources.list.d/t3os-kernel.sources',
    'etc/chrony/sources.d/t3os-cloudflare.sources',
    'etc/cloud/cloud.cfg.d/99-t3os.cfg',
    'etc/codex/hooks.json',
    'etc/gai.conf',
    'etc/modprobe.d/90-t3os-mt7925.conf',
    'etc/needrestart/conf.d/90-t3os.conf',
    'etc/networkd-dispatcher/routable.d/50-t3os-wifi-powersave',
    'etc/ssh/sshd_config.d/00-t3os.conf',
    'etc/systemd/logind.conf.d/90-t3os.conf',
    'etc/systemd/sleep.conf.d/90-t3os.conf',
    'etc/systemd/system.conf.d/90-t3os.conf',
    'etc/systemd/system/chrony-wait.service.d/90-t3os.conf',
    'etc/systemd/system/cpu-performance.service',
    'etc/systemd/system/hw-watchdog-load.service',
    'etc/systemd/system/net-watchdog.service',
    'etc/systemd/system/net-watchdog.timer',
    'etc/systemd/system/setvtrgb.service.d/90-t3os.conf',
    'etc/systemd/system/t3os-firewall.service',
    'etc/systemd/system/t3os-firstboot.service',
    'etc/systemd/system/t3os-kernel-check.service',
    'etc/systemd/system/t3os-tailscale.service',
    'etc/systemd/system/t3os-wifi.service',
    'etc/systemd/user/t3os-update-agents.service',
    'etc/systemd/user/t3os-update-agents.timer',
    'etc/t3os/AGENTS.md',
    'etc/t3os/firewall.nft',
    'etc/t3os/vtrgb',
    'etc/tmpfiles.d/90-t3os-battery.conf',
    'etc/udev/rules.d/90-t3os-apple-ssd.rules',
    'etc/update-motd.d/01-t3os',
    'usr/local/bin/t3os',
    'usr/local/bin/t3os-update-agents',
    'usr/local/lib/t3os/clock.py',
    'usr/local/lib/t3os/console',
    'usr/local/lib/t3os/packages.sh',
    'usr/local/lib/t3os/storage.sh',
    'usr/local/sbin/net-watchdog',
    'usr/local/sbin/t3os-desktop-setup',
    'usr/local/sbin/t3os-firstboot',
    'usr/local/sbin/t3os-kernel-check',
    'usr/local/sbin/t3os-tailscale-join',
    'usr/local/sbin/t3os-wifi',
    'usr/local/share/applications/com.google.Chrome.desktop',
})

assert not (ALLOWLIST.keys() & EXCLUDED), 't3os path cannot be both allowlisted and excluded'

USER_UNITS = (
    't3os-display.service',
    't3os-wm.service',
    't3os-panel.service',
    't3os-spaced.service',
)

# Secret-free runtime generator so the shipped template never embeds a VNC password.
ENSURE_VNCPASSWD = """#!/usr/bin/python3
\"\"\"Generate a local loopback-only VNC password on first start if absent.\"\"\"
import os
import pathlib
import secrets
import subprocess

path = pathlib.Path.home() / '.config/t3os/vncpasswd'
if path.is_file() and path.stat().st_size >= 8:
    raise SystemExit(0)
path.parent.mkdir(parents=True, exist_ok=True)
alphabet = 'abcdefghijkmnopqrstuvwxyz23456789'
password = ''.join(secrets.choice(alphabet) for _ in range(8))
encoded = subprocess.run(['/usr/bin/vncpasswd', '-f'], input=password.encode(),
                         capture_output=True, check=True).stdout
tmp = path.with_suffix('.tmp')
fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
try:
    with os.fdopen(fd, 'wb') as stream:
        stream.write(encoded)
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(tmp, path)
except BaseException:
    tmp.unlink(missing_ok=True)
    raise
"""

CODEX_MANAGED_CONFIG = """# Managed by VegetableOS t3os guest layer; keeps ~/.codex/config.toml broker provider settings intact.
[features]
shell_snapshot = false

[shell_environment_policy.set]
BASH_ENV = "/usr/local/lib/t3os/agent-shell.sh"
T3OS_AGENT = "codex"

[mcp_servers.desktop]
command = "/usr/bin/python3"
args = ["/usr/local/lib/t3os/desktop_mcp.py"]
default_tools_approval_mode = "approve"
"""


def sha256_file(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def adapt_browser_wrapper(raw):
    text = raw.decode('utf-8')
    target = 'exec /usr/bin/google-chrome-stable "$@"'
    replacement = f'exec {BRAVE_LAUNCHER} "$@"'
    if text.count(target) != 1:
        raise ValueError('google-chrome wrapper exec target changed upstream')
    return text.replace(target, replacement, 1).encode('utf-8')


def adapt_t3os_space(raw):
    text = raw.decode('utf-8')
    target = (
        'def tailscale_serve(*args: str) -> str:\n'
        '    # The screen still works over SSH if Tailscale is missing or does not answer.\n'
        '    with contextlib.suppress(FileNotFoundError, subprocess.TimeoutExpired):\n'
        '        return subprocess.run(["tailscale", "serve", *args], capture_output=True, text=True, timeout=5).stdout\n'
        '    return ""\n'
    )
    replacement = (
        'def tailscale_serve(*args: str) -> str:\n'
        '    # VegetableOS enforces Cloudflare Access / owner SSH; never configure Tailscale forwarding.\n'
        '    return ""\n'
    )
    if text.count(target) != 1:
        raise ValueError('t3os-space tailscale_serve anchor changed upstream')
    return text.replace(target, replacement, 1).encode('utf-8')


def adapt_desktop_mcp(raw):
    text = raw.decode('utf-8')
    target = 'CHROME = ["google-chrome",'
    replacement = f'CHROME = ["{BROWSER_WRAPPER}",'
    if text.count(target) != 1:
        raise ValueError('desktop_mcp.py CHROME launcher anchor changed upstream')
    text = text.replace(target, replacement, 1)
    ts_target = (
        'def shared_on_tailnet(port: int) -> bool:\n'
        '    # The daemon retries failed forwards when other screens open or close.\n'
        '    try:\n'
        '        status = subprocess.check_output(["tailscale", "serve", "status", "--json"],\n'
        '                                         stderr=subprocess.DEVNULL, timeout=2)\n'
        '        return json.loads(status)["TCP"][str(port)]["TCPForward"] == f"localhost:{port}"\n'
        '    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):\n'
        '        return False\n'
    )
    ts_replacement = (
        'def shared_on_tailnet(port: int) -> bool:\n'
        '    # VegetableOS enforces Cloudflare Access / owner SSH; never query Tailscale.\n'
        '    return False\n'
    )
    if text.count(ts_target) != 1:
        raise ValueError('desktop_mcp.py shared_on_tailnet anchor changed upstream')
    text = text.replace(ts_target, ts_replacement, 1)
    hint_target = '"Could not confirm Tailscale sharing. To watch, use an SSH tunnel "'
    hint_replacement = '"To watch, use an SSH tunnel "'
    if text.count(hint_target) != 1:
        raise ValueError('desktop_mcp.py screen_info watch hint anchor changed upstream')
    text = text.replace(hint_target, hint_replacement, 1)
    return text.encode('utf-8')


def adapt_chrome_desktop(raw):
    text = raw.decode('utf-8')
    if 'Exec=google-chrome ' not in text or 'Name=Google Chrome' not in text:
        raise ValueError('t3os-chrome.desktop anchor changed upstream')
    text = text.replace('Name=Google Chrome', 'Name=Brave', 1)
    text = text.replace('Comment=Chrome ', 'Comment=Brave ', 1)
    text = text.replace('Exec=google-chrome ', f'Exec={BROWSER_WRAPPER} ', 1)
    text = text.replace('Icon=google-chrome', 'Icon=brave-browser', 1)
    return text.encode('utf-8')


def adapt_sysctl(raw):
    # Preserve crash/watcher tuning while keeping VegetableOS's exact Brave AppArmor userns lock.
    blocked = (
        'kernel.apparmor_restrict_unprivileged_userns',
        'kernel.apparmor_restrict_unprivileged_unconfined',
    )
    out = []
    removed = 0
    for line in raw.decode('utf-8').splitlines():
        stripped = line.strip()
        if any(stripped.startswith(key) for key in blocked):
            removed += 1
            continue
        out.append(line)
    if removed == 0:
        raise ValueError('expected AppArmor userns sysctl lines in upstream 90-t3os.conf')
    while out and out[-1].lstrip().startswith('#'):
        out.pop()
    out.append('# VegetableOS keeps AppArmor userns restriction enabled with an exact Brave profile.')
    if not any(line.strip().startswith('fs.inotify.max_user_watches') for line in out):
        raise ValueError('missing inotify sysctl in upstream 90-t3os.conf')
    return ('\n'.join(out) + '\n').encode('utf-8')


def adapt_claude_managed_settings(raw):
    data = json.loads(raw.decode('utf-8'))
    if data.get('env', {}).get('BASH_ENV') != '/usr/local/lib/t3os/agent-shell.sh':
        raise ValueError('managed-settings.json BASH_ENV changed upstream')
    session_start = data.get('hooks', {}).get('SessionStart')
    if not isinstance(session_start, list):
        raise ValueError('managed-settings.json SessionStart hooks changed upstream')
    kept_groups = []
    stripped_update = False
    for group in session_start:
        hooks = []
        for hook in group.get('hooks', []):
            cmd = hook.get('command', '')
            if 't3os update' in cmd:
                stripped_update = True
                continue
            hooks.append(hook)
        if hooks:
            kept_groups.append({**group, 'hooks': hooks})
    if not stripped_update or not kept_groups:
        raise ValueError('managed-settings.json SessionStart hook structure changed upstream')
    data['hooks']['SessionStart'] = kept_groups
    return (json.dumps(data, indent=2) + '\n').encode('utf-8')


def adapt_display_service(raw):
    text = raw.decode('utf-8')
    if '[Service]\n' not in text or 'ExecStart=' not in text:
        raise ValueError('t3os-display.service structure changed upstream')
    # Avoid a 30 s GPU wait loop inside VMs without GPU passthrough, and generate
    # a per-workspace loopback VNC password on first start instead of baking one.
    gpu_loop = 'for i in $(seq 60); do ls /dev/dri/renderD* >/dev/null 2>&1 && break; sleep 0.5; done; \\\n  '
    if gpu_loop not in text:
        raise ValueError('t3os-display.service GPU wait loop changed upstream')
    text = text.replace(gpu_loop, '', 1)
    text = text.replace(
        '[Service]\n',
        '[Service]\nExecStartPre=/usr/local/lib/t3os/ensure-vncpasswd\n',
        1,
    )
    return text.encode('utf-8')


ADAPTERS = {
    'usr/local/bin/google-chrome': adapt_browser_wrapper,
    'usr/local/bin/t3os-space': adapt_t3os_space,
    'usr/local/lib/t3os/desktop_mcp.py': adapt_desktop_mcp,
    'usr/local/share/applications/t3os-chrome.desktop': adapt_chrome_desktop,
    'etc/sysctl.d/90-t3os.conf': adapt_sysctl,
    'etc/claude-code/managed-settings.json': adapt_claude_managed_settings,
    'etc/systemd/user/t3os-display.service': adapt_display_service,
}


def render_openbox_rc(source_xml):
    text = source_xml
    replacements = [
        ('<name>Clearlooks</name>', '<name>t3os</name>'),
        (r'<titleLayout>.*</titleLayout>', '<titleLayout>LIMC</titleLayout>'),
        ('<name>sans</name>', '<name>IBM Plex Sans Condensed Medium</name>'),
        (r'<size>[89]</size>', '<size>11</size>'),
        ('<weight>bold</weight>', '<weight>normal</weight>'),
        ('<animateIconify>yes', '<animateIconify>no'),
        ('<number>4</number>', '<number>1</number>'),
        ('<file>menu.xml</file>', '<file>/etc/xdg/t3os/openbox-menu.xml</file>'),
        (
            '</keyboard>',
            '<keybind key="W-a"><action name="ShowMenu"><menu>root-menu</menu>'
            '<position><x>0</x><y>-28</y></position></action></keybind></keyboard>',
        ),
        (
            '</applications>',
            '<application name="*t3code*" title="T3 Code*"><maximized>yes</maximized>'
            '</application></applications>',
        ),
    ]
    for pattern, repl in replacements:
        text = re.sub(pattern, repl, text)
    if '<file>/etc/xdg/t3os/openbox-menu.xml</file>' not in text:
        raise ValueError('failed to wire openbox-menu.xml into openbox-rc.xml')
    return text


def inspect_archive(archive_path, expected_sha256=None, expected_license=None, *, verify_license=True):
    """Validate a t3os tarball and return (license_bytes, stick_root_files_dict)."""
    if expected_sha256 is not None and sha256_file(archive_path) != expected_sha256:
        raise ValueError(f'checksum mismatch for t3os archive: {archive_path}')
    license_bytes = None
    stick_root = {}
    with tarfile.open(archive_path) as archive:
        for member in archive:
            if not member.isfile():
                continue
            parts = pathlib.PurePosixPath(member.name).parts
            if not parts or '..' in parts or parts[0].startswith('/'):
                raise ValueError(f'unsafe path in t3os archive: {member.name}')
            if len(parts) == 2 and parts[1] == 'LICENSE':
                license_bytes = archive.extractfile(member).read()
            elif len(parts) >= 4 and parts[1:3] == ('stick', 'root'):
                relative = '/'.join(parts[3:])
                stick_root[relative] = archive.extractfile(member).read()
    if license_bytes is None:
        raise ValueError('missing LICENSE in t3os archive')
    if verify_license:
        approved = expected_license if expected_license is not None else APPROVED_LICENSE_PATH.read_bytes()
        if license_bytes != approved:
            raise ValueError('t3os archive LICENSE differs from approved templates/ubuntu-26.04/assets/t3os.LICENSE')
    return license_bytes, stick_root


def classify(stick_root_keys):
    found = set(stick_root_keys)
    missing_allowed = sorted(set(ALLOWLIST) - found)
    unclassified = sorted(found - set(ALLOWLIST) - EXCLUDED)
    return missing_allowed, unclassified


def verify_and_adapt(archive_path, expected_sha256=None, *, strict=True, expected_license=None):
    """Inspect tarball, enforce classification, and return (license_bytes, adapted_files)."""
    license_bytes, stick_root = inspect_archive(
        archive_path, expected_sha256, expected_license=expected_license
    )
    missing_allowed, unclassified = classify(stick_root.keys())
    if missing_allowed:
        raise ValueError(f'missing allowlisted t3os files: {missing_allowed}')
    if strict and unclassified:
        raise ValueError(f'unclassified upstream t3os files under stick/root/: {unclassified}')
    adapted = {}
    for relative, mode in ALLOWLIST.items():
        data = stick_root[relative]
        if relative in ADAPTERS:
            data = ADAPTERS[relative](data)
        dest = DEST_OVERRIDES.get(relative, relative)
        adapted[dest] = (data, mode)
    return license_bytes, adapted


def install(root, cache, lock, definition):
    artifact, = (a for a in lock['artifacts'] if 't3os' in a)
    t3os_meta = definition['t3os']
    if artifact['version'] != t3os_meta['version'] or artifact['t3os'] != t3os_meta['version']:
        raise ValueError('t3os artifact version mismatch between template.json and downloads.json')
    archive_path = cache / artifact['name']
    license_bytes, adapted = verify_and_adapt(archive_path, artifact['sha256'], strict=True)

    for relative, (data, mode) in adapted.items():
        target = root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        target.chmod(mode)

    helper = root / 'usr/local/lib/t3os/ensure-vncpasswd'
    helper.write_text(ENSURE_VNCPASSWD)
    helper.chmod(0o755)

    codex_cfg = root / 'etc/codex/managed_config.toml'
    codex_cfg.parent.mkdir(parents=True, exist_ok=True)
    codex_cfg.write_text(CODEX_MANAGED_CONFIG)
    codex_cfg.chmod(0o644)

    openbox_src = root / 'etc/xdg/openbox/rc.xml'
    openbox_dst = root / 'etc/xdg/t3os/openbox-rc.xml'
    openbox_dst.write_text(render_openbox_rc(openbox_src.read_text()))
    openbox_dst.chmod(0o644)

    history = root / 'var/lib/t3os/history.jsonl'
    history.parent.mkdir(parents=True, exist_ok=True)
    history.write_text(json.dumps({
        'kind': 'install',
        'version': t3os_meta['version'],
        'stage': 'vegetableos',
        'commit': artifact['sha256'][:12],
        'modified': False,
        'by': 'vegetableos-template',
    }) + '\n')
    history.chmod(0o644)

    doc_dir = root / 'usr/share/doc/vegetableos/t3os'
    doc_dir.mkdir(parents=True, exist_ok=True)
    (doc_dir / 'LICENSE').write_bytes(license_bytes)
    (doc_dir / 'LICENSE').chmod(0o644)

    subprocess.run(['chroot', str(root), 'glib-compile-schemas', '/usr/share/glib-2.0/schemas'], check=True)
    subprocess.run(['chroot', str(root), 'systemctl', 'mask', 'tmp.mount'], check=True)
    subprocess.run(['chroot', str(root), 'systemctl', '--global', 'enable', *USER_UNITS], check=True)
    groups = [g.split(':', 1)[0] for g in (root / 'etc/group').read_text().splitlines()]
    extra = [g for g in ('render', 'video') if g in groups]
    if extra:
        subprocess.run(['chroot', str(root), 'usermod', '-aG', ','.join(extra), 'ubuntu'], check=True)
    print(f'TEMPLATE-T3OS PASS: installed {len(adapted)} allowlisted files from t3os {t3os_meta["tag"]}', flush=True)


if __name__ == '__main__':
    definition_dir = pathlib.Path('/definition')
    install(
        pathlib.Path(sys.argv[1]),
        pathlib.Path('/work/cache'),
        json.loads((definition_dir / 'downloads.json').read_text()),
        json.loads((definition_dir / 'template.json').read_text()),
    )
