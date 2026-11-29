#!/bin/bash
# Run in the image at build time: the console input helper's contract against the
# image's own spice-glib, PyGObject and QEMU SPICE server.
set -euo pipefail
fail() { echo "console input check: $*" >&2; exit 1; }
helper=/usr/libexec/vegetableos-console-input
name=ws-image-check-$(printf '%x' "$$")
dir=/run/incus/$name
work=$(mktemp -d)
# The SPICE fixture can initialize GStreamer. Keep its cache inside the fixture.
export GST_REGISTRY="$work/gstreamer-registry.bin"
made_root=
made_dir=
[ -e /run/incus ] || made_root=1
cleanup() {
    [ -s "$work/qemu.pid" ] && kill "$(cat "$work/qemu.pid")" 2>/dev/null || :
    rm -rf "$work"
    [ -z "$made_dir" ] || rm -rf "$dir"
    [ -z "$made_root" ] || rmdir /run/incus 2>/dev/null || :
}
trap cleanup EXIT

[ "$(stat -c %a "$helper")" = 755 ] || fail 'helper is not executable'
[ "$(head -n 1 "$helper")" = '#!/usr/bin/python3 -I' ] || fail 'helper must run isolated'
python3 -I - <<'PY' || fail 'SpiceClientGLib API missing'
import gi
gi.require_version("SpiceClientGLib", "2.0")
from gi.repository import GLib, GObject, SpiceClientGLib as S
for cls, names in [
    (S.Session, ["open_fd", "disconnect"]),
    (S.Channel, ["open_fd", "flush_async", "flush_finish", "disconnect"]),
    (S.MainChannel, ["request_mouse_mode"]),
    (S.InputsChannel, ["key_press", "key_release", "position", "motion", "button_press", "button_release"]),
]:
    missing = [n for n in names if not hasattr(cls, n)]
    assert not missing, (cls, missing)
assert S.ChannelEvent.OPENED and GLib.MainLoop and GObject.Object.connect
PY

expect() {
    local want=$1 input=$2; shift 2
    local got=0
    printf '%s\n' "$input" | "$helper" "$@" 2>"$work/err" || got=$?
    [ "$got" = "$want" ] || fail "exit $got, expected $want for $* <<< $input"
    # Input never reaches diagnostics.
    if grep -q '"keys"' "$work/err"; then fail 'request echoed to stderr'; fi
}
key='[{"keys":[30]}]'
expect 64 "$key"
expect 64 "$key" ubuntu
expect 64 "$key" ubuntu demo
expect 64 "$key" ubuntu ws-
expect 64 "$key" ubuntu ws-Demo
expect 64 "$key" ubuntu ws-a/b
expect 64 "$key" ubuntu ../ws-x
expect 64 "$key" windows ws-demo
expect 64 "$key" windows -demo
expect 64 "$key" windows demo-
expect 64 "$key" windows "$(printf 'a%.0s' {1..41})"
expect 64 "$key" linux ws-demo
expect 64 "$key" ubuntu ws-demo extra
for request in '' '[]' '{}' '[1]' '[{"keys":[]}]' '[{"keys":[0]}]' '[{"keys":[128]}]' \
    '[{"keys":[256]}]' '[{"keys":[384]}]' '[{"keys":[30,30]}]' '[{"keys":[true]}]' \
    '[{"keys":[30.0]}]' '[{"keys":[1,2,3,4,5,6,7,8,9]}]' '[{"keys":[1],"keys":[2]}]' \
    '[{"x":1,"y":2}]' '[{"x":1,"y":2,"button":0}]' '[{"x":1,"y":2,"button":6}]' \
    '[{"x":-1,"y":2,"button":1}]' '[{"x":16384,"y":2,"button":1}]' \
    '[{"x":1,"y":2,"button":1,"display":0}]' '[NaN]' "$key"$'\n'"$key"; do
    expect 65 "$request" ubuntu ws-demo
done
expect 65 "$(python3 -I -c 'import json; print(json.dumps([{"keys": [30]}] * 33))')" ubuntu ws-demo
expect 65 "[$(printf '%*s' 5000 '')]" ubuntu ws-demo
expect 69 "$key" ubuntu ws-absent
expect 69 "$key" windows absent

# The image's QEMU, shaped like an Incus VM console, paused before firmware runs.
mkdir -p /run/incus
mkdir -m 0700 "$dir"
made_dir=1
qemu-system-x86_64 -machine q35 -accel tcg -m 64 -nodefaults -no-user-config -S \
    -display none -device virtio-vga -device virtio-keyboard-pci -device virtio-tablet-pci \
    -spice "unix=on,addr=$dir/qemu.spice,disable-ticketing=on" \
    -daemonize -pidfile "$work/qemu.pid" || fail 'QEMU SPICE fixture did not start'
for _ in $(seq 50); do [ -S "$dir/qemu.spice" ] && break; sleep 0.1; done
expect 0 '[{"keys":[42,30]},{"keys":[285,328]}]' ubuntu "$name"
# No guest driver has made the tablet active, so the server refuses absolute mode.
expect 69 '[{"x":10,"y":10,"button":1}]' ubuntu "$name"
expect 0 '[{"dx":10,"dy":10,"button":0},{"dx":0,"dy":0,"button":1}]' ubuntu "$name"
# Back-to-back requests must not see the previous one as another client.
expect 0 "$key" ubuntu "$name"
python3 -I - "$dir/qemu.spice" <<'PY' &
import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
time.sleep(2)
PY
holder=$!
sleep 0.5
expect 75 "$key" ubuntu "$name"
wait "$holder"
