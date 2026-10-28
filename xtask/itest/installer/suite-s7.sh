#!/bin/bash
set -uo pipefail
S=/work; cd "$S"
. /suite/credentials.sh
creds /suite/drill.sh
cp s6.vars s7.vars
timeout --foreground 1500 qemu-system-x86_64 -accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -monitor none -nic none \
  -serial file:s7.serial.log -serial file:s7.drill.log \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/ovmf/OVMF_CODE.fd -drive if=pflash,format=raw,file=s7.vars \
  -drive if=none,id=A,format=qcow2,file=s5a.qcow2 -device virtio-blk-pci,drive=A,serial=TARGET-A \
  -drive if=none,id=B,format=raw,readonly=on,file=image-b.ext4 -device virtio-blk-pci,drive=B,serial=IMGB \
  "${CREDS[@]}"
rc=$?
if [ "$rc" = 0 ] && python3 /suite/validate-s7.py; then
  printf '%-34s %s\n' S7-composefs-switch-rollback PASS | tee -a results.txt
else printf '%-34s %s\n' S7-composefs-switch-rollback "FAIL (qemu=$rc)" | tee -a results.txt; exit 1; fi
