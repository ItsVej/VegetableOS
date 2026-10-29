#!/bin/sh
# Build-time assertions on systemd unit state. Fails the image build if an invariant is broken.
set -eu
export LC_ALL=C
here=$(dirname "$0")
fail=0
state() { systemctl is-enabled "$1" 2>/dev/null || true; }

# Row 3: OS updates happen only as passkey change sets, never automatically. Must be explicitly masked.
for unit in bootc-fetch-apply-updates.timer bootc-fetch-apply-updates.service; do
  s=$(state "$unit")
  [ "$s" = masked ] || { echo "unit $unit must be masked, is '${s:-<empty>}'"; fail=1; }
done

# Configured by later tasks; must not start by themselves yet. Allow-list of acceptable states.
# `indirect`: not enabled itself, only reachable via another unit (incus.service via its socket), so it
# cannot start at boot on its own while the socket is disabled.
for unit in incus.service incus.socket incus-user.socket incus-startup.service; do
  s=$(state "$unit")
  case "$s" in disabled|masked|not-found|indirect) ;; *) echo "unit $unit must be disabled, is '${s:-<empty>}'"; fail=1 ;; esac
done

# The live kernel explicitly requests this service; an installed node never does.
s=$(state veg-install.service)
[ "$s" = static ] || { echo "veg-install.service must stay static, is '$s'"; fail=1; }

# The full enabled set must equal the reviewed list (base defaults + sshd + systemd-boot-update). Any package preset that
# enables something new fails the build until the list is updated in a reviewed diff.
systemctl list-unit-files --state=enabled --no-legend --no-pager | awk '{print $1}' | sort > /tmp/enabled-actual.txt
if ! diff -u "$here/enabled-units.txt" /tmp/enabled-actual.txt; then
  echo "enabled unit set differs from image/checks/enabled-units.txt; full actual set:"
  sed 's/^/  = /' /tmp/enabled-actual.txt
  fail=1
fi
grep -qx sshd.service /tmp/enabled-actual.txt || { echo "sshd.service must be enabled"; fail=1; }
rm -f /tmp/enabled-actual.txt
exit "$fail"
