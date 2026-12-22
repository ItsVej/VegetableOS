set -euxo pipefail
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
# Live ISO suppression must never leak into the installed image.
# set -e ignores '!' pipelines, so fail explicitly.
if grep -Eq '^[^#]*auto_activation_volume_list[[:space:]]*=' /etc/lvm/lvm.conf; then
  echo 'installed lvm.conf carries the live auto-activation override' >&2
  exit 1
fi
bootc status --json | jq -e '.status.booted.composefs.bootloader == "systemd"'
lsblk --json --bytes --paths --tree --output PATH,TYPE,PKNAME,SIZE,PARTLABEL,PARTTYPE,FSTYPE,MOUNTPOINTS > /run/pool-disks.json
cat /run/pool-disks.json
root=$(jq -r '[.. | objects | select(.type? == "part" and (.mountpoints | index("/sysroot"))) | .path] | if length == 1 then .[0] else error("root identity") end' /run/pool-disks.json)
root_size=$(lsblk -bdno SIZE "$root")
if [[ $root_size == $((100 << 30)) || $root_size == $((44 << 30)) ]]; then
  pool=$(jq -r '[.. | objects | select(.partlabel? == "vegetableos-pool") | .path] | if length == 1 then .[0] else error("pool identity") end' /run/pool-disks.json)
  [[ $(lsblk -dno PKNAME "$root") == "$(lsblk -dno PKNAME "$pool")" ]]
  [[ $(lsblk -dno PARTTYPE "$pool") == e6d6d379-f507-44c2-a23c-238f2a3df928 ]]
  # The rest of the disk less ESP, GPT and alignment, with no filesystem.
  bytes=$(lsblk -bdno SIZE "$pool")
  rest=$(($(lsblk -bdno SIZE "/dev/$(lsblk -dno PKNAME "$root")") - root_size))
  [[ $bytes -ge $((64 << 30)) && $bytes -ge $((rest - (3 << 30))) && $bytes -lt $rest ]]
  systemctl start vegetableos-auto-pool.service
  grep -qx "pool: ready" /var/lib/vegetableos/pool-result
  incus storage show workspaces
  pvs --reportformat json
  lvs -a --reportformat json
  veg-node pool ensure | tee /run/pool-unchanged.log
  grep -qx 'POOL-UNCHANGED: workspaces; no changes' /run/pool-unchanged.log
  veg-node pool admit | grep '^POOL-ADMIT:'
  lvcreate -V 1G -T veg-workspaces/IncusThinPool -n reinstall-sentinel
  echo "S18-POOL-BOOT-ENSURE-PASS root=$((root_size >> 30))"
else
  [[ $root_size -ge 64424509440 && $root_size -lt 68719476736 ]]
  jq -e '[.. | objects | select(.partlabel? == "vegetableos-pool")] | length == 0' /run/pool-disks.json
  if veg-node pool ensure > /run/no-pool.log 2>&1; then exit 1; fi
  cat /run/no-pool.log
  grep -q 'no unique vegetableos-pool partition on root disk' /run/no-pool.log
  echo S19-SMALL-NO-POOL-BOOT-PASS
fi
systemctl poweroff
