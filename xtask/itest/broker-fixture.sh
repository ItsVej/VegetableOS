#!/bin/bash
# Source only inside a NIC-less disposable node after mounting the verified inputs.
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
install -d -m 700 /run/itest-broker /var/lib/vegetableos/snapshots
install -m 755 veg-broker /run/itest-broker/
chcon --reference=/usr/bin/veg-broker /run/itest-broker/veg-broker
mkdir -p /etc/systemd/system/vegetableos-node-tenant@.service.d
printf '[Service]\nEnvironment=VEG_TENANT_DEV_NODE=%s\n' "${VEG_ITEST_NODE:-itest-node}" > /etc/systemd/system/vegetableos-node-tenant@.service.d/itest.conf
systemctl daemon-reload
systemctl start vegetableos-node-tenant.socket
install -d -m 700 /etc/vegetableos/broker
python3 - <<'CONFIG'
import json, pathlib, time
cap = dict(dollars_micros=1000000, tokens=100000, requests=1000)
config = dict(state_dir='/var/lib/vegetableos/broker', workspace_dir='/var/lib/vegetableos/snapshots',
              epoch_day=int(time.time()) // 86400, listen='127.0.0.1:8444', upstream=None,
              credential_file=None, route='subscription', models=['gpt-test'], price_micros=1,
              task_limit=cap, day_limit=cap, max_output_tokens=1024, max_input_tokens=4096)
path = pathlib.Path('/etc/vegetableos/broker/config.json')
path.write_text(json.dumps(config))
path.chmod(0o600)
CONFIG
/run/itest-broker/veg-broker /etc/vegetableos/broker/config.json > /run/itest-broker/broker.log 2>&1 &
fixture_broker=$!
for _ in {1..50}; do
    if ! kill -0 "$fixture_broker"; then cat /run/itest-broker/broker.log; return 1; fi
    [[ -S /var/lib/vegetableos/broker/control.sock ]] && break
    sleep .1
done
python3 - <<'STATUS'
import json, socket
with socket.socket(socket.AF_UNIX) as s:
    s.settimeout(3)
    s.connect('/var/lib/vegetableos/broker/control.sock')
    s.sendall(b'{"command":"panic_status"}\n')
    assert json.loads(s.makefile().readline()) == {'result': 'clear'}
STATUS
echo 'BROKER-FIXTURE PASS: real broker reports panic clear without upstream credentials'
