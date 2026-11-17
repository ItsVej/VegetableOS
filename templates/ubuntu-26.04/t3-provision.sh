#!/bin/bash
# Node supplies canonical owner and fleet-workspace PUBLIC keys over Incus vsock.
# Decision 79: ordinary SSH; peers log in with the fleet workspace identity.
set -euo pipefail
systemctl stop ssh.service ssh.socket
# Ignore guest-supplied paths when replacing the root-managed SSH policy/key file.
rm -f /etc/ssh/vegetableos-owner.keys /etc/ssh/sshd_config
umask 077
cat > /etc/ssh/vegetableos-owner.keys
chmod 644 /etc/ssh/vegetableos-owner.keys
chown root:root /etc/ssh/vegetableos-owner.keys
cat > /etc/ssh/sshd_config <<'CFG'
Port 22
UsePAM yes
PermitRootLogin no
AllowUsers ubuntu
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
PubkeyAuthentication yes
AuthorizedKeysFile /etc/ssh/vegetableos-owner.keys .ssh/authorized_keys
AuthorizedKeysCommand none
TrustedUserCAKeys none
HostbasedAuthentication no
GSSAPIAuthentication no
PermitUserEnvironment no
PermitUserRC no
AllowAgentForwarding no
X11Forwarding no
AllowStreamLocalForwarding no
AllowTcpForwarding yes
PermitTunnel no
GatewayPorts no
Subsystem sftp internal-sftp
CFG
usermod --password '*' ubuntu
ssh-keygen -A
mkdir -p /run/sshd
/usr/sbin/sshd -t
systemctl unmask ssh.service
systemctl enable --now ssh.service
