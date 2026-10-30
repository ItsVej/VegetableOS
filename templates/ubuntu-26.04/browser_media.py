#!/usr/bin/env python3
"""Preload the browser pair from verified archives; never run an online installer."""
import json
import pathlib
import shutil
import subprocess
import sys
import tarfile
import zipfile

BROWSERS = '/opt/vegetableos/playwright'
REVISION = '1223'
CHROMIUM = f'{BROWSERS}/chromium-{REVISION}/chrome-linux64/chrome'
HEADLESS = f'{BROWSERS}/chromium_headless_shell-{REVISION}/chrome-headless-shell-linux64/chrome-headless-shell'
ENV = {'PLAYWRIGHT_BROWSERS_PATH': BROWSERS, 'PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD': '1'}


def browser_launcher(real):
    # Chromium treats switches with =values as present too. Preserve every
    # other argument verbatim, including whitespace and empty arguments.
    return f"""#!/usr/bin/python3 -I
# VegetableOS launcher; upstream Chromium binaries and Playwright are unmodified.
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
os.execv({real!r}, [{real!r}, *args])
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
        else:
            assert name in ('chromium', 'chromium-headless-shell'), name
            directory = ('chromium' if name == 'chromium' else 'chromium_headless_shell') + '-' + artifact['revision']
            destination = root / BROWSERS.lstrip('/') / directory
            destination.mkdir(parents=True)
            with zipfile.ZipFile(source) as archive:
                for member in archive.infolist():
                    path = pathlib.PurePosixPath(member.filename)
                    assert not path.is_absolute() and '..' not in path.parts
                    target = pathlib.Path(archive.extract(member, destination))
                    mode = member.external_attr >> 16
                    if mode & 0o111:
                        target.chmod(0o755)  # no setuid browser helper
            (destination / 'INSTALLATION_COMPLETE').touch()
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
    for artifact in artifacts:
        if artifact.get('browser') in ('chromium', 'chromium-headless-shell'):
            descriptor, = (d for d in descriptors if d['name'] == artifact['browser'])
            assert descriptor['revision'] == artifact['revision'] == REVISION
            assert descriptor['browserVersion'] == artifact['version']
    for name, path in [('chromium', CHROMIUM), ('chromium-headless-shell', HEADLESS)]:
        launcher = root / path.lstrip('/')
        real = path + '.real'
        launcher.rename(root / real.lstrip('/'))
        launcher.write_text(browser_launcher(real))
        launcher.chmod(0o755)
        wrapper = root / 'usr/local/bin' / name
        wrapper.write_text('#!/bin/sh\nexec ' + path + ' --disable-breakpad --disable-crash-reporter --disable-background-networking --disable-component-update --metrics-recording-only --no-first-run "$@"\n')
        wrapper.chmod(0o755)
    profile = '# Exact pinned binaries only, following Ubuntu\'s Chrome userns profile.\nabi <abi/4.0>,\ninclude <tunables/global>\n\n'
    for name, path in [('chromium', CHROMIUM), ('headless', HEADLESS)]:
        profile += f'profile vegetableos-{name} {path}.real flags=(unconfined) {{\n  userns,\n}}\n\n'
    (root / 'etc/apparmor.d/vegetableos-chromium').write_text(profile)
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
    for name in ('browser-smoke.cjs', 'media-smoke.py'):
        shutil.copyfile(pathlib.Path('/definition') / name, share / name)
    subprocess.run(['chroot', str(root), 'systemctl', 'enable', 'apparmor.service'], check=True)
    # The distro also ships an inference server. No model/service starts by default.
    if (root / 'usr/lib/systemd/system/llama-server.service').exists():
        subprocess.run(['chroot', str(root), 'systemctl', 'disable', 'llama-server.service'], check=True)
        subprocess.run(['chroot', str(root), 'systemctl', 'mask', 'llama-server.service'], check=True)


if __name__ == '__main__':
    install(pathlib.Path(sys.argv[1]), pathlib.Path('/work/cache'),
            json.load(open('/definition/downloads.json'))['artifacts'])
