#!/bin/bash
# Invoked from the repository root by cargo xtask image. No host Podman storage,
# mounts or privileged tools: rechunking runs inside Docker.
set -euo pipefail
image=$1
output=$2
# The host FROM is the single source of truth for the chunkah tool image.
builder=$(sed -nE 's/^FROM (quay[.]io\/fedora\/fedora-bootc:44@sha256:[0-9a-f]{64}) AS host$/\1/p' image/Containerfile)
[[ "$builder" =~ ^quay.io/fedora/fedora-bootc:44@sha256:[0-9a-f]{64}$ ]] || {
    echo 'Expected exactly one digest-pinned Fedora host FROM in image/Containerfile' >&2; exit 1;
}
config=$(docker image inspect --format '{{json .Config}}' "$image")
# Composefs bootc status reads the manifest annotation, while other consumers
# read the config label. Derive both from the committed Containerfile label.
version=$(jq -er '.Labels["org.opencontainers.image.version"] | select(length > 0)' <<< "$config")
mkdir -p target/image
archive=$(mktemp target/image/rechunk.XXXXXX.tar)
trap 'rm -f "$archive"' EXIT
# Same chunkah path as Fedora's bootc-base-imagectl rechunk --chunkah, with
# explicit Docker tagging after load. Preserve the image configuration;
# discard only the two obsolete embedded-OSTree labels.
docker run --rm --network=none --mount "type=image,source=$image,target=/chunkah" \
    --env "CHUNKAH_CONFIG_STR=$config" \
    "$builder" chunkah build --rootfs=/chunkah --prune=/sysroot/ \
        --label ostree.commit- --label ostree.final-diffid- \
        --annotation "org.opencontainers.image.version=$version" \
        --threads 4 --compressed > "$archive"
# Untagged OCI avoids Docker's inconsistent normalization of short OCI tag
# annotations. Tag the single loaded manifest through Docker's own parser.
loaded=$(docker load --input "$archive")
printf '%s\n' "$loaded"
id=$(printf '%s\n' "$loaded" | sed -n 's/^Loaded image ID: //p')
[[ "$id" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo 'Expected one loaded image ID' >&2; exit 1; }
docker tag "$id" "$output"
