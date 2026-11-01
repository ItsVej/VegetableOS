#!/bin/bash
# Appended to egress.sh: only this NIC-less, disposable QEMU node is mutated.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
mkdir /run/operator-input
tar -xf /run/workspace-input/operator-input.tar -C /run/operator-input
# recipe-stage deliberately refuses port/credential recipes. This isolated test
# fixture verifies and stages only guest artifacts, never adds a product bypass.
python3 - <<'VERIFY'
import hashlib, json, pathlib, shutil
source = pathlib.Path('/run/operator-input')
assert hashlib.sha256((source / 'manifest.json').read_bytes()).hexdigest() == (source / 'manifest.sha256').read_text().strip()
manifest = json.loads((source / 'manifest.json').read_text())
out = pathlib.Path('/run/verified-operator')
out.mkdir()
for artifact in manifest['artifacts']:
    file = source / artifact['name']
    assert hashlib.sha256(file.read_bytes()).hexdigest() == artifact['sha256']
    if not artifact['name'].startswith('host-proxy'):
        shutil.copyfile(file, out / file.name)
VERIFY
# Retain one real peer but reserve the recipe's full 8 GiB for the operator.
incus stop ws-beta --force
incus config set ws-alpha limits.memory=1GiB
veg-node operator-fence
incus profile create operator-offline
incus profile device add operator-offline root disk path=/ pool=workspaces size=12GiB
incus init "ubuntu-26.04-$version" op-operator --vm --profile operator-offline \
    -c boot.autostart=false -c security.guestapi=false -c security.nesting=false \
    -c security.secureboot=false -c limits.cpu=4 -c limits.memory=8GiB
incus config device add op-operator eth0 nic network=vegbr-op name=eth0 \
    host_name=op-operator hwaddr=00:16:3e:23:20:02 ipv4.address=10.232.0.2 ipv6.address=none \
    security.mac_filtering=true security.ipv4_filtering=true security.ipv6_filtering=true
# Cloud-init is non-secret static addressing, present before the first vCPU.
incus config set op-operator cloud-init.network-config "$(cat <<'NET'
version: 2
ethernets:
  operator:
    match:
      macaddress: "00:16:3e:23:20:02"
    set-name: eth0
    link-local: []
    dhcp4: false
    dhcp6: false
    accept-ra: false
    addresses: [10.232.0.2/30]
NET
)"
# Prove both stale-boot and missing-live-fence refusal before first start.
cp /run/vegetableos/operator-fence-boot /run/operator-boot
printf 'previous-boot\n' > /run/vegetableos/operator-fence-boot
if veg-node operator-start; then exit 1; fi
cp /run/operator-boot /run/vegetableos/operator-fence-boot
nft delete table inet veg_operator
if veg-node operator-start; then exit 1; fi
veg-node operator-fence
veg-node operator-start
for _ in {1..180}; do
    if incus exec op-operator -- systemctl is-system-running 2>/dev/null | grep -Eq 'running|degraded'; then break; fi
    sleep 2
done
incus file push -r /run/verified-operator op-operator/run/
incus exec op-operator -- python3 /run/verified-operator/install.py
incus exec op-operator -- /usr/local/libexec/opencode --version | grep -x 1.19.5
# The fixture owns synthetic upstreams, fake credentials and proxy processes.
# No real fleet identity, subscription, tunnel or external LAN is involved.
python3 /run/operator-input/bench-host.py
incus stop op-operator --force
incus delete op-operator
incus profile delete operator-offline
incus network delete vegbr-op
echo OPERATOR-SUITE-COMPLETE
