import json
import pathlib
import sys

iso = pathlib.Path(sys.argv[1])
table = json.loads(pathlib.Path('iso-partitions.json').read_text())['partitiontable']
assert table['sectorsize'] == 512
esp = table['partitions'][1]
assert esp['type'].upper() == 'C12A7328-F81F-11D2-BA4B-00A0C93EC93B'
with iso.open('rb') as stream:
    stream.seek(16 * 2048)
    pvd = stream.read(2048)
assert pvd[:7] == b'\x01CD001\x01'
blocks = int.from_bytes(pvd[80:84], 'little')
assert blocks == int.from_bytes(pvd[84:88], 'big')
# EDK II sizes zero-count El Torito images using this boundary. The old
# volume ended at the ESP start, producing a zero-size firmware partition.
assert esp['start'] + esp['size'] <= blocks * 4 <= iso.stat().st_size // 512
print(esp['start'], esp['size'])
