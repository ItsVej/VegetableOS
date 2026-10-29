"""Reused-stick proof: real --device writes, QEMU claim, scrub and full scrub.

Run only inside the privileged installer-suite Docker container. All config is
synthetic. Backup GPT candidates are deliberately before the physical disk end.
"""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import sys
import termios
import time
import zlib


def read_direct(device, offset, size):
    return subprocess.check_output(['dd', f'if={device}', 'iflag=direct', 'bs=512',
                                    f'skip={offset // 512}', f'count={size // 512}',
                                    'status=none'])


def scrub(binary, device, full=False):
    pid, fd = pty.fork()
    if pid == 0:
        os.environ['NO_COLOR'] = '1'
        os.execv(binary, [binary, 'iso', 'scrub', *(['--full'] if full else []), device])
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 40, 100, 0, 0))
    raw = bytearray()
    answered = False
    deadline = time.monotonic() + 180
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
        assert os.waitstatus_to_exitcode(status) == 0 and answered, raw.decode(errors='replace')
        assert b'Scrubbed.' in raw
        if full:
            assert b'Erasing and verifying whole device:' in raw
    finally:
        os.close(fd)


def prepare(binary, config, generic, device, image):
    small = Path(generic).stat().st_size
    with open(generic, 'rb') as file:
        file.seek(512)
        header = bytearray(file.read(512))
        table_lba = struct.unpack_from('<Q', header, 72)[0]
        count, entry_size = struct.unpack_from('<II', header, 80)
        assert entry_size == 128
        file.seek(table_lba * 512)
        table = bytearray(file.read(count * entry_size))
        start, end = struct.unpack_from('<QQ', table, 256 + 32)
        file.seek(start * 512)
        fat = file.read((end - start + 1) * 512)
    old_offset = small + 1024 * 1024
    large_size = old_offset + len(fat) + 1024 * 1024
    sectors = large_size // 512
    backup_table = sectors - 1 - (len(table) + 511) // 512
    struct.pack_into('<QQ', table, 256 + 32, old_offset // 512,
                     old_offset // 512 + len(fat) // 512 - 1)
    table_crc = zlib.crc32(table)

    def gpt(lba, alternate, entries):
        h = bytearray(header)
        struct.pack_into('<QQ', h, 24, lba, alternate)
        struct.pack_into('<Q', h, 48, backup_table - 1)
        struct.pack_into('<Q', h, 72, entries)
        struct.pack_into('<I', h, 88, table_crc)
        struct.pack_into('<I', h, 16, 0)
        struct.pack_into('<I', h, 16, zlib.crc32(h[:struct.unpack_from('<I', h, 12)[0]]))
        return h

    large = image.with_suffix('.large.iso')
    try:
        subprocess.run(['cp', '--reflink=auto', '--sparse=always', generic, str(large)], check=True)
        with large.open('r+b') as file:
            file.truncate(large_size)
            for at, data in [(512, gpt(1, sectors - 1, table_lba)),
                             (table_lba * 512, table), (old_offset, fat),
                             (backup_table * 512, table),
                             ((sectors - 1) * 512, gpt(sectors - 1, 1, backup_table))]:
                file.seek(at)
                file.write(data)
        # Unrelated sectors beyond both images must survive every targeted erase.
        total = large_size + 8 * 1024 * 1024
        subprocess.run(['losetup', '--detach', device], check=True)
        with image.open('r+b') as file:
            file.truncate(total)
        subprocess.run(['losetup', device, str(image)], check=True)
        for source in [large, Path(generic)]:
            if source == Path(generic):
                data = read_direct(device, old_offset, len(fat))
                assert b'TunnelSecret' in data
                with open(device, 'r+b', buffering=0) as file:
                    file.seek(512)
                    file.write(bytes(512))  # lose every primary GPT backup pointer
                    file.seek(large_size + 512)
                    file.write(b'UNRELATED-T21'.ljust(512, b'!'))
                    os.fsync(file.fileno())
                before = read_direct(device, small, total - small)
            subprocess.run([binary, 'iso', 'personalize', '--iso', str(source),
                            '--config', config, '--device', device, '--erase', 'ERASE'], check=True)
        after = read_direct(device, small, total - small)
        a = old_offset - small
        assert after[:a] == before[:a] and after[a + len(fat):] == before[a + len(fat):]
        assert not any(after[a:a + len(fat)])
        interrupted_growth(binary, config, generic, device, image, large, start * 512, len(fat))
        after = read_direct(device, small, total - small)
        state = {'small': small, 'old_offset': old_offset, 'old_size': len(fat), 'total': total,
                 'outside_sha256': hashlib.sha256(after).hexdigest(),
                 'config_offset': start * 512, 'config_size': len(fat)}
        image.with_suffix('.reuse.json').write_text(json.dumps(state))
        print('T21-REWRITE-PASS: larger then smaller through --device; primary missing; '
              'old backup found before disk end; old config zero O_DIRECT; every unrelated tail byte unchanged')
    finally:
        large.unlink(missing_ok=True)


def interrupted_growth(binary, config, generic, device, image, large, old_offset, config_size):
    """An old config inside the larger image must be gone before a failed copy."""
    new_offset = Path(generic).stat().st_size + 1024 * 1024
    # Bound the permitted copy prefix; compare every byte outside it and the
    # two erased extents without holding whole ISO-sized buffers in memory.
    prefix = min(256 * 1024 * 1024, old_offset - 1024 * 1024)
    ranges = [(prefix, old_offset - prefix),
              (old_offset + config_size, new_offset - old_offset - config_size),
              (new_offset + config_size, image.stat().st_size - new_offset - config_size)]

    def digest(offset, size):
        h = hashlib.sha256()
        for at in range(offset, offset + size, 16 * 1024 * 1024):
            h.update(read_direct(device, at, min(16 * 1024 * 1024, offset + size - at)))
        return h.hexdigest()

    before = [digest(at, size) for at, size in ranges]
    writer = subprocess.Popen([binary, 'iso', 'personalize', '--iso', str(large),
                               '--config', config, '--device', device, '--erase', 'ERASE'],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        deadline = time.monotonic() + 120
        # Buffered writes need not reach block statistics immediately. Observe
        # the CLI's callback after write_all completed 16 MiB of image copying.
        output = bytearray()
        while b'Writing and verifying: 16777216/' not in output:
            assert writer.poll() is None, 'writer finished before interruption'
            assert time.monotonic() < deadline, 'image copy never started'
            if select.select([writer.stderr], [], [], .001)[0]:
                output.extend(os.read(writer.stderr.fileno(), 65536))
        writer.send_signal(signal.SIGSTOP)
        writer.send_signal(signal.SIGINT)
        writer.send_signal(signal.SIGCONT)
        _, error = writer.communicate(timeout=60)
        assert writer.returncode != 0 and b'VEGCONFIG was zeroed and verified' in error, error
        # The small installer's primary GPT is valid: skip fallback scan UI.
        assert b'Scanning for previous config:' not in output
        assert not any(read_direct(device, old_offset, config_size))
        # Everything after the old extent, except the new cleanup extent, must
        # be byte-identical. No image bytes were copied as far as old_offset.
        assert [digest(at, size) for at, size in ranges] == before
        print('T21-GROWTH-INTERRUPT-PASS: smaller to larger; actual SIGINT after copy started; '
              'old config inside new image zero O_DIRECT; unrelated tail bytes unchanged')
    finally:
        if writer.poll() is None:
            writer.kill()
            writer.wait()
    # Restore the small installer so the real QEMU claim uses the same path.
    subprocess.run([binary, 'iso', 'personalize', '--iso', generic, '--config', config,
                    '--device', device, '--erase', 'ERASE'], check=True)


def verify(binary, device, image, finish):
    state = json.loads(image.with_suffix('.reuse.json').read_text())
    data = read_direct(device, state['small'], state['total'] - state['small'])
    assert hashlib.sha256(data).hexdigest() == state['outside_sha256']
    assert not any(read_direct(device, state['old_offset'], state['old_size']))
    if not finish:
        print('T21-CLAIM-PASS: real QEMU hub claim; old extent still zero; unrelated sectors unchanged')
        return
    scrub(binary, device)
    assert not any(read_direct(device, state['config_offset'], state['config_size']))
    data = read_direct(device, state['small'], state['total'] - state['small'])
    assert hashlib.sha256(data).hexdigest() == state['outside_sha256']
    print('T21-SCRUB-PASS: current and old config zero O_DIRECT; every unrelated tail byte unchanged')
    scrub(binary, device, full=True)
    for at in range(0, state['total'], 16 * 1024 * 1024):
        assert not any(read_direct(device, at, min(16 * 1024 * 1024, state['total'] - at)))
    print('T21-FULL-SCRUB-PASS: ERASE gate answered; progress observed; every logical sector zero O_DIRECT')


mode, binary, config, generic, image = sys.argv[1:]
image = Path(image)
if mode == 'prepare':
    with image.open('wb') as file:
        file.truncate(Path(generic).stat().st_size + 32 * 1024 * 1024)
loop = subprocess.check_output(['losetup', '--find', '--show', str(image)], text=True).strip()
try:
    if mode == 'prepare':
        prepare(binary, config, generic, loop, image)
    else:
        assert mode in ['claim', 'finish']
        verify(binary, loop, image, mode == 'finish')
finally:
    subprocess.run(['losetup', '--detach', loop], check=True)
