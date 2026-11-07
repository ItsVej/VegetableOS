#!/bin/sh
# Run interactively by the owner ON THE HUB; never by a guest or fleet MCP.
set -eu
[ "$(id -u)" = 0 ] || { echo 'Run as root on the hub' >&2; exit 1; }
umask 077
# Both console and browser login share preparation and final store validation.
mode=${1:-console}
case "$mode" in console|prepare|finish) ;; *) exit 1 ;; esac
if [ "$mode" = console ]; then
  exec 9>/run/vegetableos/model-login.lock
  flock -n 9 || exit 1
fi
root=/var/lib/vegetableos/cliproxyapi
if [ "$mode" != finish ]; then
install -d -m 0700 "$root" "$root/auth"
[ ! -L "$root" ]
[ ! -L "$root/auth" ]
# A running adapter already has verified configuration. Signing into another
# provider must not interrupt existing models or rewrite the live config.
if ! systemctl is-active --quiet cliproxyapi.service; then
rm -f "$root/ready"
if [ ! -e "$root/broker-key" ]; then
  od -An -N32 -tx1 /dev/urandom | tr -d ' \n' > "$root/broker-key"
fi
key=$(cat "$root/broker-key")
jq --arg key "$key" '.access["api-keys"] = [$key]' /usr/share/vegetableos/cliproxyapi/config.json > "$root/config.json"
fi
fi
[ "$mode" != prepare ] || exit 0
# Upstream returns exit 0 for some login failures: validate the store afterwards.
# Interactive output contains a short-lived device code; do not tee or journal it.
if [ "$mode" = console ]; then
cd "$root"
env -i PATH=/usr/bin:/bin HOME="$root" /usr/libexec/cli-proxy-api \
  --config "$root/config.json" --codex-device-login --no-browser
fi
chmod 0600 "$root"/auth/*
/usr/libexec/vegetableos-cliproxyapi-check
touch "$root/ready"
echo 'Sign-in store verified. Existing model connections stay active; first-time connection setup requires the owner passkey.'
