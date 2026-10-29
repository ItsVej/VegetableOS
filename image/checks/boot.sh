#!/bin/sh
# Assert the image and its initramfs both select the composefs boot path.
set -eu
fail() { echo "boot check: $*" >&2; exit 1; }
rpm -q bootc || fail 'bootc is not installed or RPM query failed'
rpm -q systemd-boot-unsigned || fail 'systemd-boot-unsigned is not installed or RPM query failed'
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
