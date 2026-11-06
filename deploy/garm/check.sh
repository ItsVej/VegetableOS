#!/bin/sh
set -eu
for dir in /etc/vegetableos/garm /var/lib/vegetableos/garm /var/lib/vegetableos/garm/state; do
  [ ! -L "$dir" ]
  [ "$(stat -c '%u:%g:%a' "$dir")" = 0:0:700 ]
done
for file in /etc/vegetableos/garm/config.toml /etc/vegetableos/garm/github-token /etc/vegetableos/garm/github-token-expires /etc/vegetableos/garm-policy.json; do
  [ -f "$file" ]
  [ ! -L "$file" ]
  [ "$(stat -c '%u:%g:%a' "$file")" = 0:0:600 ]
done
for file in /var/lib/vegetableos/garm/bin/garm; do
  [ -f "$file" ]
  [ ! -L "$file" ]
  [ "$(stat -c '%u:%g:%a' "$file")" = 0:0:700 ]
done
# T2 integration is mandatory; fail activation until the reviewed adapter exists.
[ -x /usr/libexec/veg-garm-runner-provider ]
[ ! -L /usr/libexec/veg-garm-runner-provider ]
[ "$(stat -c '%u:%g:%a' /usr/libexec/veg-garm-runner-provider)" = 0:0:700 ]
[ -S /run/vegetableos/garm-runner/socket ]
[ "$(stat -c '%u:%g:%a' /run/vegetableos/garm-runner/socket)" = 0:0:600 ]
# Verify tools in the exact offline base used by this controller, not on the host.
/usr/bin/podman run --rm --pull=never --network=none --entrypoint /bin/sh \
  localhost/vegetableos-cliproxyapi-base:44 -ec 'command -v bash; command -v flock; command -v curl'
