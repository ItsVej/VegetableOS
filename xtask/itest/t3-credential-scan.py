#!/usr/bin/env python3
"""Fail without printing candidate secret bytes; public owner/host keys are not credentials."""
import pathlib
import re

# T3's guest-local state is allowed, but never exempt the whole .t3 tree from
# provider-key scanning. Run again on the real guest after desktop SSH pairing.
for root in ('/home', '/root', '/etc', '/var/lib'):
    for path in pathlib.Path(root).rglob('*'):
        if path.is_symlink() or not path.is_file():
            continue
        name = path.name.lower()
        assert name not in ('auth.json', 'hosts.yml', 'credentials', 'credentials.json',
                            'id_rsa', 'id_ed25519', 'id_ecdsa', '.env'), 'forbidden credential file'
        assert not ('.aws' in path.parts or '.azure' in path.parts or 'gcloud' in path.parts), 'cloud state'
        # SSH host keys identify this guest, not an owner or fleet credential.
        if path.parent == pathlib.Path('/etc/ssh') and name.startswith('ssh_host_'):
            continue
        if path.stat().st_size > 16 * 1024 * 1024:
            continue
        data = path.read_bytes()
        assert not re.search(rb'-----BEGIN (?:OPENSSH |RSA |EC )?PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{20}|sk-(?:proj-)?[A-Za-z0-9_-]{20}|AKIA[A-Z0-9]{16}|TUNNEL_TOKEN=', data), 'forbidden credential content'
        if path.suffix == '.json':
            # Account/provider login material is forbidden even under .t3.
            assert not re.search(rb'"(?:access_token|refresh_token|api_key|apiKey|client_secret)"\s*:\s*"[^"\s]+"', data), 'account credential JSON'
print('GUEST-CREDENTIAL-SCAN PASS (heuristic; review new provider state formats)')
