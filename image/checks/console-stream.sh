#!/bin/bash
# Run in the image at build time: the console helper's contract against the image's own
# spice-glib, PyGObject, Pillow and QEMU SPICE server.
set -euo pipefail
fail() { echo "console stream check: $*" >&2; exit 1; }
helper=/usr/libexec/vegetableos-console-stream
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

expect() {
    local want=$1; shift
    local got=0
    "$helper" "$@" </dev/null >"$work/out" 2>"$work/err" || got=$?
    [ "$got" = "$want" ] || fail "exit $got, expected $want for $*"
}
for bad in '' 'ubuntu' 'ubuntu demo' 'ubuntu ws-' 'ubuntu ws-Demo' 'ubuntu ws-a/b' 'ubuntu ../ws-x' \
    'windows ws-demo' 'windows -demo' 'windows demo-' "windows $(printf 'a%.0s' {1..41})" \
    'linux ws-demo' 'ubuntu ws-demo extra'; do
    # shellcheck disable=SC2086 # The words are the arguments.
    expect 64 $bad
done
expect 69 ubuntu ws-absent
expect 69 windows absent

# The image's QEMU, shaped like an Incus VM console. The firmware draws its own screen.
mkdir -p /run/incus
mkdir -m 0700 "$dir"
made_dir=1
qemu-system-x86_64 -machine q35 -accel tcg -m 64 -nodefaults -no-user-config \
    -display none -device virtio-vga -device virtio-keyboard-pci -device virtio-tablet-pci \
    -spice "unix=on,addr=$dir/qemu.spice,disable-ticketing=on" \
    -daemonize -pidfile "$work/qemu.pid" || fail 'QEMU SPICE fixture did not start'
for _ in $(seq 50); do [ -S "$dir/qemu.spice" ] && break; sleep 0.1; done

python3 -I - "$helper" "$name" <<'PY' || fail 'screen, input or shutdown contract'
import io, json, runpy, struct, subprocess, sys
from PIL import Image, ImageChops

helper, name = sys.argv[1:]


def start():
    return subprocess.Popen([helper, "ubuntu", name], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, env={})


def message(process):
    length, kind = struct.unpack(">IB", process.stdout.read(5))
    return kind, process.stdout.read(length - 1)


def send(process, *events):
    process.stdin.write(b"".join(json.dumps(event).encode() + b"\n" for event in events))
    process.stdin.flush()


# Two sessions in a row: the first must not look like another client to the second.
for _ in range(2):
    process = start()
    kinds = {}
    while not {1, 2} <= set(kinds):
        kind, payload = message(process)
        kinds.setdefault(kind, payload)
    assert set(json.loads(kinds[1])) == {"absolute", "clipboard"}
    number, width, height = struct.unpack(">IHH", kinds[2][:8])
    x, y, length = struct.unpack(">HHI", kinds[2][8:16])
    picture = Image.open(io.BytesIO(kinds[2][16:16 + length]), formats=["WEBP"])
    picture.load()
    assert number == 1 and (x, y) == (0, 0)
    assert picture.size == (min(width, 1024), min(height, 256))
    send(process, {"t": "ack", "frame": 1}, {"t": "key", "code": 30, "down": True},
         {"t": "move", "dx": 4, "dy": 4, "buttons": 1}, {"t": "wheel", "up": True},
         {"t": "clip", "text": "no agent, so it goes nowhere"})
    process.stdin.close()
    assert process.wait(5) == 0
    assert not process.stderr.read()

# What cannot be read ends the session without repeating it.
process = start()
send(process, {"t": "key", "secret": 1})
process.stdin.write(b"private\n")
process.stdin.flush()
assert process.wait(8) in (65, 70)
assert b"private" not in process.stderr.read()

# Whatever changes, the browser ends up with the guest's exact screen once it is quiet.
module = runpy.run_path(helper)
rectangles, Screen, Pace, TILE = (module[key] for key in ("rectangles", "Screen", "Pace", "TILE"))
tiles = {(0, 0), (1, 0), (0, 1), (1, 1), (3, 1), (3, 2), (0, 4)}
covered = [(x, y) for left, top, right, bottom in rectangles(tiles)
           for x in range(left, right) for y in range(top, bottom)]
assert sorted(covered) == sorted(tiles)
wide = rectangles({(x, y) for x in range(40) for y in range(23)})
assert len(wide) == 18 and all(right - left <= 16 and bottom - top <= 4 for left, top, right, bottom in wide)

size = (700, 500)
screen = Screen(Image, ImageChops, Pace())
screen.shown = Image.new("RGB", size, (1, 254, 3))
seen = Image.new("RGB", size)
every = {(x, y) for x in range(-(-size[0] // TILE)) for y in range(-(-size[1] // TILE))}


def paint(areas):
    for area in areas:
        x, y, length = struct.unpack(">HHI", area[:8])
        assert len(area) == 8 + length
        seen.paste(Image.open(io.BytesIO(area[8:]), formats=["WEBP"]).convert("RGB"), (x, y))


guest = Image.radial_gradient("L").resize(size).convert("RGB")
paint(screen.update(guest, 0, every))
assert screen.rough
assert screen.update(guest, 0, every) == []  # Redrawn but the same: nothing to send.
changed = guest.copy()
changed.paste((250, 250, 250), (130, 200, 150, 210))
top = 192
areas = screen.update(changed.crop((0, top, size[0], 256)), top, {(x, 3) for x in range(11)})
assert len(areas) == 1  # Only the tile that differs.
paint(areas)
while screen.rough:
    paint(screen.sharpen())
worst = max(high for _, high in ImageChops.difference(seen, changed).getextrema())
assert worst <= 24, worst

# A slow connection gets rougher frames, and never a queue of them.
pace, now = Pace(), 0.0
for number in range(1, 9):
    assert pace.ready()
    pace.sent(number, 60_000, now)
    assert not pace.ready(), (number, pace.rate)
    now += 60_000 / 100_000 + 0.08
    pace.acked(number, now)
    pace.encoded(60_000)
assert 50_000 < pace.rate < 200_000 and pace.quality == 25, (pace.rate, pace.quality)
pace.acked(99, now)  # Never sent.
PY

python3 -I - "$dir/qemu.spice" <<'PY' &
import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
time.sleep(2)
PY
holder=$!
sleep 0.5
expect 75 ubuntu "$name"
wait "$holder"
echo CONSOLE-STREAM-OK
