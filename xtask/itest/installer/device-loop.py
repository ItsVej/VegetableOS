"""Real block-device writer and primary-only scrub; Docker privileged only."""
import fcntl
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

binary, config, generic = sys.argv[1:]
with tempfile.TemporaryDirectory(dir='/work', prefix='device-loop-') as directory:
    image = Path(directory) / 'disk.img'
    size = Path(generic).stat().st_size
    with image.open('wb') as file:
        file.truncate(size + 16 * 1024 * 1024)
    loop = subprocess.check_output(['losetup', '--find', '--show', str(image)], text=True).strip()
    try:
        subprocess.run([binary, 'iso', 'personalize', '--iso', generic, '--config', config,
                        '--device', loop, '--erase', 'ERASE'], check=True)
        with image.open('r+b') as file:
            file.seek(512)
            header = file.read(512)
            backup = struct.unpack_from('<Q', header, 32)[0]
            file.seek(struct.unpack_from('<Q', header, 72)[0] * 512 + 256)
            entry = file.read(128)
            start, end = struct.unpack_from('<QQ', entry, 32)
        with open(loop, 'rb') as file:
            file.seek(start * 512)
            original = file.read((end - start + 1) * 512)
        # Interrupt a real write, including an already-sensitive config extent.
        stat = Path('/sys/class/block') / Path(loop).name / 'stat'
        before = int(stat.read_text().split()[6])
        writer = subprocess.Popen([binary, 'iso', 'personalize', '--iso', generic,
                                   '--config', config, '--device', loop, '--erase', 'ERASE'],
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        deadline = time.monotonic() + 90
        while int(stat.read_text().split()[6]) == before:
            assert writer.poll() is None, 'writer finished before interrupt'
            if time.monotonic() > deadline:
                writer.terminate()
                raise RuntimeError('write never started')
            time.sleep(.001)
        writer.send_signal(signal.SIGINT)
        _, error = writer.communicate(timeout=30)
        assert writer.returncode != 0 and b'VEGCONFIG was zeroed and verified' in error
        data = subprocess.check_output(['dd', f'if={loop}', 'iflag=direct', 'bs=512',
                                        f'skip={start}', f'count={end-start+1}', 'status=none'])
        assert len(data) == len(original) and not any(data)
        print('S12-DEVICE-INTERRUPT-PROOF: actual SIGINT after write; known VEGCONFIG extent zeroed; O_DIRECT verified')
        with open(loop, 'r+b') as file:
            file.seek(start * 512)
            file.write(original)
            # Simulate an interrupted final chunk: backup GPT never reached disk.
            file.seek((backup - 32) * 512)
            file.write(bytes(33 * 512))
            file.flush()
            os.fsync(file.fileno())
        pid, fd = pty.fork()
        if pid == 0:
            os.environ['NO_COLOR'] = '1'
            os.execv(binary, [binary, 'iso', 'scrub', loop])
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 40, 80, 0, 0))
        raw = bytearray()
        answered = False
        deadline = time.monotonic() + 60
        try:
            while time.monotonic() < deadline:
                if select.select([fd], [], [], .1)[0]:
                    try:
                        chunk = os.read(fd, 65536)
                    except OSError:
                        break
                    if not chunk:
                        break
                    raw.extend(chunk)
                    if not answered and b'Type ERASE to scrub' in raw:
                        os.write(fd, b'ERASE\r')
                        answered = True
            else:
                os.kill(pid, 15)
                raise RuntimeError('scrub timed out')
            _, status = os.waitpid(pid, 0)
            assert os.waitstatus_to_exitcode(status) == 0 and answered
            assert b'Scrubbed.' in raw
        finally:
            os.close(fd)
        data = subprocess.check_output(['dd', f'if={loop}', 'iflag=direct', 'bs=512',
                                        f'skip={start}', f'count={end-start+1}', 'status=none'])
        assert len(data) == 16 * 1024 * 1024 and not any(data)
        print('S12-DEVICE-LOOP-PROOF: --device PASS; primary-only GPT scrub PASS; O_DIRECT all zeros')
    finally:
        subprocess.run(['losetup', '--detach', loop], check=True)
