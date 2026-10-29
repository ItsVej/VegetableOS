#!/usr/bin/env python3
"""Install only the declared executables from verified upstream release archives."""
import json
import pathlib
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
