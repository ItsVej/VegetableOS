#!/bin/sh
# Shared image/local assertion: caller provides fail=0.
for setting in 'MemoryMax=512M' 'User=root' 'StandardInput=socket' 'ReadOnlyPaths=/etc/ssh/sshd_config -/etc/ssh/sshd_config.d -/etc/ssh/vegetableos-owner.keys -/etc/ssh/vegetableos-jump.keys -/etc/ssh/ssh_host_rsa_key -/etc/ssh/ssh_host_ecdsa_key -/etc/ssh/ssh_host_ed25519_key' 'ExecStart=/usr/bin/veg-node control socket' 'StandardOutput=journal' 'PrivateTmp=yes' 'ReadWritePaths=-/var/lib/vegetableos-hub-public -/var/lib/private /etc/vegetableos/publisher /etc/vegetableos/publisher-receivers /etc/ssh /etc/vegetableos/github /etc/systemd/system/multi-user.target.wants /etc/systemd/system/timers.target.wants /etc/vegetableos/broker /etc/vegetableos/egress/workspaces /var/lib/vegetableos /var/lib/vegetableos-egress /run/vegetableos /run/incus /run/lock/lvm -/run/lvm'; do
  grep -qxF "$setting" "${UNIT_ROOT:-/usr/lib/systemd/system}/vegetableos-node-control@.service" || fail=1
done
