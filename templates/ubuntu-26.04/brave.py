"""Verify Brave's apt trust chain and select its payload without updater scripts."""
import io
import pathlib
import subprocess
import tarfile

from build import digest, verify_cloud_signature


def verify(cache, lock):
    # Verify the committed key and metadata hashes before trusting the signature.
    names = {'brave-browser-archive-keyring.gpg', 'brave-InRelease', 'brave-Packages'}
    package, = (a for a in lock['artifacts'] if a.get('browser') == 'brave')
    for artifact in lock['artifacts']:
        if artifact['name'] in names or artifact is package:
            assert digest(cache / artifact['name']) == artifact['sha256'], artifact['name']
    result = subprocess.run(['gpgv', '--status-fd', '1', '--keyring',
                             str((cache / 'brave-browser-archive-keyring.gpg').resolve()),
                             str(cache / 'brave-InRelease')], capture_output=True, text=True, check=True)
    verify_cloud_signature(result.stdout, lock['brave_signer'])
    release = (cache / 'brave-InRelease').read_text()
    sha256 = release.split('\nSHA256:\n', 1)[1].split('\nSHA512:', 1)[0]
    expected, size = next(line.split()[:2] for line in sha256.splitlines()
                          if line.strip().endswith(' main/binary-amd64/Packages'))
    index = cache / 'brave-Packages'
    assert digest(index) == expected and index.stat().st_size == int(size), 'signed Packages hash'
    records = [dict(line.split(': ', 1) for line in stanza.splitlines() if ': ' in line and not line.startswith(' '))
               for stanza in index.read_text().split('\n\n') if stanza]
    entry, = (e for e in records if e.get('Package') == 'brave-browser' and e.get('Version') == package['version'])
    assert entry['Architecture'] == 'amd64'
    assert entry['SHA256'] == package['sha256'] and int(entry['Size']) == (cache / package['name']).stat().st_size
    assert package['url'] == 'https://brave-browser-apt-release.s3.brave.com/' + entry['Filename']
    print('TEMPLATE-BRAVE-SIGNATURE PASS: pinned key ' + lock['brave_signer'] + '; signed Packages -> ' + package['name'] + ' sha256=' + package['sha256'], flush=True)
    return package


def payload(source):
    # A .deb is an ar container. Only the authenticated data tar is interpreted.
    with source.open('rb') as stream:
        assert stream.read(8) == b'!<arch>\n'
        while header := stream.read(60):
            assert len(header) == 60 and header[58:] == b'`\n'
            size = int(header[48:58])
            data = stream.read(size)
            assert len(data) == size
            stream.read(size % 2)
            if header[:16].rstrip(b' /').startswith(b'data.tar.'):
                return tarfile.open(fileobj=io.BytesIO(data))
    raise ValueError('missing Brave data payload')


def install(root, cache, lock):
    package = verify(cache, lock)
    with payload(cache / package['name']) as archive:
        for member in archive:
            path = pathlib.PurePosixPath(member.name)
            assert not path.is_absolute() and '..' not in path.parts
            # No dpkg maintainer scripts, apt sources, updater cron, broad vendor
            # AppArmor profile, desktop integrations or setuid sandbox helper.
            if path.is_relative_to('opt/brave.com/brave') or path.is_relative_to('usr/share/doc/brave-browser'):
                assert member.isfile() or member.isdir(), member.name
                member.mode &= 0o777
                archive.extract(member, root, filter='data')
    directory = root / 'opt/brave.com/brave'
    for name in ('cron', 'apparmor.d'):
        import shutil
        shutil.rmtree(directory / name)
    for name in ('chrome-sandbox', 'chrome-management-service', 'brave-browser'):
        (directory / name).unlink()
    (directory / 'brave').rename(directory / 'brave.real')
    notices = root / 'usr/share/doc/vegetableos/brave'
    notices.mkdir(parents=True)
    (notices / 'LICENSE').write_bytes((directory / 'LICENSE').read_bytes())
    policy = root / 'etc/brave/policies/managed'
    policy.mkdir(parents=True)
    (policy / 'vegetableos.json').write_bytes(pathlib.Path('/definition/brave-policy.json').read_bytes())
