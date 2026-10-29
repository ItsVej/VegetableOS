# All QEMU, firmware, mount and image tools are confined to this container.
FROM fedora:44@sha256:43b29f65a41eb9c35e1cd5323e3bdf3b655c2357a9f4f1ff2f9c2798e5045d80
RUN dnf install -y --setopt=install_weak_deps=False --setopt=tsflags=nodocs \
    qemu-system-x86-core qemu-img edk2-ovmf xorriso util-linux python3 \
    e2fsprogs skopeo mtools openssh-clients tar libcap zstd \
    && dnf clean all
