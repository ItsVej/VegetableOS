#!/usr/bin/env python3
"""Preload headless Brave and Playwright from verified packages; never run an online installer."""
import json
import pathlib
import shutil
import subprocess
import sys
import tarfile
from brave import install as install_brave

BROWSERS = '/opt/vegetableos/playwright'
REVISION = '1223'
CHROMIUM = f'{BROWSERS}/chromium-{REVISION}/chrome-linux64/chrome'
HEADLESS = f'{BROWSERS}/chromium_headless_shell-{REVISION}/chrome-headless-shell-linux64/chrome-headless-shell'
BRAVE = '/opt/brave.com/brave/brave.real'
LAUNCHER = '/opt/brave.com/brave/brave'
ENV = {'PLAYWRIGHT_BROWSERS_PATH': BROWSERS, 'PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD': '1'}


def browser_launcher(real):
    # Chromium treats switches with =values as present too. Preserve every
    # other argument verbatim, including whitespace and empty arguments.
    return f"""#!/usr/bin/python3 -I
# VegetableOS launcher; upstream Brave binary and Playwright are unmodified.
import os
import sys

# Remove switches disabling sandbox layers or moving children into the browser.
# Like Chromium on Linux, trim ASCII whitespace and accept '--' or '-' prefixes.
disabled = {{'no-sandbox', 'disable-namespace-sandbox',
            'disable-seccomp-filter-sandbox', 'disable-setuid-sandbox',
            'disable-gpu-sandbox', 'single-process', 'in-process-gpu',
            'no-zygote'}}


def switch(arg):
    arg = arg.strip(' \\t\\n\\v\\f\\r')
    return arg.split('=', 1)[0].lstrip('-') if arg.startswith('-') else None


args = [arg for arg in sys.argv[1:] if switch(arg) not in disabled]
# Chromium treats everything after a bare '--' as plain arguments, so the
# hardening switches go before it.
end = args.index('--') if '--' in args else len(args)
# Preserve Playwright/the caller's final disabled-feature list when adding ours.
features = ''
for arg in args[:end]:
    if switch(arg) == 'disable-features':
        features = arg.strip(' \\t\\n\\v\\f\\r').partition('=')[2]
# Last switches win in Chromium. These apply to all package/channel entrypoints.
hardening = ['--disable-breakpad', '--disable-crash-reporter',
             '--disable-background-networking', '--disable-component-update',
             '--disable-domain-reliability', '--disable-sync', '--no-pings',
             '--metrics-recording-only', '--no-first-run', '--no-default-browser-check',
             '--disable-features=' + (features + ',' if features else '') + 'BraveP3A,BraveStats,BraveWebDiscovery,OptimizationHints,MediaRouter']
os.environ['CHROME_VERSION_EXTRA'] = 'stable'
os.execv({real!r}, [{real!r}, *args[:end], *hardening, *args[end:]])
"""


def install(root, cache, artifacts):
    modules = root / 'usr/local/lib/node_modules'
    for artifact in artifacts:
        name = artifact.get('browser')
        if not name:
            continue
        source = cache / artifact['name']
        if name in ('playwright', 'playwright-core'):
            destination = modules / name
            destination.mkdir(parents=True)
            with tarfile.open(source) as archive:
                for member in archive.getmembers():
                    assert member.name.startswith('package/'), member.name
                    member.name = member.name.removeprefix('package/')
                    if member.name:
                        archive.extract(member, destination, filter='data')
            assert json.loads((destination / 'package.json').read_text())['version'] == artifact['version']
    # Node's ESM resolver ignores NODE_PATH. Root ancestor links let both import
    # and require resolve from arbitrary directories; a project's local pin wins.
    ancestors = root / 'node_modules'
    ancestors.mkdir()
    for name in ('playwright', 'playwright-core'):
        (ancestors / name).symlink_to('/usr/local/lib/node_modules/' + name)
    binary = root / 'usr/local/bin/playwright'
    node, = (a['version'] for a in artifacts if a.get('runtime') == 'node')
    binary.write_text('#!/bin/sh\nexport PLAYWRIGHT_BROWSERS_PATH=' + BROWSERS + '\nexport PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1\nexec /home/ubuntu/.volta/tools/image/node/' + node + '/bin/node /usr/local/lib/node_modules/playwright/cli.js "$@"\n')
    binary.chmod(0o755)
    descriptors = json.loads((modules / 'playwright-core/browsers.json').read_text())['browsers']
    for name in ('chromium', 'chromium-headless-shell'):
        descriptor, = (d for d in descriptors if d['name'] == name)
        assert descriptor['revision'] == REVISION
    install_brave(root, cache, json.load(open('/definition/downloads.json')))
    for path in (CHROMIUM, HEADLESS, '/opt/google/chrome/chrome', LAUNCHER):
        launcher = root / path.lstrip('/')
        launcher.parent.mkdir(parents=True, exist_ok=True)
        launcher.write_text(browser_launcher(BRAVE))
        launcher.chmod(0o755)
    for name in ('brave-browser', 'brave-browser-stable', 'chromium', 'chromium-headless-shell'):
        (root / 'usr/local/bin' / name).symlink_to(LAUNCHER)
    for path in (CHROMIUM, HEADLESS):
        (root / path.lstrip('/')).parents[1].joinpath('INSTALLATION_COMPLETE').touch()
    profile = '# Exact Brave binary only; no global userns relaxation.\nabi <abi/4.0>,\ninclude <tunables/global>\n\n'
    profile += f'profile vegetableos-brave {BRAVE} flags=(unconfined) {{\n  userns,\n}}\n'
    (root / 'etc/apparmor.d/vegetableos-brave').write_text(profile)
    # Use the same four loaders as T3, including explicit non-shell service env.
    literal = ''.join(f'{key}={value}\n' for key, value in ENV.items())
    for relative in ('etc/environment', 'etc/environment.d/60-vegetableos-runtimes.conf'):
        with (root / relative).open('a') as stream:
            stream.write(literal)
    with (root / 'etc/profile.d/vegetableos-runtimes.sh').open('a') as stream:
        stream.write(''.join(f'export {key}="{value}"\n' for key, value in ENV.items()))
    with (root / 'etc/fish/conf.d/vegetableos-runtimes.fish').open('a') as stream:
        stream.write(''.join(f'set -gx {key} "{value}"\n' for key, value in ENV.items()))
    # Keep test fixtures beside the installed inventory, without generated data.
    share = root / 'usr/share/vegetableos'
    for name in ('browser-smoke.cjs', 'media-smoke.py', 'brave_trace.py'):
        shutil.copyfile(pathlib.Path('/definition') / name, share / name)
    subprocess.run(['chroot', str(root), 'systemctl', 'enable', 'apparmor.service'], check=True)
    # The distro also ships an inference server. No model/service starts by default.
    if (root / 'usr/lib/systemd/system/llama-server.service').exists():
        subprocess.run(['chroot', str(root), 'systemctl', 'disable', 'llama-server.service'], check=True)
        subprocess.run(['chroot', str(root), 'systemctl', 'mask', 'llama-server.service'], check=True)


if __name__ == '__main__':
    install(pathlib.Path(sys.argv[1]), pathlib.Path('/work/cache'),
            json.load(open('/definition/downloads.json'))['artifacts'])
