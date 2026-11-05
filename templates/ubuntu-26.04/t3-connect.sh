set -euo pipefail
# Run before owner access on every start. No token is read, written or transferred.
if [ "$1" = enable ]; then
  loginctl enable-linger ubuntu
  systemctl start user@1000.service
  install -d -m 0700 -o ubuntu -g ubuntu /home/ubuntu/.t3
  file=$(mktemp)
  trap 'rm -f "$file"' EXIT
  cat > "$file"
  if ! cmp -s "$file" /home/ubuntu/.t3/service.env; then
    install -m 0600 -o ubuntu -g ubuntu "$file" /home/ubuntu/.t3/service.env
  fi
  install -d /etc/profile.d
  { printf '%s\n' 'if [ "$(id -un)" = ubuntu ]; then' 'set -a'; cat "$file"; printf '%s\n' 'set +a' 'fi'; } > /etc/profile.d/vegetableos-t3-connect.sh
  chmod 0644 /etc/profile.d/vegetableos-t3-connect.sh
  # The host-provisioned on-link default route also carries the pinned edge ranges.
  install -d /etc/systemd/resolved.conf.d
  printf '[Resolve]\nDNS=10.231.0.1:5354\nDomains=~argotunnel.com\nFallbackDNS=\n' > /etc/systemd/resolved.conf.d/vegetableos-t3.conf
else
  cat > /dev/null
  # An unapproved legacy workspace has nothing to clean up and no new service requirement.
  if [ ! -e /etc/profile.d/vegetableos-t3-connect.sh ] && [ ! -e /home/ubuntu/.t3/service.env ] && [ ! -e /etc/systemd/resolved.conf.d/vegetableos-t3.conf ]; then
    exit 0
  fi
  ip route del 198.41.192.0/24 2>/dev/null || true
  ip route del 198.41.200.0/24 2>/dev/null || true
  rm -f /etc/profile.d/vegetableos-t3-connect.sh /home/ubuntu/.t3/service.env /etc/systemd/resolved.conf.d/vegetableos-t3.conf
fi
systemctl restart systemd-resolved
