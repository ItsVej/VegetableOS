#!/bin/bash
# Runs only in the disposable QEMU dev VM. No network or SSH credentials.
set -euo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
trap 'echo "TEMPLATE-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "TEMPLATE-ERROR: line $LINENO"; incus info template-smoke --show-log || :' ERR
# The shipped node must refuse vsock SSH without test-only service changes.
ss --listen --vsock --no-header > /run/template-vsock.txt 2>/run/template-vsock-errors.txt
[[ -d /sys/module/vsock_diag ]]
cat /run/template-vsock.txt /run/template-vsock-errors.txt
[[ ! -s /run/template-vsock.txt && ! -s /run/template-vsock-errors.txt ]]
[[ $(systemctl show --value --property=LoadState sshd-vsock.socket) == not-found ]]
[[ $(systemctl show --value --property=ActiveState sshd-vsock.socket) == inactive ]]
[[ -z $(systemctl list-units --all --plain --no-legend 'sshd*vsock*') ]]
echo 'TEMPLATE-NODE-VSOCK PASS: no listeners or loaded/active sshd-vsock units'
systemctl start incus.service
incus admin waitready --timeout=60
# Fail on missing diagnostics as well as unexpected listeners. Attribute every
# listener to the service's actual PID, rather than trusting a port number.
ss --listen --vsock --no-header --processes > /run/template-vsock.txt 2>/run/template-vsock-errors.txt
cat /run/template-vsock.txt /run/template-vsock-errors.txt
[[ ! -s /run/template-vsock-errors.txt ]]
incus_pid=$(systemctl show --value --property=MainPID incus.service)
[[ $incus_pid =~ ^[1-9][0-9]*$ ]]
while IFS= read -r listener; do
    [[ $listener == *"(\"incusd\",pid=$incus_pid,"* ]]
done < /run/template-vsock.txt
echo 'TEMPLATE-NODE-VSOCK-AFTER-INCUS PASS: only Incus listeners'
[[ -z $(incus config get core.https_address) ]]
printf 'label: gpt\n,19G,L\n' | sfdisk "$disk"
udevadm settle
part=$(blkid -s PARTUUID -o value /dev/disk/by-id/virtio-POOL-TEST-part1)
veg-node pool ensure --device "/dev/disk/by-partuuid/$part"
veg-node pool admit
input=/dev/disk/by-id/virtio-TEMPLATE-INPUT
[[ $(lsblk -dn -o SERIAL "$input") == TEMPLATE-INPUT && $(blockdev --getro "$input") == 1 ]]
mkdir /run/template-input
mount -o ro "$input" /run/template-input
cd /run/template-input
mapfile -t artifacts < <(jq -r '.artifacts[].file' artifacts.json)
[[ ${#artifacts[@]} == 2 ]]
while read -r sha name; do
    echo "$sha  $name" | sha256sum -c -
done < <(jq -r '.artifacts[] | "\(.sha256) \(.file)"' artifacts.json)
version=$(jq -r .template_version artifacts.json)
alias="ubuntu-26.04-$version"
incus image import "${artifacts[1]}" "${artifacts[0]}" --alias "$alias"
incus profile create template-offline
incus profile device add template-offline root disk path=/ pool=workspaces size=12GiB
incus init "$alias" template-smoke --vm --profile template-offline -c security.secureboot=false -c security.guestapi=false -c limits.memory=2GiB -c limits.cpu=2
incus query /1.0/instances/template-smoke | jq -e '
    (.expanded_devices | keys) == ["root"] and
    .expanded_devices.root.pool == "workspaces" and
    (.expanded_devices.root.source // "") == ""'
echo 'TEMPLATE-DEVICES PASS: one pool-backed root disk; no NIC or host-path disks'
incus start template-smoke
ready=0
for _ in {1..180}; do
    if incus exec template-smoke -- systemctl start dbus.service 2>/dev/null &&
       incus exec template-smoke -- systemctl is-active --quiet dbus.service 2>/dev/null; then
        ready=1; break
    fi
    sleep 2
done
[[ $ready == 1 ]]
incus exec template-smoke -- cat /usr/share/vegetableos/tools.json > /run/guest-tools.json
cmp tools.json /run/guest-tools.json
incus exec template-smoke -- cat /usr/share/vegetableos/THIRD_PARTY_NOTICES.md > /run/guest-notices.md
cmp THIRD_PARTY_NOTICES.md /run/guest-notices.md
echo 'TEMPLATE-NOTICES PASS: installed notices match generated template definition'
# A system service explicitly imports the template environment. Incus itself
# bypasses PAM and does not promise to source /etc/environment.
incus exec template-smoke -- systemd-run --quiet --wait --pipe --collect --uid=ubuntu \
    --property=EnvironmentFile=/etc/environment /usr/bin/python3 - --environment-only < smoke.py
# Only public SHA-256-locked npm archives enter the scratch guest fixture.
incus file push downloads.json template-smoke/run/
while IFS= read -r archive; do
    incus file push "$archive" template-smoke/run/
done < <(jq -r '.artifacts[] | select(.browser == "playwright" or .browser == "playwright-core") | .name' downloads.json)
incus file push public-credential-artifacts.json template-smoke/run/
incus exec template-smoke -- python3 - < smoke.py
# No persistent task data: deterministic teardown does not depend on guest ACPI.
incus stop template-smoke --force
incus delete template-smoke
incus image delete "$alias"
incus profile delete template-offline
cd /
umount /run/template-input
# Retained receiver ledgers are outside disposable workspace fixtures.
publisher_lvs=$(lvs --noheadings -o lv_name,lv_tags 2>/dev/null) || exit 1
if printf '%s' "$publisher_lvs" | grep -Eq 'veg-publisher-|vegetableos[.]publisher'; then
  echo 'REFUSED: retained publisher storage; export and manually remove it first' >&2
  exit 1
fi
incus storage delete workspaces
! vgs veg-workspaces >/dev/null 2>&1
systemctl stop incus.service incus.socket
echo 'TEMPLATE-CLEANUP PASS: image, instance, profile and pool removed'
echo 'TEMPLATE-SUITE-COMPLETE'
