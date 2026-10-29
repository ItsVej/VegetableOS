set -euxo pipefail
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
marker=/usr/share/vegetableos/drill-marker
state=/var/lib/veg-boot-drill
status=$(bootc status --json)
echo "STATUS-JSON:$status"
boot_digest=$(echo "$status" | jq -er '.status.booted.composefs.bootDigest')
echo "$status" | jq -e '.status.booted.composefs | . != null and .missingVerityAllowed == false and .bootloader == "systemd"'
systemctl show -p Result,ActiveState systemd-boot-update.service
systemctl show -p Result --value systemd-boot-update.service | grep -qx success
systemctl show -p ActiveState --value systemd-boot-update.service | grep -qx active
bootctl status
esp=$(bootctl --print-esp-path)
test "$esp" = /boot
# List the actual ESP files and check bootctl resolves the default to this boot.
bls() {
  local count=$1
  set -- "$esp"/loader/entries/*.conf
  test "$#" -eq "$count"
  echo BLS-BEGIN
  for entry in "$@"; do echo "ENTRY:$entry"; cat "$entry"; done
  echo BLS-END
  bootctl list --json=short > /run/bls.json
  echo "BLS-JSON:$(cat /run/bls.json)"
  jq -e --argjson count "$count" '[.[] | select(.type == "type1")] | length == $count' /run/bls.json
  jq -e '[.[] | select(.isDefault and .isSelected)] | length == 1' /run/bls.json
  # The selected entry must name the booted composefs root, not only share its title.
  verity=$(echo "$status" | jq -r '.status.booted.composefs.verity')
  jq -e --arg verity "$verity" '.[] | select(.isDefault and .isSelected) | .options | contains($verity)' /run/bls.json
}
stage=$(cat "$state" 2>/dev/null || echo start)
case "$stage" in
start)
  if test -e "$marker"; then echo "FAIL: unexpected drill marker"; exit 1; fi
  echo "$status" | jq -e '.status.staged == null'
  echo "$boot_digest" > "$state.a-boot-digest"
  bls 1
  echo S7-A-FIRST-BOOT
  mkdir -p /var/mnt/imgb
  mount -o ro /dev/disk/by-id/virtio-IMGB /var/mnt/imgb
  stat -c "BLS-BEFORE:%n birth=%W mtime=%Y" /boot/loader/entries/*.conf
  bootc switch --transport oci /var/mnt/imgb/image:B
  stat -c "BLS-STAGED:%n birth=%W mtime=%Y" /boot/loader/entries/*.conf
  bootc status --json
  systemctl start vegetableos-facts.service
  cat /run/vegetableos/facts.json
  jq -e '.bootc_ok == true and .lvm_ok == true and .staged_image_digest != null and .staged_awaiting_approval' /run/vegetableos/facts.json
  echo S7-STAGED-FACTS-PASS
  echo staged > "$state"
  sync
  systemctl reboot
  ;;
staged)
  test "$(cat "$marker")" = B
  echo "$status" | jq -e '.status.booted.image.image | .transport == "oci" and .image == "/var/mnt/imgb/image:B"'
  test "$boot_digest" != "$(cat "$state.a-boot-digest")"
  bls 2
  systemctl start vegetableos-facts.service
  cat /run/vegetableos/facts.json
  jq -e '.bootc_ok == true and .lvm_ok == true and .booted_image.digest != null and .booted_image.version == "0.1.0-beta" and .rollback_available and (.staged_awaiting_approval | not)' /run/vegetableos/facts.json
  echo S7-BOOTED-FACTS-PASS
  echo S7-B-BOOT-MARKER-B
  bootc rollback
  stat -c "BLS-ROLLBACK:%n birth=%W mtime=%Y" /boot/loader/entries/*.conf
  bootc status --json
  echo rolled-back > "$state"
  sync
  systemctl reboot
  ;;
rolled-back)
  if test -e "$marker"; then echo "FAIL: unexpected drill marker"; exit 1; fi
  echo "$status" | jq -e '.status.booted.image.image.image == "/run/initramfs/live/veg/image:veg"'
  test "$boot_digest" = "$(cat "$state.a-boot-digest")"
  bls 2
  echo "$status" | jq -e '.status.staged == null'
  systemctl start vegetableos-facts.service
  cat /run/vegetableos/facts.json
  jq -e '.bootc_ok == true and .lvm_ok == true and .booted_image.digest != null and .booted_image.version == "0.1.0-beta" and .rollback_available and (.staged_awaiting_approval | not)' /run/vegetableos/facts.json
  echo S7-ROLLBACK-FACTS-PASS
  echo S7-A-RETURN-MARKER-ABSENT
  systemctl poweroff
  ;;
*) exit 1 ;;
esac
