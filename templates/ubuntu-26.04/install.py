#!/usr/bin/env python3
"""Install only the declared executables from verified upstream release archives."""
import json
import pathlib
import shutil
import sys
import tarfile
import zipfile

root = pathlib.Path(sys.argv[1])
bin_dir = root / 'usr/local/bin'
bin_dir.mkdir(parents=True, exist_ok=True)
for artifact in json.load(open('/definition/downloads.json'))['artifacts']:
    if 'tool' not in artifact:
        continue
    name = artifact['tool']
    source = pathlib.Path('/work/cache') / artifact['name']
    target = bin_dir / name
    if zipfile.is_zipfile(source):
        with zipfile.ZipFile(source) as archive:
            matches = [m for m in archive.namelist() if pathlib.PurePosixPath(m).name == name]
            assert len(matches) == 1, name
            target.write_bytes(archive.read(matches[0]))
    elif tarfile.is_tarfile(source):
        with tarfile.open(source) as archive:
            matches = [m for m in archive if m.isfile() and pathlib.PurePosixPath(m.name).name == name]
            assert len(matches) == 1, name
            with archive.extractfile(matches[0]) as stream, target.open('wb') as dest:
                shutil.copyfileobj(stream, dest)
    else:
        shutil.copyfile(source, target)
    target.chmod(0o755)
for name, dest in [('fd', '/usr/bin/fdfind'), ('bat', '/usr/bin/batcat')]:
    target = bin_dir / name
    target.unlink(missing_ok=True)
    target.symlink_to(dest)
