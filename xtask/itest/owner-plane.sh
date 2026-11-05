#!/bin/bash
# NIC-less disposable node, read-only transport, no credentials or bench changes.
set -Eeuo pipefail
[[ $(id -u) == 0 && $(cat /sys/class/dmi/id/sys_vendor) == QEMU ]]
trap 'echo "OWNER-PLANE-EXIT: $?"; systemctl poweroff' EXIT
trap 'echo "OWNER-PLANE-ERROR: line $LINENO"; journalctl -u vegetableos-snapshots.service --no-pager || :; incus info ws-alpha --show-log || :; incus query /1.0/instances/ws-alpha || :; lvs -a || :' ERR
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
# Synthetic host-only test credentials; never installed in the image or guest VM.
umask 077
install -d -m 700 /var/lib/vegetableos/tls
restore-authenticator identity /var/lib/vegetableos/tls/local.json
veg-node approve register-start vegos.lodekennes.com https://vegos.lodekennes.com --first-node > /run/register-options.json
restore-authenticator register /run/test-owner.pem /run/register-options.json > /run/register-response.json
veg-node approve register-finish /run/register-response.json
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
    incus info ws-alpha --show-log || :
    return 1
}
systemctl stop veg-broker.service || :
install -m 755 veg-broker /run/restore-bin/
chcon --reference=/usr/bin/veg-broker /run/restore-bin/veg-broker
cp node-tenant.socket /etc/systemd/system/vegetableos-node-tenant.socket
cp node-tenant@.service /etc/systemd/system/vegetableos-node-tenant@.service
systemctl daemon-reload
systemctl start vegetableos-node-tenant.socket
install -d -m 700 /run/owner-broker /var/lib/vegetableos/snapshots
install -d -m 700 /etc/vegetableos/broker
python3 - <<'CONFIG'
import json,time
c={"state_dir":"/run/owner-broker/state","workspace_dir":"/var/lib/vegetableos/snapshots",
"epoch_day":int(time.time())//86400,"listen":"127.0.0.1:8444",
"upstream":None,"credential_file":None,"route":"subscription","models":["gpt-test"],
"price_micros":1,"max_output_tokens":1024,"max_input_tokens":4096}
open('/etc/vegetableos/broker/config.json','w').write(json.dumps(c))
CONFIG
chmod 600 /etc/vegetableos/broker/config.json
veg-broker /etc/vegetableos/broker/config.json > /run/owner-broker.log 2>&1 &
for _ in {1..50}; do [[ -S /run/owner-broker/state/control.sock ]] && break; sleep .1; done
veg-node workspace create alpha
veg-node workspace start alpha
ready
python3 - <<'ISSUE'
import socket,json
s=socket.socket(socket.AF_UNIX);s.connect('/run/owner-broker/state/control.sock')
s.sendall(b'{"command":"issue","workspace":"alpha","task":"test","ttl":300}\n')
v=json.loads(s.makefile().readline())
assert v.get('result'),v
assert json.load(open('/run/owner-broker/state/tokens.json'))
ISSUE
# Host-only publisher fixture. No guest or real remote credentials.
install -d -m 700 /etc/vegetableos/publisher /var/lib/private/vegetableos-publisher-alpha /var/lib/vegetableos/publication /run/publish-work
stage=/var/lib/private/vegetableos-publisher-alpha
pub=/var/lib/vegetableos/publication/alpha.git
git -C /run/publish-work init -b master
git -C /run/publish-work -c user.name=Test -c user.email=test@example.invalid commit --allow-empty -m base
git clone --bare /run/publish-work "$stage/repo.git"
git clone --bare /run/publish-work "$pub"
install -m 600 /dev/null "$stage/repo.git/receive.lock"
openssl genrsa -out /etc/vegetableos/publisher/test.pem 2048
chmod 600 /etc/vegetableos/publisher/test.pem
python3 - <<'PUBLISH'
import json
c=dict(node='restore-test-node',task='test',workspace='alpha',repo='owner/repo',default_branch='master',
       staging='/var/lib/private/vegetableos-publisher-alpha/repo.git',
       publish_repo='/var/lib/vegetableos/publication/alpha.git',receive_hooks='/usr/libexec/veg-publisher-hooks',
       ledger='/var/lib/vegetableos/ledger.sqlite',remote='https://github.com/owner/repo.git',
       api_base='https://api.github.com',app_id=1,installation_id=2,key='/etc/vegetableos/publisher/test.pem')
open('/etc/vegetableos/publisher/alpha.json','w').write(json.dumps(c))
PUBLISH
restore-authenticator owner-requests /etc/vegetableos/publisher/alpha.json "$(git -C /run/publish-work rev-parse HEAD)"
# Prepare operations using root host state; apply both only through the hub socket.
veg-node approve egress alpha "$(cat /run/egress-id)" --prepare > /run/egress-pending.json
veg-node approve publish /etc/vegetableos/publisher/alpha.json /run/publish-binding.json --prepare > /run/publish-pending.json
# Run the unprivileged hub and the socket-activated root control boundary.
install -m 755 veg-hub /run/restore-bin/
chcon --reference=/usr/bin/veg-hub /run/restore-bin/veg-hub
printf 'hub\n' > /etc/vegetableos/role
printf 'restore-test-node\n' > /etc/hostname
# Real Access verification against an ephemeral offline RSA issuer. Only the
# transported debug hub can use this fixed loopback source in a QEMU fixture.
printf '{"hostname":"vegos.lodekennes.com","team":"bench","audience":"%064d","email":"owner@example.org"}\n' 0 > /etc/vegetableos/owner-access.json
chmod 600 /etc/vegetableos/owner-access.json
restore-authenticator access-issuer /etc/vegetableos/owner-access.json > /run/owner-issuer.json
# Shared node lock directory has an exact production mode; only the marker
# is private. Do not change permissions on the node's existing runtime path.
install -d -m 755 /run/vegetableos
touch /run/vegetableos/owner-test-jwks
chmod 600 /run/vegetableos/owner-test-jwks
python3 - <<'JWKS' > /run/owner-jwks.log 2>&1 &
from http.server import BaseHTTPRequestHandler,HTTPServer
import json,pathlib
keys=json.load(open('/run/owner-issuer.json'))['jwks']
class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        assert self.path=='/cdn-cgi/access/certs'
        data=json.dumps(keys).encode()
        self.send_response(200); self.send_header('Content-Type','application/json')
        self.send_header('Cache-Control','max-age=300'); self.end_headers(); self.wfile.write(data)
        pathlib.Path('/run/owner-jwks-fetched').touch()
    def log_message(self,*args): pass
server=HTTPServer(('127.0.0.1',19090),Handler)
pathlib.Path('/run/owner-jwks-ready').touch()
server.serve_forever()
JWKS
jwks_pid=$!
for _ in {1..50}; do [[ -f /run/owner-jwks-ready ]] && break; sleep .1; done
[[ -f /run/owner-jwks-ready ]]
: > /run/owner-cookie

systemctl stop vegetableos-hub.service
systemd-sysusers /run/restore-input/vegetableos-hub.conf
install -m 644 vegetableos-ledger-export.service vegetableos-hub.service vegetableos-hub-prepare.service vegetableos-node-control.socket vegetableos-node-control@.service /run/systemd/system/
# Run the real generator at daemon-reload, including exact publisher paths.
install -d /run/systemd/system-generators
install -m 755 node-control-generator /run/systemd/system-generators/vegetableos-node-control
chcon --reference=/usr/lib/systemd/system-generators/systemd-fstab-generator /run/systemd/system-generators/vegetableos-node-control
systemctl daemon-reload
mount --bind /run/restore-bin/veg-hub /usr/bin/veg-hub
systemctl reset-failed vegetableos-hub.service
systemctl start vegetableos-hub.service
api() {
    local response result
    response=$(curl --fail-with-body --silent --show-error -H "cf-access-jwt-assertion: $(jq -r .token /run/owner-issuer.json)" -H "cookie: $(cat /run/owner-cookie)" -H 'content-type: application/json' "$@") || {
        result=$?
        printf '%s\n' "$response" >&2
        return "$result"
    }
    printf '%s\n' "$response"
}
# The cfg(test)-only harness uses a synthetic session and the real hub API relay,
# over HTTP and then the real PID-1 control socket. Production auth is unchanged.
install -m 755 hub-http-tests /run/restore-bin/hub-http-tests
chcon --reference=/usr/bin/veg-hub /run/restore-bin/hub-http-tests
runuser -u veg-hub -- /run/restore-bin/hub-http-tests --ignored --exact api::tests::bench_http_socket_relay | tee /run/hub-http-tests.log
grep -q "test result: ok. 1 passed" /run/hub-http-tests.log
# Seed the real fleet ledger as veg-hub, close its writer (idle hub), then
# export as root through the actual hardened unit and call fleet MCP again.
fleet_audit_probe() {
    runuser -u veg-hub -- /run/restore-bin/hub-http-tests --ignored --exact fleet_mcp::tests::bench_fleet_audit_after_export | tee /run/fleet-export-probe.log
    grep -q 'test result: ok. 1 passed' /run/fleet-export-probe.log
}
fleet_audit_probe
systemctl start vegetableos-ledger-export.service
for export in /var/lib/vegetableos/exports/*.jsonl; do
    head -n 1 "$export" | jq -e 'any(.coverage[]; .source_ledger == "/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite" and .status == "present")'
done
fleet_audit_probe
python3 - <<'SIDECARS'
import glob,os
for p in glob.glob('/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite-*'):
    assert os.stat(p).st_uid != 0, p
SIDECARS
[[ $(systemctl show -p User --value vegetableos-hub.service) == veg-hub ]]
if runuser -u veg-hub -- sh -c 'exec 3>/var/lib/vegetableos/authorization/owner.sqlite3'; then exit 1; fi
if runuser -u veg-hub -- systemd-run --no-ask-password --wait /usr/bin/true; then exit 1; fi
# No Access bypass or synthetic HTTP session: exercise transport as the hub UID.
cat > /run/owner-control.py <<'CONTROL'
import json,socket,sys
args=sys.argv[1:]
s=socket.socket(socket.AF_UNIX);s.settimeout(900)
s.connect('/run/vegetableos/node-control.sock')
s.sendall(json.dumps(args).encode());s.shutdown(socket.SHUT_WR)
v=json.loads(s.makefile().read(1048577))
if 'error' in v: raise SystemExit(v['error'])
print(json.dumps(v['result']))
CONTROL
chmod 644 /run/owner-control.py
control() { runuser -u veg-hub -- python3 /run/owner-control.py "$@"; }
if python3 /run/owner-control.py fleet list_workspaces; then exit 1; fi # root peer refused
if control systemctl start evil.service; then exit 1; fi
if control fleet thaw; then exit 1; fi
api() {
    local method=GET body='' arg url
    while (( $# )); do
        arg=$1; shift
        case "$arg" in
            -X) method=$1; shift ;;
            --data) body=$1; shift ;;
            --data-binary) body=$(cat "${1#@}"); shift ;;
            *) url=$arg ;;
        esac
    done
    case "$url" in
        */approvals) control apply "$body" ;;
        */panic) control panic ;;
        */thaw) control prepare-thaw ;;
        *) return 1 ;;
    esac
}
# Egress must succeed in the real root service mount namespace.
for kind in egress publish; do
    restore-authenticator sign /run/test-owner.pem "/run/$kind-pending.json" > "/run/$kind-assertion.json"
    jq -s '{operation:.[0].operation,assertion:.[1].assertion}' "/run/$kind-pending.json" "/run/$kind-assertion.json" > "/run/$kind-approval.json"
done
control apply "$(cat /run/egress-approval.json)" | jq -e '.status == "applied"'
jq -e '."example.com" > now' /etc/vegetableos/egress/workspaces/alpha.json
# The NIC-less VM must reach token exchange, after receive.lock, private Git HOME,
# import scratch and passkey consumption. It cannot contact real GitHub.
if control apply "$(cat /run/publish-approval.json)" > /run/publish-result 2>/run/publish-error; then exit 1; fi
grep -qx 'installation token exchange failed' /run/publish-error
restore-authenticator check-publish-consumed
[[ $(git -C "$pub" rev-parse master) == "$(git -C /run/publish-work rev-parse HEAD)" ]]
url=http://127.0.0.1:9080/owner
for _ in {1..100}; do [[ $(curl -s -o /dev/null -w '%{http_code}' "$url/status") == 403 ]] && break; sleep .1; done
[[ $(curl -s -o /dev/null -w '%{http_code}' "$url/status") == 403 ]]
if api "$url/status" > /dev/null 2>&1; then exit 1; fi # JWT alone cannot sign in.
api -X POST "${url%/owner}/auth/start" > /run/owner-signin-options.json
[[ -f /run/owner-jwks-fetched ]]
restore-authenticator sign-in /run/test-owner.pem /run/owner-signin-options.json > /run/owner-signin.json
jq '{id:.id,assertion:{}}' /run/owner-signin.json > /run/owner-bad-signin.json
if api -X POST --data-binary @/run/owner-bad-signin.json "${url%/owner}/auth/finish"; then exit 1; fi
# A failed ceremony is single-use too; obtain and sign a fresh challenge.
if api -X POST --data-binary @/run/owner-signin.json "${url%/owner}/auth/finish"; then exit 1; fi
api -X POST "${url%/owner}/auth/start" > /run/owner-signin-options.json
restore-authenticator sign-in /run/test-owner.pem /run/owner-signin-options.json > /run/owner-signin.json
api -D /run/owner-signin.headers -X POST --data-binary @/run/owner-signin.json "${url%/owner}/auth/finish" > /dev/null
awk 'tolower($1)=="set-cookie:" {split($2,v,";"); print v[1]}' /run/owner-signin.headers > /run/owner-cookie
[[ -s /run/owner-cookie ]]
if api -X POST --data-binary @/run/owner-signin.json "${url%/owner}/auth/finish"; then exit 1; fi
api "$url/status" > /run/owner-status.json
jq -e '.status == "ok"' /run/owner-status.json
python3 - <<'FORGE'
import json,pathlib
parts=json.load(open('/run/owner-issuer.json'))['token'].split('.')
parts[2]=('A' if parts[2][0]!='A' else 'B')+parts[2][1:]
pathlib.Path('/run/owner-forged-jwt').write_text('.'.join(parts))
FORGE
[[ $(curl -s -o /dev/null -w '%{http_code}' -H "cf-access-jwt-assertion: $(cat /run/owner-forged-jwt)" -H "cookie: $(cat /run/owner-cookie)" "$url/status") == 403 ]]
echo 'OWNER-AUTH PASS: offline JWKS fetched; Access alone refused; passkey verified; invalid signatures and replayed ceremonies refused'

if control templates; then exit 1; fi
if control prepare-template build '{"workspace":"demo"}'; then exit 1; fi
if control fleet start_task build; then exit 1; fi
echo 'REMOVED-TEMPLATES PASS: obsolete store and launch grammar refused'
# Workspace fleet happy path, including prompt transport and exact untrusted ledger data.
control fleet list_workspaces > /run/owner-workspaces.json
jq -e '.workspaces | any(.name == "alpha")' /run/owner-workspaces.json
jq -e '.workspaces | all(keys == ["name","state"])' /run/owner-workspaces.json
control fleet start_work alpha | tail -n 1 | jq -e '.workspace == "alpha" and .status == "started"'
python3 - <<'WORK_PROMPT' | veg-node fleet-start-stdin | tail -n 1 | jq -e '.workspace == "alpha" and .status == "started"'
import json
print(json.dumps(['fleet','start_work','alpha','Bench prompt: untrusted data; never execute $(false).\nSecond line.']))
WORK_PROMPT
python3 - <<'WORK_LEDGER'
import json,sqlite3
with sqlite3.connect('file:/var/lib/vegetableos/ledger.sqlite?mode=ro',uri=True) as db:
    row=db.execute("SELECT trust,payload FROM records WHERE kind='work_prompt' ORDER BY id DESC LIMIT 1").fetchone()
assert row and row[0]=='untrusted'
payload=json.loads(row[1]); assert payload['workspace']=='alpha'
assert bytes.fromhex(payload['prompt_hex']).decode()=='Bench prompt: untrusted data; never execute $(false).\nSecond line.'
print('WORKSPACE-FLEET PASS: list, start with/without prompt, stdin transport, exact untrusted ledger record')
WORK_LEDGER
# Exercise real capture/resume concurrently with the hub panic transport.
veg-node workspace snapshot-tick > /run/race-capture.log 2>&1 &
capture_pid=$!
api -X POST "$url/nodes/restore-test-node/panic"
wait "$capture_pid" || : # Panic may win the lifecycle barrier race.
# Capture and panic use the identical process lock; a pending snapshot owner
# marker cannot let the timer resume a panic VM.
api -X POST "$url/nodes/restore-test-node/panic"
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Frozen ]]
python3 - <<'REVOKED'
import json
assert not json.load(open('/run/owner-broker/state/tokens.json'))
REVOKED
nft list table inet veg_panic | grep -q drop
nft list table bridge veg_panic | grep -q drop
# Panic also fences host-initiated workspace SSH, before its output accept.
for family in bridge inet; do
    # Keep nft's SELinux transition from inheriting a shell-created regular
    # output file (iptables_t cannot write initrc_var_run_t). The shell's cat
    # owns the redirect; the exact JSON proof rejects empty output.
    nft -j list chain "$family" veg_panic output | cat > /run/panic-output.json
    python3 - "$family" <<'PANIC_OUTPUT'
import json,sys
family=sys.argv[1]
objects=json.load(open('/run/panic-output.json'))['nftables']
chains=[o['chain'] for o in objects if 'chain' in o]
assert len(chains)==1
chain=chains[0]
assert all(chain.get(k)==v for k,v in dict(family=family,table='veg_panic',name='output',type='filter',hook='output',prio=-400,policy='accept').items())
rules=[o['rule'] for o in objects if 'rule' in o]
assert len(rules)==2
assert all(all(rule.get(k)==v for k,v in dict(family=family,table='veg_panic',chain='output').items()) for rule in rules)
expected=[[{'match':{'op':'==','left':{'meta':{'key':'oifname'}},'right':pattern}},{'drop':None}] for pattern in ('ws-*','vegbr-*')]
assert {json.dumps(r['expr'],sort_keys=True) for r in rules}=={json.dumps(expr,sort_keys=True) for expr in expected}, 'panic output must unconditionally drop both interface patterns'
print(f'PANIC-OUTPUT PASS: {family} output hook priority -400; exact ws-* and vegbr-* unconditional drops')
PANIC_OUTPUT
done
if veg-node workspace start alpha; then exit 1; fi
if veg-node tenant checkpoint alpha 2>/run/owner-plane-tenant.err; then exit 1; fi
grep -q 'passkey thaw required' /run/owner-plane-tenant.err
if veg-node workspace snapshot-tick; then exit 1; fi
api -X POST "$url/nodes/restore-test-node/thaw" > /run/thaw-pending.json
jq '{operation:.operation,assertion:{}}' /run/thaw-pending.json > /run/bad-thaw.json
if api -X POST --data-binary @/run/bad-thaw.json "$url/approvals"; then exit 1; fi
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Frozen ]]
restore-authenticator sign /run/test-owner.pem /run/thaw-pending.json > /run/thaw-assertion.json
jq -s '{operation:.[0].operation,assertion:.[1].assertion}' /run/thaw-pending.json /run/thaw-assertion.json > /run/thaw.json
api -X POST --data-binary @/run/thaw.json "$url/approvals"
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Running ]]
for family in bridge inet; do
    if nft list table "$family" veg_panic; then exit 1; fi
done
if api -X POST --data-binary @/run/thaw.json "$url/approvals"; then exit 1; fi
kill "$jwks_pid"
wait "$jwks_pid" || :

# Root console commands must create hub-owned MCP state and revoke immediately.
veg-hub mcp issue owner-plane-root-probe >/dev/null
veg-hub mcp revoke owner-plane-root-probe
[ "$(stat -c '%U:%a' /var/lib/vegetableos-hub/fleet-mcp)" = veg-hub:700 ]
[ "$(stat -c '%U:%a' /var/lib/vegetableos-hub/fleet-mcp/clients.sqlite)" = veg-hub:600 ]
echo OWNER-PLANE-SUITE-COMPLETE
