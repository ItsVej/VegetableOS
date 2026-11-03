# Sourced by units.sh and the repository script gate.
for name in dns edge; do
  unit="${T3_UNIT_ROOT:-/usr/lib/systemd/system}/vegetableos-t3-$name.service"
  for setting in 'PrivateDevices=yes' 'ProtectKernelTunables=yes' 'ProtectKernelModules=yes' 'ProtectKernelLogs=yes' 'ProtectControlGroups=yes' 'RestrictNamespaces=yes' 'LockPersonality=yes' 'MemoryDenyWriteExecute=yes' 'SystemCallFilter=@system-service' 'RestrictAddressFamilies=AF_INET' 'DynamicUser=yes' 'NoNewPrivileges=yes' 'ProtectSystem=strict' 'ProtectHome=yes' 'PrivateTmp=yes' 'CapabilityBoundingSet=' 'IPAddressDeny=any'; do
    grep -qxF "$setting" "$unit" || { echo "$unit missing $setting"; fail=1; }
  done
  if [ "$name" = dns ]; then
    grep -qxF 'MemoryMax=64M' "$unit" || fail=1
    grep -qxF 'TasksMax=16' "$unit" || fail=1
  fi
done
