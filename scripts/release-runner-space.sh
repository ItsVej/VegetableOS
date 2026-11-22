#!/usr/bin/env bash
set -euo pipefail

[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]] ||
    { echo 'This script runs only on disposable GitHub-hosted runners.' >&2; exit 1; }
required_gib=${1:-30}
[[ $required_gib == 30 || $required_gib == 36 ]] || { echo "Invalid runner disk floor: $required_gib" >&2; exit 1; }

# Release jobs need Docker and Rust. Reclaim bundled SDKs they never use.
sudo rm -rf -- /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup \
    /usr/local/share/boost /opt/hostedtoolcache /opt/mssql /usr/local/share/powershell
df -h .
available=$(df --output=avail -B1 . | tail -1)
(( available >= required_gib * 1024 ** 3 )) ||
    { echo "Release build needs at least $required_gib GiB free. Available bytes: $available." >&2; exit 1; }
# The image builder uses Docker image mounts via the containerd image store.
if [[ $(docker info --format '{{json .DriverStatus}}') != *io.containerd.snapshotter.v1* ]]; then
    config=$(mktemp)
    if sudo test -f /etc/docker/daemon.json; then
        sudo cat /etc/docker/daemon.json
    else
        printf '{}\n'
    fi | jq '.features["containerd-snapshotter"] = true' > "$config"
    sudo install -m 0644 "$config" /etc/docker/daemon.json
    rm -- "$config"
    sudo systemctl restart docker
fi
docker info --format '{{json .DriverStatus}}' | grep -q 'io.containerd.snapshotter.v1'
