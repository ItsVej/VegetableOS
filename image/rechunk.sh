#!/bin/bash
# Invoked from the repository root by cargo xtask image. No host Podman storage,
# mounts or privileged tools: rechunking runs inside Docker.
set -euo pipefail
image=$1
output=$2
# The host FROM is the single source of truth for the chunkah tool image.
builder=$(sed -nE 's/^FROM (quay[.]io\/fedora\/fedora-bootc:45@sha256:[0-9a-f]{64}) AS host$/\1/p' image/Containerfile)
[[ "$builder" =~ ^quay.io/fedora/fedora-bootc:45@sha256:[0-9a-f]{64}$ ]] || {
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
runner="$builder"
if ! docker image inspect "$builder" >/dev/null 2>&1; then
    runner="$image"
fi
docker run --rm --network=none --mount "type=image,source=$image,target=/chunkah" \
    --env "CHUNKAH_CONFIG_STR=$config" \
    "$runner" chunkah build --rootfs=/chunkah --prune=/sysroot/ \
        --label ostree.commit- --label ostree.final-diffid- \
        --annotation "org.opencontainers.image.version=$version" \
        --threads 4 --compressed --tag "$output" > "$archive"
loaded=$(docker load --input "$archive")
printf '%s\n' "$loaded"
loaded_id=""
if id=$(printf '%s\n' "$loaded" | sed -n 's/^Loaded image ID: //p') && [[ "$id" =~ ^sha256:[0-9a-f]{64}$ ]]; then
    loaded_id="$id"
elif tag=$(printf '%s\n' "$loaded" | sed -n 's/^Loaded image: //p') && [ -n "$tag" ]; then
    loaded_id=$(docker images -q "$tag" 2>/dev/null | head -n 1 || true)
fi
if [ -n "$loaded_id" ]; then
    docker tag "$loaded_id" "$output" 2>/dev/null || true
    if [[ "$output" != */* ]]; then
        docker tag "$loaded_id" "docker.io/library/$output" 2>/dev/null || true
    fi
elif [[ "$output" != */* ]]; then
    docker tag "$output" "docker.io/library/$output" 2>/dev/null || true
fi
