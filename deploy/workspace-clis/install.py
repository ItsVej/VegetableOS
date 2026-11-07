#!/usr/bin/python3
"""Verified node-local runtime cache; vendor code is never executed on the host."""
import fcntl
import hashlib
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import urllib.request

PINS = {
    'claude': {
        'version': '2.1.311', 'size': 293776752,
        'sha256': '86dc1fcc69498159eaf15f446613e847010f9036bfbbdffd4c49350be8489ada',
        'url': 'https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.311/linux-x64/claude',
        'notice': 'Claude Code 2.1.311. Copyright Anthropic. Proprietary; installed directly from the vendor. Terms: https://code.claude.com/docs/en/legal-and-compliance\n',
    },
    'grok': {
        'version': '1.0.77', 'size': 57051508,
        'sha256': '09025f571741742aac83edaeebab934288b0ad816acae05003a85f849b888e51',
        'url': 'https://registry.npmjs.org/@xai-official/grok-linux-x64/-/grok-linux-x64-1.0.77.tgz',
        'compressed_size': 57076695, 'binary_size': 201655392,
        'binary_sha256': 'b702950aa5827d855e493278ab6215a4e0f5bceb5bba6c6243a9f55cdd143b0a',
        'notice': 'Grok Build 1.0.77. xAI. Package licence: Apache-2.0; fetched directly at runtime, not redistributed by VegetableOS. Source: https://github.com/xai-org/grok-build\n',
    },
    'muse': {
        'version': '1.4.14-R7309.1', 'size': 414927192,
        'sha256': '0809aac7cb58d18f5022b6d05e02aa1974683c0ec430e5f04d25b60ed17de2da',
        'url': 'https://lookaside.facebook.com/lookaside/muse/download/?channel=muse&version=1.4.14-R7309.1&file=muse-x86-linux',
        'notice': 'Meta Muse Code 1.4.14-R7309.1. Copyright Meta. Proprietary runtime fetched directly from the vendor; not redistributed by VegetableOS. Vendor documentation: https://dev.meta.ai/docs/muse-code\n',
    },
    'antigravity': {
        'version': '1.4.1', 'size': 336170339,
        'sha256': '2e37012ceb2a5c7fc7309b6e6596234fb637ee3c62a5199f65d4cbe777871384',
        'url': 'https://dl.google.com/agy-extensions/releases/linux/agy-acp-server-1.4.1-linux-x86_64.zip',
        'binary_size': 930826753,
        'binary_sha256': '57e7c4c505fdc8787993d4ff868274f44fd7aa4e4c82cf424fece3bf6c487643',
        'harness_size': 131187512,
        'harness_sha256': '5ba6f2f24faffa6bceaf9344871ccc8624ebeccb27a7d0d45a9ffdda851d72c7',
        'notice': 'Google Antigravity ACP 1.4.1. Copyright Google. Proprietary runtime fetched directly from Google; not redistributed by VegetableOS. https://antigravity.google/\n',
    },
}


def verify(path, size, sha256):
    with open(path, 'rb') as stream:
        info = os.fstat(stream.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_size != size or hashlib.file_digest(stream, 'sha256').hexdigest() != sha256:
            raise ValueError('invalid runtime artifact')


def artifact(cache, pin):
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    if cache.is_symlink() or cache.stat().st_uid != os.geteuid() or stat.S_IMODE(cache.stat().st_mode) != 0o700:
        raise ValueError('unsafe CLI cache')
    path = cache / pin['sha256']
    if path.is_symlink():
        raise ValueError('unsafe artifact')
    if path.exists():
        verify(path, pin['size'], pin['sha256'])
        return path
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
    # Called under the node cache lock; reclaim only our own abandoned downloads.
    for partial in cache.glob('.runtime-download-*'):
        if partial.is_file() and not partial.is_symlink() and partial.stat().st_uid == os.geteuid():
            partial.unlink()
    with tempfile.NamedTemporaryFile(dir=cache, prefix='.runtime-download-') as temporary:
        with opener.open(pin['url'], timeout=60) as response:
            remaining = pin['size'] + 1
            while remaining:
                chunk = response.read(min(1048576, remaining))
                if not chunk:
                    break
                temporary.write(chunk)
                remaining -= len(chunk)
        temporary.flush()
        verify(temporary.name, pin['size'], pin['sha256'])
        os.chmod(temporary.name, 0o500)
        try:
            os.link(temporary.name, path)
        except FileExistsError:
            verify(path, pin['size'], pin['sha256'])
    return path


GUEST_COMMON = r'''
import hashlib, io, os, shutil, stat, subprocess, sys, tarfile, tempfile, zipfile
from pathlib import Path
def directory(path):
 fd=os.open('/',os.O_RDONLY|os.O_DIRECTORY)
 for part in Path(path).parts[1:]:
  try: os.mkdir(part,0o755,dir_fd=fd)
  except FileExistsError: pass
  child=os.open(part,os.O_RDONLY|os.O_DIRECTORY|os.O_NOFOLLOW,dir_fd=fd)
  os.close(fd); fd=child
 return fd
'''

GUEST_INSTALL = GUEST_COMMON + r'''
payload=sys.stdin.buffer.read(PIN['size']+1)
if len(payload)!=PIN['size'] or hashlib.sha256(payload).hexdigest()!=PIN['sha256']: raise ValueError('artifact mismatch')
notice=PIN['notice']+'SHA256: '+PIN['sha256']+'\n'
if NAME=='grok':
 with tarfile.open(fileobj=io.BytesIO(payload),mode='r:gz') as archive:
  if len(archive.getmembers())>8: raise ValueError('archive member limit')
  binary=archive.getmember('package/bin/grok.br')
  third_party=archive.getmember('package/THIRD_PARTY_NOTICES.md')
  if not binary.isfile() or binary.size!=PIN['compressed_size'] or not third_party.isfile() or third_party.size>16384: raise ValueError('invalid runtime archive')
  payload=archive.extractfile(binary).read(PIN['compressed_size']+1)
  notice+='\n'+archive.extractfile(third_party).read(16385).decode('utf-8')
fd=directory('/usr/local/libexec')
temporary='.'+NAME+'-'+str(os.getpid())
out=os.open(temporary,os.O_RDWR|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o755,dir_fd=fd)
try:
 with os.fdopen(out,'w+b') as stream:
  if NAME=='grok':
   # Decode only in the VM, as ubuntu, into a pre-opened destination. Bounded
   # output and a second digest check precede making the executable visible.
   code="const fs=require('node:fs'),z=require('node:zlib');const b=fs.readFileSync(0);if(b.length!=="+str(PIN['compressed_size'])+")process.exit(1);fs.writeFileSync(1,z.brotliDecompressSync(b,{maxOutputLength:"+str(PIN['binary_size'])+"}));"
   # Keep the ubuntu decoder's writable fd away from the final root-owned file.
   with tempfile.TemporaryFile() as decoded:
    subprocess.run(['/home/ubuntu/.volta/tools/image/node/24.19.0/bin/node','-e',code],input=payload,stdout=decoded,stderr=subprocess.DEVNULL,user=1000,group=1000,extra_groups=[],check=True,timeout=60)
    if os.fstat(decoded.fileno()).st_size!=PIN['binary_size']: raise ValueError('decoded size')
    decoded.seek(0);shutil.copyfileobj(decoded,stream,1048576)
  else: stream.write(payload)
  stream.flush(); os.fsync(stream.fileno()); stream.seek(0)
  if os.fstat(stream.fileno()).st_size!=PIN.get('binary_size',PIN['size']) or hashlib.file_digest(stream,'sha256').hexdigest()!=PIN.get('binary_sha256',PIN['sha256']): raise ValueError('executable mismatch')
 os.rename(temporary,NAME,src_dir_fd=fd,dst_dir_fd=fd)
finally:
 try: os.unlink(temporary,dir_fd=fd)
 except FileNotFoundError: pass
 os.close(fd)
for path,name,content,mode in [('/usr/local/bin',NAME,LAUNCHER,0o755),('/usr/share/doc/vegetableos/'+NAME,'NOTICE',notice,0o644)]:
 fd=directory(path)
 try:
  try: os.unlink(name,dir_fd=fd)
  except FileNotFoundError: pass
  out=os.open(name,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,mode,dir_fd=fd)
  with os.fdopen(out,'w') as stream: stream.write(content)
 finally: os.close(fd)
'''


GUEST_INSTALL_ANTIGRAVITY = GUEST_COMMON + r'''
# Spool the large archive to a private file; neither native executable is
# buffered in memory, and ZIP members never choose filesystem destinations.
version_dir='/usr/local/libexec/antigravity-'+PIN['version']
fd=directory(version_dir)
staged=[]
# Reclaim only this installer's known, root-owned staging names after a killed
# install. Never remove files belonging to a live process or an unknown name.
for entry in os.listdir(fd):
 for prefix in ('.server.par-', '.localharness_external-', '.launch.py-'):
  suffix=entry.removeprefix(prefix)
  if suffix==entry or not suffix.isdecimal():continue
  info=os.stat(entry,dir_fd=fd,follow_symlinks=False)
  if not stat.S_ISREG(info.st_mode) or info.st_uid!=os.getuid():continue
  try:os.kill(int(suffix),0)
  except ProcessLookupError:os.unlink(entry,dir_fd=fd)
def stage(source,name,size,digest):
 temporary='.'+name+'-'+str(os.getpid())
 out=os.open(temporary,os.O_RDWR|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o755,dir_fd=fd)
 staged.append(temporary)
 with os.fdopen(out,'w+b') as output:
  remaining=size+1
  while remaining:
   block=source.read(min(1048576,remaining))
   if not block:break
   output.write(block);remaining-=len(block)
  output.flush();os.fsync(output.fileno());output.seek(0)
  if os.fstat(output.fileno()).st_size!=size or hashlib.file_digest(output,'sha256').hexdigest()!=digest:raise ValueError('runtime member mismatch')
 return temporary
try:
 with tempfile.TemporaryFile() as archive:
  remaining=PIN['size']+1;digest=hashlib.sha256()
  while remaining:
   block=sys.stdin.buffer.read(min(1048576,remaining))
   if not block:break
   archive.write(block);digest.update(block);remaining-=len(block)
  if archive.tell()!=PIN['size'] or digest.hexdigest()!=PIN['sha256']:raise ValueError('archive mismatch')
  archive.seek(0)
  with zipfile.ZipFile(archive) as bundle:
   if {i.filename for i in bundle.infolist()}!={'agy_acp_server.par','localharness_external'} or len(bundle.infolist())!=2:raise ValueError('archive members')
   outputs=[]
   for name,target,size,digest in [('agy_acp_server.par','server.par',PIN['binary_size'],PIN['binary_sha256']),('localharness_external','localharness_external',PIN['harness_size'],PIN['harness_sha256'])]:
    info=bundle.getinfo(name)
    if info.file_size!=size or not stat.S_ISREG(info.external_attr>>16) or info.flag_bits&1:raise ValueError('invalid ZIP member')
    with bundle.open(info) as source:outputs.append((stage(source,target,size,digest),target))
   for temporary,target in outputs:os.rename(temporary,target,src_dir_fd=fd,dst_dir_fd=fd)
 source=io.BytesIO(LAUNCHER.encode());data=LAUNCHER.encode()
 temporary=stage(source,'launch.py',len(data),hashlib.sha256(data).hexdigest())
 os.rename(temporary,'launch.py',src_dir_fd=fd,dst_dir_fd=fd);os.fsync(fd)
finally:
 for temporary in staged:
  try:os.unlink(temporary,dir_fd=fd)
  except FileNotFoundError:pass
 os.close(fd)
notice=PIN['notice']+'Archive SHA256: '+PIN['sha256']+'\n'
with tempfile.TemporaryDirectory(prefix='veg-agy-notices-') as work, tempfile.TemporaryFile() as output:
  os.chown(work,1000,1000)
  result=subprocess.run([version_dir+'/server.par','--uid=','--notices'],user=1000,group=1000,extra_groups=[],env={'HOME':work,'TMPDIR':work,'PATH':'/usr/bin:/bin'},cwd=work,stdout=output,stderr=subprocess.DEVNULL,timeout=60)
  if result.returncode!=0 or not 0<os.fstat(output.fileno()).st_size<=16777216:raise ValueError('runtime notices unavailable')
  output.seek(0);notice+='\n'+output.read(16777217).decode('utf-8')
fd=directory('/usr/share/doc/vegetableos/antigravity')
try:
 temporary='.NOTICE-'+str(os.getpid())
 out=os.open(temporary,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o644,dir_fd=fd)
 with os.fdopen(out,'w') as output:output.write(notice)
 os.rename(temporary,'NOTICE',src_dir_fd=fd,dst_dir_fd=fd)
finally:
 try:os.unlink(temporary,dir_fd=fd)
 except FileNotFoundError:pass
 os.close(fd)
fd=directory('/usr/local/bin')
temporary='.agy-link-'+str(os.getpid())
try:
 os.symlink(version_dir+'/launch.py',temporary,dir_fd=fd)
 os.rename(temporary,'agy_acp_server.par',src_dir_fd=fd,dst_dir_fd=fd);os.fsync(fd)
finally:
 try:os.unlink(temporary,dir_fd=fd)
 except FileNotFoundError:pass
 os.close(fd)
'''


def install(name, project, launcher):
    pin = PINS[name]
    if not project or len(project) > 48 or any(c not in 'abcdefghijklmnopqrstuvwxyz0123456789-' for c in project):
        raise ValueError('invalid workspace')
    if len(launcher.encode()) > 65536 or not launcher.startswith('#!/usr/bin/python3\n'):
        raise ValueError('invalid launcher')
    probe = "import hashlib,pathlib; p=pathlib.Path('/usr/local/libexec/"+name+"'); w=pathlib.Path('/usr/local/bin/"+name+"'); assert not p.is_symlink() and p.is_file() and p.stat().st_size=="+str(pin.get('binary_size',pin['size']))+"; assert hashlib.file_digest(p.open('rb'),'sha256').hexdigest()=="+repr(pin.get('binary_sha256',pin['sha256']))+"; assert not w.is_symlink() and w.read_text()=="+repr(launcher)
    if name=='antigravity':
        directory='/usr/local/libexec/antigravity-'+pin['version']
        probe="import hashlib,pathlib,os; root=pathlib.Path("+repr(directory)+"); w=pathlib.Path('/usr/local/bin/agy_acp_server.par'); assert w.is_symlink() and os.readlink(w)==str(root/'launch.py'); assert (root/'launch.py').read_text()=="+repr(launcher)
        for filename,size,digest in [('server.par',pin['binary_size'],pin['binary_sha256']),('localharness_external',pin['harness_size'],pin['harness_sha256'])]:
            probe+="; p=root/"+repr(filename)+"; assert not p.is_symlink() and p.is_file() and p.stat().st_size=="+str(size)+"; assert hashlib.file_digest(p.open('rb'),'sha256').hexdigest()=="+repr(digest)
    if subprocess.run(['/usr/bin/incus','exec','ws-'+project,'--','/usr/bin/python3','-I','-c',probe],timeout=30,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode == 0:
        return
    cache = Path('/var/lib/vegetableos/workspace-clis')
    cache.mkdir(mode=0o700,parents=True,exist_ok=True)
    if cache.is_symlink() or cache.stat().st_uid!=os.geteuid() or stat.S_IMODE(cache.stat().st_mode)!=0o700:
        raise ValueError('unsafe CLI cache')
    lock=os.open(cache/'.lock',os.O_CREAT|os.O_RDWR|os.O_NOFOLLOW,0o600)
    with os.fdopen(lock,'w') as lease:
        fcntl.flock(lease,fcntl.LOCK_EX)
        path=artifact(cache,pin)
    script='PIN='+repr(pin)+'\nNAME='+repr(name)+'\nLAUNCHER='+repr(launcher)+'\n'+(GUEST_INSTALL_ANTIGRAVITY if name=='antigravity' else GUEST_INSTALL)
    with path.open('rb') as payload:
        subprocess.run(['/usr/bin/incus','exec','ws-'+project,'--','/usr/bin/python3','-I','-c',script],stdin=payload,check=True,timeout=240 if name=='antigravity' else 120,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)


if __name__ == '__main__':
    try:
        install(sys.argv[1],sys.argv[2],sys.stdin.read(65537))
    except Exception:
        sys.exit('CLI installation unavailable (node artifact verification or guest install failed)')
