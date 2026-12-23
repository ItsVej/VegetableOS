set -euxo pipefail
# Reaching this unit proves the live root booted with the shipped safety args.
[[ $(readlink /etc/systemd/system-generators/systemd-fstab-generator) == /dev/null ]]
grep -Eq '^[^#]*auto_activation_volume_list[[:space:]]*=[[:space:]]*\[\]' /etc/lvm/lvm.conf
# Exercise the independent zram generator even if the base has no default config.
if [[ -x /usr/lib/systemd/system-generators/zram-generator ]]; then
  mkdir -p /run/systemd
  printf '[zram0]\nzram-size = 256\n' > /run/systemd/zram-generator.conf
  systemctl daemon-reload
  systemctl start dev-zram0.swap
else
  # Minimal bases may have no generator; verify kernel zram swap still works.
  modprobe zram
  zramctl /dev/zram0 --size 256M
  mkswap /dev/zram0
  swapon /dev/zram0
fi
swapon --show=NAME --noheadings | grep -x /dev/zram0
# The old on-disk pool must not have auto-activated in the live environment.
# set -e ignores '!' pipelines, so fail explicitly.
if dmsetup ls --target thin-pool | grep -q veg--workspaces; then
  echo 'old thin pool auto-activated in the live environment' >&2
  exit 1
fi
# Explicit test-only activation makes the installer exercise storage release;
# the observation above proves this was not automatic live activation.
vgchange -ay veg-workspaces
lvs veg-workspaces/reinstall-sentinel
# Target-local swap must be released, while unrelated zram stays active.
# The pool fills the volume group, so the swap volume lives in the pool.
lvcreate -V 128M -T veg-workspaces/IncusThinPool -n reinstall-swap
mkswap /dev/veg-workspaces/reinstall-swap
swapon /dev/veg-workspaces/reinstall-swap
swap_device=$(readlink -f /dev/veg-workspaces/reinstall-swap)
swapon --show=NAME --noheadings | while read -r device; do readlink -f "$device"; done | grep -Fx "$swap_device"
echo "S20-LIVE-TARGET-SWAP-DEVICE=$swap_device"
echo S20-LIVE-TARGET-SWAP-PASS
echo S20-LIVE-ZRAM-PASS
