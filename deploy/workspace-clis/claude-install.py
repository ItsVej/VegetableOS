#!/usr/bin/python3
"""Node-local proprietary artifact cache. Never called by the template builder."""
import hashlib
import fcntl
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import urllib.request

VERSION = '2.1.311'
SHA256 = '86dc1fcc69498159eaf15f446613e847010f9036bfbbdffd4c49350be8489ada'
SIZE = 293776752
URL = 'https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/' + VERSION + '/linux-x64/claude'
# Pin evidence: vendor versioned manifest.json, linux-x64; no installer execution.


def verify(path):
    with open(path, 'rb') as stream:
        info = os.fstat(stream.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_size != SIZE:
            raise ValueError('invalid Claude artifact size')
        if hashlib.file_digest(stream, 'sha256').hexdigest() != SHA256:
            raise ValueError('invalid Claude artifact digest')


def artifact(cache):
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    if cache.is_symlink() or cache.stat().st_uid != os.geteuid() or stat.S_IMODE(cache.stat().st_mode) != 0o700:
        raise ValueError('unsafe CLI cache')
    path = cache / SHA256
    if path.is_symlink():
        raise ValueError('unsafe artifact')
    if path.exists():
        verify(path)
        return path
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
    # Serialized by install's flock. Reclaim only this installer's abandoned downloads.
    for partial in cache.glob('.claude-download-*'):
        if partial.is_file() and not partial.is_symlink() and partial.stat().st_uid == os.geteuid():
            partial.unlink()
    with tempfile.NamedTemporaryFile(dir=cache, prefix='.claude-download-') as temporary:
        with opener.open(URL, timeout=60) as response:
            remaining = SIZE + 1
            while remaining:
                chunk = response.read(min(1048576, remaining))
                if not chunk:
                    break
                temporary.write(chunk)
                remaining -= len(chunk)
        temporary.flush()
        verify(temporary.name)
        os.chmod(temporary.name, 0o500)
        # No archive or executable is ever run on the host.
        try:
            os.link(temporary.name, path)
        except FileExistsError:
            verify(path)
    return path


GUEST_INSTALL = r'''
import os, sys, tempfile, hashlib
from pathlib import Path
# Guest filesystem only. Open each destination directory without following links.
def directory(path):
 fd=os.open('/',os.O_RDONLY|os.O_DIRECTORY)
 for part in Path(path).parts[1:]:
  try: os.mkdir(part,0o755,dir_fd=fd)
  except FileExistsError: pass
  child=os.open(part,os.O_RDONLY|os.O_DIRECTORY|os.O_NOFOLLOW,dir_fd=fd)
  os.close(fd); fd=child
 return fd
fd=directory('/usr/local/libexec')
name='.claude-'+str(os.getpid())
out=os.open(name,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o755,dir_fd=fd)
try:
 with os.fdopen(out,'wb') as stream:
  data=sys.stdin.buffer.read(SIZE+1)
  if len(data)!=SIZE or hashlib.sha256(data).hexdigest()!=SHA256: raise ValueError('artifact mismatch')
  stream.write(data); stream.flush(); os.fsync(stream.fileno())
 os.rename(name,'claude',src_dir_fd=fd,dst_dir_fd=fd)
finally:
 try: os.unlink(name,dir_fd=fd)
 except FileNotFoundError: pass
 os.close(fd)
fd=directory('/usr/local/bin')
try:
 try: os.unlink('claude',dir_fd=fd)
 except FileNotFoundError: pass
 out=os.open('claude',os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o755,dir_fd=fd)
 with os.fdopen(out,'w') as stream: stream.write(LAUNCHER)
finally: os.close(fd)
fd=directory('/usr/share/doc/vegetableos/claude')
try:
 try: os.unlink('NOTICE',dir_fd=fd)
 except FileNotFoundError: pass
 out=os.open('NOTICE',os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o644,dir_fd=fd)
 with os.fdopen(out,'w') as stream:
  stream.write('Claude Code 2.1.311. Copyright Anthropic. Proprietary; installed directly from the vendor. Terms: https://code.claude.com/docs/en/legal-and-compliance\nSHA256: '+SHA256+'\n')
finally: os.close(fd)
'''


def install(project, launcher):
    if not project or len(project) > 48 or any(c not in 'abcdefghijklmnopqrstuvwxyz0123456789-' for c in project):
        raise ValueError('invalid workspace')
    probe = "import hashlib, pathlib; p=pathlib.Path('/usr/local/libexec/claude'); w=pathlib.Path('/usr/local/bin/claude'); assert not p.is_symlink() and p.is_file() and p.stat().st_size==" + str(SIZE) + "; assert hashlib.file_digest(p.open('rb'),'sha256').hexdigest()=="+repr(SHA256)+"; assert not w.is_symlink() and w.read_text()=="+repr(launcher)
    if subprocess.run(['/usr/bin/incus','exec','ws-'+project,'--','/usr/bin/python3','-I','-c',probe], timeout=30, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
        return
    cache = Path('/var/lib/vegetableos/workspace-clis')
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    if cache.is_symlink() or cache.stat().st_uid != os.geteuid() or stat.S_IMODE(cache.stat().st_mode) != 0o700:
        raise ValueError('unsafe CLI cache')
    lock = os.open(cache / '.lock', os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    with os.fdopen(lock, 'w') as lease:
        fcntl.flock(lease, fcntl.LOCK_EX)
        path = artifact(cache)
    script = 'SIZE=' + str(SIZE) + '\nSHA256=' + repr(SHA256) + '\nLAUNCHER=' + repr(launcher) + '\n' + GUEST_INSTALL
    with path.open('rb') as payload:
        subprocess.run(['/usr/bin/incus', 'exec', 'ws-' + project, '--', '/usr/bin/python3', '-c', script],
                       stdin=payload, check=True, timeout=120, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


if __name__ == '__main__':
    try:
        install(sys.argv[1], sys.stdin.read(65537))
    except Exception:
        sys.exit('Claude installation unavailable (node artifact verification or guest install failed)')
