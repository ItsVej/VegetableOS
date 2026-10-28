#!/usr/bin/env python3
"""Offline byte-range, determinism, private-mode and Ctrl-C proofs on a real ISO.
Usage: python3 scripts/verify-personal-iso.py VEG GENERIC_ISO CONFIG OUTPUT_DIR
"""
import hashlib
import os
from pathlib import Path
import signal
import struct
import subprocess
import sys
import time

veg, generic, config, out = [Path(s).resolve() for s in sys.argv[1:]]
out.mkdir(parents=True, exist_ok=True)
with generic.open("rb") as f:
    f.seek(512 + 72)
    table_lba = struct.unpack("<Q", f.read(8))[0]
    f.seek(table_lba * 512 + 2 * 128 + 32)
    first, last = struct.unpack("<QQ", f.read(16))
start, end = first * 512, (last + 1) * 512
assert end - start == 16 * 1024 * 1024


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def command(output):
    return [str(veg), "iso", "personalize", "--iso", str(generic), "--config", str(config), "--out", str(output)]


first_iso, second_iso = out / "first.iso", out / "second.iso"
for path in (first_iso, second_iso):
    subprocess.run(command(path), check=True)
    assert path.stat().st_mode & 0o777 == 0o600
assert first_iso.stat().st_size == generic.stat().st_size
hash_one, hash_two = digest(first_iso), digest(second_iso)
assert hash_one == hash_two
with (out / "cmp-l.txt").open("wb") as output:
    result = subprocess.run(["cmp", "-l", str(generic), str(first_iso)], stdout=output)
# On large ISO inputs this bench's cmp -l returned 0 while reporting
# differences. Verify the ranges independently instead of trusting status.
assert result.returncode in (0, 1), f"cmp failed: {result.returncode}"
positions = [int(line.split()[0]) - 1 for line in (out / "cmp-l.txt").read_text().splitlines()]
assert positions and all(start <= p < end for p in positions)
with generic.open("rb") as source, first_iso.open("rb") as personal:
    for begin, finish in [(0, start), (end, generic.stat().st_size)]:
        source.seek(begin)
        personal.seek(begin)
        remaining = finish - begin
        while remaining:
            size = min(1024 * 1024, remaining)
            assert source.read(size) == personal.read(size), "changed outside VEGCONFIG"
            remaining -= size
print(f"CMP-OBSERVED status={result.returncode} listed-differences={len(positions)}; independent prefix/suffix comparison PASS")
print(f"BYTE-RANGE-PASS partition=[{start},{end}) differences={len(positions)} min={min(positions)} max={max(positions)} ISO-size={generic.stat().st_size}")
print(f"DETERMINISM-PASS SHA256(first)=SHA256(second)={hash_one}")
second_iso.unlink()
# Cancellation after staging begins must leave no destination or temporary file.
cancel_dir = out / "cancel"
cancel_dir.mkdir()
cancel_path = cancel_dir / "cancel.iso"
with (out / "cancel.log").open("wb") as log:
    proc = subprocess.Popen(command(cancel_path), stdout=log, stderr=subprocess.STDOUT)
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline and proc.poll() is None and not list(cancel_dir.iterdir()):
        time.sleep(0.001)
    assert proc.poll() is None, "copy finished before cancellation could be tested"
    proc.send_signal(signal.SIGINT)
    assert proc.wait(timeout=30) != 0
assert not list(cancel_dir.iterdir()), "cancel left partial output"
cancel_dir.rmdir()
print("CTRL-C-CLEANUP-PASS no output or staging files")
result = subprocess.run([str(veg), "iso", "personalize"], input=b"", capture_output=True)
assert result.returncode != 0 and b"--config" in result.stderr and b"terminal" in result.stderr
print("NO-TTY-PASS actionable --config guidance")
subprocess.run([str(veg), "iso", "inspect", str(generic)], check=True)
subprocess.run([str(veg), "iso", "inspect", str(first_iso)], check=True)
