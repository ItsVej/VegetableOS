#!/usr/bin/env bash
set -euo pipefail

expected_version=$(jq -er '.version' templates/ubuntu-26.04/template.json)
expected_template_sha=$(sha256sum templates/ubuntu-26.04/template.json | cut -d' ' -f1)
expected_downloads_sha=$(sha256sum templates/ubuntu-26.04/downloads.json | cut -d' ' -f1)
expected_tools_sha=$(sha256sum templates/ubuntu-26.04/tools.json | cut -d' ' -f1)
expected_inputs_sha=$(python3 templates/ubuntu-26.04/build.py --inputs-sha256)

if [[ -z "${TEMPLATE_IMAGE:-}" ]]; then
  echo "VEG_RELEASE_TEMPLATE_IMAGE is unset; building workspace template $expected_version"
  echo "rebuild=true" >> "$GITHUB_OUTPUT"
  exit 0
fi

[[ "$TEMPLATE_IMAGE" =~ ^ghcr\.io/itsvej/vegetableos@sha256:[a-f0-9]{64}$ ]] || {
  echo 'Set VEG_RELEASE_TEMPLATE_IMAGE to empty or a verified release image digest' >&2
  exit 1
}

container=''
cleanup() {
  [[ -z "$container" ]] || docker rm -f "$container" >/dev/null 2>&1 || true
  docker image rm -f "$TEMPLATE_IMAGE" >/dev/null 2>&1 || true
  docker logout ghcr.io >/dev/null 2>&1 || true
}
trap cleanup EXIT

printf '%s' "$GHCR_TOKEN" | docker login ghcr.io -u "$GHCR_USER" --password-stdin
unset GHCR_TOKEN

if ! docker pull "$TEMPLATE_IMAGE"; then
  echo "Cached template image $TEMPLATE_IMAGE could not be pulled; rebuilding"
  rm -rf target/template
  echo "rebuild=true" >> "$GITHUB_OUTPUT"
  exit 0
fi

if ! container=$(docker create --pull=never "$TEMPLATE_IMAGE"); then
  echo "Cached template image $TEMPLATE_IMAGE could not be instantiated; rebuilding"
  rm -rf target/template
  echo "rebuild=true" >> "$GITHUB_OUTPUT"
  exit 0
fi

mkdir -p target
if ! docker cp "$container:/usr/share/vegetableos/workspace-template" target/template; then
  echo "Cached template image lacks /usr/share/vegetableos/workspace-template; rebuilding"
  rm -rf target/template
  echo "rebuild=true" >> "$GITHUB_OUTPUT"
  exit 0
fi

cached_version=$(jq -r '.template_version // ""' target/template/artifacts.json 2>/dev/null || true)
cached_template_sha=$(jq -r '.template_sha256 // ""' target/template/artifacts.json 2>/dev/null || true)
cached_downloads_sha=$(jq -r '.downloads_sha256 // ""' target/template/artifacts.json 2>/dev/null || true)
cached_tools_sha=$(jq -r '.tools_sha256 // ""' target/template/artifacts.json 2>/dev/null || true)
cached_inputs_sha=$(jq -r '.inputs_sha256 // ""' target/template/artifacts.json 2>/dev/null || true)

if [[ "$cached_version" == "$expected_version" \
  && "$cached_template_sha" == "$expected_template_sha" \
  && "$cached_downloads_sha" == "$expected_downloads_sha" \
  && "$cached_tools_sha" == "$expected_tools_sha" \
  && "$cached_inputs_sha" == "$expected_inputs_sha" ]]; then
  jq '{template_version, template_sha256, downloads_sha256, tools_sha256, inputs_sha256, artifacts: [.artifacts[] | {file, sha256, size_bytes}]}' target/template/artifacts.json
  echo "rebuild=false" >> "$GITHUB_OUTPUT"
else
  echo "Cached template (${cached_version:-missing}) does not match checkout ($expected_version / hashes); rebuilding"
  rm -rf target/template
  echo "rebuild=true" >> "$GITHUB_OUTPUT"
fi
