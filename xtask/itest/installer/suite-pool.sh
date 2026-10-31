#!/bin/bash
# Real bootc installs and pool creation; sparse disks only inside Docker/QEMU.
set -Eeuo pipefail
cd /work
scenario=S18-install-reserved-pool
trap 'rc=$?; res "$scenario" FAIL; exit "$rc"' ERR
res() { printf '%-34s %s\n' "$1" "$2" | tee -a results.txt; }
. /suite/credentials.sh
ovmf=/usr/share/edk2/ovmf
base=(-accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -monitor none -nic none -no-reboot
  -drive if=pflash,format=raw,readonly=on,file="$ovmf/OVMF_CODE.fd")
for spec in '18 200' '19 64'; do
  read -r number size <<< "$spec"
  scenario=S${number}-install-reserved-pool
  [[ $number == 18 ]] || scenario=S19-small-disk-no-pool
  qemu-img create -q -f qcow2 "s$number.qcow2" "${size}G"
  cp "$ovmf/OVMF_VARS.fd" "s$number.vars"
  target=(-drive if=none,id=A,format=qcow2,file="s$number.qcow2" -device virtio-blk-pci,drive=A,serial="POOL-TARGET-$number")
  timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" \
    -serial file:"s$number.serial.log" -drive if=pflash,format=raw,file="s$number.vars" \
    -drive file=/iso/installer.iso,media=cdrom,readonly=on \
    -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img \
    -append 'root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=0' "${target[@]}"
  grep -q 'installation complete' "s$number.serial.log"
  if [[ $number == 18 ]]; then
    grep -q 'Reserved vegetableos-pool: GPT Linux LVM, blank signatures and root extent verified' s18.serial.log
    grep -q -- '--root-size.*100G' s18.serial.log
  else
    grep -q 'NO workspace pool: disk too small' s19.serial.log
    if grep -q -- '--root-size' s19.serial.log; then false; fi
  fi
  creds /suite/pool-inspect.sh
  timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
    -serial file:"s$number.boot.serial.log" -serial file:"s$number.drill.log" \
    -drive if=pflash,format=raw,file="s$number.vars" "${CREDS[@]}" "${target[@]}"
  if [[ $number == 18 ]]; then grep -q '^S18-POOL-BOOT-ENSURE-PASS' s18.drill.log
  else grep -q '^S19-SMALL-NO-POOL-BOOT-PASS' s19.drill.log; fi
  res "$scenario" PASS
  rm -f "s$number.qcow2" "s$number.vars"
done
