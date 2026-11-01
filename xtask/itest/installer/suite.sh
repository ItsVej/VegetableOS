#!/bin/bash
# Installer verification suite (runs inside Docker; /work = workspace target/itest/installer/).
set -uo pipefail
[[ ${1:-} == /work && -f /work/.installer-output ]] || { echo "Refusing non-workspace scratch directory" >&2; exit 1; }
cleanup() {
  local rc=$?
  jobs -pr | xargs -r kill 2>/dev/null || :
  wait 2>/dev/null || :
  if [[ $rc != 0 ]] || grep -q FAIL /work/results.txt 2>/dev/null; then
    echo 'FAILURE: scratch retained in /work for diagnosis only'
    return
  fi
  rm -f /work/s13-config.toml /work/s15-config.toml /work/largest-stick.img
  rm -f /work/s12-personal.iso /work/s12-config.toml /work/s12-secrets.txt
  rm -f /work/s9-personal.iso /work/s9-owner /work/s9-owner.pub /work/s9-config.toml /work/s9-secrets.txt /work/s10-*.toml /work/s10-*.fat
  rm -f /work/*.qcow2 /work/*.qcow2.raw /work/*.vars /work/*.mon /work/*-stick.img /work/efiboot.img /work/image-b.ext4 /work/image-b.tar
  rm -f /work/pxe/vmlinuz /work/pxe/initrd.img
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
bash /suite/prepare-b.sh || exit 1
S=/work; ISO=/iso/installer.iso; cd "$S"
OVMF=/usr/share/edk2/ovmf/OVMF_CODE.fd
mkdir -p "$S/pxe"
# The FAT ESP exists only as appended GPT partition 2, outside the ISO9660 tree.
xorriso -indev "$ISO" -report_el_torito plain -report_system_area plain > iso-layout.txt 2>&1 || exit 1
sfdisk --json "$ISO" > iso-partitions.json || exit 1
read -r esp_start esp_size < <(python3 /suite/validate-iso.py "$ISO")
[ -n "$esp_start" ] && [ -n "$esp_size" ] || exit 1
dd if="$ISO" of="$S/efiboot.img" bs=512 skip="$esp_start" count="$esp_size" status=none || exit 1
mcopy -o -i "$S/efiboot.img" ::/images/vmlinuz "$S/pxe/vmlinuz" || exit 1
mcopy -o -i "$S/efiboot.img" ::/images/initrd.img "$S/pxe/initrd.img" || exit 1
KARGS="root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=0"
blank() { rm -f "$1"; qemu-img create -q -f qcow2 "$1" 80G; }
datadisk() { rm -f "$1" "$1.raw"; truncate -s 80G "$1.raw"; printf 'label: gpt\n,1G\n,\n' | sfdisk -q "$1.raw"; \
             dd if=/dev/urandom of="$1.raw" bs=1M count=8 seek=1100 conv=notrunc status=none; \
             qemu-img convert -O qcow2 "$1.raw" "$1"; rm -f "$1.raw"; }
alloc() { qemu-img map --output=json "$1" | python3 -c 'import json,sys; print(sum(x["length"] for x in json.load(sys.stdin) if x.get("data")))'; }
vm() { # name timeout extra-args...
  local n=$1 to=$2; shift 2; cp /usr/share/edk2/ovmf/OVMF_VARS.fd "$n.vars"
  timeout --foreground "$to" qemu-system-x86_64 -accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -monitor none \
    -nic none -no-reboot -serial file:"$n.serial.log" \
    -drive if=pflash,format=raw,readonly=on,file=$OVMF -drive if=pflash,format=raw,file="$n.vars" "$@"; VM_RC=$?; echo "$n qemu-exit=$VM_RC"; return "$VM_RC"; }
disk() { echo "-drive if=none,id=$2,format=qcow2,file=$1 -device virtio-blk-pci,drive=$2,serial=$3"; }
cd_kernel() { echo "-drive file=$ISO,media=cdrom,readonly=on -kernel $S/pxe/vmlinuz -initrd $S/pxe/initrd.img"; }
res() { printf '%-34s %s\n' "$1" "$2" | tee -a results.txt; }
: > results.txt
# Check the new storage layout before spending time on the existing regressions.
bash /suite/suite-pool.sh || exit 1

# S1 two blank disks -> abort, nothing written
blank s1a.qcow2; blank s1b.qcow2
vm s1 900 -drive file="$ISO",media=cdrom,readonly=on $(disk s1a.qcow2 A TARGET-A) $(disk s1b.qcow2 B TARGET-B)
[ "$VM_RC" = 0 ] && grep -q 'found 2' s1.serial.log && grep -q 'Install VegetableOS (blank disk; e + veg.disk=SERIAL)' s1.serial.log && [ "$(alloc s1a.qcow2)" = 0 ] && [ "$(alloc s1b.qcow2)" = 0 ] && res S1-two-blank-abort PASS || res S1-two-blank-abort FAIL

# S2 data disk + blank disk -> installs to blank only; data disk byte-identical
datadisk s2a.qcow2; blank s2b.qcow2; cp --sparse=always s2a.qcow2 s2-before.qcow2 || exit 1
vm s2 1200 $(cd_kernel) -append "$KARGS" $(disk s2a.qcow2 A DATA-A) $(disk s2b.qcow2 B TARGET-B)
qemu-img compare -q s2-before.qcow2 s2a.qcow2; S2_COMPARE=$?
[ "$VM_RC" = 0 ] && grep -q 'installation complete' s2.serial.log && [ "$S2_COMPARE" = 0 ] && [ "$(alloc s2b.qcow2)" != 0 ] && res S2-data+blank-installs-blank PASS || res S2-data+blank-installs-blank "FAIL (compare=$S2_COMPARE)"

# S3 only a data disk -> abort with veg.disk hint; untouched. Keep the screen up 40 s and capture VGA.
datadisk s3a.qcow2; cp --sparse=always s3a.qcow2 s3-before.qcow2 || exit 1; cp /usr/share/edk2/ovmf/OVMF_VARS.fd s3.vars; rm -f s3.mon s3-*.ppm
timeout --foreground 600 qemu-system-x86_64 -accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none \
  -monitor unix:$S/s3.mon,server,nowait -nic none -no-reboot -serial file:s3.serial.log \
  -drive if=pflash,format=raw,readonly=on,file=$OVMF -drive if=pflash,format=raw,file=s3.vars \
  $(cd_kernel) -append "${KARGS/veg.abort_wait=0/veg.abort_wait=40}" $(disk s3a.qcow2 A DATA-A) & QP=$!
for i in $(seq 1 120); do sleep 2; if grep -q 'already hold data' s3.serial.log 2>/dev/null; then sleep 6; \
  python3 -c "import socket;s=socket.socket(socket.AF_UNIX);s.connect('$S/s3.mon');s.recv(4096);s.send(b'screendump $S/s3-screen.ppm\\n');import time;time.sleep(2)"; break; fi; done
wait $QP; S3_RC=$?; echo "s3 qemu-exit=$S3_RC"
qemu-img compare -q s3-before.qcow2 s3a.qcow2; S3_COMPARE=$?
[ "$S3_RC" = 0 ] && grep -q 'already hold data' s3.serial.log && grep -Fq 'veg.disk=<serial>' s3.serial.log && [ -s s3-screen.ppm ] && [ "$S3_COMPARE" = 0 ] && res S3-data-only-abort-hint+screen PASS || res S3-data-only-abort-hint+screen FAIL

# S4 explicit serial selects the data disk
datadisk s4a.qcow2; cp --sparse=always s4a.qcow2 s4-before.qcow2 || exit 1
vm s4 1200 $(cd_kernel) -append "$KARGS veg.disk=DATA-A" $(disk s4a.qcow2 A DATA-A)
S4_RC=$VM_RC
qemu-img compare -q s4-before.qcow2 s4a.qcow2; S4_COMPARE=$?
[ "$S4_RC" = 0 ] && grep -q 'installation complete' s4.serial.log && [ "$S4_COMPARE" = 1 ] && res S4-serial-installs-data-disk PASS || res S4-serial-installs-data-disk FAIL

# S5 real firmware + systemd-boot, ISO as a USB stick on xHCI, one blank disk -> installs + powers off
blank s5a.qcow2; cp "$ISO" s5-stick.img
vm s5 1200 -device qemu-xhci -drive if=none,id=U,format=raw,file=s5-stick.img -device usb-storage,drive=U,bootindex=0 \
   $(disk s5a.qcow2 A TARGET-A)
if grep -qi GRUB s5.serial.log; then res S5-usb-stick-install 'FAIL (GRUB found)'; exit 1; fi
[ "$VM_RC" = 0 ] && grep -q 'installation complete' s5.serial.log && grep -q 'Remove the installer medium' s5.serial.log && grep -q 'Install VegetableOS' s5.serial.log && res S5-usb-stick-install PASS || res S5-usb-stick-install FAIL

# S6 inspect the booted system through systemd's SMBIOS unit credentials.
. /suite/credentials.sh
cp s5.vars s6.vars
creds /suite/inspect.sh
timeout --foreground 420 qemu-system-x86_64 -accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -monitor none -nic none \
  -serial file:s6.serial.log -serial file:s6.drill.log \
  -drive if=pflash,format=raw,readonly=on,file=$OVMF -drive if=pflash,format=raw,file=s6.vars \
  "${CREDS[@]}" $(disk s5a.qcow2 A TARGET-A)
S6_RC=$?
if grep -qi GRUB s6.serial.log; then res S6-installed-systemd-boot-composefs 'FAIL (GRUB found)'; exit 1; fi
if [ "$S6_RC" = 0 ] && grep -q '^S6-INSPECT-PASS' s6.drill.log && grep -q 'systemd-boot' s6.drill.log && grep -q 'login:' s6.serial.log; then
  res S6-installed-systemd-boot-composefs PASS
else res S6-installed-systemd-boot-composefs FAIL; fi
rm -f s5-stick.img
cp --reflink=auto --sparse=always s5a.qcow2 s8a.qcow2 || exit 1
bash /suite/suite-s7.sh || exit 1
bash /suite/suite-s8.sh || exit 1
# The generic suite is complete. Release its successful scratch before the
# personal installs; retain every disk if any generic scenario failed.
if grep -q FAIL results.txt || [[ $(grep -c PASS results.txt) != 10 ]]; then exit 1; fi
rm -f s[1-8]*.qcow2 s[1-8]*.vars image-b.ext4 image-b.tar efiboot.img
bash /suite/suite-personal.sh || exit 1
bash /suite/suite-fleet.sh || exit 1
grep -q 'S12b-DUPLICATE-HUB-PROOF:' s12-primitives.log || exit 1
grep -q 'S12d-PINNED-HUB-PROOF:' s12-primitives.log || exit 1
res S12b-duplicate-hub-preflight PASS
res S12d-pinned-hub-identity PASS
# Release earlier successful VM scratch before the largest-target installs.
if grep -q FAIL results.txt || [[ $(grep -c PASS results.txt) != 18 ]]; then exit 1; fi
rm -f s9-personal.iso s12-personal.iso s*.qcow2 s*-stick.img
bash /suite/suite-largest.sh || exit 1
echo DONE
if grep -q FAIL results.txt || [ "$(grep -c PASS results.txt)" != 23 ]; then exit 1; fi
