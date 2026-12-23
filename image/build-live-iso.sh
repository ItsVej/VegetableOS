#!/bin/sh
# Runs only in the pinned, privileged Fedora builder; no host tooling or mounts
# other than this task's output directory. Arguments: calling UID:GID.
set -eu
owner=$1
# Hand back only the files this build produces; never chown the mount recursively.
trap 'for f in /output/vegetableos-live.iso /output/rootfs.tar /output/source-image.tar; do if [ -e "$f" ]; then chown "$owner" "$f"; fi; done' EXIT

dnf install -y --setopt=install_weak_deps=False --setopt=tsflags=nodocs squashfs-tools xorriso mtools skopeo tar findutils
mkdir -p /work/rootfs /work/iso/LiveOS /work/iso/veg /work/esp/EFI/BOOT /work/esp/loader/entries /work/esp/images
root=/work/rootfs
iso=/work/iso
esp=/work/esp
# Docker export retains security.capability in PAX headers. GNU tar ignores
# those headers unless explicitly enabled; retain them in the live squashfs.
tar --xattrs --xattrs-include=security.capability --numeric-owner -xf /output/rootfs.tar -C "$root"
[ "$(chroot "$root" getcap /usr/bin/newuidmap)" = '/usr/bin/newuidmap cap_setuid=ep' ]
[ "$(chroot "$root" getcap /usr/bin/newgidmap)" = '/usr/bin/newgidmap cap_setgid=ep' ]
[ "$(chroot "$root" getcap /usr/bin/arping)" = '/usr/bin/arping cap_net_raw=p' ]
[ "$(chroot "$root" getcap /usr/bin/clockdiff)" = '/usr/bin/clockdiff cap_net_raw=p' ]
printf 'ISO-LIVE-CAPS-PASS: four RPM capabilities preserved after Docker export\n'
# docker create adds runtime markers; this tree will boot on real hardware.
rm -f "$root/.dockerenv" "$root/run/.containerenv"
# Live root only: never assemble storage from a previous installation. The
# installed OCI payload below remains unchanged. Apply before generating initrd.
mkdir -p "$root/etc/lvm" "$root/etc/udev/rules.d" "$root/etc/systemd/system"
# Deliberately replace the live-only file; compiled LVM defaults fill omitted settings.
cat > "$root/etc/lvm/lvm.conf" <<'LVM'
global { event_activation = 0 }
activation { auto_activation_volume_list = [] }
LVM
printf 'AUTO -all\n' > "$root/etc/mdadm.conf"
# mdadm's incremental udev path must also stay off in the live root.
for rule in 64-md-raid-assembly.rules 65-md-incremental.rules; do
    ln -sf /dev/null "$root/etc/udev/rules.d/$rule"
done
for unit in lvm2-monitor.service lvm2-pvscan@.service mdmonitor.service systemd-gpt-auto-generator systemd-fstab-generator; do
    case "$unit" in
        *generator) mkdir -p "$root/etc/systemd/system-generators"; ln -sf /dev/null "$root/etc/systemd/system-generators/$unit" ;;
        *) ln -sf /dev/null "$root/etc/systemd/system/$unit" ;;
    esac
done
# Docker export does not retain SELinux xattrs. Label the live tree with its own
# policy before compression, so the live system can boot with SELinux enabled.
# The base's OSTree cache shares hardlinks with /usr. Do not relabel those
# inodes as repository objects and override the executable paths' labels.
chroot "$root" setfiles -F -e /sysroot /etc/selinux/targeted/contexts/files/file_contexts /

# Require exactly one kernel; never build against the container or host kernel.
set -- "$root"/usr/lib/modules/*
[ "$#" -eq 1 ] || { echo 'Expected exactly one kernel'; exit 1; }
[ -f "$1/vmlinuz" ] || { echo 'Missing image kernel'; exit 1; }
kernel=${1##*/}
cp "$1/vmlinuz" "$esp/images/vmlinuz"

mount --rbind /dev "$root/dev"
mount --make-rslave "$root/dev"
mount -t proc proc "$root/proc"
mount --rbind /sys "$root/sys"
mount --make-rslave "$root/sys"
chroot "$root" dracut --force --no-hostonly --no-hostonly-cmdline \
    --add 'dmsquash-live qemu' --omit 'ostree bootc plymouth lvm mdraid resume' --add-drivers vmd \
    /tmp/veg-live-initramfs.img "$kernel"
cp "$root/tmp/veg-live-initramfs.img" "$esp/images/initrd.img"
rm "$root/tmp/veg-live-initramfs.img"
umount -R "$root/sys"
umount "$root/proc"
umount -R "$root/dev"

# The live system boots the ESP's initrd; bootc --source-imgref imports the
# installed boot payload from OCI. Drop only this generated, non-RPM-owned
# duplicate from the live root, retaining it in the unchanged OCI image.
if chroot "$root" rpm -qf "/usr/lib/modules/$kernel/initramfs.img"; then
    echo 'Refusing to omit an RPM-owned initramfs from the live root'; exit 1
else
    [ "$?" -eq 1 ] || exit 1
fi
printf 'ISO omitted generated live initramfs bytes=%s\n' "$(stat -c %s "$root/usr/lib/modules/$kernel/initramfs.img")"
rm "$root/usr/lib/modules/$kernel/initramfs.img"
# The live installer never imports the workspace template (its unit is skipped on
# veg.install); the installed system gets it from the OCI payload below.
template="$root/usr/share/vegetableos/workspace-template"
[ -d "$template" ] || { echo 'Expected the image to ship the workspace template'; exit 1; }
printf 'ISO omitted live workspace template bytes=%s\n' "$(du -sb "$template" | cut -f1)"
rm -r "$template"

# A squashfs containing /usr uses dracut's automatic tmpfs OverlayFS live root.
# No ext4-in-squashfs image and no loop device are needed while building.
started=$(date +%s)
mksquashfs "$root" "$iso/LiveOS/squashfs.img" -noappend -comp xz -b 1M -Xbcj x86 -processors 4
printf 'ISO squashfs xz -b 1M -Xbcj x86 bytes=%s seconds=%s\n' \
    "$(stat -c %s "$iso/LiveOS/squashfs.img")" "$(( $(date +%s) - started ))"
# Docker save includes an OCI layout. Read that manifest rather than rebuilding
# it via docker-archive, which drops the composefs bootc version annotation.
# OCI *directory* layout: the installer reads blobs in place from the ISO (no RAM-backed untar).
started=$(date +%s)
skopeo copy --dest-compress --dest-compress-format zstd --dest-compress-level 19 \
    oci-archive:/output/source-image.tar "oci:$iso/veg/image:veg"
# Fail if packaging loses the version composefs bootc status reads.
version=$(skopeo inspect --format '{{ index .Labels "org.opencontainers.image.version" }}' "oci:$iso/veg/image:veg")
skopeo inspect --raw "oci:$iso/veg/image:veg" | chroot "$root" jq -e --arg version "$version" \
    '.annotations["org.opencontainers.image.version"] == $version and $version != ""'
printf 'ISO-BOOTC-VERSION-PASS: %s\n' "$version"
printf 'ISO OCI zstd level19 bytes=%s seconds=%s\n' \
    "$(du -sb "$iso/veg/image" | cut -f1)" "$(( $(date +%s) - started ))"

cat > "$esp/loader/loader.conf" <<'LOADER'
default veg-install.conf
timeout 10
LOADER
cat > "$esp/loader/entries/veg-install.conf" <<'ENTRY'
title Install VegetableOS (blank disk; e + veg.disk=SERIAL)
linux /images/vmlinuz
initrd /images/initrd.img
options root=live:CDLABEL=VEGOS-LIVE rd.live.image rd.lvm=0 rd.md=0 rd.dm=0 rd.luks=0 rd.auto=0 noresume systemd.gpt_auto=0 veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200
ENTRY
# systemd-boot can only read the ESP: include the kernel and live initramfs there.
cp "$root/usr/lib/systemd/boot/efi/systemd-bootx64.efi" "$esp/EFI/BOOT/BOOTX64.EFI"
# Read-only, fixed-content ESP: 5% plus 8 MiB covers FAT metadata and slack.
# The previous 25% + 32 MiB left 65 MB unused. mcopy fails if payloads do not fit.
bytes=$(find "$esp" -type f -printf '%s\n' | awk '{n += $1} END {printf "%.0f", n}')
mib=$(( (bytes + 1048575) / 1048576 ))
esp_mib=$((mib + mib / 20 + 8))
[ "$esp_mib" -ge 64 ] || esp_mib=64
truncate -s "${esp_mib}M" /work/efiboot.img
mformat -F -i /work/efiboot.img ::
mcopy -s -i /work/efiboot.img "$esp/EFI" "$esp/loader" "$esp/images" ::/
printf 'ISO ESP bytes=%s payload bytes=%s\n' "$(stat -c %s /work/efiboot.img)" "$bytes"
# Generic media carry no machine settings or secrets. This third partition is
# deliberately outside the ISO file tree; personalise only its GPT byte range.
truncate -s 16M /work/vegconfig.img
mformat -i /work/vegconfig.img -v VEGCONFIG -N 0x56454731 ::
printf '%s\n' 'VegetableOS config partition (VEGCONFIG).' \
    'Put a validated version 1 vegos.toml here using veg iso personalize.' \
    'Treat personalised media as a key until installed. See docs/personalised-install.md.' \
    > /work/README.txt
mcopy -i /work/vegconfig.img /work/README.txt ::/README.txt
# Hybrid image: the EFI system partition is appended as a real GPT partition so UEFI
# firmware boots the ISO from a USB stick (El Torito alone only works as optical media).
# Include the appended ESP in the outer volume size: OVMF uses that boundary
# for El Torito EFI images larger than the catalog's 16-bit sector count.
# ISO level 3 permits single OCI blobs of 4 GiB or more (the workspace template layer).
# `veg` refuses installers that do not know its settings: raise the number with a new setting
# (INSTALLER in crates/veg-cli/src/iso.rs).
xorriso -as mkisofs -iso-level 3 -R -J -V VEGOS-LIVE -A 'VEGETABLEOS INSTALLER 3' -partition_offset 16 \
    -append_partition 2 0xef /work/efiboot.img \
    -append_partition 3 0x0c /work/vegconfig.img -appended_part_as_gpt \
    -e --interval:appended_partition_2:all:: -no-emul-boot \
    -o /output/vegetableos-live.iso "$iso"
