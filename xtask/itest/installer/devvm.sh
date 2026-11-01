#!/bin/bash
# QEMU always runs inside Docker, with only the bench directory writable.
set -euo pipefail
[[ ${2:-} == /work && -f /work/.devvm-output ]] || { echo 'Refusing unsafe dev VM directory'; exit 1; }
cd /work
ovmf=/usr/share/edk2/ovmf
case "$1" in
install)
    [[ ! -e installed ]] || exit 0
    trap 'rm -f esp.img vmlinuz initrd.img; for f in base.qcow2 firmware.vars install.serial.log iso-partitions.json; do if [[ -f $f ]]; then chown "$OWNER" "$f"; fi; done' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    rm -f esp.img vmlinuz initrd.img
    # An interrupted installation is never reused as a completed base.
    rm -f base.qcow2 firmware.vars
    qemu-img create -q -f qcow2 base.qcow2 80G
    cp "$ovmf/OVMF_VARS.fd" firmware.vars
    sfdisk --json /iso/installer.iso > iso-partitions.json
    read -r start size < <(python3 /suite/validate-iso.py /iso/installer.iso)
    dd if=/iso/installer.iso of=esp.img bs=512 skip="$start" count="$size" status=none
    mcopy -o -i esp.img ::/images/vmlinuz vmlinuz
    mcopy -o -i esp.img ::/images/initrd.img initrd.img
    timeout --foreground 1200 qemu-system-x86_64 -accel kvm -machine q35 -cpu host -m 11264 -smp 4 \
        -display none -monitor none -nic none -no-reboot -serial file:install.serial.log \
        -drive if=pflash,format=raw,readonly=on,file="$ovmf/OVMF_CODE.fd" \
        -drive if=pflash,format=raw,file=firmware.vars \
        -drive file=/iso/installer.iso,media=cdrom,readonly=on \
        -kernel vmlinuz -initrd initrd.img \
        -append 'root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=0' \
        -drive if=none,id=A,format=qcow2,file=base.qcow2,discard=unmap,detect-zeroes=unmap -device virtio-blk-pci,drive=A,serial=DEVVM-BASE
    grep -q 'installation complete' install.serial.log
    touch installed
    chown "$OWNER" installed
    echo 'DEVVM-INSTALL PASS: generic ISO installed to persistent base.qcow2'
    ;;
boot)
    test -f installed
    touch boot.serial.log
    chown "$OWNER" boot.serial.log
    extra=()
    CREDS=()
    runner=()
    memory=11264
    network='user,model=virtio-net-pci,hostfwd=tcp:0.0.0.0:2222-:22'
    if [[ ${POOL_DISK:-0} == 1 ]]; then
        # Two 2 GiB workspaces plus the node fit without exhausting a 15 GiB bench.
        memory=8192
        # Operator contract reserves 8 GiB, plus a peer and the nested node.
        if [[ ${OPERATOR_SUITE:-0} == 1 ]]; then memory=12288; fi
        # Reuse the installer suite's offline boot drill: no NIC or SSH keys.
        . /suite/credentials.sh
        creds /work/pool-test.sh
        test ! -e pool.qcow2
        qemu-img create -q -f qcow2 pool.qcow2 20G
        chown "$OWNER" pool.qcow2
        touch pool.drill.log
        chown "$OWNER" pool.drill.log
        # Keep guest zeroing and real thin allocation without allocating zero-filled host blocks.
        extra=(-serial file:pool.drill.log -drive if=none,id=P,format=qcow2,file=pool.qcow2,discard=unmap,detect-zeroes=unmap -device virtio-blk-pci,drive=P,serial=POOL-TEST)
        if [[ -f template-input.raw ]]; then
            extra+=(-drive if=none,id=T,format=raw,readonly=on,file=template-input.raw -device virtio-blk-pci,drive=T,serial=TEMPLATE-INPUT)
        fi
        network=none
        runner=(timeout --foreground 1200)
    else
        # This public, dev-only key is the only SSH material passed to the VM.
        public=$(base64 -w0 id_ed25519.pub)
        CREDS=(-smbios "type=11,value=io.systemd.credential.binary:ssh.authorized_keys.root=$public")
    fi
    exec "${runner[@]}" qemu-system-x86_64 -accel kvm -machine q35 -cpu host -m "$memory" -smp 4 \
        -display none -monitor none -serial file:boot.serial.log \
        -nic "$network" \
        -drive if=pflash,format=raw,readonly=on,file="$ovmf/OVMF_CODE.fd" \
        -drive if=pflash,format=raw,file=firmware.vars \
        -drive if=none,id=A,format=qcow2,file=base.qcow2,discard=unmap,detect-zeroes=unmap -device virtio-blk-pci,drive=A,serial=DEVVM-BASE \
        "${extra[@]}" "${CREDS[@]}"
    ;;
*) exit 2 ;;
esac
