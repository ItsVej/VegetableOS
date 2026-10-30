#!/usr/bin/env python3
"""Install only the declared executables from verified upstream release archives."""
import json
import pathlib
import tarfile
import zipfile
import sys

from runtimes import executable

root = pathlib.Path(sys.argv[1])
bin_dir = root / 'usr/local/bin'
bin_dir.mkdir(parents=True, exist_ok=True)
for artifact in json.load(open('/definition/downloads.json'))['artifacts']:
    if 'tool' not in artifact:
        continue
    name = artifact['tool']
    source = pathlib.Path('/work/cache') / artifact['name']
    target = bin_dir / name
    executable(source, name, target)
for name, dest in [('fd', '/usr/bin/fdfind'), ('bat', '/usr/bin/batcat')]:
    target = bin_dir / name
    target.unlink(missing_ok=True)
    target.symlink_to(dest)

# Preserve upstream licence and attribution files even when only binaries are
# selected from an archive. Distro packages retain their own copyright files.
for artifact in json.load(open('/definition/downloads.json'))['artifacts']:
    if not ('tool' in artifact or 'runtime' in artifact or 'notice_for' in artifact or 'browser' in artifact):
        continue
    source = pathlib.Path('/work/cache') / artifact['name']
    destination = root / 'usr/share/doc/vegetableos' / artifact.get('tool', artifact.get('runtime', artifact.get('notice_for', artifact.get('browser'))))
    def retain(name, data):
        basename = pathlib.PurePosixPath(name).name
        if 'notice_for' in artifact and len(pathlib.PurePosixPath(name).parts) > 2:
            return
        if basename.lower().startswith(('license', 'licence', 'copying', 'notice', 'copyright')):
            destination.mkdir(parents=True, exist_ok=True)
            # Keep distinct nested notices without trusting archive paths.
            import hashlib
            target = destination / (hashlib.sha256(name.encode()).hexdigest()[:12] + '-' + basename)
            target.write_bytes(data())
    if zipfile.is_zipfile(source):
        with zipfile.ZipFile(source) as archive:
            for member in archive.namelist():
                if not member.endswith('/'):
                    retain(member, lambda member=member: archive.read(member))
    elif tarfile.is_tarfile(source):
        with tarfile.open(source) as archive:
            for member in archive:
                if member.isfile():
                    retain(member.name, lambda member=member: archive.extractfile(member).read())
