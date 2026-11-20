#!/bin/sh
# The image ships exactly one workspace template: the version veg-node creates
# workspaces from, with both artifacts matching artifacts.json.
set -eu
dir=/usr/share/vegetableos/workspace-template
fail() {
    echo "workspace template: $1 (build with --build-context workspace-template=DIR)" >&2
    exit 1
}
[ -f "$dir/artifacts.json" ] || fail "missing $dir/artifacts.json"
# Same ceilings as veg_common::template_store::parse, which boot applies.
[ "$(stat -c %s "$dir/artifacts.json")" -le 16384 ] || fail "artifacts.json is over 16 KiB"
[ "$(find "$dir" -mindepth 1 | wc -l)" -eq 3 ] || fail "expected artifacts.json plus one template version"
version=$(jq -er '.template_version | select(test("^[0-9]+[.][0-9]+[.][0-9]+$"))' "$dir/artifacts.json") ||
    fail "invalid template_version"
alias="ubuntu-26.04-$version"
grep -aqF "$alias" /usr/bin/veg-node || fail "$alias is not the template this veg-node uses"
[ "$(jq -r '.artifacts | length' "$dir/artifacts.json")" -eq 2 ] || fail "expected two artifacts"
for suffix in metadata.tar.xz qcow2; do
    file="$alias.$suffix"
    [ -f "$dir/$file" ] && [ ! -L "$dir/$file" ] || fail "missing $file"
    size=$(jq -er --arg f "$file" '.artifacts[] | select(.file == $f) | .size_bytes' "$dir/artifacts.json") ||
        fail "$file is not listed"
    sha=$(jq -er --arg f "$file" '.artifacts[] | select(.file == $f) | .sha256' "$dir/artifacts.json")
    [ "$size" -gt 0 ] || fail "$file is empty"
    [ "$(stat -c %s "$dir/$file")" = "$size" ] || fail "$file size mismatch"
    [ "$(sha256sum "$dir/$file" | cut -d' ' -f1)" = "$sha" ] || fail "$file sha256 mismatch"
done
[ "$(stat -c %s "$dir/$alias.metadata.tar.xz")" -le 1048576 ] || fail "metadata archive is over 1 MiB"
[ "$(stat -c %s "$dir/$alias.qcow2")" -le 8589934592 ] || fail "disk is over 8 GiB"
[ "$(head -c 4 "$dir/$alias.qcow2" | od -An -tx1 | tr -d ' \n')" = 514649fb ] || fail "disk is not QCOW2"
# Incus takes the image identity from metadata.yaml; veg-node checks os, variant and version.
meta=$(tar -xJOf "$dir/$alias.metadata.tar.xz" metadata.yaml) || fail "unreadable metadata archive"
for line in 'os: Ubuntu' 'variant: vegetableos-toolkit' "version: \"$version\""; do
    printf '%s\n' "$meta" | grep -qxF "  $line" || fail "metadata.yaml lacks '$line'"
done
[ "$(stat -c %a "$dir")" = 755 ] || fail "directory must be world-readable for veg-hub"
echo "workspace template: $alias"
