#!/bin/sh
set -eu
# fish writes per-user state on first run; keep it out of the image's /var (bootc lint var-tmpfiles).
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export HOME="$scratch" XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache"
for tool in fish fzf zoxide eza bat atuin starship sudo visudo useradd chpasswd; do command -v "$tool"; done
fish -n /etc/fish/conf.d/vegetableos.fish
fish -c 'test -z "$ATUIN_CONFIG_DIR"'
for tool in veg veg-node incus; do test -s "/usr/share/fish/vendor_completions.d/$tool.fish"; done
# Ask fish, not the disk: recent versions carry their own completions inside the program.
fish -c 'complete -C "git comm"' | grep -qP '^commit\t'
fish -c 'complete -C "systemctl resta"' | grep -qP '^restart\t'
if bootc generate-completions --help >/dev/null 2>&1; then
    test -s /usr/share/fish/vendor_completions.d/bootc.fish
fi
grep -q 'auto_sync = false' /etc/atuin/config.toml
grep -q 'update_check = false' /etc/atuin/config.toml
test -s /usr/lib/systemd/system/vegetableos-owner-ssh.service
