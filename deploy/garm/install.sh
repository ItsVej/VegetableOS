#!/bin/sh
# Owner-invoked install-time fetch; never run in a host image/release build.
set -eu
umask 077
[ "$(id -u)" = 0 ]
[ "$(uname -m)" = x86_64 ]
root=/var/lib/vegetableos/garm
for dir in /var/lib/vegetableos "$root" "$root/bin" "$root/state"; do
  [ ! -L "$dir" ]
  if [ ! -d "$dir" ]; then mkdir -m 0700 "$dir"; fi
  [ "$(stat -c '%u:%g' "$dir")" = 0:0 ]
done
[ "$(stat -c '%a' "$root")" = 700 ]
[ "$(stat -c '%a' "$root/bin")" = 700 ]
stage=$(mktemp -d "$root/install.XXXXXX")
trap 'rm -rf "$stage"' EXIT HUP INT TERM
fetch() {
  name=$1
  manifest=/usr/share/vegetableos/garm/artifacts.json
  digest=$(jq -er --arg name "$name" '.[$name].sha256' "$manifest")
  url=$(jq -er --arg name "$name" '.[$name].url' "$manifest")
  curl -q --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --connect-timeout 10 --max-time 300 \
    "$url" -o "$stage/$name.tgz"
  printf '%s  %s\n' "$digest" "$stage/$name.tgz" | sha256sum --check --status
  tar -xzf "$stage/$name.tgz" -C "$stage" "$name"
  [ -f "$stage/$name" ]
  [ ! -L "$stage/$name" ]
  chmod 0700 "$stage/$name"
}
fetch garm
# Refuse upgrades while the service owns the artifacts.
# set -e ignores "!" commands: refuse explicitly while the service runs.
if systemctl is-active --quiet garm.service; then exit 1; fi
for name in garm; do
  [ ! -e "$root/bin/$name" ]
  [ ! -L "$root/bin/$name" ]
done
mv "$stage/garm" "$root/bin/"
