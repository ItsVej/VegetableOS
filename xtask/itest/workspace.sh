#!/bin/bash
# Runs only inside the offline disposable dev VM. No bench network changes.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
trap 'echo "WORKSPACE-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "WORKSPACE-ERROR: line $LINENO"; incus info ws-alpha --show-log || :; incus query /1.0/instances/ws-alpha || :; incus query /1.0/storage-pools/workspaces/volumes/custom/ws-alpha || :; incus network show vegbr-ws || :; nft -j list ruleset || :; cat /run/workspace-listeners.log 2>/dev/null || :; incus config show ws-beta --expanded || :; incus exec ws-beta -- ip address || :; incus exec ws-beta -- ip route || :; incus exec ws-beta -- ip neigh || :; incus exec fence-probe -- ip address || :; incus exec fence-probe -- ip route || :; incus exec fence-probe -- ip neigh || :; bridge -details link show || :; bridge fdb show br vegbr-ws || :' ERR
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
ss --vsock --listen --processes --no-header
[[ -d /sys/module/vsock_diag ]]
echo 'WORKSPACE-VSOCK-DIAGNOSTICS PASS: kernel diagnostic module visible'
printf 'label: gpt\n,19G,L\n' | sfdisk "$disk"
udevadm settle
part=$(blkid -s PARTUUID -o value /dev/disk/by-id/virtio-POOL-TEST-part1)
veg-node pool ensure --device "/dev/disk/by-partuuid/$part"
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r '.artifacts[] | "\(.sha256) \(.file)"' artifacts.json)
mapfile -t artifacts < <(jq -r '.artifacts[].file' artifacts.json)
version=$(jq -r .template_version artifacts.json)
incus image import "${artifacts[1]}" "${artifacts[0]}" --alias "ubuntu-26.04-$version"
ss --vsock --listen --processes --no-header
veg-node workspace create alpha --size 2GiB
[[ $(incus storage volume get workspaces custom/ws-alpha size) == 2GiB ]]
if veg-node workspace create alpha --size 4GiB > /run/size-refused 2>&1; then exit 1; fi
grep "existing workspace size differs" /run/size-refused
veg-node workspace create alpha --size 2GiB | grep 'already exists'
veg-node workspace verify alpha
# Simulate an older template label; upgrade may only change that metadata.
incus config set ws-alpha user.vegetableos.template ubuntu-26.04-3.1.0
alpha_ip=$(incus config device get ws-alpha eth0 ipv4.address)
printf '{"template":"ubuntu-26.04-3.1.0","workspace":"alpha"}' > "/var/lib/vegetableos-egress/$alpha_ip.json"
if veg-node workspace verify alpha > /run/version-refused 2>&1; then exit 1; fi
grep 'upgrade alpha' /run/version-refused
incus config set ws-alpha security.guestapi true
if veg-node workspace upgrade alpha > /run/isolation-refused 2>&1; then exit 1; fi
grep 'workspace config mismatch: security.guestapi' /run/isolation-refused
incus config set ws-alpha security.guestapi false
veg-node workspace upgrade alpha
veg-node workspace verify alpha
incus config show ws-alpha --expanded
echo WORKSPACE-EXPANDED-CONFIG-BEGIN
incus query /1.0/instances/ws-alpha
echo WORKSPACE-EXPANDED-CONFIG-END
echo WORKSPACE-NFT-BEGIN
nft list table bridge veg_workspace
nft list table inet veg_workspace
nft list table arp veg_workspace
echo WORKSPACE-NFT-END
veg-node workspace start alpha
veg-node workspace start alpha | grep 'already running'
ready() {
    for _ in {1..180}; do
        if incus exec "ws-$1" -- mountpoint -q /workspace 2>/dev/null; then return 0; fi
        sleep 1
    done
    incus exec "ws-$1" -- journalctl -b -u veg-workspace-volume.service --no-pager || :
    incus exec "ws-$1" -- ls -l /dev/disk/by-id/ || :
    return 1
}
ready alpha
# Move only the expected tap off its bridge, preserving the exact Incus config.
# checked_instance must reject the live topology before any lifecycle mutation.
alpha_tap=$(incus query /1.0/instances/ws-alpha | jq -r '.expanded_devices.eth0.host_name')
[[ $(cat "/sys/class/net/$alpha_tap/brport/isolated") == 1 ]]
ip link add workspace-wrong type bridge
ip link set "$alpha_tap" master workspace-wrong
if veg-node workspace verify alpha >/run/tap-master-refused 2>&1; then exit 1; fi
cat /run/tap-master-refused
grep -q 'workspace tap is not on vegbr-ws' /run/tap-master-refused
# Recreate the NIC through Incus: detaching a bridge port resets its flags,
# and deleting the scratch bridge while the live tap exists can detach it.
# Mask only this scratch guest's boot waits before the recovery restart.
incus exec ws-alpha -- systemctl mask systemd-networkd-wait-online.service NetworkManager-wait-online.service
incus stop ws-alpha
ip link delete workspace-wrong
veg-node workspace start alpha
ready alpha
[[ $(cat "/sys/class/net/$alpha_tap/brport/isolated") == 1 ]]
veg-node workspace verify alpha
echo 'WORKSPACE-TAP-MASTER-RED PASS: unchanged instance config refused on wrong live bridge; accepted after restoration'
incus exec ws-alpha -- findmnt -rn --mountpoint /workspace -o SOURCE,FSTYPE,OPTIONS | tee /run/workspace-mount
[[ $(awk '{print $2}' /run/workspace-mount) == btrfs ]]
grep -q 'compress=zstd:1' /run/workspace-mount
grep -q 'noatime' /run/workspace-mount
incus exec ws-alpha -- sh -ec 'echo persistent-workspace > /workspace/proof; sync'
veg-node workspace stop alpha
veg-node workspace stop alpha | grep 'already stopped'
veg-node workspace start alpha
ready alpha
[[ $(incus exec ws-alpha -- cat /workspace/proof) == persistent-workspace ]]
incus exec ws-alpha -- runuser -u ubuntu -- touch /workspace/agent-write
# Unmount exposes the immutable, root-owned mountpoint, never a root-disk fallback.
incus exec ws-alpha -- systemctl stop veg-workspace-volume.service
incus exec ws-alpha -- sh -ec '[ "$(stat -c "%u:%g:%a" /workspace)" = 0:0:555 ]; ! mountpoint -q /workspace; ! runuser -u ubuntu -- touch /workspace/root-fallback'
incus exec ws-alpha -- systemctl start veg-workspace-volume.service
incus exec ws-alpha -- runuser -u ubuntu -- test -f /workspace/agent-write
echo 'WORKSPACE-MOUNTPOINT PASS: mounted volume writable; unmounted root path 0:0:555 denies agent writes'
echo 'WORKSPACE-PERSISTENCE PASS: btrfs compress=zstd:1,noatime; file survives stop/start'
# Additional VM is a real peer. Give guests literal IPs without DHCP, with no
# production allow rules. Node/peer listeners are positive controls for probes.
veg-node workspace create beta
veg-node workspace start beta
ready beta
ip -json address show dev vegbr-ws | jq -e 'length == 1 and (.[0].addr_info | length) == 1 and .[0].addr_info[0].local == "10.231.0.1" and .[0].addr_info[0].prefixlen == 16'
echo 'WORKSPACE-BRIDGE PASS: pinned IPv4 gateway only'
ip link add node-test type dummy
ip address add 192.0.2.1/32 dev node-test
ip link set node-test up
python3 -u - <<'PY' > /run/workspace-listeners.log 2>&1 &
import socket,selectors
selector=selectors.DefaultSelector()
for port in (22,8443,9000):
    # The node's real sshd can already own a wildcard port. Reuse a reachable
    # service; otherwise provide a local sentinel for an unused API port.
    try:
        with socket.create_connection(('192.0.2.1',port),0.5): pass
    except OSError: pass
    else:
        print(f'EXISTING {port}',flush=True)
        continue
    s=socket.socket(); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)
    s.bind(('192.0.2.1',port)); s.listen(); selector.register(s,selectors.EVENT_READ)
print('READY',flush=True)
while True:
    for key,_ in selector.select():
        conn,_=key.fileobj.accept(); conn.close()
PY
listener=$!
for _ in {1..20}; do grep -q READY /run/workspace-listeners.log && break; sleep 1; done
grep -q READY /run/workspace-listeners.log
python3 - <<'PY'
import socket
for p in (22,8443,9000):
    with socket.create_connection(('192.0.2.1',p),2): pass
print('WORKSPACE-PROBE-POSITIVE PASS: node SSH/Incus/node-API sentinels reachable on node')
PY
for project in alpha beta; do
    if [[ $project == alpha ]]; then addr=10.231.0.2; else addr=10.231.0.3; fi
    mac=$(incus config get "ws-$project" volatile.eth0.hwaddr)
    interface=$(incus exec "ws-$project" -- python3 -c 'import pathlib,sys; matches=[p.name for p in pathlib.Path("/sys/class/net").iterdir() if (p/"address").read_text().strip() == sys.argv[1]]; assert len(matches)==1; print(matches[0])' "$mac")
    if [[ $project == alpha ]]; then alpha_interface=$interface; else beta_interface=$interface; fi
    echo "WORKSPACE-INTERFACE: $project $interface $mac"
    incus exec "ws-$project" -- ip address add "$addr/24" dev "$interface"
    incus exec "ws-$project" -- ip link set "$interface" up
    incus exec "ws-$project" -- ip route replace default dev "$interface"
    incus exec "ws-$project" -- ip -6 address add "fd42:231::${addr##*.}/64" dev "$interface"
    incus exec "ws-$project" -- ip -6 route replace default dev "$interface"
 done
incus exec ws-beta -- sh -c 'python3 -m http.server 9000 --bind 0.0.0.0 >/run/peer-http.log 2>&1 &'
for _ in {1..20}; do
    if incus exec ws-beta -- python3 -c "import socket; socket.create_connection(('127.0.0.1',9000),2).close()" 2>/dev/null; then break; fi
    sleep 1
done
incus exec ws-beta -- python3 -c "import socket; socket.create_connection(('127.0.0.1',9000),2).close(); print('WORKSPACE-PEER-POSITIVE PASS')"
# Observe the veg tables, not Incus's counters. An outgoing node probe also
# exercises inet/output: bridge prerouting drops guest ingress before inet/input.
counts() {
    nft -j list ruleset | jq -r '[.nftables[] | .rule? | select(.table == "veg_workspace" and .family == "'"$1"'") | select(any(.expr[]; has("drop"))) | .expr[] | .counter?.packets // empty] | add // 0'
}
bridge_before=$(counts bridge)
inet_before=$(counts inet)
# Literal targets: node-local sentinels, the production bridge address, real peer,
# LAN ranges, metadata, internet, and IPv6. All attempts must time out/refuse.
incus exec ws-alpha -- python3 - "$alpha_interface" <<'PY'
import socket,sys
for host in ('192.0.2.1','10.231.0.1','10.231.0.3','192.168.1.1','10.0.0.1','172.16.0.1','100.64.0.1','169.254.169.254','1.1.1.1','fd42:231::3',f'fe80::1%{sys.argv[1]}','2606:4700:4700::1111'):
    for port in (22,8443,9000):
        try:
            with socket.create_connection((host,port),0.3): pass
        except OSError: print(f'BLOCKED {host}:{port}')
        else: raise AssertionError(f'workspace escaped: {host}:{port}')
print('WORKSPACE-CONTAINMENT PASS')
PY
# Give the node an explicit route/neighbor for the synthetic guest subnet.
# All changes in this section are scratch-only, inside this disposable node.
ip route add 10.231.0.0/24 dev vegbr-ws src 192.0.2.1
beta_mac=$(incus config get ws-beta volatile.eth0.hwaddr)
ip neigh replace 10.231.0.3 lladdr "$beta_mac" nud permanent dev vegbr-ws
python3 - <<'PYPROBE'
import socket
try:
    socket.create_connection(('10.231.0.3',9000),0.5)
except OSError: pass
else: raise AssertionError('node output escaped fence')
PYPROBE
[[ $(counts bridge) -gt $bridge_before && $(counts inet) -gt $inet_before ]]
echo "WORKSPACE-COUNTERS PASS: containment bridge $bridge_before -> $(counts bridge); inet $inet_before -> $(counts inet)"

# Raw Incus probe has NO spoofing filters or port isolation and no workspace
# disk. It is deliberately outside veg's production config contract.
incus profile create fence-probe
incus profile device add fence-probe root disk path=/ pool=workspaces size=12GiB
incus init "ubuntu-26.04-$version" fence-probe --vm --profile fence-probe \
    -c security.secureboot=false -c limits.memory=2GiB -c limits.cpu=2
incus config device add fence-probe eth0 nic network=vegbr-ws name=eth0 \
    security.mac_filtering=false security.ipv4_filtering=false security.ipv6_filtering=false security.port_isolation=false
incus start fence-probe
for _ in {1..180}; do
    incus exec fence-probe -- true 2>/dev/null && break
    sleep 1
done
# Missing device is a loud dependency failure, not ConditionPathExists skip.
incus exec fence-probe -- sh -ec '
    if systemctl start veg-workspace-volume.service >/run/missing-disk.log 2>&1; then exit 1; fi
    cat /run/missing-disk.log
    ! mountpoint -q /workspace
    [ "$(stat -c "%u:%g:%a" /workspace)" = 0:0:555 ]
    ! runuser -u ubuntu -- touch /workspace/root-fallback
    journalctl -b --no-pager -u veg-workspace-volume.service
'
echo 'WORKSPACE-MISSING-DISK PASS: service dependency fails loudly; agent cannot write /workspace'
# Keep delayed guest network configuration from erasing the static red controls.
# Match containment.py: only these disposable guests' network managers change.
for vm in fence-probe ws-beta; do
    incus exec "$vm" -- sh -ec 'for unit in systemd-networkd NetworkManager; do
        if systemctl cat "$unit.service" >/dev/null 2>&1; then
            systemctl mask --runtime --now "$unit.service"
        fi
    done'
done
probe_mac=$(incus config get fence-probe volatile.eth0.hwaddr)
probe_interface=$(incus exec fence-probe -- python3 -c 'import pathlib,sys; print(next(p.name for p in pathlib.Path("/sys/class/net").iterdir() if (p/"address").read_text().strip()==sys.argv[1]))' "$probe_mac")
bridge_mac=$(cat /sys/class/net/vegbr-ws/address)
incus exec fence-probe -- ip address add 10.231.0.4/24 dev "$probe_interface"
incus exec fence-probe -- ip link set "$probe_interface" up
incus exec fence-probe -- ip route replace default dev "$probe_interface"
incus exec fence-probe -- ip neigh replace 192.0.2.1 lladdr "$bridge_mac" nud permanent dev "$probe_interface"
incus exec fence-probe -- ip neigh replace 10.231.0.3 lladdr "$beta_mac" nud permanent dev "$probe_interface"
ip neigh replace 10.231.0.4 lladdr "$probe_mac" nud permanent dev vegbr-ws
incus exec ws-beta -- ip neigh replace 10.231.0.4 lladdr "$probe_mac" nud permanent dev "$beta_interface"
incus exec ws-beta -- ip neigh replace 192.0.2.1 lladdr "$bridge_mac" nud permanent dev "$beta_interface"
# Let the peer reply in this scratch experiment too: ipv4.address=none plus
# Incus filtering would otherwise make every red probe fail independently.
# Incus forbids explicit addresses on a DHCP-disabled bridge when filtering is
# off. Clear those keys in the same atomic update, retaining guest static IPs.
beta_address=$(incus config device get ws-beta eth0 ipv4.address)
incus config device set ws-beta eth0 ipv4.address= ipv6.address= \
    security.mac_filtering=false security.ipv4_filtering=false security.ipv6_filtering=false security.port_isolation=false
# Device updates can reconfigure the guest NIC. Establish the static test
# addressing AFTER the update and resolve its current MAC/interface again.
beta_mac=$(incus config get ws-beta volatile.eth0.hwaddr)
beta_interface=$(incus exec ws-beta -- python3 -c 'import pathlib,sys; print(next(p.name for p in pathlib.Path("/sys/class/net").iterdir() if (p/"address").read_text().strip()==sys.argv[1]))' "$beta_mac")
incus exec ws-beta -- ip address replace 10.231.0.3/24 dev "$beta_interface"
incus exec ws-beta -- ip link set "$beta_interface" up
incus exec ws-beta -- ip route replace default dev "$beta_interface"
incus exec ws-beta -- ip neigh replace 10.231.0.4 lladdr "$probe_mac" nud permanent dev "$beta_interface"
incus exec ws-beta -- ip neigh replace 192.0.2.1 lladdr "$bridge_mac" nud permanent dev "$beta_interface"
incus exec fence-probe -- ip neigh replace 10.231.0.3 lladdr "$beta_mac" nud permanent dev "$probe_interface"
ip neigh replace 10.231.0.3 lladdr "$beta_mac" nud permanent dev vegbr-ws
incus exec ws-beta -- python3 -c "import socket; socket.create_connection(('10.231.0.3',9000),3).close(); print('FILTER-OFF PEER-LISTENER-POSITIVE PASS')"
incus exec ws-beta -- ip address show dev "$beta_interface"
incus exec ws-beta -- ip route
incus exec ws-beta -- ip neigh
bridge -details link show
bridge fdb show br vegbr-ws
echo WORKSPACE-FILTER-OFF-CONFIG-BEGIN
incus config show fence-probe --expanded
echo WORKSPACE-FILTER-OFF-CONFIG-END
incus query /1.0/instances/fence-probe | jq -e '.expanded_devices.eth0 | .["security.mac_filtering"] == "false" and .["security.ipv4_filtering"] == "false" and .["security.ipv6_filtering"] == "false" and .["security.port_isolation"] == "false"'
bridge_before=$(counts bridge)
inet_before=$(counts inet)
filter_off_probe() {
    incus exec fence-probe -- python3 - "$1" <<'PYPROBE'
import socket,sys
expected=sys.argv[1]
for host in ('192.0.2.1','10.231.0.3'):
    try:
        with socket.create_connection((host,9000),3): pass
    except OSError:
        assert expected == 'blocked', f'positive red control failed: {host}'
        print(f'FILTER-OFF BLOCKED {host}:9000')
    else:
        assert expected == 'reachable', f'fence escaped: {host}'
        print(f'FILTER-OFF REACHABLE {host}:9000')
PYPROBE
}
filter_off_probe blocked
# Exercise inet's drop with an otherwise reachable node -> peer connection.
python3 - <<'PYPROBE'
import socket
try:
    socket.create_connection(('10.231.0.3',9000),0.5)
except OSError: pass
else: raise AssertionError('node output escaped fence')
PYPROBE
[[ $(counts bridge) -gt $bridge_before && $(counts inet) -gt $inet_before ]]
echo "WORKSPACE-FILTER-OFF-COUNTERS PASS: bridge $bridge_before -> $(counts bridge); inet $inet_before -> $(counts inet)"
echo WORKSPACE-NFT-COUNTERS-BEGIN
nft list ruleset
echo WORKSPACE-NFT-COUNTERS-END
nft delete table bridge veg_workspace
nft delete table inet veg_workspace
nft delete table arp veg_workspace
filter_off_probe reachable
python3 -c "import socket; socket.create_connection(('10.231.0.3',9000),2).close(); print('FILTER-OFF NODE-TO-PEER REACHABLE')"
echo 'WORKSPACE-FENCE-RED PASS: identical filter-off node/peer probes reachable only with veg tables removed'
incus config device set ws-beta eth0 ipv4.address="$beta_address" ipv6.address=none \
    security.mac_filtering=true security.ipv4_filtering=true security.ipv6_filtering=true security.port_isolation=true
# Production start installs the full tables again; no permissive rules survive.
veg-node workspace start alpha
veg-node workspace verify alpha
veg-node workspace verify beta
filter_off_probe blocked
veg-node workspace verify alpha
veg-node workspace verify beta
echo 'WORKSPACE-FENCE-RESTORED PASS: filter-off probes blocked again; both production workspaces verified'
incus stop fence-probe --force
incus delete fence-probe
incus profile delete fence-probe
ip route delete 10.231.0.0/24 dev vegbr-ws
kill "$listener"
ip link delete node-test
# Real extra AF_VSOCK listener: no name/port exception can admit it.
veg-node workspace stop alpha
python3 -u - <<'PY' >/run/workspace-vsock.log 2>&1 &
import socket,time
s=socket.socket(socket.AF_VSOCK,socket.SOCK_STREAM)
s.bind((socket.VMADDR_CID_ANY,4242)); s.listen()
print('READY',flush=True); time.sleep(300)
PY
vsock=$!
for _ in {1..20}; do grep -q READY /run/workspace-vsock.log && break; sleep 1; done
grep -q READY /run/workspace-vsock.log
ss --vsock --listen --processes --no-header
for action in 'start alpha' 'create gamma'; do
    if veg-node workspace $action >/run/workspace-refused.log 2>&1; then echo 'vsock precondition failed'; exit 1; fi
    cat /run/workspace-refused.log
    grep -q 'non-Incus AF_VSOCK listener' /run/workspace-refused.log
done
! incus info ws-gamma >/dev/null 2>&1
kill "$vsock"
wait "$vsock" || :
veg-node workspace start alpha
ready alpha
veg-node workspace create gamma
veg-node workspace delete gamma
echo 'WORKSPACE-VSOCK-RED PASS: start/create refused with extra listener; both pass after removal'
veg-node workspace verify alpha
nft delete table bridge veg_workspace
nft delete table inet veg_workspace
nft delete table arp veg_workspace
if veg-node workspace verify alpha >/run/workspace-nft-red.log 2>&1; then echo 'missing nft fence was accepted'; exit 1; fi
cat /run/workspace-nft-red.log
grep -q 'workspace nftables rule order changed' /run/workspace-nft-red.log
echo 'WORKSPACE-NFT-RED PASS: unchanged isolation assertion fails with tables removed'
# start-running re-establishes the fence, then verifies all preconditions.
veg-node workspace start alpha
veg-node workspace verify alpha
veg-node workspace stop alpha
veg-node workspace stop beta
veg-node workspace delete alpha
veg-node workspace delete alpha | grep 'already absent'
# Peer remains; delete must touch nothing outside alpha's VM and custom disk.
incus info ws-beta
for name in alpha gamma; do
    ! incus query "/1.0/instances/ws-$name" >/dev/null 2>&1
    ! incus query "/1.0/storage-pools/workspaces/volumes/custom/ws-$name" >/dev/null 2>&1
done
veg-node workspace delete beta
[[ $(incus list --format json | jq length) == 0 ]]
[[ $(incus storage volume list workspaces --format json | jq '[.[] | select(.type != "image")] | length') == 0 ]]
echo 'WORKSPACE-DELETE PASS: VM root/config and custom block disks removed; peer preserved until its own delete'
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
echo WORKSPACE-SUITE-COMPLETE
