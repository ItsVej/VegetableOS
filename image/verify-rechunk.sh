#!/bin/bash
# Compare image mounts, never container roots (Docker injects init/runtime files).
set -euo pipefail
before=$1
after=$2
docker run --rm --pull=never --network=none \
    --mount "type=image,source=$before,target=/before" \
    --mount "type=image,source=$after,target=/after" \
    "$before" bash -euo pipefail -c '
      export LC_ALL=C
      for root in /before /after; do
        test -L "$root/etc/resolv.conf" || {
          echo "Expected resolver symlink: $root/etc/resolv.conf" >&2; exit 1;
        }
        for path in etc/hostname dev/console .dockerenv run/.containerenv; do
          if [ -e "$root/$path" ] || [ -L "$root/$path" ]; then
            echo "Unexpected image file: $root/$path" >&2; exit 1
          fi
        done
      done
      test "$(readlink /before/etc/resolv.conf)" = "$(readlink /after/etc/resolv.conf)"
      cmp /before/etc/hosts /after/etc/hosts
      echo "RECHUNK-ETC-PASS: resolv.conf -> $(readlink /after/etc/resolv.conf); hosts identical ($(stat -c %s /after/etc/hosts) bytes)"
      echo "RECHUNK-ABSENT-PASS: /etc/hostname /dev/console /.dockerenv /run/.containerenv"
      for tree in etc usr; do
        for side in before after; do
          # Directory st_size is filesystem storage, not image payload size.
          # Like tar, record zero for directories; compare every child instead.
          (cd "/$side"; find "$tree" -printf "%p\t%y\t%m\t%l\t" \
            \( -type d -printf "0\0" -o -printf "%s\0" \) | sort -z) > "/tmp/$side.list"
        done
        if ! cmp /tmp/before.list /tmp/after.list; then
          diff -u <(tr "\0" "\n" </tmp/before.list) <(tr "\0" "\n" </tmp/after.list)
          exit 1
        fi
        echo "RECHUNK-TREE-PASS: /$tree file list, types, modes, symlink targets and sizes identical"
      done
      # /sysroot is the only documented prune, outside the compared trees.
      test -d /after/sysroot
      test -z "$(find /after/sysroot -mindepth 1 -print -quit)"
      echo "RECHUNK-SYSROOT-PASS: pruned /sysroot is empty"
    '
docker run --rm --pull=never --network=none --mount "type=bind,source=$PWD/image/checks,target=/checks,readonly" \
    "$after" bash -euo pipefail -c '
      bash /checks/overview.sh
      for check in boot units selinux caps firstboot; do
        sh "/checks/$check.sh"
        echo "RECHUNK-CHECK-PASS: $check.sh"
      done
    '
