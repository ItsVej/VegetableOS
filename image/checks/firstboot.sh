#!/bin/sh
# Disposable state only inside the image builder/test container.
set -eu
state=/var/lib/vegetableos
[ ! -e "$state" ] || { echo 'Image contains unexpected personalised state'; exit 1; }
mkdir -p "$state"
trap 'rm -rf "$state"' EXIT
link=/usr/lib/systemd/system/multi-user.target.wants/vegetableos-firstboot.service
[ -L "$link" ] && [ "$(readlink "$link")" = ../vegetableos-firstboot.service ] || {
    echo 'Missing static firstboot dependency symlink'; exit 1;
}
ready=/usr/libexec/vegetableos-firstboot-ready
"$ready"
printf 'failed:interrupted\n' > "$state/firstboot-result"
if "$ready"; then echo 'Interrupted firstboot opened remote access'; exit 1; fi
printf 'ok\n' > "$state/firstboot-result"
"$ready"
touch "$state/firstboot.toml"
if "$ready"; then echo 'Pending config opened remote access'; exit 1; fi
# A separate executable path avoids carrying install_t into firstboot service work.
case $(matchpathcon -n /usr/libexec/vegetableos-firstboot) in
    *:bin_t:*) ;; *) echo 'Unexpected firstboot executable label'; exit 1 ;;
esac
case $(matchpathcon -n /var/lib/vegetableos/firstboot.toml) in
    *:var_lib_t:*) ;; *) echo 'Unexpected carried config label'; exit 1 ;;
esac
grep -qx 'Before=NetworkManager.service network-online.target sshd.service vegetableos-facts.service' /usr/lib/systemd/system/vegetableos-firstboot.service
unit=/usr/lib/systemd/system/vegetableos-firstboot.service
for trigger in firstboot.toml firstboot.pending; do
    grep -qx "ConditionPathExists=|/var/lib/vegetableos/$trigger" "$unit" || {
        echo "Firstboot unit does not start for $trigger"; exit 1;
    }
done
[ "$(grep -c '^ConditionPathExists=' "$unit")" = 2 ] || { echo 'Unexpected firstboot conditions'; exit 1; }
grep -qx 'ConditionKernelCommandLine=!veg.install' "$unit" || { echo 'Firstboot unit may run in the live installer'; exit 1; }
grep -qx 'ExecCondition=/usr/libexec/vegetableos-firstboot-ready' /usr/lib/systemd/system/sshd.service.d/20-vegetableos-firstboot.conf
echo FIRSTBOOT-CHECK-PASS
