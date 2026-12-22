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
# Read the shipped entry so direct kernel boots retain every live safety option.
kargs=$(mtype -i /work/efiboot.img ::/loader/entries/veg-install.conf | sed -n 's/^options //p')
[[ -n $kargs ]]
kargs+=" veg.abort_wait=0"
# Name, disk, OS root in GiB. S18b is a drive sold as 120 GB, the smallest that can hold a pool.
for spec in '18 200G 100' '18b 120034123776 44' '19 64G 0'; do
  read -r number size root <<< "$spec"
  scenario=S${number}-install-reserved-pool
  [[ $root != 0 ]] || scenario=S19-small-disk-no-pool
  qemu-img create -q -f qcow2 "s$number.qcow2" "$size"
  cp "$ovmf/OVMF_VARS.fd" "s$number.vars"
  target=(-drive if=none,id=A,format=qcow2,file="s$number.qcow2" -device ide-hd,drive=A,bus=ide.0,serial="POOL-TARGET-$number",rotation_rate=1)
  timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" \
    -serial file:"s$number.serial.log" -drive if=pflash,format=raw,file="s$number.vars" \
    -drive if=none,id=CD,file=/iso/installer.iso,media=cdrom,readonly=on -device ide-cd,drive=CD,bus=ide.1 \
    -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img \
    -append "$kargs" "${target[@]}"
  grep -q 'installation complete' "s$number.serial.log"
  if [[ $root != 0 ]]; then
    grep -q 'Reserved vegetableos-pool: GPT Linux LVM, blank signatures and root extent verified' "s$number.serial.log"
    grep -q -- "--root-size.*${root}G" "s$number.serial.log"
  else
    grep -q 'NO workspace pool: disk too small' s19.serial.log
    if grep -q -- '--root-size' s19.serial.log; then false; fi
  fi
  creds /suite/pool-inspect.sh
  timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
    -serial file:"s$number.boot.serial.log" -serial file:"s$number.drill.log" \
    -drive if=pflash,format=raw,file="s$number.vars" "${CREDS[@]}" "${target[@]}"
  if [[ $root != 0 ]]; then grep -q "^S18-POOL-BOOT-ENSURE-PASS root=$root" "s$number.drill.log"
  else grep -q '^S19-SMALL-NO-POOL-BOOT-PASS' s19.drill.log; fi
  res "$scenario" PASS
  if [[ $number == 18 ]]; then
    # Each variant consumes the pool and sentinel created by the preceding boot.
    for variant in serial largest rule; do
      scenario=S20-reinstall-existing-pool
      [[ $variant != largest ]] || scenario=S20b-reinstall-largest-wipe
      [[ $variant != rule ]] || scenario=S20c-reinstall-rule-wipe
      prefix="s20-$variant"
      python3 - "$variant" "$prefix" <<'PYCONFIG'
from pathlib import Path
import re, sys
text = Path('s9-config.toml').read_text()
targets = {
    'serial': '{ serial = "POOL-TARGET-18" }',
    'largest': '{ version = 1, largest = "internal-ssd", wipe = true }',
    'rule': '{ rule = { bus = "sata", min_size = 214748364800, max_size = 214748364800, model = "QEMU HARDDISK" }, wipe = true }',
}
Path(sys.argv[2] + '-config.toml').write_text(re.sub(r'^target = .*$', 'target = ' + targets[sys.argv[1]], text, flags=re.M))
PYCONFIG
      chmod 600 "$prefix-config.toml"
      /work/veg-cli iso personalize --iso /iso/installer.iso --config "$prefix-config.toml" --out "$prefix-stick.img" > "$prefix-cli.log" 2>&1
      creds /suite/reinstall-live.sh
      # Make live assertions a prerequisite of installation, not a racing unit.
      live_drop=$(printf '[Unit]\nRequires=drill.service\nAfter=drill.service\n' | base64 -w0)
      timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" \
        -serial file:"$prefix.serial.log" -serial file:"$prefix.live.log" \
        -drive if=pflash,format=raw,file=s18.vars "${CREDS[@]}" \
        -smbios "type=11,value=io.systemd.credential.binary:systemd.unit-dropin.veg-install.service~live-check=$live_drop" \
        -device qemu-xhci -drive if=none,id=U,format=raw,file="$prefix-stick.img" -device usb-storage,drive=U \
        -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img \
        -append "$kargs" "${target[@]}"
      grep -q '^S20-LIVE-TARGET-SWAP-PASS' "$prefix.live.log"
      swap_device=$(sed -n 's/^S20-LIVE-TARGET-SWAP-DEVICE=//p' "$prefix.live.log" | tr -d '\r')
      [[ $swap_device == /dev/* && $swap_device != *$'\n'* ]]
      grep -Eq "swapoff ${swap_device}([[:space:]]|$)" "$prefix.serial.log"
      grep -q '^S20-LIVE-ZRAM-PASS' "$prefix.live.log"
      grep -q 'installation complete' "$prefix.serial.log"
      if grep -q 'swapoff /dev/zram' "$prefix.serial.log"; then false; fi
      grep -q 'Deactivating the target volume group, thin pools and logical volumes: vgchange -an' "$prefix.serial.log"
      # Require blank signatures, then create a fresh pool and sentinel.
      creds /suite/pool-inspect.sh
      timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
        -serial file:"$prefix.boot.serial.log" -serial file:"$prefix.drill.log" \
        -drive if=pflash,format=raw,file=s18.vars "${CREDS[@]}" "${target[@]}"
      grep -q '^S18-POOL-BOOT-ENSURE-PASS root=100' "$prefix.drill.log"
      # A second firmware boot must activate the fresh pool without pool ensure.
      creds /suite/reinstall-reboot.sh
      timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
        -serial file:"$prefix.reboot.serial.log" -serial file:"$prefix.reboot.log" \
        -drive if=pflash,format=raw,file=s18.vars "${CREDS[@]}" "${target[@]}"
      grep -q '^S20-POOL-AUTOACTIVATION-PASS' "$prefix.reboot.log"
      res "$scenario" PASS
      rm -f "$prefix-stick.img" "$prefix-config.toml"
    done
  fi
  rm -f "s$number.qcow2" "s$number.vars"
done
