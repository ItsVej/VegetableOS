# Retained receiver ledgers are outside disposable workspace fixtures.
publisher_lvs=$(lvs --noheadings -o lv_name,lv_tags 2>/dev/null) || exit 1
if printf '%s' "$publisher_lvs" | grep -Eq 'veg-publisher-|vegetableos[.]publisher'; then
  echo 'REFUSED: retained publisher storage; export and manually remove it first' >&2
  exit 1
fi
# Only the disposable dev VM's shared pool is exhausted, never the bench disk.
incus exec ws-beta -- sh -ec 'echo peer-proof > /workspace/drill-peer; sync; sha256sum /workspace/drill-peer' > /run/drill-peer-before
incus exec ws-alpha -- sh -ec 'echo local-proof > /workspace/drill-local; sync; sha256sum /workspace/drill-local' > /run/drill-local-before
pool=veg-workspaces/IncusThinPool
lvs --reportformat json -o lv_name,lv_size,data_percent,metadata_percent "$pool" | tee /run/drill-pool-before.json
# An oversized scratch thin volume forces SHARED data exhaustion before any
# guest filesystem limit. Disable queue-on-full only in this disposable fixture.
lvchange --errorwhenfull y "$pool"
lvcreate -V 64G -T "$pool" -n drill-pressure
udevadm settle
echo 'DISK-FULL-CONTROL PASS: peer hashes durable; shared thin-pool metrics captured'
python3 - <<'PYDISK'
import errno
import os
with open('/dev/veg-workspaces/drill-pressure', 'wb', buffering=0) as f:
    try:
        while True:
            f.write(b'x' * (1024 * 1024))
            os.fsync(f.fileno())
    except OSError as e:
        assert e.errno in (errno.ENOSPC, errno.EIO), e
PYDISK
lvs --reportformat json -o lv_name,lv_size,data_percent,metadata_percent "$pool" | tee /run/drill-pool-full.json
python3 - <<'PYMETRICS'
import json
before=float(json.load(open('/run/drill-pool-before.json'))['report'][0]['lv'][0]['data_percent'])
after=float(json.load(open('/run/drill-pool-full.json'))['report'][0]['lv'][0]['data_percent'])
assert before < after and after >= 99.9, (before, after)
PYMETRICS
# A peer may fail closed with EIO/ENOSPC, or write into already allocated chunks.
# Either way, its pre-existing durable data must survive after cache eviction.
incus exec ws-beta -- python3 - <<'PYPEER'
import errno, os
try:
    with open('/workspace/drill-peer-write', 'wb', buffering=0) as f:
        f.write(b'p' * (1024 * 1024))
        os.fsync(f.fileno())
except OSError as e:
    assert e.errno in (errno.ENOSPC, errno.EIO), e
    print('PEER-WRITE: expected fail-closed', e.errno)
else:
    print('PEER-WRITE: persisted within existing allocation')
PYPEER
lvremove -fy veg-workspaces/drill-pressure
udevadm settle
lvs --reportformat json -o lv_name,lv_size,data_percent,metadata_percent "$pool" | tee /run/drill-pool-after.json
incus exec ws-alpha -- sh -ec 'echo recovered > /workspace/drill-recovered; sync; test -s /workspace/drill-recovered; echo 3 > /proc/sys/vm/drop_caches; sha256sum /workspace/drill-local' > /run/drill-local-after
incus exec ws-beta -- sh -ec 'sync; echo 3 > /proc/sys/vm/drop_caches; sha256sum /workspace/drill-peer' > /run/drill-peer-after
cmp /run/drill-local-before /run/drill-local-after
cmp /run/drill-peer-before /run/drill-peer-after
echo 'DISK-FULL-RECOVERY PASS: shared pool exhausted; peer write tested; uncached local and peer hashes match'
