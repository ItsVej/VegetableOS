FROM veg:dev
# Exercise a different boot payload while keeping Fedora's exact kernel.
RUN set -eu; \
    mkdir -p /usr/share/vegetableos; echo B > /usr/share/vegetableos/drill-marker; \
    set -- /usr/lib/modules/*; test "$#" -eq 1; kver=${1##*/}; \
    DRACUT_NO_XATTR=1 dracut --no-hostonly --reproducible --add systemd-ac-power -f "$1/initramfs.img" "$kver"; \
    lsinitrd -m "$1/initramfs.img" > /tmp/b-modules; \
    grep -qx systemd-ac-power /tmp/b-modules; rm /tmp/b-modules; \
    bootc container lint --fatal-warnings
