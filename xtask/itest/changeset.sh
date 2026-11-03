#!/bin/bash
# NIC-less disposable node, read-only transport, no credentials or bench changes.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
trap 'echo "CHANGESET-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "CHANGESET-ERROR: line $LINENO"; journalctl -u vegetableos-snapshots.service --no-pager || :; incus info ws-alpha --show-log || :; incus query /1.0/instances/ws-alpha || :; lvs -a || :' ERR
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
input=/dev/disk/by-id/virtio-TEMPLATE-INPUT
[[ $(lsblk -dn -o SERIAL "$input") == TEMPLATE-INPUT && $(blockdev --getro "$input") == 1 ]]
mkdir /run/restore-input
mount -o ro "$input" /run/restore-input
cd /run/restore-input
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r 'to_entries[] | "\(.value) \(.key)"' test-binaries.json)
mkdir /run/restore-bin
install -m 755 veg-node veg veg-node-release restore-authenticator /run/restore-bin/
chcon --reference=/usr/bin/veg-node /run/restore-bin/veg-node /run/restore-bin/veg-node-release
mount --bind /run/restore-bin/veg-node /usr/bin/veg-node
export PATH=/run/restore-bin:/usr/sbin:/usr/bin
# Synthetic host-only test credentials; never installed in the image or guest VM.
umask 077
install -d -m 700 /var/lib/vegetableos/tls
restore-authenticator identity /var/lib/vegetableos/tls/local.json
veg-node approve register-start vegos.lodekennes.com https://vegos.lodekennes.com --first-node > /run/register-options.json
restore-authenticator register /run/test-owner.pem /run/register-options.json > /run/register-response.json
veg-node approve register-finish /run/register-response.json
install -m 644 vegetableos-snapshots.{service,timer} /run/systemd/system/
systemctl daemon-reload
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
ready() {
    local deadline=$((SECONDS+240))
    while (( SECONDS < deadline )); do
        timeout 5 incus exec ws-alpha -- mountpoint -q /workspace 2>/dev/null && return 0
        sleep 1
    done
    incus info ws-alpha --show-log || :
    return 1
}
systemctl stop veg-broker.service || :
install -m 755 veg-broker /run/restore-bin/
chcon --reference=/usr/bin/veg-broker /run/restore-bin/veg-broker
cp node-tenant.socket /etc/systemd/system/vegetableos-node-tenant.socket
cp node-tenant@.service /etc/systemd/system/vegetableos-node-tenant@.service
systemctl daemon-reload
systemctl start vegetableos-node-tenant.socket
install -d -m 700 /run/owner-broker /var/lib/vegetableos/snapshots
install -d -m 700 /etc/vegetableos/broker
python3 - <<'CONFIG'
import json,time
cap={"dollars_micros":1000000,"tokens":100000,"requests":1000}
c={"state_dir":"/run/owner-broker/state","workspace_dir":"/var/lib/vegetableos/snapshots",
"epoch_day":int(time.time())//86400,"listen":"127.0.0.1:8444",
"upstream":None,"credential_file":None,"route":"subscription","models":["gpt-test"],
"price_micros":1,"task_limit":cap,"day_limit":cap,"max_output_tokens":1024,"max_input_tokens":4096}
open('/etc/vegetableos/broker/config.json','w').write(json.dumps(c))
CONFIG
chmod 600 /etc/vegetableos/broker/config.json
veg-broker /etc/vegetableos/broker/config.json > /run/owner-broker.log 2>&1 &
for _ in {1..50}; do [[ -S /run/owner-broker/state/control.sock ]] && break; sleep .1; done
broker_pid=$!
veg-node workspace create alpha
veg-node workspace start alpha
ready
# Bridge now exists; expose the real fixture broker on its allowed host address.
kill "$broker_pid"
wait "$broker_pid" || :
python3 - <<'REBIND'
import json,pathlib
p=pathlib.Path('/etc/vegetableos/broker/config.json');c=json.loads(p.read_text())
c['listen']='10.231.0.1:8444';p.write_text(json.dumps(c))
REBIND
veg-broker /etc/vegetableos/broker/config.json > /run/owner-broker.log 2>&1 &
for _ in {1..50}; do
    if python3 -c "import socket; socket.create_connection(('10.231.0.1',8444),1).close()"; then break; fi
    sleep .1
done
python3 - <<'ISSUE'
import socket,json
s=socket.socket(socket.AF_UNIX);s.connect('/run/owner-broker/state/control.sock')
s.sendall(b'{"command":"issue","workspace":"alpha","task":"test","ttl":300}\n')
v=json.loads(s.makefile().readline())
assert v.get('result'),v
assert json.load(open('/run/owner-broker/state/tokens.json'))
ISSUE

# Generate local, secret-free test catalog. No production catalog is modified.
printf 'hub\n' > /etc/vegetableos/role
python3 - <<'CATALOG'
import hashlib,json,pathlib
root=pathlib.Path('/etc/vegetableos/changeset-fixture');root.mkdir(mode=0o700)
recipes={}
for name in ('plain','ingress'):
    directory=root/name;directory.mkdir(mode=0o700)
    payload=b"from pathlib import Path\nPath('/opt/changeset-installed').touch()\n"
    (directory/'install.py').write_bytes(payload)
    runtime=None if name=='plain' else dict(vcpu=2,memory_gib=2,disk_gib=12,bridge='bot',reserved_address='10.231.0.2',ingress_ports=[8080],guest_docker_override=False)
    manifest=dict(schema_version=1,name=name,version='1.0.0',runtime=runtime,egress=[],ports=[] if name=='plain' else [8080],credential_types=[],skills=[],mcp=[],installer='install.py',artifacts=[dict(name='install.py',url=None,sha256=hashlib.sha256(payload).hexdigest())],licenses=[dict(component=name,license='Apache-2.0')])
    raw=json.dumps(manifest).encode();(directory/'manifest.json').write_bytes(raw)
    recipes[name]=dict(path=str(directory),sha256=hashlib.sha256(raw).hexdigest())
skill=b'# Reviewed fixture skill\n';pin=hashlib.sha256(skill).hexdigest();(root/'skill').write_bytes(skill)
pathlib.Path('/run/skill-pin').write_text(pin)
pathlib.Path('/etc/vegetableos/catalog.json').write_text(json.dumps(dict(recipes=recipes,skills={pin:dict(path=str(root/'skill'),sha256=pin)})))
CATALOG
request() {
    veg-node control fleet "$1" "$(jq -cn --arg recipe "$2" '{workspace:"alpha",recipe:$recipe,skill:null}')"
}
sign() {
    restore-authenticator sign /run/test-owner.pem /run/pending.json > /run/assertion.json
    jq -cs '{operation:.[0].operation,assertion:.[1].assertion}' /run/pending.json /run/assertion.json > /run/approval.json
}
apply() { veg-node control apply "$(cat /run/approval.json)"; }
request install_recipe plain | jq -e '.status == "applied"'
incus exec ws-alpha -- test -f /opt/changeset-installed
# A raw skill is refused; reviewed pinned skill bytes still require a passkey.
if veg-node control fleet add_skill '{"workspace":"alpha","recipe":null,"skill":"arbitrary text"}'; then exit 1; fi
veg-node control fleet add_skill "$(jq -cn --arg skill "$(cat /run/skill-pin)" '{workspace:"alpha",recipe:null,skill:$skill}')" > /run/pending.json
jq -e '.operation.kind == "change-set"' /run/pending.json
if incus exec ws-alpha -- test -f "/etc/vegetableos/skills/$(cat /run/skill-pin)"; then exit 1; fi
sign
apply
cp /var/lib/vegetableos/changes/alpha.json /run/applied-state.json
if apply > /run/replay-error 2>&1; then exit 1; fi
grep -F 'approval already consumed' /run/replay-error
cmp /run/applied-state.json /var/lib/vegetableos/changes/alpha.json
incus exec ws-alpha -- test -f "/etc/vegetableos/skills/$(cat /run/skill-pin)"
request install_recipe ingress > /run/pending.json
jq -e '.operation.kind == "change-set"' /run/pending.json
if incus info bot-rakazo; then exit 1; fi
if nft list table inet veg_bot; then exit 1; fi
# Neither the fleet relay nor an empty assertion can authorize.
for verb in approve apply approved; do
    if veg-node control fleet "$verb" "$(cat /run/pending.json)"; then exit 1; fi
done
jq -c '{operation:.operation,assertion:{}}' /run/pending.json > /run/approval.json
if apply; then exit 1; fi
sign
# Altering pinned recipe bytes after signing is refused without VM creation.
cp /etc/vegetableos/changeset-fixture/ingress/install.py /run/installer-original
printf '# drift\n' >> /etc/vegetableos/changeset-fixture/ingress/install.py
if apply > /run/drift-error 2>&1; then exit 1; fi
grep -F 'artifact SHA-256 mismatch' /run/drift-error
cmp /run/applied-state.json /var/lib/vegetableos/changes/alpha.json
if incus info bot-rakazo; then exit 1; fi
cp /run/installer-original /etc/vegetableos/changeset-fixture/ingress/install.py
apply
cp /var/lib/vegetableos/changes/alpha.json /run/applied-state.json
if apply > /run/replay-error 2>&1; then exit 1; fi
grep -F 'approval already consumed' /run/replay-error
cmp /run/applied-state.json /var/lib/vegetableos/changes/alpha.json
incus exec bot-rakazo -- test -f /opt/changeset-installed
# All ports below have real listeners. A refused connection is policy evidence,
# not a false pass caused by an absent service.
incus exec bot-rakazo -- /bin/sh -c 'nohup python3 -m http.server 8080 --bind 0.0.0.0 >/dev/null 2>&1 </dev/null & nohup python3 -m http.server 8081 --bind 0.0.0.0 >/dev/null 2>&1 </dev/null &'
for _ in {1..60}; do
    incus exec bot-rakazo -- python3 -c 'import socket; [socket.create_connection(("127.0.0.1",p),2).close() for p in (8080,8081)]' && break
    sleep 1
done
incus exec bot-rakazo -- python3 -c 'import socket; [socket.create_connection(("127.0.0.1",p),2).close() for p in (8080,8081)]'
curl --noproxy '*' --interface 10.231.0.1 --fail --max-time 5 http://10.231.0.2:8080/
if curl --noproxy '*' --interface 10.231.0.1 --fail --max-time 3 http://10.231.0.2:8081/; then exit 1; fi
ip address add 10.232.0.1/32 dev lo
if curl --noproxy '*' --interface 10.232.0.1 --fail --max-time 3 http://10.231.0.2:8080/; then exit 1; fi
# Workspace peer cannot enter the bot route, even on the approved port.
incus exec ws-alpha -- python3 - <<'PEER'
import socket
# Positive control: the workspace can reach its allowed broker endpoint.
socket.create_connection(('10.231.0.1',8444),3).close()
try:
    socket.create_connection(('10.231.0.2',8080),3)
except OSError:
    pass
else:
    raise AssertionError('workspace entered bot ingress')
PEER
echo CHANGESET-SUITE-COMPLETE
