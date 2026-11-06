# Appended after the ENTIRE unchanged egress suite. Its EXIT trap powers off.
set -Eeuo pipefail
alpha_ip=$(veg-node workspace ssh-config alpha)
beta_ip=$(veg-node workspace ssh-config beta)
veg-node workspace verify alpha
/usr/sbin/sshd -T -C user=root,host=localhost,addr=127.0.0.1 | cat > /run/t3-access/root.policy
/usr/sbin/sshd -T -C user=veg-jump,host=localhost,addr=127.0.0.1 | cat > /run/t3-access/jump.policy
incus exec ws-alpha -- /usr/sbin/sshd -T > /run/t3-access/guest.policy
# Positive listener at the forbidden alternate port too, to avoid false negatives.
incus exec ws-alpha -- sh -c 'nohup python3 -u - <<'"'"'PY'"'"' >/run/t3-test-listener.log 2>&1 &
import socketserver,threading
class Echo(socketserver.BaseRequestHandler):
    def handle(self): self.request.sendall(b"t3-test")
for port in (3772,3773,3972,3973):
    s=socketserver.ThreadingTCPServer(("0.0.0.0",port),Echo)
    threading.Thread(target=s.serve_forever,daemon=True).start()
threading.Event().wait()
PY'
for _ in {1..30}; do
    if incus exec ws-alpha -- sh -c 'ss -ltn | grep -q :3973'; then break; fi
    sleep 1
done
ip addr add 10.9.0.1/32 dev lo
# Give the guest a return route to the alternate source, so a broken host SSH admission rule
# would let the handshake complete (and fail the probe below) instead of timing out anyway.
incus exec ws-alpha -- ip route add 10.9.0.1/32 via 10.231.0.1
# Count any IPv4 packet from 10.9.0.1 that reaches the guest during the probes.
incus exec ws-alpha -- sh -c 'rm -f /run/t3-sniff.*; nohup python3 -u - >/run/t3-sniff.log 2>&1 <<'"'"'PY'"'"' &
import socket,time,pathlib
s=socket.socket(socket.AF_PACKET,socket.SOCK_RAW,socket.htons(0x0800)); s.settimeout(0.5)
pathlib.Path("/run/t3-sniff.ready").touch(); seen=0; control=0; end=time.time()+300
while not pathlib.Path("/run/t3-sniff.stop").exists():
    if time.time()>=end:
        pathlib.Path("/run/t3-sniff.deadline").touch(); break
    try: frame=s.recv(65535)
    except socket.timeout: continue
    if frame[26:30]==bytes([10,9,0,1]): seen+=1
    # Positive control: only TCP SYNs from 10.231.0.1 to guest port 22 (the permitted SSH probes
    # starting a handshake), not unrelated broker or proxy traffic from the same address.
    ihl=(frame[14]&0x0f)*4 if len(frame)>14 else 0
    if (frame[26:30]==bytes([10,231,0,1]) and frame[23]==6 and len(frame)>=14+ihl+14
            and int.from_bytes(frame[16+ihl:18+ihl],"big")==22 and frame[14+ihl+13]&0x02): control+=1
pathlib.Path("/run/t3-sniff.count").write_text(f"{seen} {control}\n")
PY'
for _ in {1..30}; do
    if incus exec ws-alpha -- test -e /run/t3-sniff.ready; then break; fi
    sleep 1
done
incus exec ws-alpha -- test -e /run/t3-sniff.ready
python3 - "$alpha_ip" "$beta_ip" <<'PY'
import pathlib,socket,subprocess,sys
alpha,beta=sys.argv[1:]
base=['ssh','-F','/dev/null','-o','BatchMode=yes','-o','IdentitiesOnly=yes','-o','ForwardAgent=no','-o','StrictHostKeyChecking=no','-o','UserKnownHostsFile=/dev/null','-o','ConnectTimeout=3']
def ssh(key,target,*args):
    return subprocess.run(base+['-i','/run/t3-access/'+key,target,*args],capture_output=True,timeout=15)
owner=ssh('owner','ubuntu@'+alpha,'true')
assert owner.returncode==0, (owner.returncode,owner.stderr.decode(errors='replace'))
assert ssh('wrong','ubuntu@'+alpha,'true').returncode!=0
assert ssh('owner','root@'+alpha,'true').returncode!=0
assert ssh('owner','veg-jump@127.0.0.1','true').returncode!=0
# Actual -W jump path: valid target returns guest's SSH banner, others fail.
for host,port,allowed in [(alpha,22,True),(alpha,3773,False),('127.0.0.1',22,False),('10.231.254.254',22,False)]:
    p=subprocess.run(base+['-i','/run/t3-access/owner','-W',f'{host}:{port}','veg-jump@127.0.0.1'],input=b'',capture_output=True,timeout=10)
    assert (b'SSH-2.0-' in p.stdout)==allowed, (host,port)
for host,port,allowed in [('127.0.0.1',3772,False),('127.0.0.1',3773,True),('127.0.0.1',3972,True),('127.0.0.1',3973,False),(alpha,3773,False)]:
    p=subprocess.run(base+['-i','/run/t3-access/owner','-W',f'{host}:{port}','ubuntu@'+alpha],input=b'',capture_output=True,timeout=10)
    assert (b't3-test' in p.stdout)==allowed, (host,port)
p=subprocess.run(base+['-i','/run/t3-access/owner','-o','ExitOnForwardFailure=yes','-N','-R','0:127.0.0.1:3773','ubuntu@'+alpha],capture_output=True,timeout=10)
assert p.returncode!=0
# Effective policies are checked independently of rendered source.
def policy(name):
    return [key.lower()+' '+value for key,value in (line.split(' ',1) for line in pathlib.Path('/run/t3-access/'+name+'.policy').read_text().splitlines())]
for line in ['disableforwarding yes','allowtcpforwarding no','allowagentforwarding no']:
    assert line in policy('root')
for line in ['maxsessions 0','permittty no','forcecommand none','allowtcpforwarding local','allowstreamlocalforwarding no','allowagentforwarding no','x11forwarding no']:
    assert line in policy('jump')
assert 'permitopen '+alpha+':22 '+beta+':22' in policy('jump')
for line in ['permitrootlogin no','passwordauthentication no','kbdinteractiveauthentication no','authenticationmethods publickey','allowtcpforwarding local','allowagentforwarding no','x11forwarding no','allowstreamlocalforwarding no']:
    assert line in policy('guest')
assert 'permitopen '+' '.join(f'127.0.0.1:{p}' for p in range(3773,3973)) in policy('guest')
# The permitted 22 path, alternate source and live alternate ports.
for source,port,allowed in [('10.231.0.1',22,True),('10.9.0.1',22,False),('10.231.0.1',3773,False)]:
    s=socket.socket(); s.settimeout(2); s.bind((source,0))
    try: s.connect((alpha,port)); reached=True
    except OSError: reached=False
    finally: s.close()
    assert reached==allowed,(source,port)
PY
incus exec ws-alpha -- touch /run/t3-sniff.stop
for _ in {1..30}; do
    if incus exec ws-alpha -- test -e /run/t3-sniff.count; then break; fi
    sleep 1
done
# The capture must have run for the whole probe (no deadline) and seen the permitted 10.231.0.1 SSH probe
# (positive control), and must have seen nothing from 10.9.0.1.
if incus exec ws-alpha -- test -e /run/t3-sniff.deadline; then echo 'FAIL: capture deadline hit'; exit 1; fi
read -r sniff_seen sniff_control < <(incus exec ws-alpha -- cat /run/t3-sniff.count)
test "$sniff_control" -gt 0
test "$sniff_seen" = 0
echo "T3-ACCESS-ALTERNATE-SOURCE PASS: return route present; $sniff_control control frames from 10.231.0.1, none from 10.9.0.1"
incus exec ws-alpha -- ip route del 10.9.0.1/32 via 10.231.0.1
ip addr del 10.9.0.1/32 dev lo
# Guest peer cannot reach the other guest's live SSH service.
incus exec ws-beta -- python3 - "$alpha_ip" <<'PY'
import socket,sys
for address in (sys.argv[1], '10.231.0.1'):
    try: socket.create_connection((address,22),2)
    except OSError: pass
    else: raise AssertionError('guest SSH escaped: '+address)
PY
for vm in ws-alpha ws-beta; do
    incus file push /run/workspace-input/public-credential-artifacts.json "$vm/run/"
    incus exec "$vm" -- python3 - /run/public-credential-artifacts.json < /run/workspace-input/t3-credential-scan.py
done
# Deletion removes both jump destinations and nft SSH admission, retaining tombstones.
veg-node workspace stop beta
veg-node workspace delete beta
/usr/sbin/sshd -T -C user=veg-jump,host=localhost,addr=127.0.0.1 | cat > /run/t3-access/deleted.policy
if awk 'tolower($1) == "permitopen" {for (i=2;i<=NF;i++) print $i}' /run/t3-access/deleted.policy | grep -Fx "$beta_ip:22"; then exit 1; fi
nft -j list ruleset > /run/t3-access/deleted.nft.json
if grep -F "\"$beta_ip\"" /run/t3-access/deleted.nft.json; then exit 1; fi
veg-node workspace verify alpha
# Hosts carry no runtime; public owner keys are the only material provisioned.
[[ ! -e /root/.t3/runtime && ! -e /home/veg-jump/.t3/runtime ]]
echo T3-ACCESS-SUITE-COMPLETE
