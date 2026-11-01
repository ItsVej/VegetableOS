#!/usr/bin/env python3
"""Render the restricted Rakazo VM deployment; grants no host capabilities.

The caller must bind these exact bytes to a node-verified change set before
installing them. Rendering never changes Docker, Incus, egress or Cloudflare.
"""
import argparse
import html
import ipaddress
import json
from pathlib import Path
import re

BROKER = 'http://10.231.0.1:8444/v1'


def hostname(value):
    if not isinstance(value, str) or len(value) > 253 or value != value.lower():
        raise ValueError('hostname must be canonical lowercase DNS')
    labels = value.split('.')
    if len(labels) < 2 or any(not re.fullmatch(r'[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?', x) for x in labels):
        raise ValueError('hostname must be canonical DNS')
    try:
        ipaddress.ip_address(value)
    except ValueError:
        return value
    raise ValueError('IP addresses are not guest domains')


def validate(config):
    if set(config) != {'guest_hostname', 'guest_zone', 'owner_access_zone', 'owner_hostnames'}:
        raise ValueError('exact guest and owner domain configuration required')
    guest, zone, owner = [hostname(config[k]) for k in ('guest_hostname', 'guest_zone', 'owner_access_zone')]
    hosts = config['owner_hostnames']
    if not isinstance(hosts, list) or not hosts:
        raise ValueError('owner hostnames required from trusted host configuration')
    hosts = [hostname(h) for h in hosts]
    def under(h, parent):
        return h == parent or h.endswith('.' + parent)
    if not under(guest, zone) or under(zone, owner) or under(owner, zone):
        raise ValueError('guest zone must be separate from owner Access zone')
    if any(under(guest, h) or under(h, zone) for h in [owner, *hosts]):
        raise ValueError('guest origin overlaps an owner hostname')
    return guest


def render(config):
    guest = validate(config)
    origin = 'https://' + guest
    return {
        'deployment.json': json.dumps({'guest_origin': origin, 'broker_base_url': BROKER,
                                       'vcpu': 4, 'memory_bytes': 8 * 1024**3,
                                       'egress_additions': ['exp.host:443'],
                                       'classification': 'requires_change_set'}, indent=2) + '\n',
        'phone.html': phone_page(origin),
        'connect-phone.js': COPY_SCRIPT,
    }


def phone_page(origin):
    address = html.escape(origin, quote=True)
    # No tokens, cookies, credentials, external assets or analytics. Copy is a
    # user gesture; script lives beside this page under the same guest origin.
    return f'''<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Connect the Rakazo app</title><main><h1>Connect Rakazo</h1>
<p>Copy this public server address, open Rakazo, choose “Use a custom server”,
paste it, then sign in with your password or OIDC.</p>
<input id="server" aria-label="Public server address" readonly value="{address}">
<button id="copy" type="button">Copy server address</button><p id="status" role="status"></p>
<p><a href="https://apps.apple.com/app/rakazo/id6801531099">iPhone link (unverified)</a> · <a href="https://github.com/elie222/rakazo/releases/download/android/rakazo.apk">Android APK link (unverified)</a></p>
<p>This page does not sign you in. One-scan session pairing is pending upstream support.</p>
</main><script src="/connect-phone.js"></script></html>'''


COPY_SCRIPT = '''document.getElementById('copy').addEventListener('click', async () => {
  try { await navigator.clipboard.writeText(document.getElementById('server').value);
    document.getElementById('status').textContent = 'Copied. Paste the address in Rakazo.';
  } catch { document.getElementById('status').textContent = 'Select and copy the address above.'; }
});\n'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('config', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    files = render(json.loads(args.config.read_text()))
    args.output.mkdir(mode=0o700, parents=False, exist_ok=False)
    for name, content in files.items():
        (args.output / name).write_text(content)



if __name__ == '__main__':
    main()
