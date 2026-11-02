#!/usr/bin/python3
"""Hub/GARM only: check metadata with GARM's App installation token, never on a node."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import sys
import time


def admission(repository, jit, metadata, expected, now):
    if (not re.fullmatch(r'ItsVej/[A-Za-z0-9_.-]+', repository)
            or type(expected) is not int or metadata.get('id') != expected
            or metadata.get('private') is not True or metadata.get('visibility') != 'private'
            or metadata.get('full_name') != repository
            or metadata.get('owner', {}).get('login') != 'ItsVej'):
        raise ValueError('repository not eligible for private CI')
    return {key: metadata[key] for key in ('id', 'private', 'visibility', 'full_name', 'owner')} | {
        'jit_sha256': hashlib.sha256(jit.encode()).hexdigest(), 'checked_at': now}


if __name__ == '__main__':
    repository = sys.argv[1]
    if not re.fullmatch(r'ItsVej/[A-Za-z0-9_.-]+', repository):
        raise SystemExit('invalid repository')
    # GARM supplies a freshly minted, metadata-read App installation token as a
    # hub systemd credential, not argv/environment or a node file.
    credentials = Path(os.environ['CREDENTIALS_DIRECTORY'])
    expires = int((credentials / 'github-token-expires').read_text())
    if not time.time() + 60 < expires <= time.time() + 30 * 86400:
        raise SystemExit('hub admission credential expired or invalid')
    token = (credentials / 'github-token').read_text().strip()
    connection = http.client.HTTPSConnection('api.github.com', timeout=15)
    connection.request('GET', '/repos/' + repository, headers={
        'Authorization': 'Bearer ' + token, 'User-Agent': 'VegetableOS-GARM',
        'Accept': 'application/vnd.github+json', 'X-GitHub-Api-Version': '2022-11-28'})
    response = connection.getresponse()
    if response.status != 200:  # No redirect on rename/transfer, no cached fallback.
        raise SystemExit('repository metadata unavailable')
    metadata = json.load(response)
    policy = json.loads(Path('/etc/vegetableos/runner-repositories.json').read_text())
    jit = sys.stdin.read(262145).strip()
    print(json.dumps(admission(repository, jit, metadata, policy.get(repository), time.time())))
