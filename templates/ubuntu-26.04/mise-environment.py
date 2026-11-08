#!/usr/bin/python3
"""Upgrade only the template's forced mise offline defaults; network policy enforces access."""
import os
from pathlib import Path
import stat
import tempfile

FILES = ('etc/environment', 'etc/environment.d/60-vegetableos-runtimes.conf',
         'etc/profile.d/vegetableos-runtimes.sh', 'etc/fish/conf.d/vegetableos-runtimes.fish')
REPLACEMENTS = {'MISE_OFFLINE=1': 'MISE_OFFLINE=0',
                'export MISE_OFFLINE="1"': 'export MISE_OFFLINE="0"',
                'set -gx MISE_OFFLINE "1"': 'set -gx MISE_OFFLINE "0"'}


def migrate(root=Path('/')):
    for relative in FILES:
        path = root / relative
        try:
            info = path.lstat()
        except FileNotFoundError:
            continue
        if not stat.S_ISREG(info.st_mode) or path.parent.is_symlink():
            raise ValueError('managed runtime environment must be a regular file')
        original = path.read_text()
        updated = ''.join(REPLACEMENTS.get(line.removesuffix('\n'), line.removesuffix('\n'))
                          + ('\n' if line.endswith('\n') else '') for line in original.splitlines(keepends=True))
        if updated == original:
            continue
        fd, temporary = tempfile.mkstemp(dir=path.parent, prefix='.vegetableos-mise-')
        try:
            with os.fdopen(fd, 'w') as output:
                output.write(updated)
                output.flush()
                os.fchown(output.fileno(), info.st_uid, info.st_gid)
                os.fchmod(output.fileno(), stat.S_IMODE(info.st_mode))
                os.fsync(output.fileno())
            os.replace(temporary, path)
        finally:
            Path(temporary).unlink(missing_ok=True)


if __name__ == '__main__':
    migrate()
