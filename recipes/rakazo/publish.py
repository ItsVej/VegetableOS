#!/usr/bin/env python3
"""Fail-closed publication preflight. Emits an origin; never changes Cloudflare."""
import json
import secrets
from pathlib import Path
import subprocess
import sys
import urllib.error
import urllib.request
from configure import validate


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def preflight(directory, config):
    guest = validate(config)
    directory = Path(directory)
    output = subprocess.check_output(['docker','compose','-f',str(directory / 'compose.json'),'ps','--format','json'])
    # Probe live process config, not merely the desired Compose environment.
    for service in ('api','worker'):
        subprocess.run(['docker','compose','-f',str(directory / 'compose.json'),'exec','-T',service,
            'node','-e', "if(process.env.SIGNUPS_ENABLED!=='false'||process.env.MCP_STDIO_ENABLED!=='false')process.exit(1)"],check=True)
    if not output.strip():
        raise ValueError('stack is not running')
    email = 'publication-probe-' + secrets.token_hex(16) + '@example.invalid'
    pending = directory / 'publication-probe-pending.json'
    # A failed/ambiguous attempt latches publication off until private DB recovery.
    with pending.open('x') as log:
        log.write(json.dumps({'email':email,'cleanup_required':True}))
        log.flush()
        import os
        os.fsync(log.fileno())
    req = urllib.request.Request('http://10.231.0.2:8080/api/auth/sign-up/email',
        data=json.dumps({'email':email,'password':secrets.token_urlsafe(48),'name':'Probe'}).encode(),
        headers={'Content-Type':'application/json','Origin':'https://' + guest},method='POST')
    try:
        response = urllib.request.build_opener(NoRedirect).open(req,timeout=10)
    except urllib.error.HTTPError as e:
        body = e.read(65536)
        e.close()
        if not signup_refused(e.code, body):
            raise ValueError('signup probe did not prove policy refusal') from e
    else:
        code = response.status
        response.close()
        if 200 <= code < 300:
            cleanup_probe(directory, email)
            pending.unlink()
        raise ValueError('signup accepted or ambiguous; publication refused')
    pending.unlink()
    return 'https://' + guest


def signup_refused(status, body):
    try:
        value = json.loads(body)
    except (ValueError, UnicodeError):
        return False
    return status == 400 and isinstance(value, dict) and value.get('code') == 'REGISTRATION_CLOSED'


def cleanup_probe(directory, email):
    # Generated hex email only; never interpolate response/request data into SQL.
    import re
    if not re.fullmatch(r'publication-probe-[0-9a-f]{32}@example.invalid', email):
        raise ValueError('invalid probe identity')
    sql = """BEGIN; DELETE FROM "user" WHERE email = '%s'; COMMIT; SELECT count(*) FROM "user" WHERE email = '%s';""" % (email, email)
    result = subprocess.run(['docker','compose','-f',str(directory / 'compose.json'),
        'exec','-T','postgres','psql','-U','rakazo','-d','rakazo','-v','ON_ERROR_STOP=1','-Atq'],
        input=sql, text=True, capture_output=True, check=True)
    if result.stdout.strip() != '0':
        raise ValueError('probe cleanup unverified; keep origin private')
    # Persist successful cleanup before returning the refusal. No password is logged.
    with (directory / 'publication-cleanup.jsonl').open('a') as log:
        log.write(json.dumps({'email':email,'deleted':True,'remaining':0}) + '\n')
        log.flush()
        import os
        os.fsync(log.fileno())


if __name__ == '__main__':
    print(preflight(sys.argv[1],json.loads(Path(sys.argv[2]).read_text())))
