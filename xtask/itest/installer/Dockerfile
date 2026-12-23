# All QEMU, firmware, mount and image tools are confined to this container.
FROM fedora:45@sha256:a7d72ba2745b100a3351087472e5ee7b2450af7cf331e7673007e3817612839c
RUN dnf install -y --setopt=install_weak_deps=False --setopt=tsflags=nodocs \
    qemu-system-x86-core qemu-img edk2-ovmf xorriso util-linux python3 \
    e2fsprogs skopeo mtools openssh-clients tar libcap zstd \
    && dnf clean all
