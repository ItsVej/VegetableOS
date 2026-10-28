import json
import pathlib
import re
import sys

scenario = sys.argv[1] if len(sys.argv) == 2 else "s7"
assert scenario in ("s7", "s8")

text = pathlib.Path(f'/work/{scenario}.drill.log').read_text(errors='replace').replace('S8-', 'S7-')
# Parse real bootc JSON emitted on each boot, then check the boot order and identities.
statuses = []
for match in re.finditer(r'^STATUS-JSON:', text, re.M):
    statuses.append(json.JSONDecoder().raw_decode(text[match.end():])[0])
assert len(statuses) == 3, len(statuses)
assert all(s['status']['booted']['composefs'] is not None for s in statuses)
assert all(s['status']['booted']['composefs']['missingVerityAllowed'] is False for s in statuses)
assert all(s['status']['booted']['composefs']['bootloader'] == 'systemd' for s in statuses)
refs = [s['status']['booted']['image']['image'] for s in statuses]
assert refs[0]['image'] == refs[2]['image'] == '/run/initramfs/live/veg/image:veg', refs
assert refs[1] == {'image': '/var/mnt/imgb/image:B', 'transport': 'oci'}, refs
digests = [s['status']['booted']['image']['imageDigest'] for s in statuses]
expected_b = json.loads(pathlib.Path('/work/image-b-inspect.json').read_text())['Digest']
assert digests[0] == digests[2] and digests[1] == expected_b and digests[0] != digests[1], digests
boot_digests = [s['status']['booted']['composefs']['bootDigest'] for s in statuses]
assert boot_digests[0] == boot_digests[2] and boot_digests[0] != boot_digests[1], boot_digests
bls = [json.JSONDecoder().raw_decode(text[m.end():].lstrip())[0]
       for m in re.finditer(r'^BLS-JSON:', text, re.M)]
assert len(bls) == 3, len(bls)
for entries, expected_count, status in zip(bls, [1, 2, 2], statuses):
    assert len([e for e in entries if e['type'] == 'type1']) == expected_count, entries
    defaults = [e for e in entries if e.get('isDefault')]
    assert len(defaults) == 1 and defaults[0]['isSelected'], defaults
    assert status['status']['booted']['composefs']['verity'] in defaults[0]['options']
assert len(re.findall(r'^Result=success$', text, re.M)) == 3
assert len(re.findall(r'^ActiveState=active$', text, re.M)) == 3
markers = ['S7-A-FIRST-BOOT', 'S7-B-BOOT-MARKER-B', 'S7-A-RETURN-MARKER-ABSENT']
# Ignore bash xtrace when locating result markers.
lines = [line.strip() for line in text.splitlines()]
assert all(m in lines for m in markers)
assert [lines.index(m) for m in markers] == sorted(lines.index(m) for m in markers)

assert statuses[2]['status']['staged'] is None, 'rollback left a staged deployment'
print('S7 nothing staged after rollback verified')
print('S7 A/B/A image digests, distinct bootDigests, BLS defaults, loader updater and marker order verified')
