#!/usr/bin/env python3
"""Preload verified language archives inside the offline assembly container."""
import json
import pathlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile


def executable(source, name, target):
    if zipfile.is_zipfile(source):
        with zipfile.ZipFile(source) as archive:
            members = [m for m in archive.namelist() if pathlib.PurePosixPath(m).name == name]
            assert len(members) == 1, name
            target.write_bytes(archive.read(members[0]))
    elif tarfile.is_tarfile(source):
        with tarfile.open(source) as archive:
            members = [m for m in archive if m.isfile() and pathlib.PurePosixPath(m.name).name == name]
            assert len(members) == 1, name
            with archive.extractfile(members[0]) as stream, target.open('wb') as dest:
                shutil.copyfileobj(stream, dest)
    else:
        shutil.copyfile(source, target)
    target.chmod(0o755)


def install(root, cache, artifacts):
    binaries = root / 'usr/local/bin'
    home = root / 'home/ubuntu'
    volta = home / '.volta'
    (volta / 'bin').mkdir(parents=True, exist_ok=True)
    # fish_add_path only includes directories that already exist.
    (home / '.cargo/bin').mkdir(parents=True, exist_ok=True)
    for artifact in artifacts:
        if 'runtime' not in artifact:
            continue
        name, version = artifact['runtime'], artifact['version']
        source = cache / artifact['name']
        if name == 'volta':
            for binary in ('volta', 'volta-shim', 'volta-migrate'):
                executable(source, binary, volta / 'bin' / binary)
            # Seed the initial shims; run one after installing Node to settle Volta state.
            for binary in ('node', 'npm', 'npx'):
                (volta / 'bin' / binary).symlink_to('volta-shim')
            (binaries / 'volta').symlink_to('/home/ubuntu/.volta/bin/volta')
        elif name == 'node':
            image = volta / 'tools/image/node' / version
            image.mkdir(parents=True)
            with tempfile.TemporaryDirectory(dir=root / 'opt') as directory:
                with tarfile.open(source) as archive:
                    archive.extractall(directory, filter='data')
                unpacked, = pathlib.Path(directory).iterdir()
                shutil.copytree(unpacked, image, dirs_exist_ok=True, symlinks=True)
            user = volta / 'tools/user'
            user.mkdir(parents=True)
            (user / 'platform.json').write_text(json.dumps({
                'node': {'runtime': version, 'npm': None}, 'pnpm': None, 'yarn': None}) + '\n')
            # Volta reads the bundled npm version from this inventory record.
            inventory = volta / 'tools/inventory/node'
            inventory.mkdir(parents=True)
            npm = json.loads((image / 'lib/node_modules/npm/package.json').read_text())['version']
            (inventory / f'node-v{version}-npm').write_text(npm)
        elif name == 'pnpm':
            # Pnpm 12 ships its native executable with node-gyp support files.
            image = root / 'opt/pnpm'
            image.mkdir()
            with tarfile.open(source) as archive:
                archive.extractall(image, filter='data')
            (binaries / 'pnpm').symlink_to('/opt/pnpm/pnpm')
        elif name == 'rust':
            # Install the selected components from the full official distribution;
            # no rustup network install, docs or foreign-target toolchains.
            stage = root / 'opt/template-rust'
            stage.mkdir()
            components = ('rustc', 'cargo', 'rust-std-x86_64-unknown-linux-gnu',
                          'clippy-preview', 'rustfmt-preview', 'rust-analyzer-preview')
            with tarfile.open(source) as archive:
                members = [m for m in archive if len(pathlib.PurePosixPath(m.name).parts) < 3 or
                           pathlib.PurePosixPath(m.name).parts[1] in components]
                archive.extractall(stage, members=members, filter='data')
            distribution, = stage.iterdir()
            prefix = f'/home/ubuntu/.rustup/toolchains/{version}-x86_64-unknown-linux-gnu'
            subprocess.run(['chroot', str(root), 'bash',
                            '/opt/template-rust/' + distribution.name + '/install.sh',
                            '--prefix=' + prefix, '--disable-ldconfig',
                            '--components=' + ','.join(components)], check=True)
            rustup = home / '.rustup'
            (rustup / 'settings.toml').write_text(
                'version = "12"\nprofile = "minimal"\nauto_self_update = "disable"\n'
                f'default_toolchain = "{version}-x86_64-unknown-linux-gnu"\n')
            # Rustup recognises an official toolchain only with its channel and
            # component records. Missing records cause a first-use online sync.
            lib = root / prefix.lstrip('/') / 'lib/rustlib'
            shutil.copyfile(cache / f'channel-rust-{version}.toml',
                            lib / 'multirust-channel-manifest.toml')
            records = [('cargo', 'x86_64-unknown-linux-gnu'),
                       ('clippy-preview', 'x86_64-unknown-linux-gnu'),
                       ('rust-std', 'x86_64-unknown-linux-gnu'),
                       ('rustc', 'x86_64-unknown-linux-gnu'),
                       ('rustfmt-preview', 'x86_64-unknown-linux-gnu'),
                       ('rust-analyzer-preview', 'x86_64-unknown-linux-gnu')]
            config = 'config_version = "1"\n'
            for package, target in records:
                config += (f'\n[[components]]\npkg = "{package}"\ntarget = "{target}"\n'
                           'is_extension = false\n')
            (lib / 'multirust-config.toml').write_text(config)
            # Match rustup's target-qualified installer component names too, so
            # component list/remove bookkeeping agrees with the installed files.
            installed = (lib / 'components').read_text().splitlines()
            qualified = []
            for component in installed:
                name = component if component.endswith('x86_64-unknown-linux-gnu') else (
                    component + '-x86_64-unknown-linux-gnu')
                if name != component:
                    (lib / ('manifest-' + component)).rename(lib / ('manifest-' + name))
                qualified.append(name)
            (lib / 'components').write_text('\n'.join(qualified) + '\n')
            shutil.rmtree(stage)
        else:
            executable(source, name, binaries / name)
            if name == 'uv':
                executable(source, 'uvx', binaries / 'uvx')

    # Shared by clean Bash and Fish login shells. Mise is available on demand;
    # there is deliberately no global mise activation/shim directory.
    env = {'https_proxy': 'http://10.231.0.1:4750',
           'http_proxy': 'http://10.231.0.1:4750',
           'HTTPS_PROXY': 'http://10.231.0.1:4750',
           'HTTP_PROXY': 'http://10.231.0.1:4750',
           'no_proxy': '127.0.0.1,localhost,10.231.0.1', 'NO_PROXY': '127.0.0.1,localhost,10.231.0.1',
           'VOLTA_HOME': '/home/ubuntu/.volta', 'DO_NOT_TRACK': '1',
           'MISE_DISABLE_UPDATE_WARNING': '1', 'MISE_OFFLINE': '1',
           'PNPM_CONFIG_MANAGE_PACKAGE_MANAGER_VERSIONS': 'false',
           'DOTNET_CLI_TELEMETRY_OPTOUT': '1',
           'DOTNET_SKIP_FIRST_TIME_EXPERIENCE': '1', 'DOTNET_NOLOGO': '1',
           'DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE': 'true',
           'DOTNET_GENERATE_ASPNET_CERTIFICATE': 'false'}
    runtime_path = '/usr/local/bin:/home/ubuntu/.volta/bin:/home/ubuntu/.cargo/bin:/usr/local/sbin:/usr/sbin:/usr/bin:/sbin:/bin'
    environment = '\n'.join(f'{key}={value}' for key, value in {**env, 'PATH': runtime_path}.items()) + '\n'
    # PAM sessions and systemd user managers have separate environment loaders.
    (root / 'etc/environment').write_text(environment)
    environment_d = root / 'etc/environment.d'
    environment_d.mkdir(exist_ok=True)
    (environment_d / '60-vegetableos-runtimes.conf').write_text(environment)
    sh = '\n'.join(f'export {key}="{value}"' for key, value in env.items())
    sh += '\nexport PATH="/usr/local/bin:$HOME/.volta/bin:$HOME/.cargo/bin:$PATH"\n'
    (root / 'etc/profile.d/vegetableos-runtimes.sh').write_text(sh)
    fish = '\n'.join(f'set -gx {key} "{value}"' for key, value in env.items())
    fish += '\nfish_add_path -g -p /usr/local/bin "$HOME/.volta/bin" "$HOME/.cargo/bin"\n'
    (root / 'etc/fish/conf.d/vegetableos-runtimes.fish').write_text(fish)
    for relative, content in {
        '.npmrc': 'update-notifier=false\n',
        '.config/pnpm/config.yaml': 'packageImportMethod: clone\npmOnFail: ignore\nupdateNotifier: false\n',
        '.config/uv/uv.toml': 'link-mode = "clone"\npython-downloads = "never"\n',
        '.config/mise/config.toml': '[settings]\nauto_install = false\n',
        '.cargo/config.toml': '# Keep target/ in each worktree for btrfs snapshots.\n'
                              '# Cargo has no stable reflink import option; do not enable sccache globally.\n',
    }.items():
        path = home / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    # Exercise a shim offline at build time, including Volta's shim repair.
    subprocess.run(['chroot', str(root), '/usr/bin/env', 'HOME=/home/ubuntu',
                    'VOLTA_HOME=/home/ubuntu/.volta', 'PATH=' + runtime_path,
                    '/home/ubuntu/.volta/bin/node', '--version'], check=True)
    subprocess.run(['chroot', str(root), 'chown', '-R', 'ubuntu:ubuntu', '/home/ubuntu'], check=True)


if __name__ == '__main__':
    install(pathlib.Path(sys.argv[1]), pathlib.Path('/work/cache'),
            json.load(open('/definition/downloads.json'))['artifacts'])
