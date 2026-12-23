#!/bin/bash
set -Eeuo pipefail
cd /work
. /suite/credentials.sh
qp=
trap 'if [[ -n $qp ]]; then kill "$qp" 2>/dev/null || :; wait "$qp" 2>/dev/null || :; fi' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
scenario=S12-fleet-hub-then-node
res() { printf '%-34s %s\n' "$1" "$2" | tee -a results.txt; }
trap 'rc=$?; res "$scenario" FAIL; exit "$rc"' ERR
ovmf=/usr/share/edk2/ovmf
base=(-accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -monitor none -nic user,model=virtio-net-pci -no-reboot -drive if=pflash,format=raw,readonly=on,file="$ovmf/OVMF_CODE.fd")
stick=(-device qemu-xhci -drive if=none,id=U,format=raw,file=s12-stick.img -device usb-storage,drive=U,bootindex=0)
# Every byte of the stick, except that systemd-boot 262 keeps a new random seed in its own partition.
stick_checksum() {
  local start size
  read -r start size < <(sfdisk --json s12-stick.img | python3 -c 'import json,sys; p=json.load(sys.stdin)["partitiontable"]["partitions"][1]; print(p["start"]*512, p["size"]*512)')
  rm -rf s12-esp; mkdir s12-esp
  mcopy -s -i "s12-stick.img@@$start" '::/*' s12-esp
  [[ -s s12-esp/EFI/BOOT/BOOTX64.EFI ]]
  rm -f s12-esp/loader/random-seed
  { head -c "$start" s12-stick.img; tail -c "+$((start + size + 1))" s12-stick.img
    find s12-esp -type f -print0 | sort -z | xargs -0 sha256sum; } | sha256sum
  rm -rf s12-esp
}
# Positive control without exposing the credential values.
python3 /suite/fleet-proof.py before s12-personal.iso | tee s12-before-proof.txt
python3 /suite/reuse-loop.py prepare /work/veg-cli /work/s12-config.toml /iso/installer.iso /work/s12-stick.img | tee s12-reuse-proof.txt
# Mount the settings as a desktop does, change them with a command, and pull the stick out without ejecting it.
mounted() { # stick command...
  local start loop
  start=$(sfdisk --json "$1" | python3 -c 'import json,sys; print(json.load(sys.stdin)["partitiontable"]["partitions"][2]["start"])')
  loop=$(losetup --find --show --offset $((start * 512)) --sizelimit 16M "$1")
  mount -t vfat "$loop" /mnt
  (cd /mnt; "${@:2}")
  sync --file-system /mnt
  dd if="$loop" of=mounted.fat iflag=direct bs=1M status=none
  umount /mnt
  losetup --detach "$loop"
  [[ $(od -An -tu1 -j37 -N1 mounted.fat) -eq 1 ]]  # Still marked as in use.
  dd if=mounted.fat of="$1" bs=512 seek="$start" conv=notrunc status=none
  rm mounted.fat
}
mounted s12-stick.img sh -c 'mkdir .fseventsd && echo mac >.fseventsd/fseventsd-uuid'
for role in hub node; do
  qemu-img create -q -f qcow2 "s12-$role.qcow2" 80G
  cp "$ovmf/OVMF_VARS.fd" "s12-$role.vars"
  serial=FAKE-T19-HUB; [[ $role == hub ]] || serial=FAKE-T19-NODE
  timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" -smbios type=1,product=FAKE-Model \
    -serial file:"s12-$role-install.serial.log" -drive if=pflash,format=raw,file="s12-$role.vars" \
    "${stick[@]}" -drive if=none,id=A,format=qcow2,file="s12-$role.qcow2" -device virtio-blk-pci,drive=A,serial="$serial"
  grep -q 'installation complete' "s12-$role-install.serial.log"
  if [[ $role == hub ]]; then
    grep -q 'Fleet hub claimed: hub block erased; claim marker and identity readback verified' s12-hub-install.serial.log
    python3 /suite/fleet-proof.py after s12-stick.img | tee s12-after-proof.txt
    python3 /suite/reuse-loop.py claim /work/veg-cli /work/s12-config.toml /iso/installer.iso /work/s12-stick.img | tee -a s12-reuse-proof.txt
    stick_checksum > s12-claimed-stick.sha256
  else
    grep -q 'Fleet stick already claimed: installing node' s12-node-install.serial.log
    if grep -q 'Fleet hub claimed:' s12-node-install.serial.log; then false; fi
    [[ $(stick_checksum) == "$(<s12-claimed-stick.sha256)" ]]
  fi
  DRILL_OWNER_KEY=/work/s12-claim-public.txt DRILL_SECRETS=/work/s12-secrets.txt creds /suite/fleet-inspect.sh
  timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" -smbios type=1,product=FAKE-Model \
    -serial file:"s12-$role-boot.serial.log" -serial file:"s12-$role.drill.log" \
    -drive if=pflash,format=raw,file="s12-$role.vars" "${CREDS[@]}" \
    -drive if=none,id=A,format=qcow2,file="s12-$role.qcow2" -device virtio-blk-pci,drive=A,serial="$serial"
  grep -q "^S12-$role-INSPECT-PASS" "s12-$role.drill.log"
  grep -q 'firstboot: ok' "s12-$role-boot.serial.log"
done
grep -q 'Fleet node waiting for hub and owner approval' s12-node-boot.serial.log
python3 - <<'PY' | tee s12-keys-proof.txt
from pathlib import Path
import re
hub = Path('s12-hub.drill.log').read_text()
node = Path('s12-node.drill.log').read_text()
for what in ['SSH-FINGERPRINT', 'MACHINE-ID']:
    a = re.search(f'S12-hub-{what}:(.*)', hub)[1].strip()
    b = re.search(f'S12-node-{what}:(.*)', node)[1].strip()
    assert a and b and a != b
    print(f'S12-DISTINCT-{what}: {a} != {b}')
assert Path('s12-claim-public.txt').read_text() in hub
print('S12d-QEMU: node pinned public key and hub matching private key root-only')
PY
if grep -a -F -l -f s12-secrets.txt /work/s12*.serial.log /work/s12*.drill.log; then false; else [[ $? = 1 ]]; fi
python3 /suite/reuse-loop.py finish /work/veg-cli /work/s12-config.toml /iso/installer.iso /work/s12-stick.img | tee -a s12-reuse-proof.txt
res S12-fleet-hub-then-node PASS

# Real post-erase failure: target is writable/exclusively openable, but QEMU
# rejects all writes after a successful probe. No production test hook.
# Retry uses a replacement disk serial on the SAME machine UUID.
cat > s12c-errors.conf <<'FAULT'
[inject-error]
event = "write_aio"
errno = "5"
once = "off"
immediately = "on"
FAULT
scenario=S12c-failed-hub-recovery
cp --reflink=auto --sparse=always s12-personal.iso s12c-stick.img
qemu-img create -q -f qcow2 s12c-target.qcow2 80G
qemu-img create -q -f qcow2 s12c-replacement.qcow2 80G
for attempt in fail retry; do
  cp "$ovmf/OVMF_VARS.fd" "s12c-$attempt.vars"
  target=(-drive if=none,id=A,format=qcow2,file=s12c-replacement.qcow2 -device virtio-blk-pci,drive=A,serial=FAKE-T19-REPLACED)
  if [[ $attempt == fail ]]; then
    target=(-blockdev driver=file,node-name=target-file,filename=s12c-target.qcow2
      -blockdev driver=blkdebug,node-name=target-fault,image=target-file,config=/work/s12c-errors.conf
      -blockdev driver=qcow2,node-name=A,file=target-fault
      -device virtio-blk-pci,drive=A,serial=FAKE-T19-HUB)
  fi
  timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
    -serial file:"s12c-$attempt.serial.log" -drive if=pflash,format=raw,file="s12c-$attempt.vars" \
    -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img \
    -append 'root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=0' \
    -device qemu-xhci -drive if=none,id=U,format=raw,file=s12c-stick.img -device usb-storage,drive=U \
    -smbios type=1,product=FAKE-Model,uuid=01901901-1901-4901-8901-019019019019 "${target[@]}"
  grep -q 'installation aborted:' "s12c-$attempt.serial.log"
done
grep -q 'Fleet hub claimed:' s12c-fail.serial.log
grep -q 'this PC has the same firmware UUID as the hub this stick set up' s12c-retry.serial.log
grep -q 'If the hub already runs on another PC, keep that hub and its tunnel credential' s12c-retry.serial.log
grep -q 'this stick refuses this PC on every start, because the two share a firmware UUID. Compare /sys/class/dmi/id/product_uuid on the hub to confirm.' s12c-retry.serial.log
grep -q 'if the hub install failed on this PC, run `veg iso personalize`' s12c-retry.serial.log
if grep -q 'installing node\|installation complete\|command:.*bootc' s12c-retry.serial.log; then false; fi
[[ $(qemu-img map --output=json s12c-target.qcow2 | python3 -c 'import json,sys; print(sum(x["length"] for x in json.load(sys.stdin) if x.get("data")))') = 0 ]]
python3 /suite/fleet-proof.py after s12c-stick.img | tee s12c-proof.txt
res S12c-failed-hub-recovery PASS

# Cheap refusal: read-only USB config must never claim the hub or start bootc.
scenario=S12e-read-only-stick-refuses-hub
cp "$ovmf/OVMF_VARS.fd" s12e.vars
qemu-img create -q -f qcow2 s12e-target.qcow2 80G
sha256sum s12-personal.iso > s12e-before.sha256
timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
  -serial file:s12e.serial.log -drive if=pflash,format=raw,file=s12e.vars \
  -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img \
  -append 'root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=0' \
  -device qemu-xhci -drive if=none,id=U,format=raw,readonly=on,file=s12-personal.iso -device usb-storage,drive=U \
  -drive if=none,id=A,format=qcow2,file=s12e-target.qcow2 -device virtio-blk-pci,drive=A,serial=FAKE-T19-READONLY
grep -q 'fleet hub requires writable exclusive media; refusing hub role' s12e.serial.log
if grep -q 'Fleet hub claimed:\|command:.*bootc\|installation complete' s12e.serial.log; then false; fi
sha256sum --check s12e-before.sha256
[[ $(qemu-img map --output=json s12e-target.qcow2 | python3 -c 'import json,sys; print(sum(x["length"] for x in json.load(sys.stdin) if x.get("data")))') = 0 ]]
res S12e-read-only-stick-refuses-hub PASS

# A stick whose settings themselves changed is refused before anything is written.
scenario=S12f-changed-settings-refused
cp "$ovmf/OVMF_VARS.fd" s12f.vars
qemu-img create -q -f qcow2 s12f-target.qcow2 80G
cp --reflink=auto --sparse=always s12-personal.iso s12f-stick.img
mounted s12f-stick.img sh -c 'echo "# changed" >>vegos.toml'
timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
  -serial file:s12f.serial.log -drive if=pflash,format=raw,file=s12f.vars \
  -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img \
  -append 'root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=0' \
  -device qemu-xhci -drive if=none,id=U,format=raw,file=s12f-stick.img -device usb-storage,drive=U \
  -drive if=none,id=A,format=qcow2,file=s12f-target.qcow2 -device virtio-blk-pci,drive=A,serial=FAKE-T19-CHANGED
grep -q 'incomplete or corrupt fleet VEGCONFIG' s12f.serial.log
if grep -q 'Fleet hub claimed:\|command:.*bootc\|installation complete' s12f.serial.log; then false; fi
[[ $(qemu-img map --output=json s12f-target.qcow2 | python3 -c 'import json,sys; print(sum(x["length"] for x in json.load(sys.stdin) if x.get("data")))') = 0 ]]
res S12f-changed-settings-refused PASS
