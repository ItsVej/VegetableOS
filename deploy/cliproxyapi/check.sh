#!/bin/sh
# Fail closed before serving: only device-login-created Codex OAuth files.
set -eu
umask 077
root=/var/lib/vegetableos/cliproxyapi
expected=
trap 'status=$?; [ -z "$expected" ] || rm -f "$expected"; if [ "$status" != 0 ]; then echo "CLIProxyAPI preflight failed: verify root-only Codex store and immutable config" >&2; fi; exit "$status"' EXIT
trap 'exit 1' HUP INT TERM
[ "$(id -u)" = 0 ]
[ "$(stat -c '%u:%g:%a' "$root")" = 0:0:700 ]
[ "$(stat -c '%u:%g:%a' "$root/auth")" = 0:0:700 ]
[ ! -L "$root" ]
[ ! -L "$root/auth" ]
[ "$(stat -c '%u:%g:%a' "$root/config.json")" = 0:0:600 ]
[ ! -L "$root/config.json" ]
# Generated config must equal the immutable template except the local API key.
[ -f "$root/broker-key" ]
[ ! -L "$root/broker-key" ]
[ "$(stat -c '%u:%g:%a' "$root/broker-key")" = 0:0:600 ]
key=$(cat "$root/broker-key")
[ "${#key}" = 64 ]
case "$key" in *[!0-9a-f]*) exit 1 ;; esac
# A unique file per run: concurrent checks never rename each other's partial output.
expected=$(mktemp "$root/expected.XXXXXX")
jq --arg key "$key" '.access["api-keys"] = [$key]' /usr/share/vegetableos/cliproxyapi/config.json > "$expected"
if cmp -s "$expected" "$root/config.json"; then
  rm "$expected"
else
  # OS updates may ship a new template. The served config is derived data (template plus
  # local key), so restore it from the image instead of failing closed until the next login.
  chmod 600 "$expected"
  mv "$expected" "$root/config.json"
  echo "CLIProxyAPI config regenerated from the image template" >&2
fi
# POSIX globs cover dotfiles, including names starting with two dots.
for file in "$root"/auth/.[!.]* "$root"/auth/..?*; do
  if [ -e "$file" ] || [ -L "$file" ]; then exit 1; fi
done
found=false
for file in "$root"/auth/*; do
  [ -f "$file" ]
  [ ! -L "$file" ]
  [ "$(stat -c '%u:%g:%a' "$file")" = 0:0:600 ]
  case "$file" in
    *.json.lock)
      # CLIProxyAPI's per-store file lock: empty, and only beside its own token file.
      [ ! -s "$file" ]
      [ -f "${file%.lock}" ]
      [ ! -L "${file%.lock}" ]
      continue
      ;;
  esac
  jq -e '(.type as $t | ["codex","claude","anthropic","antigravity","kimi","kimi-ai","xai","meta"] | index($t) != null) and ((.access_token | type == "string" and length > 0) or (.api_key | type == "string" and length > 0))' "$file" >/dev/null
  found=true
done
[ "$found" = true ]
