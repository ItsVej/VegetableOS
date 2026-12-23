#!/bin/bash
set -euo pipefail
[[ ${1:-} == /work && -f /work/.installer-output ]] || exit 1
# Hand back only regular output files; find never follows symlinks.
trap 'find /work -xdev -type f -exec chown "$OWNER" {} +' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
# A loop device the kernel added after this container started has no node in its /dev.
read -r free _ < <(losetup --find)
[[ -b $free ]] || mknod "$free" b 7 "${free#/dev/loop}"
python3 /suite/device-loop.py /work/veg-cli /work/s12-config.toml /iso/installer.iso | tee /work/device-loop.log
set +e
bash /suite/suite.sh /work 2>&1 | tee /work/suite.log
rc=$?
exit "$rc"
