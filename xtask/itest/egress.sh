#!/bin/bash
# Runs only inside the offline disposable dev VM. No bench network changes.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
cleanup() (
    # This VM is disposable, but the next suite shares it. Always clear the
    # adversarial guest state, even on failure.
    local result=$?
    trap - EXIT ERR
    set +e
    for pid in ${listeners:-} ${upstream:-} ${v6listener:-}; do kill "$pid"; done
    ip addr del 10.9.0.1/32 dev lo
    ip addr del 169.254.169.254/32 dev lo
    ip -6 addr del fd42:231::1/64 dev vegbr-ws
    ip -6 neigh del fd42:231::2 dev vegbr-ws
    sysctl -qw net.ipv4.conf.vegbr-ws.forwarding=0
    if [[ -n ${v6_disabled:-} ]]; then
        sysctl -qw "net.ipv6.conf.vegbr-ws.disable_ipv6=$v6_disabled" "net.ipv6.conf.vegbr-ws.addr_gen_mode=$v6_addr_gen"
    fi
    if [[ -n ${alpha_ip:-} ]]; then
        ip neigh del "$alpha_ip" dev vegbr-ws
        incus config device set ws-alpha eth0 ipv4.address="$alpha_ip" ipv6.address=none security.mac_filtering=true security.ipv4_filtering=true security.ipv6_filtering=true security.port_isolation=true
        incus stop ws-alpha --force
        incus start ws-alpha
        veg-node workspace start alpha || result=1
    fi
    ip netns del egress-upstream
    ip link del upstream-node
    [[ ! -f /run/egress-hosts ]] || cat /run/egress-hosts > /etc/hosts
    [[ -z ${version:-} || ! -f /run/egress-policy ]] || cp /run/egress-policy "/etc/vegetableos/egress/ubuntu-26.04-$version.json"
    echo "EGRESS-EXIT: $result"
    exit "$result"
)
trap 'cleanup || :; systemctl poweroff' EXIT
trap 'echo "WORKSPACE-ERROR: line $LINENO"; incus exec ws-alpha -- journalctl -b -u ssh.service --no-pager -n 30 || :; incus info ws-alpha --show-log || :; incus query /1.0/instances/ws-alpha || :; incus query /1.0/storage-pools/workspaces/volumes/custom/ws-alpha || :; incus network show vegbr-ws || :; nft -j list ruleset || :; cat /run/workspace-listeners.log 2>/dev/null || :; incus config show ws-beta --expanded || :; incus exec ws-beta -- ip address || :; incus exec ws-beta -- ip route || :; incus exec ws-beta -- ip neigh || :; incus exec fence-probe -- ip address || :; incus exec fence-probe -- ip route || :; incus exec fence-probe -- ip neigh || :; bridge -details link show || :; bridge fdb show br vegbr-ws || :; ausearch -m avc -ts recent || :; journalctl -u vegetableos-egress -u vegetableos-smokescreen --no-pager -n 50 || :' ERR
input=/dev/disk/by-id/virtio-TEMPLATE-INPUT
[[ $(lsblk -dn -o SERIAL "$input") == TEMPLATE-INPUT && $(blockdev --getro "$input") == 1 ]]
mkdir /run/workspace-input
mount -o ro "$input" /run/workspace-input
cd /run/workspace-input
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r 'to_entries[] | "\(.value) \(.key)"' test-binaries.json)
# Test the current binaries on the cached immutable node image. Only this dev
# VM's mount namespace changes; rebuild the ISO first for smokescreen and units.
mkdir /run/workspace-bin
install -m 755 veg-node /run/workspace-bin/
chcon --reference=/usr/bin/veg-node /run/workspace-bin/veg-node
mount --bind /run/workspace-bin/veg-node /usr/bin/veg-node
# Use the current node-local entry point; no owner CLI is installed.
export PATH=/run/workspace-bin:/usr/sbin:/usr/bin
source ./broker-fixture.sh
# Boot ordering regression: start guard with Incus stopped and bridge absent.
rebuild_required() {
    echo 'Rebuild the dev-VM ISO from this commit: smokescreen and egress units are required.' >&2
    exit 1
}
[[ -x /usr/bin/smokescreen ]] || rebuild_required
for unit in vegetableos-egress.service vegetableos-smokescreen.service; do
    [[ $(systemctl show --property=LoadState --value "$unit") == loaded ]] || rebuild_required
done
install -D -m 755 guard.py /run/egress-bin/vegetableos-egress-guard
# SELinux: /run files are var_run_t; give the copy the shipped guard's label and start it through
# the interpreter so systemd never executes a var_run_t file directly.
chcon --reference=/usr/libexec/vegetableos-egress-guard /run/egress-bin/vegetableos-egress-guard
mkdir -p /run/systemd/system/vegetableos-{egress,smokescreen}.service.d
cat > /run/systemd/system/vegetableos-egress.service.d/itest.conf <<'UNIT'
[Service]
ExecStart=
ExecStart=/usr/bin/python3 /run/egress-bin/vegetableos-egress-guard
UNIT
cat > /run/systemd/system/vegetableos-smokescreen.service.d/itest.conf <<'UNIT'
[Service]
ExecStartPre=
ExecStartPre=/bin/sh -ec '/usr/bin/python3 /run/egress-bin/vegetableos-egress-guard --backend-config > /run/vegetableos-smokescreen/config.yaml'
UNIT
systemctl stop vegetableos-egress.service vegetableos-smokescreen.service incus.service incus.socket
if ip link show vegbr-ws; then
    echo 'Bridge must be absent before guard startup; use a fresh dev-VM disk.' >&2
    exit 1
fi
systemctl daemon-reload
systemctl start vegetableos-egress.service
for _ in {1..30}; do
    if ss -ltn | grep -q '10.231.0.1:4750'; then break; fi
    sleep 1
done
systemctl is-active --quiet vegetableos-egress.service
ss -ltn | grep '10.231.0.1:4750'
wait_listener() {
    local pid=$1 mode=$2 endpoint=$3
    for _ in {1..30}; do
        kill -0 "$pid"
        if ss -H "$mode" | grep -Fq -- "$endpoint"; then return 0; fi
        sleep 1
    done
    echo "Listener not ready: $endpoint" >&2
    return 1
}
wait_listener "$(systemctl show --property=MainPID --value vegetableos-smokescreen.service)" -ltn '127.0.0.1:4751'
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
veg-node workspace create alpha
veg-node workspace create alpha | grep 'already exists'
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
# All network mutations below are INSIDE this NIC-less disposable QEMU node.
mkdir -p /etc/vegetableos/egress
# The shipped image must carry the policy for the template it creates workspaces from.
test -f "/etc/vegetableos/egress/ubuntu-26.04-$version.json" || {
    echo "EGRESS-POLICY FAIL: image ships no policy for ubuntu-26.04-$version" >&2
    exit 1
}
cp /etc/hosts /run/egress-hosts
cp "/etc/vegetableos/egress/ubuntu-26.04-$version.json" /run/egress-policy
printf '["allowed.test","dual.test","private.test","loopback.test","metadata.test","mixed.test"]\n' > "/etc/vegetableos/egress/ubuntu-26.04-$version.json"
printf '\n93.184.216.34 allowed.test blocked.test dual.test mixed.test\n2606:4700::1111 dual.test\n10.9.0.1 private.test mixed.test\n127.0.0.1 loopback.test\n169.254.169.254 metadata.test\n' >> /etc/hosts
ip addr add 10.9.0.1/32 dev lo
ip addr add 169.254.169.254/32 dev lo
# Keep fixture processes in the drill's SELinux domain when entering the network
# namespace; ip netns exec leaves python and ss confined as ifconfig_t.
ip netns add egress-upstream
ip link add upstream-node type veth peer name upstream-peer
ip link set upstream-peer netns egress-upstream
ip addr add 93.184.216.33/30 dev upstream-node
ip link set upstream-node up
nsenter --net=/run/netns/egress-upstream -- ip addr add 93.184.216.34/30 dev upstream-peer
nsenter --net=/run/netns/egress-upstream -- ip link set upstream-peer up
nsenter --net=/run/netns/egress-upstream -- ip link set lo up
nsenter --net=/run/netns/egress-upstream -- python3 -u - <<'PY' >/run/egress-upstream.log 2>&1 &
import socketserver
class Echo(socketserver.BaseRequestHandler):
    def handle(self): self.request.sendall(self.request.recv(1024))
with socketserver.ThreadingTCPServer(('93.184.216.34',443),Echo) as s: s.serve_forever()
PY
upstream=$!
for _ in {1..30}; do
    kill -0 "$upstream"
    if nsenter --net=/run/netns/egress-upstream -- ss -ltn | grep -q '93.184.216.34:443'; then break; fi
    sleep 1
done
nsenter --net=/run/netns/egress-upstream -- ss -ltn | grep '93.184.216.34:443'
# Do not restart the guard after bridge creation.
# Positive control on node demonstrates the upstream really exists.
python3 - <<'PY'
import socket,time
for _ in range(30):
    try:
        with socket.create_connection(('93.184.216.34',443),1) as s:
            s.sendall(b'positive'); assert s.recv(8)==b'positive'
        break
    except OSError: time.sleep(1)
else: raise AssertionError('upstream not ready')
PY
# Broker seam echo and forbidden host listener, same process/implementation.
python3 -u - <<'PY' >/run/egress-listeners.log 2>&1 &
import socketserver,threading
class Echo(socketserver.BaseRequestHandler):
    def handle(self): self.request.sendall(self.request.recv(1024))
for host,port in [('10.231.0.1',8444),('10.231.0.1',9000),('10.9.0.1',443),('127.0.0.1',443),('169.254.169.254',443)]:
    server=socketserver.ThreadingTCPServer((host,port),Echo)
    threading.Thread(target=server.serve_forever,daemon=True).start()
class Datagram(socketserver.BaseRequestHandler):
    def handle(self):
        data,sock=self.request; sock.sendto(data,self.client_address)
udp=socketserver.ThreadingUDPServer(('10.231.0.1',53),Datagram)
threading.Thread(target=udp.serve_forever,daemon=True).start()
threading.Event().wait()
PY
listeners=$!
for endpoint in 10.231.0.1:8444 10.231.0.1:9000 10.9.0.1:443 127.0.0.1:443 169.254.169.254:443; do
    wait_listener "$listeners" -ltn "$endpoint"
done
wait_listener "$listeners" -lun '10.231.0.1:53'
nsenter --net=/run/netns/egress-upstream -- ss -ltn | grep '93.184.216.34:443'
counts() { nft -j list ruleset | jq --arg verdict "$1" '[.nftables[].rule? | select(.table=="veg_workspace") | select(any(.expr[]?; has($verdict))) | .expr[]?.counter.packets // empty] | add // 0'; }
accept_before=$(counts accept)
drop_before=$(counts drop)
incus exec ws-alpha -- python3 - <<'PY'
import socket,time
for _ in range(30):
    try: s=socket.create_connection(('10.231.0.1',8444),1); break
    except OSError: time.sleep(1)
else: raise AssertionError('broker positive failed')
with s:
    s.sendall(b'broker'); assert s.recv(6)==b'broker'
def connect(target,method='CONNECT'):
    with socket.create_connection(('10.231.0.1',4750),3) as s:
        s.sendall(f'{method} {target} HTTP/1.1\r\nX-Smokescreen-Role: other\r\n\r\n'.encode())
        reply=b''
        while b'\r\n\r\n' not in reply:
            chunk=s.recv(1); assert chunk; reply+=chunk
        if b' 200 ' in reply:
            s.sendall(b'tunnel'); assert s.recv(6)==b'tunnel'
        return reply
assert b' 200 ' in connect('allowed.test:443')
assert b' 200 ' in connect('dual.test:443')
for target in ('blocked.test:443','127.0.0.1:443','169.254.169.254:443','private.test:443','loopback.test:443','metadata.test:443','mixed.test:443'):
    assert b' 403 ' in connect(target)
assert b' 403 ' in connect('http://allowed.test/','GET')
# Route changes are attacker actions; policy must withstand root in the guest.
import subprocess
iface=next(line.split(':')[1].strip().split('@')[0] for line in subprocess.check_output(['ip','-o','link'],text=True).splitlines() if ': lo:' not in line)
subprocess.run(['ip','route','replace','default','via','10.231.0.1'],check=True)
subprocess.run(['ip','-6','addr','add','fd42:231::2/64','dev',iface],check=True)
subprocess.run(['ip','-6','route','replace','default','dev',iface],check=True)
print('EGRESS-PROXY-AND-DIRECT PASS')
PY
[[ $(counts accept) -gt $accept_before ]]
# Real endpoints behind every policy-negative name.
python3 - <<'PYCONTROL'
import socket
for host,port in [('10.9.0.1',443),('127.0.0.1',443),('169.254.169.254',443),('93.184.216.34',443),('10.231.0.1',9000)]:
    with socket.create_connection((host,port),2) as s:
        s.sendall(b'control'); assert s.recv(7)==b'control'
PYCONTROL
veg-node workspace create beta
veg-node workspace start beta
ready beta
beta_ip=$(incus query /1.0/instances/ws-beta | jq -r '.expanded_devices.eth0["ipv4.address"]')
mv "/var/lib/vegetableos-egress/$beta_ip.json" /run/beta-identity.json
incus exec ws-beta -- python3 - <<'PYUNKNOWN'
import socket
with socket.create_connection(('10.231.0.1',4750),3) as s:
    s.sendall(b'CONNECT allowed.test:443 HTTP/1.1\r\n\r\n')
    assert b' 403 ' in s.recv(1024)
PYUNKNOWN
mv /run/beta-identity.json "/var/lib/vegetableos-egress/$beta_ip.json"

# Node output must not initiate connections even to an allowed guest-side port.
alpha_ip=$(incus query /1.0/instances/ws-alpha | jq -r '.expanded_devices.eth0["ipv4.address"]')
incus exec ws-alpha -- sh -c 'python3 -m http.server 8444 --bind 0.0.0.0 >/run/egress-server.log 2>&1 &'
for _ in {1..30}; do
    if incus exec ws-alpha -- ss -ltn | grep -q ':8444'; then break; fi
    sleep 1
done
incus exec ws-alpha -- ss -ltn | grep ':8444'
python3 - "$alpha_ip" <<'PY'
import socket,sys
try: s=socket.create_connection((sys.argv[1],8444),1)
except OSError: pass
else: s.close(); raise AssertionError('node initiated connection escaped output fence')
PY
# Paired controls using identical sockets: disable ONLY Incus's independent
# anti-spoofing checks in this disposable experiment, preserving guest addresses.
incus config device set ws-alpha eth0 ipv4.address= ipv6.address= security.mac_filtering=false security.ipv4_filtering=false security.ipv6_filtering=false security.port_isolation=false
alpha_mac=$(incus config get ws-alpha volatile.eth0.hwaddr)
alpha_if=$(incus exec ws-alpha -- python3 -c 'import pathlib,sys; print(next(p.name for p in pathlib.Path("/sys/class/net").iterdir() if (p/"address").read_text().strip()==sys.argv[1]))' "$alpha_mac")
incus exec ws-alpha -- ip addr replace "$alpha_ip/16" dev "$alpha_if"
incus exec ws-alpha -- ip link set "$alpha_if" up
incus exec ws-alpha -- ip route replace default via 10.231.0.1
v6_disabled=$(cat /proc/sys/net/ipv6/conf/vegbr-ws/disable_ipv6)
v6_addr_gen=$(cat /proc/sys/net/ipv6/conf/vegbr-ws/addr_gen_mode)
sysctl -w net.ipv6.conf.vegbr-ws.addr_gen_mode=1 net.ipv6.conf.vegbr-ws.disable_ipv6=0
ip addr add fd42:231::1/64 dev vegbr-ws nodad
incus exec ws-alpha -- ip -6 addr replace fd42:231::2/64 dev "$alpha_if" nodad
bridge_mac=$(cat /sys/class/net/vegbr-ws/address)
incus exec ws-alpha -- ip neigh replace 10.231.0.1 lladdr "$bridge_mac" nud permanent dev "$alpha_if"
incus exec ws-alpha -- ip -6 neigh replace fd42:231::1 lladdr "$bridge_mac" nud permanent dev "$alpha_if"
ip neigh replace "$alpha_ip" lladdr "$alpha_mac" nud permanent dev vegbr-ws
ip -6 neigh replace fd42:231::2 lladdr "$alpha_mac" nud permanent dev vegbr-ws
[[ $(cat /proc/sys/net/ipv4/conf/vegbr-ws/forwarding) == 0 ]]
# Only the synthetic routed positive needs forwarding. After verifying production
# OFF, enable this bridge inside the disposable VM to test inet FORWARD in
# isolation, then restore OFF before production verification.
sysctl -w net.ipv4.conf.vegbr-ws.forwarding=1 net.ipv4.conf.upstream-node.forwarding=1
nsenter --net=/run/netns/egress-upstream -- ip route add 10.231.0.0/16 via 93.184.216.33
python3 -u - <<'PYLISTEN' >/run/egress-v6.log 2>&1 &
import socket,threading
s=socket.socket(socket.AF_INET6); s.bind(('fd42:231::1',9000)); s.listen(); threading.Event().wait()
PYLISTEN
v6listener=$!
wait_listener "$v6listener" -ltn '[fd42:231::1]:9000'
probe() {
    incus exec ws-alpha -- python3 - "$1" <<'PYPROBE'
import socket,sys,subprocess
for host,port in [('10.231.0.1',9000),('fd42:231::1',9000),('93.184.216.34',443)]:
    try: s=socket.create_connection((host,port),1)
    except OSError: assert sys.argv[1]=='blocked', f'failed positive {host}:{port}'
    else: s.close(); assert sys.argv[1]=='reachable', f'escaped {host}:{port}'
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.settimeout(1)
s.sendto(b'dns-control',('10.231.0.1',53))
try: data=s.recv(1024)
except OSError: assert sys.argv[1]=='blocked', 'failed UDP positive'
else: assert sys.argv[1]=='reachable' and data==b'dns-control', 'UDP escaped'
result=subprocess.run(['ping','-c','1','-W','1','10.231.0.1'],stdout=subprocess.DEVNULL).returncode
assert (result==0)==(sys.argv[1]=='reachable'), 'ICMP control failed'
PYPROBE
}
drop_before=$(counts drop)
probe blocked
[[ $(counts drop) -gt $drop_before ]]
# Remove bridge protection alone: INPUT/FORWARD must still deny, with counters.
nft delete table bridge veg_workspace
inet_before=$(nft -j list table inet veg_workspace | jq '[.nftables[].rule? | select(any(.expr[]?; has("drop"))) | .expr[]?.counter.packets // empty] | add // 0')
probe blocked
inet_after=$(nft -j list table inet veg_workspace | jq '[.nftables[].rule? | select(any(.expr[]?; has("drop"))) | .expr[]?.counter.packets // empty] | add // 0')
[[ $inet_after -gt $inet_before ]]
nft delete table inet veg_workspace
nft delete table arp veg_workspace
probe reachable
python3 - "$alpha_ip" <<'PYCONTROL'
import socket,sys
with socket.create_connection((sys.argv[1],8444),2): pass
PYCONTROL
# Restore exact production config, addressing and full rules before final proof.
incus config device set ws-alpha eth0 ipv4.address="$alpha_ip" ipv6.address=none security.mac_filtering=true security.ipv4_filtering=true security.ipv6_filtering=true security.port_isolation=true
sysctl -w net.ipv4.conf.vegbr-ws.forwarding=0 net.ipv4.conf.upstream-node.forwarding=0
# Admission requires the pinned IPv4-only bridge, even in this fixture.
ip -6 addr del fd42:231::1/64 dev vegbr-ws
veg-node workspace start alpha
veg-node workspace verify alpha
# Keep the IPv6 endpoint present for the unchanged final deny assertion.
ip -6 addr add fd42:231::1/64 dev vegbr-ws nodad
kill -0 "$listeners" "$upstream" "$v6listener"
wait_listener "$listeners" -ltn '10.231.0.1:9000'
wait_listener "$listeners" -lun '10.231.0.1:53'
wait_listener "$v6listener" -ltn '[fd42:231::1]:9000'
nsenter --net=/run/netns/egress-upstream -- ss -ltn | grep '93.184.216.34:443'
probe blocked
nft -j list ruleset
cleanup
trap 'systemctl poweroff' EXIT
ready alpha
incus exec ws-alpha -- sh -ec 'test -z "$(ip route show default)"; ! ip -6 addr show | grep -q fd42:231::2'
! ip addr show dev lo | grep -Eq '10.9.0.1|169.254.169.254'
echo EGRESS-SUITE-COMPLETE
