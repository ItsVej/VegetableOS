#!/bin/sh
# Build-time assertions on systemd unit state. Fails the image build if an invariant is broken.
set -eu
export LC_ALL=C
here=$(dirname "$0")
fail=0
. "$here/t3-units.sh"
s=$(systemctl is-enabled veg-publisher@.service 2>/dev/null || true)
[ "$s" = disabled ] || { echo 'veg-publisher must remain disabled until provisioned'; fail=1; }
publisher=/usr/lib/systemd/system/veg-publisher@.service
for setting in 'DynamicUser=yes' 'User=veg-publisher-%i' 'ProtectProc=invisible' 'SystemCallFilter=@system-service' 'Restart=on-failure' 'ReadWritePaths=/var/lib/vegetableos-publisher-%i'; do
  grep -qxF "$setting" "$publisher" || { echo "publisher missing $setting"; fail=1; }
done
[ -x /usr/libexec/veg-publisher-hooks/update ] || fail=1
[ -x /usr/bin/veg-publisher ] || { echo 'publisher binary missing'; fail=1; }
[ -x /usr/bin/veg-vej ] || { echo 'Vej binary missing'; fail=1; }
vej=/usr/lib/systemd/system/veg-vej.service
for setting in 'ExecStart=/usr/bin/veg-vej serve' 'ProtectSystem=strict' 'IPAddressDeny=any' 'CapabilityBoundingSet=' 'SystemCallFilter=@system-service' 'MemoryMax=128M' 'TasksMax=16'; do
  grep -qxF "$setting" "$vej" || { echo "Vej missing $setting"; fail=1; }
done
# Migration is enabled explicitly; every reader is ordered behind it.
migration=/usr/lib/systemd/system/vegetableos-ledger-migrate.service
for setting in 'DefaultDependencies=no' 'Type=oneshot' 'RemainAfterExit=yes' 'ExecStart=/usr/bin/veg-node ledger migrate' 'User=root'; do
  grep -qxF "$setting" "$migration" || { echo "ledger migration missing $setting"; fail=1; }
done
[ "$(systemctl is-enabled vegetableos-ledger-migrate.service)" = enabled ] || { echo "ledger migration must be enabled"; fail=1; }
for reader in vegetableos-node-control.socket vegetableos-node-tenant.socket vegetableos-fleet-agent.service vegetableos-ledger-export.service vegetableos-vej-export@.service; do
  dependency=Wants
  case "$reader" in *ledger-export.service|*vej-export@.service) dependency=Requires ;; esac
  for setting in "$dependency=vegetableos-ledger-migrate.service" 'After=vegetableos-ledger-migrate.service'; do
    grep -qxF "$setting" "/usr/lib/systemd/system/$reader" || { echo "$reader missing $setting"; fail=1; }
  done
  if [ "$dependency" = Wants ]; then
    ! grep -q '^Requires=.*vegetableos-ledger-migrate.service' "/usr/lib/systemd/system/$reader" || { echo "$reader must not require ledger migration"; fail=1; }
  fi
done
state() { systemctl is-enabled "$1" 2>/dev/null || true; }

# Updates are passkey change sets. Network readiness and home-area management
# must not gate a headless local-disk boot. These units stay explicitly masked.
for unit in bootc-fetch-apply-updates.timer bootc-fetch-apply-updates.service NetworkManager-wait-online.service systemd-homed.service systemd-homed-activate.service \
  sleep.target suspend.target hibernate.target hybrid-sleep.target suspend-then-hibernate.target; do
  s=$(state "$unit")
  [ "$s" = masked ] || { echo "unit $unit must be masked, is '${s:-<empty>}'"; fail=1; }
done

# Serial login prompts run only on a detected UART (laptops register a typeless ttyS0).
grep -qxF 'ExecCondition=/usr/bin/sh -c '"'"'test "$$(cat /sys/class/tty/%I/type 2>/dev/null)" != 0'"'"'' \
  /usr/lib/systemd/system/serial-getty@.service.d/50-vegetableos-real-uart.conf || { echo 'serial getty UART guard missing'; fail=1; }

# Always-on: the lid, sleep keys and idle never suspend a node.
# Check the merged configuration logind reads, so a later drop-in cannot silently override a key.
merged=$(systemd-analyze cat-config systemd/logind.conf)
for key in HandleLidSwitch HandleLidSwitchExternalPower HandleLidSwitchDocked HandleSuspendKey HandleSuspendKeyLongPress HandleHibernateKey HandleHibernateKeyLongPress IdleAction; do
  value=$(printf '%s\n' "$merged" | sed -n "s/^[[:space:]]*$key[[:space:]]*=[[:space:]]*//p" | tail -n 1)
  [ "$value" = ignore ] || { echo "logind $key must be ignore, is '${value:-<unset>}'"; fail=1; }
done
sleepconf=$(systemd-analyze cat-config systemd/sleep.conf)
for key in AllowSuspend AllowHibernation AllowSuspendThenHibernate AllowHybridSleep; do
  value=$(printf '%s\n' "$sleepconf" | sed -n "s/^[[:space:]]*$key[[:space:]]*=[[:space:]]*//p" | tail -n 1)
  [ "$value" = no ] || { echo "sleep $key must be no, is '${value:-<unset>}'"; fail=1; }
done

# Configured by later tasks; must not start by themselves yet. Allow-list of acceptable states.
# `indirect`: not enabled itself, only reachable via another unit (incus.service via its socket), so it
# cannot start at boot on its own while the socket is disabled.
for unit in incus.service incus.socket incus-user.socket incus-startup.service; do
  s=$(state "$unit")
  case "$s" in disabled|masked|not-found|indirect) ;; *) echo "unit $unit must be disabled, is '${s:-<empty>}'"; fail=1 ;; esac
done

# veg-node's private REST client is pinned to Fedora's packaged local socket.
for setting in 'ListenStream=/run/incus/unix.socket' 'SocketMode=0660' 'SocketGroup=incus-admin'; do
  grep -qxF "$setting" /usr/lib/systemd/system/incus.socket || {
    echo "Incus socket missing $setting"; fail=1;
  }
done
group=$(getent group incus-admin) || group=''
if printf '%s\n' "$group" | grep -qxE 'incus-admin:[^:]*:[0-9]+:'; then
  gid=$(printf '%s\n' "$group" | cut -d: -f3)
  getent passwd | awk -F: -v gid="$gid" '$4 == gid { found=1 } END { exit found }' || {
    echo 'incus-admin must have no primary members'; fail=1;
  }
else
  echo 'incus-admin must exist and have no supplementary members'; fail=1;
fi

# Composefs owns the /usr mask; /etc retains the visible override.
[ "$(readlink /usr/lib/systemd/system-generators/systemd-ssh-generator)" = /dev/null ] || {
  echo 'vendor systemd SSH generator must point to /dev/null'; fail=1;
}
# systemd.generator(7): an empty /etc generator override disables the
# vendor generator entirely, including credential-requested vsock/UNIX SSH.
# Installed-system S6 verifies manager dispatch and absence of AF_VSOCK listeners.
[ -f /etc/systemd/system-generators/systemd-ssh-generator ] &&
[ ! -s /etc/systemd/system-generators/systemd-ssh-generator ] || {
  echo 'systemd SSH generator must be masked'; fail=1;
}
# Socket activation must not bypass the firstboot gate on sshd.service.
# Cover packaged sshd sockets and systemd-ssh-generator's vsock/AF_UNIX units,
# including instantiated sshd@ names. The generator is disabled above;
# no packaged socket may be enabled either.
systemctl list-unit-files --type=socket --no-legend --no-pager > /tmp/ssh-sockets.txt
while read -r unit _; do
  case "$unit" in sshd*.socket|systemd-ssh*.socket)
    s=$(state "$unit")
    case "$s" in disabled|masked|static|not-found) ;; *) echo "SSH socket $unit must not be enabled, is '$s'"; fail=1 ;; esac
  ;; esac
done < /tmp/ssh-sockets.txt
rm -f /tmp/ssh-sockets.txt

# The live kernel explicitly requests this service; an installed node never does.
s=$(state veg-install.service)
[ "$s" = static ] || { echo "veg-install.service must stay static, is '$s'"; fail=1; }

s=$(state vegetableos-firstboot.service)
[ "$s" = static ] || { echo "vegetableos-firstboot.service must stay static, is '$s'"; fail=1; }

# LAN-facing discovery reads public identifiers as an unprivileged dynamic user.
discovery=/usr/lib/systemd/system/vegetableos-fleet-discovery.service
for setting in 'Type=exec' 'DynamicUser=yes' 'CapabilityBoundingSet=' 'PrivateDevices=yes' 'ProtectKernelTunables=yes' 'ProtectKernelModules=yes' 'ProtectKernelLogs=yes' 'SystemCallFilter=@system-service' 'MemoryDenyWriteExecute=yes' 'SystemCallArchitectures=native' 'RestrictNamespaces=yes' 'LockPersonality=yes' 'RestrictRealtime=yes' 'ProtectClock=yes' 'ProtectHostname=yes' 'ProtectProc=invisible'; do
  grep -qxF "$setting" "$discovery" || { echo "discovery missing $setting"; fail=1; }
done

# Export parses guest-influenced rows as root without network or general capabilities.
ledger_export=/usr/lib/systemd/system/vegetableos-ledger-export.service
for setting in 'CapabilityBoundingSet=CAP_DAC_OVERRIDE CAP_DAC_READ_SEARCH CAP_SETUID CAP_SETGID' 'PrivateNetwork=yes' 'SystemCallFilter=@system-service' 'SystemCallArchitectures=native' 'MemoryDenyWriteExecute=yes' 'RestrictNamespaces=yes' 'LockPersonality=yes' 'RestrictRealtime=yes' 'RestrictSUIDSGID=yes' 'ProtectKernelLogs=yes' 'ProtectClock=yes' 'ProtectHostname=yes' 'ProtectProc=invisible' 'ProtectSystem=strict' 'NoNewPrivileges=yes' 'PrivateDevices=yes' 'ProtectKernelTunables=yes' 'ProtectKernelModules=yes' 'ProtectHome=yes' 'UMask=0077' 'ReadWritePaths=/var/lib/vegetableos -/var/lib/vegetableos/broker -/var/lib/vegetableos-hub/fleet-mcp'; do
  grep -qxF "$setting" "$ledger_export" || { echo "ledger export missing $setting"; fail=1; }
done

# Exercise the binary under the service's privilege class. The generic image has
# no fleet public state, so advertisement must reach that check without root.
unprivileged_node() {
  setpriv --reuid=65534 --regid=65534 --clear-groups /usr/bin/veg-node "$@" 2>&1 || :
}
[ "$(unprivileged_node advertise-hub)" = 'veg-node: missing or unsafe fleet state' ] || {
  echo "public discovery dispatcher must allow an unprivileged user"; fail=1;
}
root_error='veg-node: init requires effective uid 0 (including --dry-run)'
[ "$(unprivileged_node hub-identity-public)" = "$root_error" ] &&
[ "$(unprivileged_node check-tunnel-credentials 00000000-0000-4000-8000-000000000000)" = "$root_error" ] &&
[ "$(unprivileged_node init --hub --owner-ssh-key /absent --dry-run)" = "$root_error" ] || {
  echo "private identity, tunnel and bootstrap commands must still require root"; fail=1;
}
[ "$fail" != 0 ] || echo 'DISCOVERY-UNPRIVILEGED-DISPATCH-PASS: public state reachable; private commands remain root-only'

# Pool administration is root-only even before Incus has been started.
[ "$(unprivileged_node pool admit)" = 'veg-node: pool requires effective uid 0' ] &&
[ "$(unprivileged_node pool ensure --device /dev/disk/by-id/absent-part1)" = 'veg-node: pool requires effective uid 0' ] || {
  echo "pool commands must require root"; fail=1;
}

# Node-local workspace operations are root-only, before Incus starts.
for action in create start stop delete verify snapshot snapshots; do
  [ "$(unprivileged_node workspace "$action" example)" = 'veg-node: workspace requires effective uid 0 on the node' ] || {
    echo "workspace $action must require root"; fail=1;
  }
done
[ "$fail" != 0 ] || echo 'WORKSPACE-UNPRIVILEGED-DISPATCH-PASS: all node-local operations require root'

[ "$(unprivileged_node workspace snapshot-tick)" = 'veg-node: workspace requires effective uid 0 on the node' ] &&
[ "$(unprivileged_node workspace restore example clean-1-0)" = 'veg-node: workspace requires effective uid 0 on the node' ] || {
  echo 'snapshot tick and restore must require root'; fail=1;
}
for setting in 'Type=oneshot' 'User=root' 'ExecStart=/usr/bin/veg-node workspace snapshot-tick'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-snapshots.service || fail=1
done
grep -qxF 'OnCalendar=*:0/30' /usr/lib/systemd/system/vegetableos-snapshots.timer || fail=1
[ "$(state vegetableos-snapshots.timer)" = enabled ] || fail=1
[ "$(state vegetableos-snapshots.service)" = static ] || fail=1
echo 'SNAPSHOT-IMAGE-CHECK: root-only timer/oneshot, 30 minute schedule'

# Snapshot markers must exist before the first workspace and broker mount namespace.
grep -qxF 'd /var/lib/vegetableos/snapshots 0700 root root - -' /usr/lib/tmpfiles.d/vegetableos.conf || fail=1

# Broker is opt-in until host upstream and containment-2 are configured.
[ -x /usr/bin/veg-broker ] || fail=1
[ "$(state veg-broker.service)" = static ] || fail=1
# Main + control + 64 workers + 64 watchdogs + 256 header readers = 386;
# reserve the remainder of 512 for upstream/runtime helper threads.
for setting in 'After=network.target incus.service' 'StartLimitIntervalSec=0' 'Restart=on-failure' 'RestartSec=2s' 'IPAddressAllow=10.231.0.0/16' 'TasksMax=512' 'KillSignal=SIGKILL' 'SuccessExitStatus=SIGKILL' 'User=root' 'UMask=0077' 'NoNewPrivileges=yes' 'CapabilityBoundingSet=' 'ProtectSystem=strict' 'ProtectHome=yes' 'PrivateDevices=yes' 'SystemCallFilter=@system-service' 'IPAddressDeny=any' 'IPAddressAllow=localhost' 'RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6' 'StateDirectory=vegetableos/broker' 'StateDirectoryMode=0700' 'TemporaryFileSystem=/var/lib/vegetableos:ro /etc/vegetableos:ro' 'BindReadOnlyPaths=/var/lib/vegetableos/snapshots /etc/vegetableos/broker/config.json -/var/lib/vegetableos/cliproxyapi/broker-key'; do
  grep -qxF "$setting" /usr/lib/systemd/system/veg-broker.service || fail=1
done

# Known startup prerequisites: the read-only namespace must keep the role visible,
# and the root process must be a socket-group member without adding capabilities.
for setting in 'User=root' 'Group=veg-hub' 'CapabilityBoundingSet=' 'BindReadOnlyPaths=/var/lib/vegetableos/cliproxyapi /etc/vegetableos/broker /etc/vegetableos/role' 'InaccessiblePaths=-/var/lib/vegetableos/cliproxyapi/auth'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-model-ingress.service || { echo "model ingress missing $setting"; fail=1; }
done

for setting in 'ListenStream=/run/vegetableos/node-tenant.sock' 'SocketMode=0600' 'Accept=yes' 'SocketUser=root'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-node-tenant.socket || fail=1
done
for setting in 'User=root' 'StandardInput=socket' 'ExecStart=/usr/bin/veg-node tenant-socket' 'NoNewPrivileges=yes' 'ProtectSystem=strict' 'ReadWritePaths=/var/lib/vegetableos /run/vegetableos /run/incus /run/lock/lvm -/run/lvm' 'RestrictAddressFamilies=AF_UNIX AF_NETLINK'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-node-tenant@.service || fail=1
done
! grep -q '^BindPaths=' /usr/lib/systemd/system/veg-broker.service || fail=1
[ "$(state vegetableos-node-tenant.socket)" = static ] || fail=1

# Exactly loopback and the workspace subnet: no LAN/public allowance.
[ "$(sed -n 's/^IPAddressAllow=//p' /usr/lib/systemd/system/veg-broker.service)" = "$(printf 'localhost\n10.231.0.0/16')" ] || fail=1

# The hub must remain role-gated and bounded on persistent startup failure.
for setting in 'User=veg-hub' 'ExecCondition=/usr/bin/grep -qx hub /etc/vegetableos/role' \
  'ExecStart=/usr/bin/veg-hub' 'StartLimitIntervalSec=60' 'StartLimitBurst=3' \
  'Restart=on-failure' 'RestartSec=5' 'ProtectSystem=strict' \
  'ReadWritePaths=/var/lib/vegetableos-hub' 'CapabilityBoundingSet=' 'StateDirectory=vegetableos-hub'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-hub.service || fail=1
done

grep -qxF 'd /var/lib/vegetableos-egress 0755 root root - -' /usr/lib/tmpfiles.d/vegetableos.conf || fail=1

# The control socket is accessible only to the hub and authenticates SO_PEERCRED.
getent passwd veg-hub >/dev/null || fail=1
for setting in 'ListenStream=/run/vegetableos/node-control.sock' 'SocketMode=0600' 'SocketUser=veg-hub' 'Accept=yes' 'MaxConnections=16'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-node-control.socket || fail=1
done
. "$here/control-unit.sh"
[ -x /usr/lib/systemd/system-generators/vegetableos-node-control ] || fail=1
# P4T10: only a systemd-created socket crosses activation, never hub pipe FDs.
# Validate expected SELinux policy labels, including the runtime socket path.
for path in /usr/lib/systemd/system/vegetableos-node-control.socket /usr/lib/systemd/system/vegetableos-node-control@.service /usr/lib/systemd/system/vegetableos-hub-prepare.service; do
  case "$(matchpathcon -n "$path")" in *:systemd_unit_file_t:*) ;; *) echo "unexpected unit label: $path"; fail=1 ;; esac
done
case "$(matchpathcon -n /run/vegetableos/node-control.sock)" in *:var_run_t:*) ;; *) echo 'unexpected control socket label'; fail=1 ;; esac
# Probe the root-owned 0700 parent DAC with the real hub UID, outside the unit
# sandbox. This does not test systemd mount restrictions. Remove probe-only dirs.
node_dir_existed=0
[ ! -d /var/lib/vegetableos ] || node_dir_existed=1
auth_dir_existed=0
[ ! -d /var/lib/vegetableos/authorization ] || auth_dir_existed=1
install -d -m 700 /var/lib/vegetableos/authorization
install -m 600 /dev/null /var/lib/vegetableos/authorization/privilege-probe
if runuser -u veg-hub -- sh -c 'exec 3>/var/lib/vegetableos/authorization/privilege-probe'; then
  echo 'hub can write node authorization state'; fail=1
fi
rm /var/lib/vegetableos/authorization/privilege-probe
[ "$auth_dir_existed" = 1 ] || rmdir /var/lib/vegetableos/authorization
[ "$node_dir_existed" = 1 ] || rmdir /var/lib/vegetableos
# Runner host code is immutable; activation is owner opt-in.
for unit in veg-garm-runner.service veg-runner-sweep.service veg-runner-sweep.timer veg-runner-egress@.service; do
  case "$(state "$unit")" in disabled|static) ;; *) fail=1 ;; esac
done
for file in lifecycle.py controller.py hub-check.py host-egress.py; do
  [ -f "/usr/libexec/veg-runner-host/$file" ] || fail=1
done
[ -x /usr/libexec/veg-garm-runner-provider ] || fail=1

# GARM is owner opt-in. Incus access stays host-side; runner guests never see these mounts.
for unit in vegetableos-garm-admission.socket vegetableos-garm-admission@.service; do
  [ "$(state "$unit")" = static ] || fail=1
done
for setting in 'User=root' 'NoNewPrivileges=yes' 'ProtectSystem=strict' 'ProtectHome=yes' 'ProtectKernelTunables=yes' 'ProtectKernelModules=yes' 'ProtectKernelLogs=yes' 'ProtectClock=yes' 'ProtectHostname=yes' 'ProtectProc=invisible' 'SystemCallFilter=@system-service' 'MemoryDenyWriteExecute=yes' 'SystemCallArchitectures=native' 'LockPersonality=yes' 'RestrictRealtime=yes' 'UMask=0077' 'LoadCredential=github-token:/etc/vegetableos/garm/github-token'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-garm-admission@.service || fail=1
done
for setting in 'Pull=never' 'ReadOnly=true' 'SecurityLabelDisable=true' 'NoNewPrivileges=true' 'DropCapability=all' 'LoadCredential=config.toml:/etc/vegetableos/garm/config.toml' 'ExecCondition=/usr/bin/grep -qx hub /etc/vegetableos/role'; do
  grep -qxF "$setting" /usr/share/containers/systemd/garm.container || fail=1
done
[ "$(unprivileged_node garm-admit)" = 'veg-node: GARM admission requires root' ] || fail=1
[ -x /usr/share/vegetableos/garm/install.sh ] || fail=1
[ -x /usr/share/vegetableos/garm/provider.sh ] || fail=1
! grep -q '^\[Install\]' /usr/share/containers/systemd/garm.container || fail=1

# The full enabled set must equal the reviewed headless-host list. Any package preset that
# enables something new fails the build until the list is updated in a reviewed diff.
systemctl list-unit-files --state=enabled --no-legend --no-pager | awk '{print $1}' | sort > /tmp/enabled-actual.txt
if ! diff -u "$here/enabled-units.txt" /tmp/enabled-actual.txt; then
  echo "enabled unit set differs from image/checks/enabled-units.txt; full actual set:"
  sed 's/^/  = /' /tmp/enabled-actual.txt
  fail=1
fi
grep -qx sshd.service /tmp/enabled-actual.txt || { echo "sshd.service must be enabled"; fail=1; }
rm -f /tmp/enabled-actual.txt
# The owner-plane test seam (offline Access JWKS) exists only in debug builds.
# The release hub must contain neither its marker path nor its loopback JWKS URL.
for needle in owner-test-jwks 127.0.0.1:19090; do
  if grep -aqF "$needle" /usr/bin/veg-hub; then
    echo "veg-hub release binary contains test seam string: $needle"
    fail=1
  fi
done

for setting in 'User=veg-hub' 'InaccessiblePaths=-/run/dbus'; do
  grep -qxF "$setting" /usr/lib/systemd/system/vegetableos-hub.service || fail=1
done

# systemd 259 ignores (with "Invalid syntax") lines it cannot parse; fail the image instead.
# systemd-analyze leaves /run/systemd/systemd-units-load; bootc lint refuses runtime content.
had_units_load=0
[ -e /run/systemd/systemd-units-load ] && had_units_load=1
for unit in /usr/lib/systemd/system/vegetableos-* /usr/lib/systemd/system/veg-*; do
  [ -f "$unit" ] || continue
  if systemd-analyze verify "$unit" 2>&1 | grep -E 'Invalid syntax|Unknown key|Failed to parse|ordering cycle'; then
    echo "$unit has a setting systemd ignores or an ordering cycle"
    fail=1
  fi
done
# Ordering cycles only appear in the full boot job set, not when verifying one unit alone.
if systemd-analyze verify multi-user.target 2>&1 | grep -E 'ordering cycle'; then
  echo "multi-user.target has an ordering cycle"
  fail=1
fi
if [ "$had_units_load" = 0 ]; then
  rm -rf /run/systemd/systemd-units-load
  rmdir /run/systemd 2>/dev/null || true
fi


# Incus remains disabled; only the explicit fenced boot gate starts it.
boot_unit=/usr/lib/systemd/system/vegetableos-incus-boot.service
for setting in 'ExecStart=/usr/bin/veg-node incus-boot' 'User=root' 'Type=oneshot' 'ConditionPathIsDirectory=/var/lib/incus/storage-pools/workspaces'; do
  grep -qxF "$setting" "$boot_unit" || fail=1
done
for consumer in vegetableos-monitoring.service vegetableos-snapshots.service veg-broker.service vegetableos-update-apply.service vegetableos-update-health.service; do
  grep '^Before=' "$boot_unit" | grep -qwF "$consumer" || fail=1
done


login="/usr/lib/systemd/system/vegetableos-model-login.service"
for setting in 'NoNewPrivileges=yes' 'ProtectSystem=strict' 'ReadWritePaths=/var/lib/vegetableos/cliproxyapi /run/vegetableos' 'PrivateTmp=yes' 'ProtectHome=yes' 'RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6' 'CapabilityBoundingSet=' 'MemoryDenyWriteExecute=yes'; do
  grep -Fxq "$setting" "$login" || { echo "model-login missing $setting"; fail=1; }
done

# Restore only a previously approved route after reboot.
route=/usr/lib/systemd/system/vegetableos-model-route.service
for setting in 'Description=Restore the owner-approved ChatGPT model route' 'ConditionPathExists=/etc/vegetableos/broker/config.json' 'ConditionPathExists=/var/lib/vegetableos/cliproxyapi/ready' 'ConditionPathExists=!/var/lib/vegetableos/panic.json' 'Requires=vegetableos-incus-boot.service' 'ExecCondition=/usr/bin/jq -e ".route == \"subscription\" and .upstream == \"http://127.0.0.1:8317\"" /etc/vegetableos/broker/config.json' 'Wants=network-online.target' 'After=network-online.target vegetableos-incus-boot.service' 'Before=vegetableos-update-apply.service vegetableos-update-health.service vegetableos-hub.service' 'Type=oneshot' 'User=root' 'ExecCondition=/usr/libexec/vegetableos-cliproxyapi-check' 'ExecStart=/usr/bin/systemctl start cliproxyapi.service' 'ExecStart=/usr/bin/systemctl start veg-broker.service' 'RemainAfterExit=yes' 'UMask=0077' 'WantedBy=multi-user.target'; do
  grep -qxF "$setting" "$route" || { echo "model-route missing $setting"; fail=1; }
done
[ "$(state vegetableos-model-route.service)" = enabled ] || { echo "model-route missing enabled state"; fail=1; }

# node-control's ReadWritePaths names /etc/vegetableos/github without "-": it must exist.
grep -qxF 'd /etc/vegetableos/github 0700 root root - -' /usr/lib/tmpfiles.d/vegetableos.conf || { echo "tmpfiles missing GitHub directory"; fail=1; }
grep -qxF 'd /etc/vegetableos/github/pending 0700 root root 10m -' /usr/lib/tmpfiles.d/vegetableos.conf || { echo "tmpfiles missing GitHub pending cleanup"; fail=1; }

# Vej never sees a live source journal and runs without root.
vej=/usr/lib/systemd/system/veg-vej.service
for setting in 'TimeoutStopSec=2s' 'BindReadOnlyPaths=%d /etc/vegetableos/vej' 'User=veg-vej' 'PrivatePIDs=yes' 'PrivateIPC=yes' 'ProtectProc=invisible' 'RestrictNamespaces=yes' 'LoadCredential=key:/etc/vegetableos/vej/key' 'BindReadOnlyPaths=-/var/lib/vegetableos-vej-spool'; do
  grep -qxF "$setting" "$vej" || fail=1
done
! grep -q 'BindReadOnlyPaths=.*ledger.sqlite' "$vej" || fail=1
! grep -qE '^LoadCredential=(config|consent):' "$vej" || fail=1
grep -q '^InaccessiblePaths=/etc/vegetableos/vej/key ' "$vej" || fail=1
[ -x /usr/bin/veg-vej-export ] || fail=1

exporter=/usr/lib/systemd/system/vegetableos-vej-export@.service
for setting in 'TimeoutStopSec=2s' 'ReadOnlyPaths=-/var/lib/vegetableos' 'ReadWritePaths=/var/lib/vegetableos-vej-spool/%i' 'ExecStartPre=+/usr/bin/veg-vej-export prepare %i'; do
  grep -qxF "$setting" "$exporter" || fail=1
done
for path in authorization tls hub-identity.pkcs8 cliproxyapi; do
  grep -qF -- "-/var/lib/vegetableos/$path" "$exporter" || fail=1
done
for instance in node broker; do
  base=/var/lib/vegetableos
  [ "$instance" != broker ] || base=$base/broker
  grep -qxF "ReadWritePaths=-$base/ledger.sqlite-shm" "/usr/lib/systemd/system/vegetableos-vej-export@$instance.service.d/journal.conf" || fail=1
done
[ "$(state vegetableos-retire-assistant.service)" = enabled ] || fail=1
exit "$fail"
