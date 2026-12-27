#!/bin/sh
# Assert the image and its initramfs both select the composefs boot path.
set -eu
fail() { echo "boot check: $*" >&2; exit 1; }
# Protect the runtime contract when changing DNF transactions or the base.
rpm -q bootc composefs systemd-boot-unsigned incus incus-client curl kmod iproute lvm2 e2fsprogs \
    device-mapper cryptsetup nftables podman openssh-server NetworkManager \
    tmux btop ripgrep fd-find bat eza fish fastfetch \
    chrony avahi jq pciutils dracut-live selinux-policy-targeted audit linux-firmware \
    NetworkManager-wifi wpa_supplicant wireless-regdb iwlwifi-mvm-firmware iwlwifi-dvm-firmware \
    atheros-firmware realtek-firmware mt7xxx-firmware brcmfmac-firmware \
    microcode_ctl systemd cloudflared clevis clevis-dracut tpm2-tools \
    incus-agent qemu-kvm-core qemu-img edk2-ovmf swtpm xorriso \
    qemu-audio-spice qemu-char-spice qemu-device-display-virtio-gpu \
    qemu-device-display-virtio-vga qemu-device-usb-redirect \
    spice-glib python3-gobject-base || fail 'required host package missing'
for package in incus incus-client incus-agent; do
    [ "$(rpm -q --qf '%{VERSION}-%{RELEASE}' "$package")" = '6.23-3.fc45.veg1' ] \
        || fail "missing patched Fedora package: $package"
done
grep -Fxq 'makestep 1.0 -1' /etc/chrony.conf || fail 'a machine that slept could keep the wrong time'
grep -Fxq 'Environment=INCUS_EDK2_PATH=/usr/share/edk2/ovmf' /usr/lib/systemd/system/incus.service \
    || fail 'Incus does not resolve firmware from the Fedora OVMF directory'
for part in CODE VARS; do
    firmware="/usr/share/edk2/ovmf/OVMF_${part}_4M.secboot"
    expected_size=$(qemu-img info -f qcow2 --output=json "$firmware.qcow2" | jq -er '."virtual-size"')
    [ -f "$firmware.fd" ] && [ "$(stat -c %s "$firmware.fd")" = "$expected_size" ] \
        || fail "incorrect 4 MiB Secure Boot firmware file size: $part"
    qemu-img compare -q -f qcow2 -F raw "$firmware.qcow2" "$firmware.fd" \
        || fail "missing or mismatched 4 MiB Secure Boot firmware: $part"
done
grep -q 'VegetableOS' /etc/issue || fail 'console banner missing'
[ "$(readlink /etc/issue.d/50-vegetableos.issue)" = /run/vegetableos/console.issue ] || fail 'console overview link missing'
for unit in vegetableos-console.service vegetableos-console.timer vegetableos-snapshots.timer vegetableos-task-renewal.timer; do
    grep -qx "enable $unit" /usr/lib/systemd/system-preset/40-vegetableos.preset || fail "$unit not kept by preset"
done
# Intel VMD ("RAID On" on newer platforms) must reach the installed initramfs.
lsinitrd /usr/lib/modules/*/initramfs.img 2>/dev/null | grep -q '/vmd\.ko' || fail 'vmd driver missing from initramfs'
for bin in /usr/bin/starship /usr/bin/smokescreen /usr/bin/veg-install /usr/bin/veg-node /usr/lib/systemd/systemd-oomd; do
    [ -x "$bin" ] || fail "missing host executable: $bin"
done
(
    mise_check=$(mktemp -d) || exit 1
    trap 'rm -rf "$mise_check"' EXIT
    MISE_CACHE_DIR="$mise_check/cache" MISE_STATE_DIR="$mise_check/state" \
        MISE_DATA_DIR="$mise_check/data" MISE_CONFIG_DIR="$mise_check/config" \
        MISE_DISABLE_UPDATE_WARNING=1 /usr/bin/mise --version | grep -Eq '^2026[.]10[.]22 '
) || fail 'pinned mise executable missing'
[ -s /usr/share/licenses/mise/LICENSE ] || fail 'mise licence missing'
if rpm -q bootupd; then fail 'bootupd is installed'; else [ "$?" -eq 1 ] || fail 'bootupd RPM query failed'; fi
if rpm -q shim-x64; then fail 'shim-x64 is installed'; else [ "$?" -eq 1 ] || fail 'shim-x64 RPM query failed'; fi
if rpm -q grub2-common; then fail 'grub2-common is installed'; else [ "$?" -eq 1 ] || fail 'grub2-common RPM query failed'; fi
if rpm -q grub2-efi-x64; then fail 'grub2-efi-x64 is installed'; else [ "$?" -eq 1 ] || fail 'grub2-efi-x64 RPM query failed'; fi
conf=usr/lib/composefs/setup-root-conf.toml
[ -f "/$conf" ] || fail "missing /$conf"
for path in /usr/lib/ostree/prepare-root.conf /etc/ostree/prepare-root.conf; do
    [ ! -e "$path" ] || fail "ostree backend selector still present: $path"
done
[ -f /usr/lib/systemd/boot/efi/systemd-bootx64.efi ] || fail 'missing systemd-boot x86-64 EFI binary'
set -- /usr/lib/modules/*
[ "$#" -eq 1 ] || fail 'expected exactly one kernel in /usr/lib/modules'
[ -f "$1/vmlinuz" ] || fail "missing kernel: $1/vmlinuz"
[ -f "$1/initramfs.img" ] || fail "missing initramfs: $1/initramfs.img"
lsinitrd -f "$conf" "$1/initramfs.img" > /tmp/boot-initramfs-conf || fail 'cannot read bootc setup-root configuration from initramfs'
cmp "/$conf" /tmp/boot-initramfs-conf || fail 'initramfs is missing the current bootc setup-root configuration'
rm /tmp/boot-initramfs-conf
lsinitrd "$1/initramfs.img" > /tmp/boot-initramfs-list || fail 'cannot list initramfs'
if grep -Eq '(^|[[:space:]])usr/lib/ostree/prepare-root[.]conf([[:space:]]|$)' /tmp/boot-initramfs-list; then
    fail 'ostree backend selector still present in initramfs'
fi
rm /tmp/boot-initramfs-list
lsinitrd -m "$1/initramfs.img" > /tmp/boot-initramfs-modules || fail 'cannot list dracut modules'
for module in bootc systemd lvm crypt tpm2-tss clevis network-manager; do
    grep -qx "$module" /tmp/boot-initramfs-modules || fail "missing dracut module: $module"
done
for module in plymouth nfs iscsi fcoe fcoe-uefi nvmf mdraid nvdimm resume walinuxagent; do
    if grep -qx "$module" /tmp/boot-initramfs-modules; then fail "unexpected dracut module: $module"; fi
done
rm /tmp/boot-initramfs-modules
