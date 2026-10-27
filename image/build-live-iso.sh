#!/bin/sh
# Runs only in the pinned, privileged Fedora builder; no host tooling or mounts
# other than this task's output directory. Arguments: calling UID:GID.
set -eu
owner=$1
# Hand back only the files this build produces; never chown the mount recursively.
trap 'for f in /output/vegetableos-live.iso /output/rootfs.tar /output/source-image.tar; do if [ -e "$f" ]; then chown "$owner" "$f"; fi; done' EXIT

dnf install -y squashfs-tools xorriso mtools skopeo tar findutils
mkdir -p /work/rootfs /work/iso/LiveOS /work/iso/veg /work/iso/EFI/BOOT /work/iso/EFI/fedora /work/iso/images/pxeboot
root=/work/rootfs
iso=/work/iso
tar --numeric-owner -xf /output/rootfs.tar -C "$root"
# docker create adds runtime markers; this tree will boot on real hardware.
rm -f "$root/.dockerenv" "$root/run/.containerenv"
# Docker export does not retain SELinux xattrs. Label the live tree with its own
# policy before compression, so the live system can boot with SELinux enabled.
# The base's OSTree cache shares hardlinks with /usr. Do not relabel those
# inodes as repository objects and override the executable paths' labels.
chroot "$root" setfiles -F -e /sysroot /etc/selinux/targeted/contexts/files/file_contexts /

# Require exactly one kernel; never build against the container or host kernel.
set -- "$root"/usr/lib/modules/*
[ "$#" -eq 1 ] && [ -f "$1/vmlinuz" ]
kernel=${1##*/}
cp "$1/vmlinuz" "$iso/images/pxeboot/vmlinuz"

mount --rbind /dev "$root/dev"
mount --make-rslave "$root/dev"
mount -t proc proc "$root/proc"
mount --rbind /sys "$root/sys"
mount --make-rslave "$root/sys"
chroot "$root" dracut --force --no-hostonly --no-hostonly-cmdline \
    --add 'dmsquash-live qemu' --omit 'ostree bootc plymouth' \
    /tmp/veg-live-initramfs.img "$kernel"
cp "$root/tmp/veg-live-initramfs.img" "$iso/images/pxeboot/initrd.img"
rm "$root/tmp/veg-live-initramfs.img"
umount -R "$root/sys"
umount "$root/proc"
umount -R "$root/dev"

# A squashfs containing /usr uses dracut's automatic tmpfs OverlayFS live root.
# No ext4-in-squashfs image and no loop device are needed while building.
mksquashfs "$root" "$iso/LiveOS/squashfs.img" -noappend -comp zstd -processors 4
# OCI *directory* layout: the installer reads blobs in place from the ISO (no RAM-backed untar).
skopeo copy docker-archive:/output/source-image.tar "oci:$iso/veg/image:veg"

cat > "$iso/EFI/BOOT/grub.cfg" <<'GRUB'
serial --unit=0 --speed=115200
terminal_input console serial
terminal_output console serial
set default=0
set timeout=10
search --no-floppy --label VEGOS-LIVE --set=root
menuentry 'Install VegetableOS (blank disk; e + veg.disk=SERIAL)' {
    linux /images/pxeboot/vmlinuz root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200
    initrd /images/pxeboot/initrd.img
}
GRUB
# Fedora's GRUB is self-contained and reads configuration alongside the binary.
# Use the image's GRUB directly: Secure Boot and shim enrollment are out of scope.
set -- "$root"/usr/lib/efi/grub2/*/EFI/fedora/grubx64.efi
[ "$#" -eq 1 ] && [ -f "$1" ]
cp "$1" "$iso/EFI/BOOT/BOOTX64.EFI"
cp "$iso/EFI/BOOT/grub.cfg" "$iso/EFI/fedora/grub.cfg"
truncate -s 16M "$iso/images/efiboot.img"
mformat -i "$iso/images/efiboot.img" ::
mmd -i "$iso/images/efiboot.img" ::/EFI ::/EFI/BOOT ::/EFI/fedora
mcopy -i "$iso/images/efiboot.img" "$iso/EFI/BOOT/BOOTX64.EFI" ::/EFI/BOOT/BOOTX64.EFI
mcopy -i "$iso/images/efiboot.img" "$iso/EFI/BOOT/grub.cfg" ::/EFI/BOOT/grub.cfg
mcopy -i "$iso/images/efiboot.img" "$iso/EFI/fedora/grub.cfg" ::/EFI/fedora/grub.cfg
# Hybrid image: the EFI system partition is appended as a real GPT partition so UEFI
# firmware boots the ISO from a USB stick (El Torito alone only works as optical media).
xorriso -as mkisofs -R -J -V VEGOS-LIVE \
    -append_partition 2 0xef "$iso/images/efiboot.img" -appended_part_as_gpt \
    -e --interval:appended_partition_2:all:: -no-emul-boot \
    -o /output/vegetableos-live.iso "$iso"
