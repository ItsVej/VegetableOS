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
# Docker 29.9 fixes missing layer blobs during pull, save, and push on the containerd store.
server_version=$(docker version --format '{{.Server.Version}}')
if dpkg --compare-versions "$server_version" lt 29.9.0; then
    # The runner image removes the Docker repository after installing its bundled version.
    sudo install -m 0755 -d /etc/apt/keyrings
    sudo curl -fsSL https://download.docker.com/linux/ubuntu/gpg -o /etc/apt/keyrings/docker.asc
    sudo chmod a+r /etc/apt/keyrings/docker.asc
    sudo tee /etc/apt/sources.list.d/docker.sources >/dev/null <<EOF
Types: deb
URIs: https://download.docker.com/linux/ubuntu
Suites: resolute
Components: stable
Architectures: $(dpkg --print-architecture)
Signed-By: /etc/apt/keyrings/docker.asc
EOF
    docker_package=5:29.9.3-1~ubuntu.26.04~resolute
    sudo apt-get update
    sudo apt-get install -y --only-upgrade "docker-ce=$docker_package" "docker-ce-cli=$docker_package"
    sudo systemctl restart docker
fi
dpkg --compare-versions "$(docker version --format '{{.Server.Version}}')" ge 29.9.0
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
