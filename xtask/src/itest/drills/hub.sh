# Sourced at the end of owner-plane, after successful signed thaw and replay refusal.
systemctl is-active --quiet vegetableos-hub.service
[[ $(curl --noproxy '*' -sS --max-time 3 -o /dev/null -w '%{http_code}' http://127.0.0.1:9080/owner/status) == 503 ]]
veg-node workspace verify alpha
echo 'HUB-DOWN-CONTROL PASS: hub active and signed thaw succeeded'
# Guest-side L2 probe uses a disposable namespace, since panic freezes the VM.
# Prove the exact destination works before panic; use the same socket afterwards.
ip netns add drill-guest
ip link add ws-drill type veth peer name drill-peer
ip link set ws-drill master vegbr-ws
ip link set ws-drill up
ip link set drill-peer netns drill-guest
ip -n drill-guest link set lo up
ip -n drill-guest link set drill-peer up
ip -n drill-guest addr add 10.231.254.254/16 dev drill-peer
cat > /run/drill-egress.py <<'PYEGRESS'
import socket, sys
try:
    s=socket.create_connection(('10.231.0.1',8444), timeout=2)
except OSError:
    assert sys.argv[1]=='denied', 'positive destination unavailable'
else:
    s.close()
    assert sys.argv[1]=='allowed', 'guest-side egress escaped panic'
PYEGRESS
# The existing broker fixture binds loopback; provide a real guest-side
# listener on the same permitted port as a fence positive control.
python3 -m http.server 8444 --bind 10.231.0.1 > /run/drill-listener.log 2>&1 &
drill_listener=$!
for _ in {1..30}; do
    kill -0 "$drill_listener"
    if ss -ltn | grep -q '10.231.0.1:8444'; then break; fi
    sleep 1
done
ip netns exec drill-guest python3 /run/drill-egress.py allowed
control panic
control prepare-thaw > /run/drill-thaw-pending.json
jq '{operation:.operation,assertion:{}}' /run/drill-thaw-pending.json > /run/drill-bad-thaw.json
systemctl stop vegetableos-hub.service
if systemctl is-active --quiet vegetableos-hub.service; then exit 1; fi
# HTTP owner approval is unavailable, and direct node apply still verifies passkeys.
python3 - <<'HUBSOCKET'
import socket
try:
    socket.create_connection(('127.0.0.1', 9080), timeout=2)
except ConnectionRefusedError:
    pass
else:
    raise AssertionError('owner listener survived hub shutdown')
HUBSOCKET
if control apply "$(cat /run/drill-bad-thaw.json)" > /run/drill-thaw-result 2>&1; then exit 1; fi
grep -Fx 'missing field `id`' /run/drill-thaw-result
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Frozen ]]
for family in inet bridge; do
    nft list table "$family" veg_panic | grep -q drop
done
ip netns exec drill-guest python3 /run/drill-egress.py denied
[[ $(incus list ws-alpha --format json | jq -r '.[0].status') == Frozen ]]
ip netns del drill-guest
ip link del ws-drill
kill "$drill_listener"
veg-node workspace verify alpha
systemctl start vegetableos-hub.service
systemctl is-active --quiet vegetableos-hub.service
echo 'HUB-DOWN-ENFORCEMENT PASS: hub stopped; owner path unavailable; malformed assertion refused; Frozen VM and panic tables persist; guest-side egress denied; workspace fence verified'
