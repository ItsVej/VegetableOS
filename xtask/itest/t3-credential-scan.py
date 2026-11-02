#!/usr/bin/env python3
"""Fail without printing candidate secret bytes; public owner/host keys are not credentials."""
import pathlib
import re
import hashlib
import json
import sys

public_references = {row['path']: row['sha256'] for row in json.loads(pathlib.Path(sys.argv[1]).read_text())}

findings = []


def require(condition, path, reason):
    if not condition:
        # Never include candidate bytes in diagnostics, including assertion reprs.
        with path.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        print(f'GUEST-CREDENTIAL-CANDIDATE {path}: {reason}; sha256={digest}', flush=True)
        findings.append(str(path))

# T3's guest-local state is allowed, but never exempt the whole .t3 tree from
# provider-key scanning. Run again on the real guest after desktop SSH pairing.
for root in ('/home', '/root', '/etc', '/var/lib'):
    for path in pathlib.Path(root).rglob('*'):
        if path.is_symlink() or not path.is_file():
            continue
        name = path.name.lower()
        require(name not in ('auth.json', 'hosts.yml', 'credentials', 'credentials.json',
                            'id_rsa', 'id_ed25519', 'id_ecdsa', '.env'), path, 'forbidden credential file')
        require(not ('.aws' in path.parts or '.azure' in path.parts or 'gcloud' in path.parts), path, 'cloud state')
        # SSH host keys identify this guest, not an owner or fleet credential.
        if path.parent == pathlib.Path('/etc/ssh') and name.startswith('ssh_host_'):
            continue
        if path.stat().st_size > 16 * 1024 * 1024:
            continue
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() == public_references.get(str(path)):
            print(f'GUEST-CREDENTIAL-PUBLIC SHA256 verified: {path}', flush=True)
            continue
        require(not re.search(rb'-----BEGIN (?:OPENSSH |RSA |EC )?PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{20}|sk-(?:proj-)?[A-Za-z0-9_-]{20}|AKIA[A-Z0-9]{16}|TUNNEL_TOKEN=', data), path, 'forbidden credential content')
        if path.suffix == '.json':
            # Account/provider login material is forbidden even under .t3.
            require(not re.search(rb'"(?:access_token|refresh_token|api_key|apiKey|client_secret)"\s*:\s*"[^"\s]+"', data), path, 'account credential JSON')
assert not findings, f'credential candidates: {len(findings)} (paths above)'
print('GUEST-CREDENTIAL-SCAN PASS (heuristic; review new provider state formats)')
