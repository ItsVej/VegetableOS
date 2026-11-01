#!/bin/bash
set -euo pipefail
umask 077
cd /work
trap 'find /work -xdev -type f -exec chown "$OWNER" {} +' EXIT
# Only test credentials: no host keys or real accounts are used. Remove them on
# success; retain failed-run scratch solely for diagnosis, like the VM disks.
rm -f s9-owner s9-owner.pub s9-personal.iso s10-refused.iso s12-personal.iso
ssh-keygen -q -t ed25519 -N '' -C FAKE-T18-throwaway-test-key -f s9-owner
python3 - <<'PY'
import base64
import json
from pathlib import Path
import tomllib

text = Path('/suite/fixture-s9.toml').read_text()
config = tomllib.loads(text)
text = text.replace(config['owner']['ssh_keys'][0], Path('s9-owner.pub').read_text().strip())
Path('s9-config.toml').write_text(text)
# Missing consent must fail at both independent validation boundaries.
Path('s10-no-wipe.toml').write_text(text.replace(', wipe = true', ''))
Path('s10-usb.toml').write_text(text.replace('bus = "sata"', 'bus = "usb"'))
secret = json.loads(config['cloudflare']['credentials_json'])['TunnelSecret']
patterns = [config['network']['wifi']['passphrase'], secret, base64.b64decode(secret).decode()]
assert all(p and '\n' not in p for p in patterns)
Path('s9-secrets.txt').write_text('\n'.join(patterns) + '\n')
PY
chmod 600 s9-config.toml s10-*.toml s9-secrets.txt

python3 - <<'PYFLEET'
from pathlib import Path
import json
import base64
import tomllib
c = Path('/suite/fixture-s12.toml').read_text()
fleet = tomllib.loads(c)
c = c.replace(fleet['fleet']['owner']['ssh_keys'][0], Path('s9-owner.pub').read_text().strip())
Path('s12-config.toml').write_text(c)
tunnel = json.loads(fleet['hub']['credentials_json'])['TunnelSecret']
Path('s12-secrets.txt').write_text('\n'.join([fleet['join']['secret'], tunnel, base64.b64decode(tunnel).decode()]) + '\n')
# Created before the hub drill; overwritten by O_DIRECT claim proof.
Path('s12-claim-public.txt').write_text('FAKE-not-yet-claimed')
PYFLEET
chmod 600 s12-config.toml s12-secrets.txt

# Largest-target media use the same CLI validation as every other config.
python3 - <<'PYLARGEST'
from pathlib import Path
import re
largest = '{ version = 1, largest = "internal-ssd", wipe = true }'
single = Path('s9-config.toml').read_text()
Path('s13-config.toml').write_text(re.sub(r'^target = .*$', 'target = ' + largest, single, flags=re.M))
fleet = Path('s12-config.toml').read_text().split('[[fleet.overrides]]')[0]
fleet = fleet.replace('target = "blank"', 'target = ' + largest)
fleet += '\n[[fleet.overrides]]\ndmi = "00000000-0000-4000-8000-000000000016"\nhostname = "veg-largest-node"\ntarget = ' + largest + '\n'
Path('s15-config.toml').write_text(fleet)
PYLARGEST
chmod 600 s13-config.toml s15-config.toml
