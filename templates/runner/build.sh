#!/bin/bash
# Offline overlay in the existing disposable template builder. No credentials.
set -euo pipefail
[[ -f /.dockerenv && -f /work/base.qcow2 && -f /work/runner.tar.gz ]]
cd /work
loop=''
cleanup() {
    umount root 2>/dev/null || :
    [[ -z $loop ]] || losetup -d "$loop"
    rm -f runner.raw
    chown -R "$OWNER" /work
}
trap cleanup EXIT
sha256sum -c base.sha256
qemu-img convert -O raw base.qcow2 runner.raw
loop=$(losetup --find --show --partscan runner.raw)
mkdir -p root
mount "${loop}p1" root
python3 /repo/templates/runner/install.py /work/root /work/runner.tar.gz
umount root
losetup -d "$loop"; loop=''
qemu-img convert -c -O qcow2 runner.raw runner-1.0.0.qcow2.partial
mv runner-1.0.0.qcow2.partial runner-1.0.0.qcow2
mkdir -p metadata
cat > metadata/metadata.yaml <<'META'
architecture: x86_64
creation_date: 1793232000
properties:
  os: Ubuntu
  release: resolute
  variant: vegetableos-runner
  version: "1.0.0"
META
tar --sort=name --mtime=@1793232000 --owner=0 --group=0 --numeric-owner -C metadata -cJf runner-1.0.0.metadata.tar.xz metadata.yaml
sha256sum runner-1.0.0.qcow2 runner-1.0.0.metadata.tar.xz > runner.sha256
