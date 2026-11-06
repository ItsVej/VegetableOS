#!/bin/bash
# Local fixture only. Never invoke on an active fleet node or change its policy.
set -Eeuo pipefail
[[ $# == 0 || ( $# == 1 && $1 == --node-fixture ) ]]
[[ $(id -u) == 0 ]]
mounted=false
created=false
cleanup() {
    if $mounted; then
        umount /usr/bin/veg-broker
    fi
    if $created; then
        rm -f /run/containment2-bin/veg-broker
        rmdir /run/containment2-bin
    fi
}
trap cleanup EXIT
[[ ! -e /etc/vegetableos/broker/config.json && ! -e /var/lib/vegetableos/broker ]]
[[ $(systemctl show -p ActiveState --value veg-broker) == inactive ]]
for guest in ws-alpha ws-beta; do incus info "$guest" >/dev/null; done
# The offline runner supplies the current binary; appliance uses its installed one.
if [[ -f /run/workspace-input/veg-broker ]]; then
    mkdir /run/containment2-bin
    created=true
    install -m 755 /run/workspace-input/veg-broker /run/containment2-bin/veg-broker
    chcon --reference=/usr/bin/veg-broker /run/containment2-bin/veg-broker
    mount --bind /run/containment2-bin/veg-broker /usr/bin/veg-broker
    mounted=true
fi
base=$(cd -- "$(dirname -- "$0")" && pwd)
python3 "$base/containment2.py"
echo CONTAINMENT-2-SUITE-COMPLETE
