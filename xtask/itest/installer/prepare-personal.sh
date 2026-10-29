#!/bin/bash
set -euo pipefail
umask 077
cd /work
trap 'find /work -xdev -type f -exec chown "$OWNER" {} +' EXIT
# Only test credentials: no host keys or real accounts are used. Remove them on
# success; retain failed-run scratch solely for diagnosis, like the VM disks.
rm -f s9-owner s9-owner.pub s9-personal.iso s10-refused.iso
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
