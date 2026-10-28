set -euxo pipefail
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
systemctl show -p Result,ActiveState systemd-boot-update.service
systemctl show -p Result --value systemd-boot-update.service | grep -qx success
systemctl show -p ActiveState --value systemd-boot-update.service | grep -qx active
# Real device-mapper thin pool, so hardening must permit more than an empty probe.
truncate -s 512M /var/tmp/overview-pool.img
loop=$(losetup --find --show /var/tmp/overview-pool.img)
pvcreate -y "$loop"
vgcreate overview_test "$loop"
lvcreate -L 256M --thinpool pool overview_test
systemctl start vegetableos-facts.service
stat -c '%a %U:%G %n' /run/vegetableos/facts.json
cat /run/vegetableos/facts.json
jq -e '.bootc_ok == true and .lvm_ok == true and .booted_image.digest != null and .install_time != null' /run/vegetableos/facts.json
jq -e '.pools[] | select(.name == "overview_test/pool") | .size_bytes > 0 and .data_percent != null and .metadata_percent != null' /run/vegetableos/facts.json
systemd-analyze security --no-pager vegetableos-facts.service
vgremove -y overview_test
pvremove -y "$loop"
losetup -d "$loop"
rm /var/tmp/overview-pool.img
echo S6-FACTS-PASS
bootctl status
bootctl --print-esp-path | grep -qx /boot
bootctl status | grep -E 'Product: +systemd-boot '
bootc status --json
bootc status --json | jq -e '.status.booted.composefs | . != null and .missingVerityAllowed == false and .bootloader == "systemd"'
if test -e /usr/share/vegetableos/drill-marker; then echo "FAIL: unexpected drill marker"; exit 1; fi
echo S6-RPM-VA-BEGIN
# rpm -Va returns 1 for recorded differences; preserve the full output and code.
set +e
rpm -Va >/run/t12-rpm-va.txt 2>&1
rpm_rc=$?
set -e
cat /run/t12-rpm-va.txt
echo "S6-RPM-VA-EXIT=$rpm_rc"
echo S6-RPM-VA-END
test "$rpm_rc" -le 1
echo S6-RPM-CAPS-BEGIN
if grep '^.\{8\}P' /run/t12-rpm-va.txt; then
  echo S6-RPM-CAPS-FAIL; exit 1
fi
echo S6-RPM-CAPS-PASS
getcap /usr/bin/{newuidmap,newgidmap,arping,clockdiff}
echo S6-RPM-CAPS-END
echo S6-INSPECT-PASS
# Let serial-getty display the login prompt before the verification powers off.
sleep 45
systemctl poweroff
