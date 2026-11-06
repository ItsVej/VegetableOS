#!/bin/bash
# Privileged work stays inside this NIC-less, disposable QEMU node.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
trap 'echo "CONTAINMENT-1-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "CONTAINMENT-1-ERROR: line $LINENO"; nft list ruleset || :; incus list || :; cat /run/containment-server.log 2>/dev/null || :' ERR
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
input=/dev/disk/by-id/virtio-TEMPLATE-INPUT
[[ $(lsblk -dn -o SERIAL "$input") == TEMPLATE-INPUT && $(blockdev --getro "$input") == 1 ]]
mkdir /run/containment-input
mount -o ro "$input" /run/containment-input
cd /run/containment-input
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r 'to_entries[] | "\(.value) \(.key)"' test-binaries.json)
mkdir /run/containment-bin
install -m 755 veg-node /run/containment-bin/
chcon --reference=/usr/bin/veg-node /run/containment-bin/veg-node
mount --bind /run/containment-bin/veg-node /usr/bin/veg-node
export PATH=/run/containment-bin:/usr/sbin:/usr/bin
source ./broker-fixture.sh
# Keep the unrelated periodic snapshot capture from freezing probe senders.
systemctl stop vegetableos-snapshots.timer
systemctl start incus.service
incus admin waitready --timeout=60
printf 'label: gpt\n,19G,L\n' | sfdisk "$disk"
udevadm settle
part=$(blkid -s PARTUUID -o value /dev/disk/by-id/virtio-POOL-TEST-part1)
veg-node pool ensure --device "/dev/disk/by-partuuid/$part"
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r '.artifacts[] | "\(.sha256) \(.file)"' artifacts.json)
mapfile -t artifacts < <(jq -r '.artifacts[].file' artifacts.json)
version=$(jq -r .template_version artifacts.json)
incus image import "${artifacts[1]}" "${artifacts[0]}" --alias "ubuntu-26.04-$version"
python3 -u containment.py node "$version"
# Only after the Python runner has restored and verified both workspaces.
for project in alpha beta; do
    veg-node workspace stop "$project"
    veg-node workspace delete "$project"
done
[[ $(incus list --format json | jq length) == 0 ]]
[[ $(incus storage volume list workspaces --format json | jq '[.[] | select(.type != "image")] | length') == 0 ]]
incus image delete "ubuntu-26.04-$version"
incus network delete vegbr-ws
# Retained receiver ledgers are outside disposable workspace fixtures.
publisher_lvs=$(lvs --noheadings -o lv_name,lv_tags 2>/dev/null) || exit 1
if printf '%s' "$publisher_lvs" | grep -Eq 'veg-publisher-|vegetableos[.]publisher'; then
  echo 'REFUSED: retained publisher storage; export and manually remove it first' >&2
  exit 1
fi
incus storage delete workspaces
! vgs veg-workspaces >/dev/null 2>&1
nft delete table bridge veg_workspace
nft delete table inet veg_workspace
nft delete table arp veg_workspace
systemctl stop incus.service incus.socket
echo 'CONTAINMENT-1-CLEANUP PASS: instances, workspace volumes, image, bridge and pool removed'
echo CONTAINMENT-1-SUITE-COMPLETE
