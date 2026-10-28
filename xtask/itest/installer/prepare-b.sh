#!/bin/bash
set -euo pipefail
cd /work
truncate -s 8G image-b.ext4
mkfs.ext4 -q -F image-b.ext4
mkdir -p /mnt/image-b
mount -o loop image-b.ext4 /mnt/image-b
trap 'umount /mnt/image-b' EXIT
skopeo copy oci-archive:/work/image-b.tar oci:/mnt/image-b/image:B
skopeo inspect oci:/mnt/image-b/image:B > /work/image-b-inspect.json
cp /mnt/image-b/image/index.json /work/image-b-index.json

sync
