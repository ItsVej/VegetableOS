#!/bin/bash
# This device is the dedicated Incus custom BLOCK disk named "workspace".
# Never discover/format an arbitrary disk or format a nonblank filesystem.
set -euo pipefail
device=/dev/disk/by-id/virtio-incus_workspace
[[ -b $device ]] || { echo "Required workspace disk missing: $device" >&2; exit 1; }
if filesystem=$(blkid -p -s TYPE -o value "$device"); then
    [[ $filesystem == btrfs ]] || { echo 'Workspace disk is not btrfs; refusing'; exit 1; }
else
    [[ $? == 2 ]]
    [[ $(wipefs --no-act --json "$device" | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["signatures"]))') == 0 ]]
    mkfs.btrfs --label veg-workspace "$device"
fi
mkdir -p /workspace
mount -t btrfs -o compress=zstd:1,noatime,user_subvol_rm_allowed "$device" /workspace
chown ubuntu:ubuntu /workspace
chmod 0755 /workspace

# Project paths below /workspace inherit the generated, credential-free guidance.
for name in AGENTS.md CLAUDE.md; do
    if [[ ! -e /workspace/$name && ! -L /workspace/$name ]]; then
        if [[ $name == AGENTS.md ]]; then
            ln -s /usr/share/vegetableos/AGENTS.md /workspace/AGENTS.md
        else
            ln -s AGENTS.md /workspace/CLAUDE.md
        fi
    fi
done
