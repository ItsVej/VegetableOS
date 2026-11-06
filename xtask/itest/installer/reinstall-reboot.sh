set -euxo pipefail
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
# set -e ignores '!' pipelines, so fail explicitly.
if grep -Eq '^[^#]*auto_activation_volume_list[[:space:]]*=' /etc/lvm/lvm.conf; then
  echo 'installed lvm.conf carries the live auto-activation override' >&2
  exit 1
fi
udevadm settle --timeout=30
# Observe only: no incus start, pool ensure or vgchange may activate the pool.
# LVM's udev rules activate through systemd-run --no-block: poll (observe only) for up to 60 s.
active=0
for _ in $(seq 1 60); do
  lvs --reportformat json --options vg_name,lv_name,lv_active > /run/reboot-lvs.json
  if jq -e '[.report[].lv[] | select(.vg_name == "veg-workspaces" and (.lv_name == "IncusThinPool" or .lv_name == "reinstall-sentinel") and .lv_active == "active")] | length == 2' /run/reboot-lvs.json >/dev/null; then
    active=1
    break
  fi
  sleep 1
done
cat /run/reboot-lvs.json
test "$active" = 1
echo S20-POOL-AUTOACTIVATION-PASS
systemctl poweroff
