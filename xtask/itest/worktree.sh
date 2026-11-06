#!/bin/bash
# Runs only inside the offline disposable dev VM. No bench network changes.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
trap 'echo "WORKTREE-EXIT: $?"; systemctl poweroff' EXIT
input=/dev/disk/by-id/virtio-TEMPLATE-INPUT
[[ $(lsblk -dn -o SERIAL "$input") == TEMPLATE-INPUT && $(blockdev --getro "$input") == 1 ]]
mkdir /run/workspace-input
mount -o ro "$input" /run/workspace-input
cd /run/workspace-input
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r 'to_entries[] | "\(.value) \(.key)"' test-binaries.json)
# Test the current binaries on the cached immutable node image. Only this dev
# VM's mount namespace changes; no image rebuild or physical-host mount occurs.
mkdir /run/workspace-bin
install -m 755 veg-node /run/workspace-bin/
chcon --reference=/usr/bin/veg-node /run/workspace-bin/veg-node
mount --bind /run/workspace-bin/veg-node /usr/bin/veg-node
# Use the current node-local entry point; no owner CLI is installed.
export PATH=/run/workspace-bin:/usr/sbin:/usr/bin
source ./broker-fixture.sh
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
ss --vsock --listen --processes --no-header
veg-node workspace create alpha
veg-node workspace start alpha
for _ in {1..180}; do
    if incus exec ws-alpha -- mountpoint -q /workspace 2>/dev/null; then break; fi
    sleep 1
done
incus exec ws-alpha -- mountpoint -q /workspace
incus exec ws-alpha -- findmnt -rn --mountpoint /workspace -o SOURCE,FSTYPE,OPTIONS
incus exec ws-alpha -- veg-guest --version
expected_tools=$(jq -r .tools_sha256 artifacts.json)
[[ $(incus exec ws-alpha -- sha256sum /usr/share/vegetableos/tools.json | awk '{print $1}') == "$expected_tools" ]]
incus file push worktree-guest.sh ws-alpha/tmp/worktree-guest.sh
incus exec ws-alpha -- runuser -u ubuntu -- env -i HOME=/home/ubuntu USER=ubuntu LOGNAME=ubuntu PATH=/usr/bin:/bin /bin/bash /tmp/worktree-guest.sh
veg-node workspace verify alpha
veg-node workspace stop alpha
veg-node workspace delete alpha
incus list --format json | jq -e 'type == "array" and all(.[]; (.name | type) == "string" and .name != "ws-alpha")'
incus storage volume list workspaces --format json | jq -e 'type == "array" and all(.[]; (.name | type) == "string" and .name != "ws-alpha")'
echo WORKTREE-SUITE-COMPLETE
