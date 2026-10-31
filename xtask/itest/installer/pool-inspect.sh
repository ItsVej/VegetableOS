set -euxo pipefail
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
bootc status --json | jq -e '.status.booted.composefs.bootloader == "systemd"'
lsblk --json --bytes --paths --tree --output PATH,TYPE,PKNAME,SIZE,PARTLABEL,PARTTYPE,FSTYPE,MOUNTPOINTS > /run/pool-disks.json
cat /run/pool-disks.json
root=$(jq -r '[.. | objects | select(.type? == "part" and (.mountpoints | index("/sysroot"))) | .path] | if length == 1 then .[0] else error("root identity") end' /run/pool-disks.json)
root_size=$(lsblk -bdno SIZE "$root")
if [[ $root_size == 107374182400 ]]; then
  pool=$(jq -r '[.. | objects | select(.partlabel? == "vegetableos-pool") | .path] | if length == 1 then .[0] else error("pool identity") end' /run/pool-disks.json)
  [[ $(lsblk -dno PKNAME "$root") == "$(lsblk -dno PKNAME "$pool")" ]]
  [[ $(lsblk -dno PARTTYPE "$pool") == e6d6d379-f507-44c2-a23c-238f2a3df928 ]]
  # 200 GiB less 100 GiB root and ESP/GPT/alignment, with no filesystem.
  bytes=$(lsblk -bdno SIZE "$pool")
  [[ $bytes -ge 104152956928 && $bytes -lt 107374182400 ]]
  wipefs --no-act --json "$pool" | jq -e '.signatures == []'
  systemctl start incus.service
  veg-node pool ensure | tee /run/pool-created.log
  grep -qx 'POOL-CREATED: workspaces' /run/pool-created.log
  incus storage show workspaces
  pvs --reportformat json
  lvs -a --reportformat json
  veg-node pool ensure | tee /run/pool-unchanged.log
  grep -qx 'POOL-UNCHANGED: workspaces; no changes' /run/pool-unchanged.log
  veg-node pool admit | grep '^POOL-ADMIT:'
  echo S18-POOL-BOOT-ENSURE-PASS
else
  [[ $root_size -ge 64424509440 && $root_size -lt 68719476736 ]]
  jq -e '[.. | objects | select(.partlabel? == "vegetableos-pool")] | length == 0' /run/pool-disks.json
  if veg-node pool ensure > /run/no-pool.log 2>&1; then exit 1; fi
  cat /run/no-pool.log
  grep -q 'no unique vegetableos-pool partition on root disk' /run/no-pool.log
  echo S19-SMALL-NO-POOL-BOOT-PASS
fi
systemctl poweroff
