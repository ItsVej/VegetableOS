"""Read the deterministic v2 FAT extent using O_DIRECT; print no secrets."""
from pathlib import Path
import struct
import subprocess
import sys
import tomllib

mode, name = sys.argv[1:]
start, size = map(int, Path('s9-config-extent.txt').read_text().split())
b = subprocess.check_output(['dd', f'if={name}', 'iflag=direct', 'bs=512', f'skip={start}', f'count={size}', 'status=none'])
assert len(b) == 16 * 1024 * 1024 and b[3:11] == b'VEGOS2  '
root = (1 + 2 * 32) * 512
length = struct.unpack_from('<I', b, root + 64 + 28)[0]
text = b[root + 32 * 512:root + 32 * 512 + length]
c = tomllib.loads(text.decode())
assert c['version'] == 2 and c['join']['use_cap'] == 2 and c['join']['expires_at'] == 2000000000
assert c['fleet']['id'] == '00000000-0000-4000-8000-000000000019'
if mode == 'before':
    assert 'hub' in c and 'claim' not in c and b'TunnelSecret' in b
    print('S12-BEFORE: O_DIRECT; v2 fleet profile + hub block + join credential present')
else:
    assert 'hub' not in c and 'claim' in c and b'TunnelSecret' not in b and b'credentials_json' not in b
    assert c['claim']['serial'] == 'FAKE-T19-HUB' and c['claim']['claimed_at'] > 0
    if name == 's12c-stick.img':
        assert c['claim']['dmi_uuid'] == '01901901-1901-4901-8901-019019019019'
        print('S12c-MACHINE-UUID-PROOF: usable DMI identity recorded; replacement-disk retry uses same UUID')
    public = c['claim']['hub_public_key']
    assert len(bytes.fromhex(public)) == 32
    if name == 's12-stick.img':
        Path('s12-claim-public.txt').write_text(public)
    print(f'S12-AFTER: O_DIRECT; hub block absent in all 16 MiB; claim serial={c["claim"]["serial"]}; time={c["claim"]["claimed_at"]}; public={public}; fleet + join retained')
