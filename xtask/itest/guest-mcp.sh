#!/bin/bash
# Runs only inside the offline disposable dev VM. No bench network changes.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
trap 'echo "WORKTREE-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "GUEST-MCP-ERROR: line $LINENO"; systemctl status veg-broker.service vegetableos-node-tenant.socket --no-pager || :; journalctl -b -u veg-broker.service -u vegetableos-node-tenant.socket --no-pager || :; ausearch -m avc -ts boot -i || :' ERR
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
# Broker and node binaries stay on this disposable node; only task handle enters guest.
install -m 755 veg-broker /run/workspace-bin/veg-broker
chcon --reference=/usr/bin/veg-broker /run/workspace-bin/veg-broker
mount --bind /run/workspace-bin/veg-broker /usr/bin/veg-broker
# Exercise the packaged units, including the unchanged broker confinement.
cp node-tenant.socket /etc/systemd/system/vegetableos-node-tenant.socket
cp node-tenant@.service /etc/systemd/system/vegetableos-node-tenant@.service
cp broker.service /etc/systemd/system/veg-broker.service
mkdir -p /etc/systemd/system/vegetableos-node-tenant@.service.d
printf '[Service]\nEnvironment=VEG_TENANT_DEV_NODE=itest-node\n' > /etc/systemd/system/vegetableos-node-tenant@.service.d/dev.conf
python3 - <<'CONFIG'
import json, pathlib, time
p=pathlib.Path('/var/lib/vegetableos'); pathlib.Path('/run/tenant-test').mkdir(mode=0o700)
c=dict(state_dir=str(p/'broker'),workspace_dir='/var/lib/vegetableos/snapshots',epoch_day=int(time.time())//86400,listen='127.0.0.1:8444',upstream=None,credential_file=None,route='subscription',models=['gpt-test'],price_micros=1,task_limit=dict(dollars_micros=100000,tokens=100000,requests=100),day_limit=dict(dollars_micros=100000,tokens=100000,requests=100),max_output_tokens=1024,max_input_tokens=4096)
path=pathlib.Path('/etc/vegetableos/broker/config.json');path.write_text(json.dumps(c));path.chmod(0o600)
CONFIG
mkdir -p /var/lib/vegetableos/workspaces /var/lib/vegetableos/snapshots
mkdir -p /var/lib/vegetableos/cliproxyapi
install -m 600 /dev/null /var/lib/vegetableos/cliproxyapi/broker-key
systemctl daemon-reload
systemctl start veg-broker.service
[[ $(systemctl show veg-broker.service -p ProtectSystem --value) == strict ]]
[[ $(systemctl show vegetableos-node-tenant@probe.service -p ProtectSystem --value) == strict ]]
[[ $(systemctl show vegetableos-node-tenant@probe.service -p ReadWritePaths --value) == *'/run/lock/lvm'* ]]
for _ in {1..30}; do [[ -S /var/lib/vegetableos/broker/control.sock ]] && break; sleep 1; done
veg-node workspace create alpha
veg-node workspace start alpha
ready() {
    local deadline=$((SECONDS+240))
    while (( SECONDS < deadline )); do
        if timeout 5 incus exec ws-alpha -- sh -ec 'systemctl is-active --quiet veg-workspace-volume.service; mountpoint -q /workspace; runuser -u ubuntu -- test -w /workspace' 2>/dev/null; then return 0; fi
        sleep 1
    done
    timeout 15 incus exec ws-alpha -- journalctl -b -u veg-workspace-volume.service --no-pager || :
    timeout 15 incus exec ws-alpha -- ls -ld /workspace || :
    return 1
}
ready
incus exec ws-alpha -- findmnt -rn --mountpoint /workspace -o SOURCE,FSTYPE,OPTIONS
incus exec ws-alpha -- veg-guest --version
expected_tools=$(jq -r .tools_sha256 artifacts.json)
[[ $(incus exec ws-alpha -- sha256sum /usr/share/vegetableos/tools.json | awk '{print $1}') == "$expected_tools" ]]
# Seed owner history; tenant bursts must never remove either class.
veg-node workspace snapshot alpha --stop
ready
veg-node workspace checkpoint alpha
owner_snapshots=$(find /var/lib/vegetableos/snapshots/alpha -maxdepth 1 -name '*.json' ! -name 'tenant-*' -printf '%f\n' | sort)
# The bridge now exists; rebind the same broker state for guest traffic.
systemctl stop veg-broker.service
python3 - <<'REBIND'
import json,pathlib
p=pathlib.Path('/etc/vegetableos/broker/config.json'); c=json.loads(p.read_text())
c['listen']='10.231.0.1:8444'; p.write_text(json.dumps(c))
REBIND
systemctl start veg-broker.service
# Keep the node side root-only, never listening on another guest port.
# Type=exec can return before the broker replaces its old control socket.
python3 - <<'READY'
import socket, json, time
deadline = time.monotonic() + 30
while True:
    try:
        with socket.socket(socket.AF_UNIX) as control:
            control.settimeout(3)
            control.connect('/var/lib/vegetableos/broker/control.sock')
            control.sendall(b'{"command":"paused_tasks"}\n')
            assert 'result' in json.loads(control.makefile().readline())
        break
    except (OSError, ValueError, AssertionError):
        if time.monotonic() >= deadline: raise
        time.sleep(.1)
READY
# Task start issues and delivers through the node, without an environment token.
veg-node workspace start alpha
[[ $(incus exec ws-alpha -- stat -c '%a:%u:%g' /run/veg-task-token) == 600:1000:1000 ]]
incus exec ws-alpha -- runuser -u ubuntu -- test -r /run/veg-task-token
incus exec ws-alpha -- runuser -u nobody -- test ! -r /run/veg-task-token
incus file push guest-mcp.py ws-alpha/tmp/guest-mcp.py
incus exec ws-alpha -- runuser -u ubuntu -- env HOME=/home/ubuntu python3 /tmp/guest-mcp.py
[[ $(find /var/lib/vegetableos/snapshots/alpha -maxdepth 1 -name '*.json' ! -name 'tenant-*' -printf '%f\n' | sort) == "$owner_snapshots" ]]
# A successful protocol response must correspond to a real durable tenant pair.
mapfile -t tenant_snapshots < <(find /var/lib/vegetableos/snapshots/alpha -maxdepth 1 -name 'tenant-*.json')
[[ ${#tenant_snapshots[@]} == 1 ]]
jq -e '.ready == true' "${tenant_snapshots[0]}"
veg-node workspace verify alpha
# Verify durable untrusted publish request and enrolled/dev node namespace.
python3 - <<'LEDGER'
import sqlite3
c=sqlite3.connect('/var/lib/vegetableos/broker/ledger.sqlite')
assert c.execute("SELECT count(*) FROM records WHERE node = 'itest-node' AND trust = 'untrusted' AND kind = 'tenant_request' AND payload LIKE '%726571756573745f7075626c697368%'").fetchone()[0] > 0
assert c.execute("SELECT count(*) FROM records WHERE kind = 'approval' AND trust = 'untrusted'").fetchone()[0] == 0
LEDGER
veg-node workspace verify alpha
python3 - <<'REVOKED'
import subprocess, urllib.request, urllib.error
# Keep the handle in memory, never argv, logs or instance configuration.
token = subprocess.check_output(['incus','exec','ws-alpha','--','cat','/run/veg-task-token'], text=True)
subprocess.run(['veg-node','workspace','stop','alpha'], check=True)
request = urllib.request.Request('http://10.231.0.1:8444/v1/models', headers={'Authorization': 'Bearer '+token})
try:
    urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request)
    raise AssertionError('stopped token still admitted')
except urllib.error.HTTPError as error:
    assert error.code == 401, error.code
REVOKED
veg-node workspace delete alpha
incus list --format json | jq -e 'type == "array" and all(.[]; (.name | type) == "string" and .name != "ws-alpha")'
incus storage volume list workspaces --format json | jq -e 'type == "array" and all(.[]; (.name | type) == "string" and .name != "ws-alpha")'
systemctl stop veg-broker.service
echo GUEST-MCP-SUITE-COMPLETE
