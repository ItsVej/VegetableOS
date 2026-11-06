#!/bin/bash
# NIC-less disposable node, read-only transport, no credentials or bench changes.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
trap 'echo "RESTORE-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "RESTORE-ERROR: line $LINENO"; journalctl -u vegetableos-snapshots.service --no-pager || :; incus info ws-alpha --show-log || :; incus query /1.0/instances/ws-alpha || :; lvs -a || :' ERR
udevadm settle
disk=$(readlink -f /dev/disk/by-id/virtio-POOL-TEST)
[[ -b $disk && $(lsblk -dn -o SERIAL "$disk") == POOL-TEST ]]
input=/dev/disk/by-id/virtio-TEMPLATE-INPUT
[[ $(lsblk -dn -o SERIAL "$input") == TEMPLATE-INPUT && $(blockdev --getro "$input") == 1 ]]
mkdir /run/restore-input
mount -o ro "$input" /run/restore-input
cd /run/restore-input
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r 'to_entries[] | "\(.value) \(.key)"' test-binaries.json)
mkdir /run/restore-bin
install -m 755 veg-node veg veg-node-release restore-authenticator /run/restore-bin/
chcon --reference=/usr/bin/veg-node /run/restore-bin/veg-node /run/restore-bin/veg-node-release
mount --bind /run/restore-bin/veg-node /usr/bin/veg-node
export PATH=/run/restore-bin:/usr/sbin:/usr/bin
VEG_ITEST_NODE=restore-test-node source ./broker-fixture.sh
# Synthetic host-only test credentials; never installed in the image or guest VM.
umask 077
install -d -m 700 /var/lib/vegetableos/tls
restore-authenticator identity /var/lib/vegetableos/tls/local.json
veg-node approve register-start vegos.lodekennes.com https://vegos.lodekennes.com --first-node > /run/register-options.json
restore-authenticator register /run/test-owner.pem /run/register-options.json > /run/register-response.json
veg-node approve register-finish /run/register-response.json
approved_restore() {
    veg restore "$1" "$2" --prepare > /run/restore-pending.json
    restore-authenticator sign /run/test-owner.pem /run/restore-pending.json > /run/restore-approval.json
    # A valid approval for A must fail at approve::restore for snapshot B,
    # without consuming the pending approval for A.
    if veg restore "$1" "$2-not-approved" --approval /run/restore-approval.json > /run/restore-binding-refused 2>&1; then exit 1; fi
    grep -q 'pending operation mismatch' /run/restore-binding-refused
    veg restore "$1" "$2" --approval /run/restore-approval.json
}
install -m 644 vegetableos-snapshots.{service,timer} /run/systemd/system/
systemctl daemon-reload
systemctl start incus.service
incus admin waitready --timeout=60
printf 'label: gpt\n,19G,L\n' | sfdisk "$disk"
udevadm settle
part=$(blkid -s PARTUUID -o value /dev/disk/by-id/virtio-POOL-TEST-part1)
veg-node pool ensure --device "/dev/disk/by-partuuid/$part"
while read -r sha name; do echo "$sha  $name" | sha256sum -c -; done < <(jq -r '.artifacts[] | "\(.sha256) \(.file)"' artifacts.json)
mapfile -t artifacts < <(jq -r '.artifacts[].file' artifacts.json)
version=$(jq -r .template_version artifacts.json)
incus image import "${artifacts[1]}" "${artifacts[0]}" --alias "ubuntu-26.04-$version"
ready() {
    local deadline=$((SECONDS+240))
    while (( SECONDS < deadline )); do
        timeout 5 incus exec ws-alpha -- mountpoint -q /workspace 2>/dev/null && return 0
        sleep 1
    done
    timeout 15 incus exec ws-alpha -- journalctl -b -u veg-workspace-volume.service --no-pager || :
    timeout 15 incus exec ws-alpha -- systemctl status veg-workspace-volume.service --no-pager || :
    timeout 15 incus exec ws-alpha -- lsblk -o NAME,SIZE,FSTYPE,SERIAL || :
    timeout 15 incus exec ws-alpha -- ls -l /dev/disk/by-id/ || :
    incus info ws-alpha --show-log || :
    return 1
}
veg-node workspace create alpha --size 2GiB
# Build an old-version pair explicitly as root, simulating a template bump.
# The production capture path must refuse old-version workspaces.
old=ubuntu-26.04-3.1.0
legacy=clean-1-1
incus config set ws-alpha user.vegetableos.template "$old"
incus snapshot create ws-alpha "$legacy"
incus storage volume snapshot create workspaces custom/ws-alpha "$legacy"
install -d -m 700 /var/lib/vegetableos/snapshots/alpha
printf '{"snapshot":{"name":"%s","kind":"clean","created":1,"template":"%s"},"ready":true,"mutation_started":true}\n' "$legacy" "$old" > "/var/lib/vegetableos/snapshots/alpha/$legacy.json"
chmod 600 "/var/lib/vegetableos/snapshots/alpha/$legacy.json"
incus config set ws-alpha user.vegetableos.template "ubuntu-26.04-$version"
if approved_restore alpha "$legacy" > /run/template-refused 2>&1; then exit 1; fi
grep 'upgrade alpha' /run/template-refused
veg-node workspace upgrade alpha
approved_restore alpha "$legacy"
veg-node workspace verify alpha
[[ $(incus storage volume get workspaces custom/ws-alpha size) == 2GiB ]]
# Remove this ancient pair before scheduled expiry/cap fixtures.
incus snapshot delete ws-alpha "$legacy"
incus storage volume snapshot delete workspaces custom/ws-alpha "$legacy"
rm "/var/lib/vegetableos/snapshots/alpha/$legacy.json"
echo 'RESTORE-TEMPLATE-UPGRADE PASS'
veg-node workspace start alpha
ready
# The fixture has deny-all networking. Record its boot delays, then mask only
# guest wait-online units before all captured states to avoid a DHCP timeout on
# every reboot. No template or physical-node service configuration changes.
incus exec ws-alpha -- systemd-analyze blame | sed -n '1,15p' || :
incus exec ws-alpha -- journalctl -b -u systemd-networkd-wait-online.service -u NetworkManager-wait-online.service --no-pager
incus exec ws-alpha -- systemctl mask systemd-networkd-wait-online.service NetworkManager-wait-online.service
incus exec ws-alpha -- sh -ec 'mkdir /root/restore-proof /workspace/restore-proof; echo root-data > /root/restore-proof/file; echo workspace-data > /workspace/restore-proof/file; sync; sha256sum /root/restore-proof/file /workspace/restore-proof/file' | tee /run/expected-hashes
if veg-node workspace snapshot alpha >/run/refused 2>&1; then exit 1; fi
grep 'VM is running; use --stop' /run/refused
veg-node workspace snapshot alpha --stop | tee /run/clean
clean=$(awk '/SNAPSHOT-CREATED:/ {print $3}' /run/clean)
[[ -n $clean && $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
ready
incus exec ws-alpha -- find /root/restore-proof /workspace/restore-proof -type f -delete
incus exec ws-alpha -- sh -ec 'echo untouched > /root/current; echo untouched > /workspace/current; sync; sha256sum /root/current /workspace/current' > /run/current-hashes
# Fault injection at the real filesystem boundary, with no production switch.
veg-node workspace stop alpha
journal=/var/lib/vegetableos/snapshots/alpha
mount --bind "$journal" "$journal"
mount -o remount,bind,ro "$journal"
if veg restore alpha "$clean" --break-glass >/run/fault-output 2>&1; then exit 1; fi
cat /run/fault-output
grep -q 'Read-only file system' /run/fault-output
grep -q 'pre-snapshot failed; restore aborted' /run/fault-output
umount "$journal"
veg-node workspace start alpha
ready
incus exec ws-alpha -- sh -ec 'test ! -f /root/restore-proof/file; test ! -f /workspace/restore-proof/file; sha256sum /root/current /workspace/current' > /run/fault-hashes
cmp /run/current-hashes /run/fault-hashes
echo 'RESTORE-FAULT PASS: pre-snapshot filesystem failure aborts; both disks unchanged'
# Full-pool fault at the metrics boundary: exercise the actual admission path
# without allocating another node-sized disk. The VM must remain running.
lvs_target=$(readlink -f /usr/sbin/lvs)
cp "$lvs_target" /run/restore-real-lvm
cat > /run/full-pool-lvs <<'FULLPOOL'
#!/bin/bash
set -euo pipefail
# lvs/pvs/vgs are symlinks to the same multicall binary. Preserve argv[0]
# for every pass-through and change only lvs JSON metrics, never other commands.
name=${0##*/}
if [[ $name != lvs || " $* " != *' --reportformat json '* ]]; then
    exec -a "$name" /run/restore-real-lvm "$@"
fi
(exec -a lvs /run/restore-real-lvm "$@") | python3 -c '
import json,sys
v=json.load(sys.stdin)
for report in v["report"]:
 for row in report.get("lv",[]):
  if "metadata_percent" in row and row["metadata_percent"].strip():
   row["metadata_percent"]="90.00"
print(json.dumps(v))'
FULLPOOL
chmod 755 /run/full-pool-lvs
mount --bind /run/full-pool-lvs "$lvs_target"
if veg restore alpha "$clean" --break-glass >/run/full-pool-refused 2>&1; then exit 1; fi
umount "$lvs_target"
cat /run/full-pool-refused
grep -q POOL-REFUSED /run/full-pool-refused
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
test ! -e "$journal/restore.json"
incus exec ws-alpha -- sha256sum /root/current /workspace/current > /run/full-pool-hashes
cmp /run/current-hashes /run/full-pool-hashes
echo 'RESTORE-FULL-POOL PASS: injected 90% metadata refuses before stop; VM running and both disks unchanged'
# Corrupt only the read-only target response at the API boundary. The saved
# snapshot itself is unchanged. Policy validation must precede stop/rollback.
cp /usr/bin/curl /run/snapshot-policy-real-curl
cat > /run/snapshot-policy-curl <<'POLICY'
#!/bin/bash
set -euo pipefail
if [[ " $* " == *' --request GET '* && ${*: -1} == */instances/ws-alpha/snapshots/* ]]; then
    echo 'injected target guestapi=true' > /run/snapshot-policy-injected
    /run/snapshot-policy-real-curl "$@" | jq '.metadata.config["security.guestapi"]="true"'
else
    exec /run/snapshot-policy-real-curl "$@"
fi
POLICY
chmod 755 /run/snapshot-policy-curl
mount --bind /run/snapshot-policy-curl /usr/bin/curl
if veg restore alpha "$clean" --break-glass >/run/target-policy-refused 2>&1; then exit 1; fi
umount /usr/bin/curl
cat /run/target-policy-refused
grep -q 'security.guestapi' /run/target-policy-refused
test -s /run/snapshot-policy-injected
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
test ! -e "$journal/restore.json"
incus exec ws-alpha -- sha256sum /root/current /workspace/current > /run/target-policy-hashes
cmp /run/current-hashes /run/target-policy-hashes
echo 'RESTORE-TARGET-POLICY PASS: injected unsafe saved config refused before stop; disks unchanged'
# Host-only synthetic token; never log it or write it into Incus configuration.
python3 - <<'TOKENS'
import json, socket, pathlib
with socket.socket(socket.AF_UNIX) as s:
    s.connect('/var/lib/vegetableos/broker/control.sock')
    s.sendall(b'{"command":"issue","workspace":"alpha","task":"restore-test","ttl":3600}\n')
    token = json.loads(s.makefile().readline())['result']
pathlib.Path('/run/old-task-token').write_text(token)
TOKENS
approved_restore alpha "$clean" | tee /run/restored
grep -q "Restore rolls back this workspace's local disks and the instance's own Incus configuration and devices to the snapshot." /run/restored
grep -q 'does not undo pushes, messages, spend or anything outside the VM' /run/restored
pre=$(awk '/PRE-RESTORE-SNAPSHOT:/ {print $2}' /run/restored)
[[ -n $pre && $(incus list ws-alpha --format json | jq -r '.[0].status') == Stopped ]]
incus query "/1.0/instances/ws-alpha/snapshots/$pre"
incus query "/1.0/storage-pools/workspaces/volumes/custom/ws-alpha/snapshots/$pre"
test ! -e "$journal/broker-refresh-required"
test "$(stat -c %a "$journal/broker-tokens.json")" == 600
python3 - <<'TOKENS'
import json, pathlib, urllib.request, urllib.error
old = pathlib.Path('/run/old-task-token').read_text()
import subprocess
new = json.loads(subprocess.check_output(['veg-node','workspace','take-broker-tokens','alpha']))['restore-test']
assert not pathlib.Path('/var/lib/vegetableos/snapshots/alpha/broker-tokens.json').exists()
assert old != new
for token, expected in [(old, 401), (new, 200)]:
    req = urllib.request.Request('http://127.0.0.1:8444/v1/models', headers={'Authorization': 'Bearer ' + token})
    try:
        status = urllib.request.urlopen(req, timeout=5).status
    except urllib.error.HTTPError as e:
        status = e.code
    assert status == expected, (status, expected)
pathlib.Path('/run/new-task-token').write_text(new)
TOKENS
# Durably pause the task with the same broker library while stopped (budgets were removed in #VOBP9T61).
kill "$fixture_broker"
wait "$fixture_broker" || :
restore-authenticator pause /etc/vegetableos/broker/config.json /run/new-task-token
/run/itest-broker/veg-broker /etc/vegetableos/broker/config.json > /run/itest-broker/broker.log 2>&1 &
fixture_broker=$!
for _ in {1..50}; do
    veg-node control paused-tasks > /run/paused-tasks.json 2>/dev/null && break
    sleep .1
done
jq -e 'index("restore-test") != null' /run/paused-tasks.json
echo 'RESTORE-TOKEN PASS: old token refused; new token works; private host delivery file'
veg-node control prepare-clear-pause restore-test > /run/unpause-pending.json
restore-authenticator sign /run/test-owner.pem /run/unpause-pending.json > /run/unpause-assertion.json
jq -n --slurpfile p /run/unpause-pending.json --slurpfile a /run/unpause-assertion.json '{operation:$p[0].operation,assertion:$a[0].assertion}' > /run/unpause-body.json
veg-node control apply "$(cat /run/unpause-body.json)"
veg-node control paused-tasks > /run/paused-tasks.json
jq -e 'index("restore-test") == null' /run/paused-tasks.json
if veg-node control apply "$(cat /run/unpause-body.json)" >/run/unpause-replay-refused 2>&1; then exit 1; fi
echo 'RESTORE-UNPAUSE PASS: node-issued passkey operation accepted once; replay refused'
test ! -e "$journal/restore.json"
veg-node workspace start alpha
ready
incus exec ws-alpha -- sha256sum /root/restore-proof/file /workspace/restore-proof/file | tee /run/restored-hashes
cmp /run/expected-hashes /run/restored-hashes
echo 'RESTORE-HASHES PASS: find -delete undone on root AND custom workspace disk'
approved_restore alpha "$pre" | tee /run/restored-pre
veg-node workspace start alpha
ready
incus exec ws-alpha -- sh -ec 'test ! -f /root/restore-proof/file; test ! -f /workspace/restore-proof/file; sha256sum /root/current /workspace/current' > /run/pre-hashes
cmp /run/current-hashes /run/pre-hashes
echo 'RESTORE-PRE-SNAPSHOT PASS: restoring the pre-restore pair recovers deleted state on both disks'
# Accelerate only the timer's runtime test override, never the shipped schedule.
mkdir -p /run/systemd/system/vegetableos-snapshots.timer.d
cat > /run/systemd/system/vegetableos-snapshots.timer.d/test.conf <<'TIMER'
[Timer]
OnCalendar=
OnActiveSec=2s
Persistent=false
TIMER
systemctl daemon-reload
fire_timer() {
    systemctl stop vegetableos-snapshots.timer
    before=$(journalctl -u vegetableos-snapshots.service --no-pager -o cat | grep -c 'SNAPSHOT-CREATED:' || :)
    systemctl start vegetableos-snapshots.timer
    for _ in {1..240}; do
        after=$(journalctl -u vegetableos-snapshots.service --no-pager -o cat | grep -c 'SNAPSHOT-CREATED:' || :)
        if (( after > before )) && [[ $(systemctl show vegetableos-snapshots.service -p ActiveState --value) == inactive ]]; then break; fi
        sleep 1
    done
    (( after > before ))
    systemctl stop vegetableos-snapshots.timer
    journalctl -u vegetableos-snapshots.service --no-pager -o cat
    [[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
}
fire_timer
journalctl -u vegetableos-snapshots.service --no-pager -o cat | grep 'SNAPSHOT-PAUSE:'
veg-node workspace snapshots alpha | tee /run/snapshots
crash=$(awk '$2 == "Crash" {print $1}' /run/snapshots | tail -1)
[[ -n $crash ]]
incus query "/1.0/instances/ws-alpha/snapshots/$crash"
incus query "/1.0/storage-pools/workspaces/volumes/custom/ws-alpha/snapshots/$crash"
echo 'RESTORE-TIMER PASS: oneshot fired by timer; crash pair complete; VM resumed; pause above'
# A process killed after marking the capture ready but before unfreeze has no
# pending record. Only its durable marker permits tick to resume it.
printf %s "$crash" > "$journal/frozen-by-capture"
sync -f "$journal/frozen-by-capture"
sync -f "$journal"
incus pause ws-alpha
veg-node workspace snapshot-tick | tee /run/no-pending-recovery
grep -q 'no pending capture' /run/no-pending-recovery
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
test ! -e "$journal/frozen-by-capture"
echo 'RESTORE-NO-PENDING-RECOVERY PASS: capture-owned frozen VM with ready journal resumed; marker cleared'
# An operator pause has no capture marker. Tick must leave it frozen, including
# when the journal contains complete captures, and emit a distinct alert.
incus pause ws-alpha
if veg-node workspace snapshot-tick >/run/operator-frozen 2>&1; then exit 1; fi
cat /run/operator-frozen
grep -q SNAPSHOT-FROZEN-UNOWNED /run/operator-frozen
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Frozen ]]
incus start ws-alpha
echo 'RESTORE-OPERATOR-FREEZE PASS: unowned pause left frozen with distinct alert; explicit operator resumed it'
# A killed capture before the first snapshot request is safe to resume on tick.
recovery=crash-$(date +%s)-42
printf %s "$recovery" > "$journal/frozen-by-capture"
sync -f "$journal/frozen-by-capture"
sync -f "$journal"
incus pause ws-alpha
jq -n --arg name "$recovery" --argjson created "$(date +%s)" '{snapshot:{name:$name,kind:"crash",created:$created},ready:false,mutation_started:false}' > "$journal/$recovery.json"
veg-node workspace snapshot-tick | tee /run/recovered
grep -q SNAPSHOT-RECOVERED /run/recovered
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
test ! -e "$journal/$recovery.json"
echo 'RESTORE-CAPTURE-RECOVERY PASS: frozen pre-mutation capture resumed and journal cleared'
printf %s "$recovery" > "$journal/frozen-by-capture"
sync -f "$journal/frozen-by-capture"
sync -f "$journal"
incus pause ws-alpha
jq -n --arg name "$recovery" --argjson created "$(date +%s)" '{snapshot:{name:$name,kind:"crash",created:$created},ready:false,mutation_started:true}' > "$journal/$recovery.json"
if veg-node workspace snapshot-tick >/run/frozen 2>&1; then exit 1; fi
cat /run/frozen
grep -q SNAPSHOT-FROZEN /run/frozen
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Frozen ]]
if veg-node workspace start alpha >/run/pending-start 2>&1; then exit 1; fi
grep -q 'incomplete snapshot pair' /run/pending-start
# Test fixture knows no POST was sent; production deliberately cannot assume it.
rm "$journal/$recovery.json" "$journal/frozen-by-capture"
curl -q --silent --show-error --noproxy '*' --unix-socket /run/incus/unix.socket \
    --request PUT --header 'Content-Type: application/json' \
    --data-raw '{"action":"unfreeze","timeout":120,"force":false,"stateful":false}' \
    http://localhost/1.0/instances/ws-alpha/state | jq -e '.type == "async" or .type == "sync"'
for _ in {1..30}; do
    [[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]] && break
    sleep 1
done
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
echo 'RESTORE-CAPTURE-BLOCK PASS: uncertain frozen capture alerted and blocked start'
veg-node workspace stop alpha
# Exercise the real 64-pair production cap, not a reduced test cap.
snapshot_count() {
    awk '
        $1 == "NAME" && $2 == "KIND" && $3 == "CREATED_UNIX" { headers++; next }
        headers && NF { if (NF < 4 || $2 !~ /^(Clean|Crash)$/ || $3 !~ /^[0-9]+$/ || $4 !~ /^[0-9]+$/) bad=1; count++ }
        END { if (headers != 1 || bad) exit 1; print count+0 }
    '
}
now=$(date +%s)
for i in {1..65}; do
    echo $((now+i)) > /run/vegetableos/snapshot-test-clock
    veg-node workspace snapshot alpha > /run/cap-output
    count=$(veg-node workspace snapshots alpha | snapshot_count)
    (( count <= 64 ))
 done
[[ $count == 64 ]]
echo 'RESTORE-COUNT-CAP PASS: 65 additional captures; count checked after each; final count 64'
# A release binary cannot read the debug-only test clock, even inside QEMU.
echo $((now+8*86400)) > /run/vegetableos/snapshot-test-clock
veg-node-release workspace snapshot alpha | tee /run/release-clock
release_created=$(awk '/SNAPSHOT-CREATED:/ {sub(/created=/,"",$5); print $5}' /run/release-clock)
(( release_created >= now && release_created < now+86400 ))
echo 'RESTORE-RELEASE-CLOCK PASS: shipped release ignored future debug-only clock file'
newest=$(veg-node workspace snapshots alpha | awk '$2 == "Clean" {name=$1} END {print name}')
veg-node workspace start alpha
ready
fire_timer
veg-node workspace snapshots alpha | tee /run/expired
[[ $(snapshot_count < /run/expired) == 2 ]]
grep -q "^$newest Clean " /run/expired
echo 'RESTORE-EXPIRY PASS: scheduled tick pruned aged pairs; newest expired clean protected; one fresh crash'
rm /run/vegetableos/snapshot-test-clock
veg-node workspace stop alpha
# Fail the real Incus volume rollback, after the instance rollback, by replacing
# only that request's restore name. The wrapper is confined to this disposable
# node; neither target snapshot is deleted, so retention can be checked exactly.
target=$newest
cp /usr/bin/curl /run/restore-real-curl
cat > /run/fault-curl <<'FAULT'
#!/bin/bash
set -euo pipefail
args=("$@")
if [[ " $* " == *' --request PUT '* && ${args[-1]} == http://localhost/1.0/storage-pools/workspaces/volumes/custom/ws-alpha ]]; then
    echo 'volume PUT redirected to missing-injected-rollback' > /run/volume-fault-injected
    for ((i=0; i<${#args[@]}; i++)); do
        if [[ ${args[i]} == --data-raw ]]; then args[i+1]='{"restore":"missing-injected-rollback"}'; break; fi
    done
fi
exec /run/restore-real-curl "${args[@]}"
FAULT
chmod 755 /run/fault-curl
mount --bind /run/fault-curl /usr/bin/curl
if veg restore alpha "$target" --break-glass >/run/rollback-fault 2>&1; then exit 1; fi
umount /usr/bin/curl
cat /run/rollback-fault
grep -q Incus /run/rollback-fault
grep -q missing-injected-rollback /run/volume-fault-injected
pre_fault=$(jq -r .pre_restore "$journal/restore.json")
[[ $(jq -r .target "$journal/restore.json") == "$target" ]]
if veg-node workspace start alpha >/run/barrier-start 2>&1; then exit 1; fi
grep -q 'restore recovery required' /run/barrier-start
if veg-node workspace snapshot alpha >/run/barrier-capture 2>&1; then exit 1; fi
grep -q 'restore recovery required' /run/barrier-capture
# Make all pairs expired: the barrier must still pin target AND pre-restore.
echo $((now+16*86400)) > /run/vegetableos/snapshot-test-clock
veg-node workspace snapshots alpha > /run/before-barrier-tick
if veg-node workspace snapshot-tick >/run/barrier-tick 2>&1; then exit 1; fi
cat /run/barrier-tick
grep -q 'restore recovery required' /run/barrier-tick
veg-node workspace snapshots alpha > /run/after-barrier-tick
cmp /run/before-barrier-tick /run/after-barrier-tick
for name in "$target" "$pre_fault"; do
    incus query "/1.0/instances/ws-alpha/snapshots/$name"
    incus query "/1.0/storage-pools/workspaces/volumes/custom/ws-alpha/snapshots/$name"
done
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Stopped ]]
echo 'RESTORE-BARRIER PASS: real volume PUT failed after root rollback; start/capture refused; target and pre-restore pairs survive expired tick'
# Explicit fixture recovery: operator retains both pairs, then restores the pre
# state through the normal CLI. Never add an automatic barrier bypass.
rm /run/vegetableos/snapshot-test-clock "$journal/restore.json"
approved_restore alpha "$pre_fault"
test ! -e "$journal/restore.json"
echo 'RESTORE-BARRIER-CLEAR PASS: successful rollback clears barrier'
# Fail token persistence at the real filesystem boundary after rollback.
mkdir /var/lib/vegetableos/broker/tokens.new
if veg restore alpha "$pre_fault" --break-glass >/run/reissue-failed 2>&1; then exit 1; fi
grep -q 'broker token re-issue failed; workspace stays blocked' /run/reissue-failed
test -f "$journal/broker-refresh-required"
test -f "$journal/restore.json"
if veg-node workspace start alpha >/run/reissue-start-refused 2>&1; then exit 1; fi
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Stopped ]]
echo 'RESTORE-REISSUE-FAIL PASS: failed persistence keeps workspace stopped and blocked'
rmdir /var/lib/vegetableos/broker/tokens.new
# Disposable fixture cleanup only, after retaining failure evidence.
rm "$journal/restore.json" "$journal/broker-refresh-required"
veg-node workspace delete alpha
[[ $(incus list --format json | jq length) == 0 ]]
[[ $(incus storage volume list workspaces --format json | jq '[.[] | select(.type != "image")] | length') == 0 ]]
incus image delete "ubuntu-26.04-$version"
incus network delete vegbr-ws
# Retained receiver ledgers are outside disposable workspace fixtures.
publisher_lvs=$(lvs --noheadings -o lv_name,lv_tags 2>/dev/null) || exit 1
if printf '%s' "$publisher_lvs" | grep -Eq 'veg-publisher-|vegetableos[.]publisher'; then
  echo 'REFUSED: retained publisher storage; export and manually remove it first' >&2
  exit 1
fi
incus storage delete workspaces
! vgs veg-workspaces >/dev/null 2>&1
nft delete table bridge veg_workspace
nft delete table inet veg_workspace
nft delete table arp veg_workspace
systemctl stop incus.service incus.socket
echo 'RESTORE-CLEANUP PASS: scratch VM, all snapshots, disks, image, pool and bridge removed'
echo RESTORE-SUITE-COMPLETE
