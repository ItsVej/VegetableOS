#!/usr/bin/env python3
"""Check or update the pinned upstream pingdotgg/t3os guest layer.

Usage:
  sync_t3os.py [--apply] [<tag>]

Without <tag>, resolves the latest release tag from https://github.com/pingdotgg/t3os.
Verifies the MIT license, compares stick/root/ against t3os_layer.ALLOWLIST/EXCLUDED,
and dry-runs every VegetableOS adaptation before changing any tracked files.
"""
import difflib
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import tempfile

import t3os_layer

DEFINITION = pathlib.Path(__file__).resolve().parent
UPSTREAM_REPO = 'pingdotgg/t3os'
TAG_RE = re.compile(r'^v[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?$')


def latest_tag():
    location = subprocess.check_output(
        ['curl', '-fsSI', '--proto', '=https', '--proto-redir', '=https',
         '-o', '/dev/null', '-w', '%{redirect_url}',
         f'https://github.com/{UPSTREAM_REPO}/releases/latest'],
        text=True,
    ).strip()
    if '/tag/' not in location:
        raise ValueError(f'could not resolve latest release tag from {location!r}')
    tag = location.rsplit('/tag/', 1)[1]
    if not TAG_RE.fullmatch(tag):
        raise ValueError(f'unexpected release tag: {tag!r}')
    return tag


def download_tarball(tag, destination):
    url = f'https://github.com/{UPSTREAM_REPO}/archive/refs/tags/{tag}.tar.gz'
    subprocess.run(
        ['curl', '-q', '--fail', '--location', '--retry', '3',
         '--proto', '=https', '--proto-redir', '=https',
         '--output', str(destination), url],
        check=True,
    )
    with destination.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    return url, digest


def diff_archives(old_files, new_files):
    changed = []
    for path in sorted(t3os_layer.ALLOWLIST):
        old_data = old_files.get(path, b'')
        new_data = new_files.get(path, b'')
        if old_data != new_data:
            changed.append(path)
    return changed


def summarize_text_diff(path, old_bytes, new_bytes):
    try:
        old_lines = old_bytes.decode('utf-8').splitlines()
        new_lines = new_bytes.decode('utf-8').splitlines()
    except UnicodeDecodeError:
        return [f'  (binary file changed: {len(old_bytes)} -> {len(new_bytes)} bytes)']
    return list(difflib.unified_diff(old_lines, new_lines, fromfile=f'old/{path}', tofile=f'new/{path}', lineterm='', n=2))


def main(argv):
    apply_changes = False
    tag = None
    for arg in argv:
        if arg == '--apply':
            apply_changes = True
        elif arg in ('-h', '--help'):
            print(__doc__.strip())
            return 0
        elif arg.startswith('-') or tag is not None:
            sys.exit('usage: sync_t3os.py [--apply] [<tag>]')
        else:
            tag = arg

    if tag is None:
        tag = latest_tag()
    if not TAG_RE.fullmatch(tag):
        sys.exit(f'invalid t3os release tag: {tag}')
    version = tag.removeprefix('v')

    template_path = DEFINITION / 'template.json'
    downloads_path = DEFINITION / 'downloads.json'
    template = json.loads(template_path.read_text())
    downloads = json.loads(downloads_path.read_text())
    current = template['t3os']
    current_artifact, = (a for a in downloads['artifacts'] if 't3os' in a)

    with tempfile.TemporaryDirectory(prefix='t3os-sync-') as tmp:
        tmpdir = pathlib.Path(tmp)
        new_tar = tmpdir / f't3os-{tag}.tar.gz'
        url, new_sha = download_tarball(tag, new_tar)
        approved_license = t3os_layer.APPROVED_LICENSE_PATH.read_bytes()
        license_changed = False
        try:
            _, new_stick = t3os_layer.inspect_archive(new_tar, new_sha, expected_license=approved_license)
        except ValueError as err:
            if 'LICENSE differs' not in str(err):
                raise
            # Extract the new LICENSE so the reviewer sees the exact diff before approving.
            import tarfile
            with tarfile.open(new_tar) as arc:
                lic_member, = (
                    m for m in arc if m.isfile()
                    and len(pathlib.PurePosixPath(m.name).parts) == 2
                    and pathlib.PurePosixPath(m.name).parts[1] == 'LICENSE'
                )
                new_license = arc.extractfile(lic_member).read()
            print('LICENSE CHANGED: review diff and update templates/ubuntu-26.04/assets/t3os.LICENSE explicitly:')
            for line in summarize_text_diff('LICENSE', approved_license, new_license):
                print('  ' + line)
            license_changed = True
            _, new_stick = t3os_layer.inspect_archive(new_tar, new_sha, expected_license=new_license)
        missing_allowed, unclassified = t3os_layer.classify(new_stick.keys())

        print(f'Current pin: {current["tag"]} ({current_artifact["sha256"][:12]})')
        print(f'Target tag:  {tag} ({new_sha[:12]})')

        if missing_allowed:
            print('MISSING allowlisted files:', ', '.join(missing_allowed))
        if unclassified:
            print('NEW unclassified files under stick/root/:', ', '.join(unclassified))
            print('Classify them into ALLOWLIST or EXCLUDED in templates/ubuntu-26.04/t3os_layer.py first.')

        # Dry-run all VegetableOS adaptations even before --apply so patch drift is caught early.
        adapter_error = None
        try:
            t3os_layer.verify_and_adapt(
                new_tar, new_sha, strict=False,
                expected_license=(new_license if license_changed else approved_license),
            )
        except Exception as err:
            adapter_error = str(err)
            print(f'ADAPTER FAILURE: {adapter_error}')

        if current['tag'] != tag:
            old_tar = tmpdir / f't3os-{current["tag"]}.tar.gz'
            download_tarball(current['tag'], old_tar)
            # Old archive is already authenticated by its pinned SHA-256; do not compare
            # it against a newly updated assets/t3os.LICENSE during a license-approval sync.
            _, old_stick = t3os_layer.inspect_archive(
                old_tar, current_artifact['sha256'], verify_license=False
            )
            changed = diff_archives(old_stick, new_stick)
            print(f'Allowlisted files changed ({len(changed)}):')
            for path in changed:
                print(f'  - {path}')
                for line in summarize_text_diff(path, old_stick.get(path, b''), new_stick.get(path, b''))[:25]:
                    print('    ' + line)
        elif new_sha != current_artifact['sha256']:
            print(
                f'DIGEST MISMATCH: upstream tag {tag} changed from '
                f'{current_artifact["sha256"]} to {new_sha}; refusing to overwrite pinned archive'
            )
            return 1
        else:
            print('Already pinned to this tag.')

        if missing_allowed or unclassified or adapter_error or license_changed:
            return 1

        if not apply_changes:
            print('Dry run clean. Re-run with --apply to update template.json and downloads.json.')
            return 0

        if current['tag'] == tag and current_artifact['sha256'] == new_sha:
            print('Already pinned to this tag; nothing to update.')
            return 0

        template['t3os'] = {
            'version': version,
            'tag': tag,
            'license': 'MIT',
            'source_url': f'https://github.com/{UPSTREAM_REPO}/tree/{tag}',
        }
        current_artifact.update({
            'name': f't3os-{tag}.tar.gz',
            't3os': version,
            'version': version,
            'url': url,
            'sha256': new_sha,
        })
        template_path.write_text(json.dumps(template, indent=2) + '\n')
        downloads_path.write_text(json.dumps(downloads, indent=2) + '\n')
        print(f'Updated pin to t3os {tag}. Run `cargo xtask template --manifest-only` to regenerate notices.')
        return 0


if __name__ == '__main__':
    raise SystemExit(main(sys.argv[1:]))
