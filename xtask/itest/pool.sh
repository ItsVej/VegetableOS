#!/bin/bash
# Runs ONLY as root inside the disposable VegetableOS dev VM, never on the bench.
set -euo pipefail
# Validate the disposable QEMU machine BEFORE installing a poweroff trap.
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
trap 'echo "POOL-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "POOL-ERROR: line $LINENO status $?"; for f in /run/*refusal.log; do if [[ -f $f ]]; then cat "$f"; fi; done; incus query /1.0/storage-pools/workspaces || :; incus query /1.0/storage-pools/workspaces/resources || :; lvs -a -o vg_name,lv_name,lv_size,lv_metadata_size,segtype,data_percent,metadata_percent || :' ERR
partition=/dev/disk/by-id/virtio-POOL-TEST-part1
[[ $(systemctl is-enabled incus.socket || :) == disabled ]]
# No enable/preset change: this deliberately started local daemon dies with the VM.
systemctl start incus.service
for _ in {1..60}; do
    [[ -S /run/incus/unix.socket ]] && break
    sleep 1
done
incus admin waitready --timeout=60
[[ -z $(incus config get core.https_address) ]]
incus query /1.0 | jq '{config, environment: (.environment | {server_name, server_clustered, addresses})}'
# Explicit GPT partition identity; blank disk is a serial-checked QEMU scratch file.
printf 'label: gpt\n,19G,L\n,512M,L\n' | sfdisk "$disk"
udevadm settle
part=$(blkid -s PARTUUID -o value "$partition")
device=/dev/disk/by-partuuid/$part
[[ -b $device ]]
# A stable by-id path naming the boot disk must be refused before touching it.
boot_source=$(findmnt -n -o SOURCE /sysroot)
boot_uuid=$(blkid -s PARTUUID -o value "$boot_source")
boot=/dev/disk/by-partuuid/$boot_uuid
[[ -b $boot ]]
if veg-node pool ensure --device "$boot" > /run/boot-refusal.log 2>&1; then
    echo 'boot partition was accepted'; exit 1
fi
grep -Eq 'boot disk|unmounted writable dedicated partition' /run/boot-refusal.log
echo 'POOL-BOOT-REFUSAL PASS'
# Existing signatures and conflicting VGs are refused without erasure/adoption.
mkfs.ext4 -q "$partition"
if veg-node pool ensure --device "$device" >/run/signature-refusal.log 2>&1; then exit 1; fi
# lsblk may already see ext4, so validate_blank can refuse before wipefs does.
grep -Eq 'contains signatures|unmounted writable dedicated partition' /run/signature-refusal.log
[[ $(blkid -s TYPE -o value "$partition") == ext4 ]]
wipefs -a "$partition"
incus storage create workspaces dir
incus storage show workspaces > /run/conflicting-before
if veg-node pool ensure --device "$device" >/run/pool-refusal.log 2>&1; then exit 1; fi
grep -q 'conflicting existing Incus pool' /run/pool-refusal.log
incus storage show workspaces > /run/conflicting-after
diff -u /run/conflicting-before /run/conflicting-after
# Retained receiver ledgers are outside disposable workspace fixtures.
publisher_lvs=$(lvs --noheadings -o lv_name,lv_tags 2>/dev/null) || exit 1
if printf '%s' "$publisher_lvs" | grep -Eq 'veg-publisher-|vegetableos[.]publisher'; then
  echo 'REFUSED: retained publisher storage; export and manually remove it first' >&2
  exit 1
fi
incus storage delete workspaces
echo 'POOL-CONFIG-CONFLICT PASS'
# Leave the candidate blank: an LVM signature on it would fail validate_blank
# before the global VG-name conflict check. Both partitions belong to POOL-TEST.
conflict_partition=/dev/disk/by-id/virtio-POOL-TEST-part2
[[ -b $conflict_partition ]]
pvcreate "$conflict_partition"
vgcreate veg-workspaces "$conflict_partition"
if veg-node pool ensure --device "$device" >/run/vg-refusal.log 2>&1; then exit 1; fi
grep -Fx 'veg-node: conflicting existing VG; refusing to modify or adopt it' /run/vg-refusal.log
[[ $(pvs --noheadings -o vg_name "$conflict_partition" | tr -d ' ') == veg-workspaces ]]
vgremove -y veg-workspaces
pvremove -y "$conflict_partition"
echo 'POOL-CONFLICT-REFUSAL PASS'
veg-node pool ensure --device "$device" | tee /run/ensure-first.log
grep -q '^POOL-CREATED:' /run/ensure-first.log
[[ $(lvs --binary --noheadings -o zero veg-workspaces/IncusThinPool | tr -d ' ') == 1 ]]
echo 'POOL-ZEROING PASS: thin pool reports zeroing on'
# Keep a thin filesystem mounted through ensure and every admission check, as
# Incus does with a running VM's config volume. Use a separate LV for raw pressure.
lvcreate -V 256M -T veg-workspaces/IncusThinPool -n pool-test-mounted
mkfs.ext4 -q -E nodiscard,lazy_itable_init=0,lazy_journal_init=0 /dev/veg-workspaces/pool-test-mounted
mkdir /run/pool-test-mounted
mount /dev/veg-workspaces/pool-test-mounted /run/pool-test-mounted
sync
mounted_volume() {
    findmnt -rn --mountpoint /run/pool-test-mounted
}
mounted_volume
state() {
    incus storage show workspaces
    # Include allocation, free bytes, identities, metadata and VG sequence number.
    pvs --noheadings --units b --nosuffix -o pv_name,pv_uuid,vg_name,pv_size,pv_free
    vgs --noheadings --units b --nosuffix -o vg_name,vg_uuid,vg_seqno,vg_size,vg_free
    lvs -a --noheadings --units b --nosuffix -o vg_name,lv_name,lv_uuid,lv_size,segtype,data_percent,metadata_percent
}
state > /run/pool-before
veg-node pool ensure --device "$device" | tee /run/ensure-second.log
grep -q '^POOL-UNCHANGED:' /run/ensure-second.log
mounted_volume
state > /run/pool-after
diff -u /run/pool-before /run/pool-after
echo 'POOL-IDEMPOTENT PASS: thin filesystem mounted; Incus config, PV/VG/LV identities, VG sequence and allocations unchanged'
veg-node pool admit | tee /run/admit-ready.log
grep -q '^POOL-ADMIT:' /run/admit-ready.log
# Safe real pressure: disposable unformatted thin LV, unique writes to <87%.
# Never fill the host, boot disk or production pool; no injected production path.
lvcreate -V 20G -T veg-workspaces/IncusThinPool -n pool-test-fill
bytes=$(lvs --noheadings --units b --nosuffix -o lv_size veg-workspaces/IncusThinPool | tr -d ' ')
alert_blocks=$(( ${bytes%.*} * 81 / 100 / 4194304 + 1 ))
blocks=$(( ${bytes%.*} * 86 / 100 / 4194304 + 1 ))
dd if=/dev/zero of=/dev/veg-workspaces/pool-test-fill bs=4M count="$alert_blocks" oflag=direct status=none
sync
mounted_volume
veg-node pool admit | tee /run/admit-alert.log
grep -q '^POOL-ALERT:' /run/admit-alert.log
echo 'POOL-80-ALERT PASS: thin filesystem mounted; real thin usage above 80% alerts and still admits'
dd if=/dev/zero of=/dev/veg-workspaces/pool-test-fill bs=4M seek="$alert_blocks" count="$((blocks-alert_blocks))" oflag=direct conv=notrunc status=none
sync
lvs --options lv_name,data_percent,metadata_percent veg-workspaces
mounted_volume
if veg-node pool admit > /run/admit-refused.log 2>&1; then
    echo 'admission unexpectedly succeeded above 85%'; exit 1
fi
cat /run/admit-refused.log
grep -q 'POOL-REFUSED:.*threshold 85%' /run/admit-refused.log
echo 'POOL-85-REFUSAL PASS: thin filesystem mounted; real thin data allocation exceeds 85%; admission returned nonzero'
lvremove -y veg-workspaces/pool-test-fill
umount /run/pool-test-mounted
lvremove -y veg-workspaces/pool-test-mounted
incus storage delete workspaces
! vgs veg-workspaces >/dev/null 2>&1
systemctl stop incus.service incus.socket
echo 'POOL-GUEST-CLEANUP PASS'
echo 'POOL-SUITE-COMPLETE'
