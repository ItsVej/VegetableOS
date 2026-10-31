#!/bin/bash
# All disks are sparse image files, visible only inside this suite's QEMU VMs.
set -Eeuo pipefail
cd /work
scenario=S13-largest-internal-ssd
res() { printf '%-34s %s\n' "$1" "$2" | tee -a results.txt; }
trap 'rc=$?; res "$scenario" FAIL; exit "$rc"' ERR
ovmf=/usr/share/edk2/ovmf
base=(-accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -monitor none -nic none -no-reboot
  -drive if=pflash,format=raw,readonly=on,file="$ovmf/OVMF_CODE.fd"
  -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img
  -append 'root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=0')
# GPT + nonzero data: whole guest-visible streams, including holes, are compared.
data() {
  local name=$1 size=$2
  truncate -s "${size}G" "$name.raw"
  printf 'label: gpt\n,1G\n,\n' | sfdisk -q "$name.raw"
  printf 'VOBP3T8-preserve-this-data\n' | dd of="$name.raw" bs=1 seek=2097152 conv=notrunc status=none
  qemu-img convert -O qcow2 "$name.raw" "$name.qcow2"
  rm "$name.raw"
  cp --sparse=always "$name.qcow2" "$name-before.qcow2"
}
# The CLI validates each target. Reuse a single ISO-sized stick scratch file.
media() {
  rm -f largest-stick.img
  /work/veg-cli iso personalize --iso /iso/installer.iso --config "$1" --out largest-stick.img > "$2-cli.log" 2>&1
  /work/veg-cli iso inspect largest-stick.img > "$2-inspect.log"
  grep -qi 'largest internal SSD' "$2-inspect.log"
}
# Assert the *real live probe*, not just the intended QEMU device configuration.
probe_proof() {
  python3 - "$1" "${@:2}" <<'PY'
import json, sys
from pathlib import Path
# Console status output can interleave multibyte characters. Decode only the
# JSON record; invalid or missing JSON still fails closed.
s = Path(sys.argv[1]).read_bytes()
line = next(l for l in s.splitlines() if b'Full disk snapshot: ' in l)
snapshot = json.loads(line.split(b'Full disk snapshot: ', 1)[1])
assert snapshot['thunderbolt_attached'] is False, snapshot
disks = snapshot['blockdevices']
byserial = {d['serial']: d for d in disks if d.get('serial')}
for serial in sys.argv[2:] or ['SMALL-SSD', 'LARGE-SSD']:
    d = byserial[serial]
    assert d['rota'] is False and d['rm'] is False and d['hotplug'] is False and d['internal'] is True, d
    if serial == 'NVME-SSD':
        assert d['tran'] == 'nvme' and '/nvme/' in d['sysfs_path'] and '/virtual/' not in d['sysfs_path'], d
        print('LIVE-NVME-PROBE-PASS:', d)
if 'USB-DATA' in byserial:
    d = byserial['USB-DATA']
    # USB HOTPLUG varies with udev; actual USB ancestry and removable are decisive.
    assert d['tran'] == 'usb' and d['internal'] is False and d['rm'] is True, d
    d = byserial['ROTATIONAL']
    assert d['rota'] is True, d
print('LIVE-PROBE-PASS: actual SSD/removable/hotplug/USB/rotational facts verified')
PY
}
for spec in 'small 80' 'large 96' 'usb 128' 'rotational 160'; do
  read -r name size <<< "$spec"; data "s13-$name" "$size"
done
media s13-config.toml s13
cp "$ovmf/OVMF_VARS.fd" s13.vars
timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" \
  -serial file:s13.serial.log -drive if=pflash,format=raw,file=s13.vars \
  -device qemu-xhci -drive if=none,id=U,format=raw,file=largest-stick.img -device usb-storage,drive=U \
  -drive if=none,id=A,format=qcow2,file=s13-small.qcow2 -device ide-hd,drive=A,bus=ide.0,serial=SMALL-SSD,rotation_rate=1 \
  -drive if=none,id=B,format=qcow2,file=s13-large.qcow2 -device ide-hd,drive=B,bus=ide.1,serial=LARGE-SSD,rotation_rate=1 \
  -drive if=none,id=C,format=qcow2,file=s13-usb.qcow2 -device usb-storage,drive=C,serial=USB-DATA,removable=on \
  -device virtio-scsi-pci,id=scsi \
  -drive if=none,id=D,format=qcow2,file=s13-rotational.qcow2 -device scsi-hd,drive=D,bus=scsi.0,serial=ROTATIONAL,rotation_rate=7200
probe_proof s13.serial.log | tee s13-proofs.txt
grep -q 'installation complete' s13.serial.log
grep -q 'serial=LARGE-SSD size=103079215104 bytes bus=sata; config: largest internal SSD' s13.serial.log
for name in small usb rotational; do qemu-img compare -q "s13-$name-before.qcow2" "s13-$name.qcow2"; done
if qemu-img compare -q s13-large-before.qcow2 s13-large.qcow2; then false; else [[ $? = 1 ]]; fi
echo 'S13: largest internal SSD installed; smaller SSD, larger USB and larger rotational disks byte-unchanged' | tee -a s13-proofs.txt
res "$scenario" PASS
rm -f s13-*.qcow2 largest-stick.img

scenario=S14-largest-tie-no-writes
data s14-small 80; data s14-large 80
media s13-config.toml s14
sha256sum largest-stick.img > s14-stick.sha256
cp "$ovmf/OVMF_VARS.fd" s14.vars
timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" \
  -serial file:s14.serial.log -drive if=pflash,format=raw,file=s14.vars \
  -device qemu-xhci -drive if=none,id=U,format=raw,file=largest-stick.img -device usb-storage,drive=U \
  -drive if=none,id=A,format=qcow2,file=s14-small.qcow2 -device ide-hd,drive=A,bus=ide.0,serial=SMALL-SSD,rotation_rate=1 \
  -drive if=none,id=B,format=qcow2,file=s14-large.qcow2 -device ide-hd,drive=B,bus=ide.1,serial=LARGE-SSD,rotation_rate=1
probe_proof s14.serial.log | tee s14-proofs.txt
grep -q 'installation aborted:.*largest internal SSD.*found 2 (ambiguous or absent)' s14.serial.log
if grep -q 'Chosen disk\|command:.*bootc\|installation complete' s14.serial.log; then false; fi
for name in small large; do qemu-img compare -q "s14-$name-before.qcow2" "s14-$name.qcow2"; done
sha256sum --check s14-stick.sha256 | tee -a s14-proofs.txt
res "$scenario" PASS
rm -f s14-*.qcow2 largest-stick.img

scenario=S15-largest-fleet-hub-and-node
# Claim the hub, then use the SAME stick for a distinct node. Defaults and a
# DMI target override both exercise this target, preserving the claim protocol.
media s15-config.toml s15
for role in hub node; do
  data s15-small 80; data s15-large 96
  serial=FAKE-T19-HUB; [[ $role == hub ]] || serial=LARGE-NODE
  uuid=00000000-0000-4000-8000-000000000015
  [[ $role == hub ]] || uuid=00000000-0000-4000-8000-000000000016
  cp "$ovmf/OVMF_VARS.fd" "s15-$role.vars"
  timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" \
    -smbios type=1,product=FAKE-Model,uuid="$uuid" \
    -serial file:"s15-$role.serial.log" -drive if=pflash,format=raw,file="s15-$role.vars" \
    -device qemu-xhci -drive if=none,id=U,format=raw,file=largest-stick.img -device usb-storage,drive=U \
    -drive if=none,id=A,format=qcow2,file=s15-small.qcow2 -device ide-hd,drive=A,bus=ide.0,serial=SMALL-SSD,rotation_rate=1 \
    -drive if=none,id=B,format=qcow2,file=s15-large.qcow2 -device ide-hd,drive=B,bus=ide.1,serial="$serial",rotation_rate=1
  grep -q 'installation complete' "s15-$role.serial.log"
  grep -q "serial=$serial .*config: largest internal SSD" "s15-$role.serial.log"
  qemu-img compare -q s15-small-before.qcow2 s15-small.qcow2
  if qemu-img compare -q s15-large-before.qcow2 s15-large.qcow2; then false; else [[ $? = 1 ]]; fi
  if [[ $role == hub ]]; then
    grep -q 'Fleet hub claimed: hub block erased; claim marker and identity readback verified' s15-hub.serial.log
    python3 /suite/fleet-proof.py after largest-stick.img | tee s15-claim-proof.txt
    sha256sum largest-stick.img > s15-claimed.sha256
  else
    grep -q 'Fleet stick already claimed: installing node' s15-node.serial.log
    sha256sum --check s15-claimed.sha256
  fi
  rm -f s15-*.qcow2
done
res "$scenario" PASS
rm -f largest-stick.img

# Real NVMe controller/namespace paths, through the unmodified live probe.
# S16 preserves a smaller SATA SSD; S17 has only NVMe internally (veg-xps-01).
for number in 16 17; do
  scenario=S${number}-largest-nvme
  [[ $number == 16 ]] || scenario=S17-largest-nvme-only-internal
  data "s$number-nvme" 96
  sata=()
  serials=(NVME-SSD)
  if [[ $number == 16 ]]; then
    data s16-sata 80
    sata=(-drive if=none,id=A,format=qcow2,file=s16-sata.qcow2
      -device ide-hd,drive=A,bus=ide.0,serial=SMALL-SSD,rotation_rate=1)
    serials+=(SMALL-SSD)
  fi
  media s13-config.toml "s$number"
  cp "$ovmf/OVMF_VARS.fd" "s$number.vars"
  timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" \
    -serial file:"s$number.serial.log" -drive if=pflash,format=raw,file="s$number.vars" \
    -device qemu-xhci -drive if=none,id=U,format=raw,file=largest-stick.img -device usb-storage,drive=U \
    "${sata[@]}" \
    -drive if=none,id=N,format=qcow2,file="s$number-nvme.qcow2" -device nvme,drive=N,serial=NVME-SSD
  probe_proof "s$number.serial.log" "${serials[@]}" | tee "s$number-proofs.txt"
  grep -q 'installation complete' "s$number.serial.log"
  grep -q 'Chosen disk /dev/nvme0n1:.*serial=NVME-SSD size=103079215104 bytes bus=nvme; config: largest internal SSD' "s$number.serial.log"
  if [[ $number == 16 ]]; then qemu-img compare -q s16-sata-before.qcow2 s16-sata.qcow2; fi
  if qemu-img compare -q "s$number-nvme-before.qcow2" "s$number-nvme.qcow2"; then false; else [[ $? = 1 ]]; fi
  res "$scenario" PASS
  rm -f "s$number-"*.qcow2 largest-stick.img
done
