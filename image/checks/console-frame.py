"""Exercise the actual isolated helper and its stdin/stdout contract in the OS image."""

import io
import subprocess

from PIL import Image

budget = 640 * 1024


def convert(data):
    return subprocess.run(
        ["/usr/bin/timeout", "--kill-after=1s", "4s", "/usr/bin/python3", "-I",
         "/usr/libexec/vegetableos-console-frame", str(budget)],
        input=data, capture_output=True, env={}, check=False,
    )


# A busy 4K desktop needs both palette reduction and downsampling.
source = io.BytesIO()
Image.effect_noise((3840, 2160), 95).convert("RGB").save(source, "PNG", compress_level=1)
assert source.tell() > budget
result = convert(source.getvalue())
assert result.returncode == 0 and not result.stderr
assert 0 < len(result.stdout) <= budget
with Image.open(io.BytesIO(result.stdout), formats=["PNG"]) as frame:
    frame.load()
    assert 640 <= frame.width <= 1920
    assert abs(frame.width * 9 - frame.height * 16) <= 16

invalid = io.BytesIO()
Image.new("RGB", (4097, 1)).save(invalid, "PNG")
for data in [invalid.getvalue(), source.getvalue()[:100], b"not a PNG"]:
    result = convert(data)
    assert result.returncode == 1 and not result.stdout and not result.stderr
