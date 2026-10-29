import json
import pathlib
import sys

iso = pathlib.Path(sys.argv[1])
table = json.loads(pathlib.Path('iso-partitions.json').read_text())['partitiontable']
assert table['sectorsize'] == 512
assert len(table['partitions']) in (3, 4)
esp = table['partitions'][1]
config = table['partitions'][2]
assert config['type'].upper() == 'EBD0A0A2-B9E5-4433-87C0-68B6B72699C7'
assert config['size'] * 512 == 16 * 1024 * 1024
assert config['start'] >= esp['start'] + esp['size']
# xorriso can represent its default 300 KiB tail padding as a fourth GPT
# Gap1 entry. It is outside VEGCONFIG and must remain unchanged too.
for gap in table['partitions'][3:]:
    assert gap['name'] == 'Gap1'
    assert gap['type'].upper() == 'EBD0A0A2-B9E5-4433-87C0-68B6B72699C7'
    assert gap['start'] == config['start'] + config['size']
    assert 0 < gap['size'] <= 2048
    assert gap['start'] + gap['size'] <= table['lastlba'] + 1
assert esp['type'].upper() == 'C12A7328-F81F-11D2-BA4B-00A0C93EC93B'
with iso.open('rb') as stream:
    stream.seek(16 * 2048)
    pvd = stream.read(2048)
    stream.seek(config['start'] * 512)
    fat = stream.read(512)
assert fat[43:54] == b'VEGCONFIG  '
assert fat[510:512] == b'\x55\xaa'
assert pvd[:7] == b'\x01CD001\x01'
blocks = int.from_bytes(pvd[80:84], 'little')
assert blocks == int.from_bytes(pvd[84:88], 'big')
# EDK II sizes zero-count El Torito images using this boundary. The old
# volume ended at the ESP start, producing a zero-size firmware partition.
assert config['start'] + config['size'] <= blocks * 4 <= iso.stat().st_size // 512
print(esp['start'], esp['size'])
