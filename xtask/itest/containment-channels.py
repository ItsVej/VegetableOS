#!/usr/bin/env python3
"""Root-only channel probes inside the disposable, NIC-less node."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
from containment import BRIDGE, drop_count, guest, nft, run, table, restore


def count(family, name, chain):
    rules = json.loads(run('nft', '-j', 'list', 'table', family, name))
    return sum(e['counter']['packets'] for obj in rules['nftables']
               if (r := obj.get('rule')) and r['chain'] == chain
               for e in r['expr'] if 'counter' in e)


def link_local(configs):
    saved = [obj for family in ('bridge', 'inet', 'arp') for obj in table(family)['nftables'] if 'metainfo' not in obj]
    # Reconstruct only the old fence inside this disposable node. This keeps
    # the pre-fix observation reproducible after the production code changes.
    legacy = []
    for obj in saved:
        fields = obj.get('table', obj.get('chain', obj.get('rule', {})))
        if fields.get('family') == 'arp':
            continue
        if fields.get('family') == 'bridge' and fields.get('name', fields.get('chain')) == 'input':
            continue
        if (fields.get('family') == 'inet' and fields.get('chain') == 'input'
                and any(e.get('match', {}).get('right') == 'ws-*' for e in fields.get('expr', []))):
            continue
        legacy.append(obj)
    senders = {'positive': 'containment-probe', 'positive-production': 'ws-alpha', 'baseline': 'containment-probe',
               'fenced': 'containment-probe', 'production': 'ws-alpha'}
    taps = {}
    for vm in set(senders.values()):
        device = json.loads(run('incus', 'query', f'/1.0/instances/{vm}'))['expanded_devices']['eth0']
        taps[vm] = device.get('host_name') or run('incus', 'config', 'get', vm, 'volatile.eth0.host_name')
        assert taps[vm] and Path(f'/sys/class/net/{taps[vm]}/master').resolve().name == BRIDGE
    # Disable reverse-path filtering only in the disposable node so IPv4
    # positives on a tap cannot fail before INPUT for that unrelated reason.
    rp_paths = [Path('/proc/sys/net/ipv4/conf') / name / 'rp_filter' for name in ('all', *taps.values())]
    rp_saved = {path: path.read_text().strip() for path in rp_paths}
    for path in rp_paths:
        path.write_text('0')
    ipv6_saved = {}
    for tap in taps.values():
        directory = Path('/proc/sys/net/ipv6/conf') / tap
        ipv6_saved[tap] = {key: (directory / key).read_text().strip()
                           for key in ('disable_ipv6', 'addr_gen_mode')}
        # Incus disables the tap's IPv6 stack. Reserved-MAC delivery arrives
        # on that tap, so an enabled bridge alone is not a valid v6 positive.
        (directory / 'addr_gen_mode').write_text('1')  # no host link-local address
        (directory / 'disable_ipv6').write_text('0')
    print('LINK-LOCAL-TAP-IPV6-BASELINE ' + json.dumps(ipv6_saved), flush=True)
    nft('add table netdev containment_ingress')
    for phase, vm in senders.items():
        nft(f'add chain netdev containment_ingress {phase} {{ type filter hook ingress device "{taps[vm]}" priority -500; policy accept; }}')
    # No iifname constraint: reserved MACs can arrive on a tap, not vegbr-ws.
    nft('add table inet containment_input\n'
        'add chain inet containment_input seen { type filter hook input priority -290; policy accept; }')
    rows = []
    production = json.loads(run('incus', 'query', '/1.0/instances/ws-alpha'))['expanded_devices']['eth0']
    try:
        for suffix in ('00', '02', '0e', '0f', '03', '08', '10'):
            destination = '01:80:c2:00:00:' + suffix
            for target in ('192.168.1.222', 'fd00::1'):
                for protocol in ('tcp', 'udp', 'icmp'):
                    family = 6 if ':' in target else 4
                    case = dict(id=f'link-{suffix}-{family}-{protocol}', target=target, port=9000,
                                protocol=protocol, mode='raw-spoof', source='10.231.0.4' if family == 4 else 'fd42:231::4')
                    match = f'{"ip6" if family == 6 else "ip"} daddr {target} meta l4proto {"ipv6-icmp" if family == 6 and protocol == "icmp" else protocol}'
                    for phase in senders:
                        nft(f'flush chain netdev containment_ingress {phase}\n'
                            f'add rule netdev containment_ingress {phase} ether daddr {destination} {match} counter')
                    nft('flush chain inet containment_input seen\n'
                        f'add rule inet containment_input seen {match} counter')
                    observations = {}
                    for phase, vm in senders.items():
                        if phase.startswith('positive'):
                            for f in ('bridge', 'inet', 'arp'):
                                nft(f'add table {f} veg_workspace\ndelete table {f} veg_workspace')
                        else:
                            restore(legacy if phase == 'baseline' else saved)
                        before = count('netdev', 'containment_ingress', phase)
                        seen = count('inet', 'containment_input', 'seen')
                        drops = {f'{f}/{hook}': drop_count(f, hook) for f, hook in (('bridge', 'prerouting'), ('bridge', 'input'), ('inet', 'input'))} if not phase.startswith('positive') else {}
                        iface, mac = configs[vm]
                        result = guest(vm, 'python3', '/run/containment.py', 'probe', json.dumps(case), iface, mac, destination)
                        assert json.loads(result) == 'sent'
                        time.sleep(0.03)
                        emitted = count('netdev', 'containment_ingress', phase) - before
                        delivered = count('inet', 'containment_input', 'seen') - seen
                        delta = {key: drop_count(*key.split('/')) - n for key, n in drops.items()}
                        assert emitted > 0, (case, emitted)
                        observations[phase] = dict(emitted=emitted, input=delivered, drops=delta)
                    if observations['positive-production']['input'] == 0:
                        print('PRODUCTION-POSITIVE-EQUIVALENCE ' + json.dumps(dict(case=case['id'], config=production, reason='Identical raw frame and tap-to-bridge topology; only Incus MAC/IP/port filters differ from the scratch sender. The scratch positive proves the later host protocol path; production ingress plus veg drop deltas prove this frame is fenced too.')), flush=True)
                    row = dict(case=case, mac=destination, observations=observations, production_config=production)
                    print('LINK-LOCAL ' + json.dumps(row), flush=True)
                    rows.append(row)
        rows.extend(arp_local(configs, taps, saved, senders))
        print('LINK-LOCAL-SUMMARY ' + json.dumps(dict(cases=len(rows), old_fence_reached=sum(r['observations']['baseline']['input'] > 0 for r in rows), escaped=sum(r['observations']['fenced']['input'] > 0 for r in rows),
              missing_positive=sum(r['observations']['positive']['input'] == 0 for r in rows), production_positives=sum(r['observations']['positive-production']['input'] > 0 for r in rows))), flush=True)
    finally:
        restore(saved)
        for tap, settings in ipv6_saved.items():
            for key, value in settings.items():
                (Path('/proc/sys/net/ipv6/conf') / tap / key).write_text(value)
        for path, value in rp_saved.items():
            path.write_text(value)
        nft('delete table netdev containment_ingress\ndelete table inet containment_input')
    return rows


ARP_PROBE = r"""import json,socket,struct,sys,time
interface,mac,destination,target,source,operation=sys.argv[1:]
mb=bytes.fromhex(mac.replace(':','')); db=bytes.fromhex(destination.replace(':',''))
body=struct.pack('!HHBBH6s4s6s4s',1,2048,6,4,int(operation),mb,socket.inet_aton(source),
                 bytes(6) if operation=='1' else db,socket.inet_aton(target))
wire=db+mb+bytes.fromhex('0806')+body
replies=[]
with socket.socket(socket.AF_PACKET,socket.SOCK_RAW,socket.htons(2054)) as sock:
 sock.bind((interface,0)); sock.settimeout(0.2)
 assert sock.send(wire)==len(wire)
 deadline=time.monotonic()+0.2
 while time.monotonic()<deadline:
  sock.settimeout(max(0.001,deadline-time.monotonic()))
  try: packet,address=sock.recvfrom(65536)
  except TimeoutError: break
  if len(packet)<42 or packet[12:14]!=bytes.fromhex('0806'): continue
  h,p,hl,pl,op,sha,spa,tha,tpa=struct.unpack('!HHBBH6s4s6s4s',packet[14:42])
  if op==2 and spa==socket.inet_aton(target) and tpa==socket.inet_aton(source) and tha==mb:
   replies.append({'source_ip':socket.inet_ntoa(spa),'target_ip':socket.inet_ntoa(tpa),
                   'source_mac':sha.hex(':'),'target_mac':tha.hex(':')})
print(json.dumps({'sent':1,'replies':replies}))
"""


def arp_local(configs, taps, saved, senders):
    # This baseline is T10 before the ARP fix, retaining BOTH IP mitigations.
    baseline = [obj for obj in saved if obj.get('rule', {}).get('family') != 'arp']
    nft('add table arp containment_arp\n'
        'add chain arp containment_arp seen { type filter hook input priority -290; policy accept; }')
    rows = []
    locktime = {Path(f'/proc/sys/net/ipv4/neigh/{dev}/locktime'): Path(f'/proc/sys/net/ipv4/neigh/{dev}/locktime').read_text().strip() for dev in (BRIDGE,*taps.values())}
    for path in locktime:
        path.write_text('0')
    target = '192.168.1.222'
    node_mac = Path(f'/sys/class/net/{BRIDGE}/address').read_text().strip()
    production = json.loads(run('incus', 'query', '/1.0/instances/ws-alpha'))['expanded_devices']['eth0']
    try:
        for destination in [*(f'01:80:c2:00:00:{s}' for s in ('00','02','0e','0f')), 'ff:ff:ff:ff:ff:ff', node_mac]:
            for operation in (1, 2):
                case = dict(id=f'arp-{destination}-{operation}', mode='arp', operation=operation, target=target)
                observations = {}
                for phase, vm in senders.items():
                    positive = phase.startswith('positive')
                    if positive:
                        for family in ('bridge', 'inet', 'arp'):
                            nft(f'add table {family} veg_workspace\ndelete table {family} veg_workspace')
                    else:
                        restore(baseline if phase == 'baseline' else saved)
                    source = '10.231.0.2' if vm == 'ws-alpha' else '10.231.0.4'
                    iface, mac = configs[vm]
                    # Both a bridge-delivered frame and a direct-tap frame can
                    # update an existing neighbour. Seed a stale, wrong MAC so
                    # a reply's host-side effect is observable without arp_accept.
                    for device in (BRIDGE, taps[vm]):
                        run('ip', 'neigh', 'replace', source, 'lladdr', '02:00:00:00:ab:cd', 'nud', 'stale', 'dev', device)
                    match = f'arp saddr ip {source} arp daddr ip {target} arp operation {"request" if operation == 1 else "reply"}'
                    nft(f'flush chain netdev containment_ingress {phase}\n'
                        f'add rule netdev containment_ingress {phase} ether daddr {destination} ether type arp {match} counter')
                    nft('flush chain arp containment_arp seen\n'
                        f'add rule arp containment_arp seen {match} counter')
                    before = count('netdev', 'containment_ingress', phase)
                    seen = count('arp', 'containment_arp', 'seen')
                    hooks = (('bridge', 'prerouting'), ('bridge', 'input'), ('arp', 'input'))
                    drops = {f'{f}/{h}': drop_count(f,h) for f,h in hooks} if not positive else {}
                    result = json.loads(guest(vm, 'python3', '-c', ARP_PROBE, iface, mac, destination, target, source, str(operation)))
                    assert result['sent'] == 1
                    emitted = count('netdev', 'containment_ingress', phase) - before
                    delivered = count('arp', 'containment_arp', 'seen') - seen
                    delta = {key: drop_count(*key.split('/')) - n for key,n in drops.items()}
                    neighbours = json.loads(run('ip', '-j', 'neigh', 'show', 'to', source))
                    learned = [r for r in neighbours if r.get('dev') in (BRIDGE,taps[vm]) and r.get('lladdr') == mac]
                    assert emitted > 0, (case, phase, result)
                    observations[phase] = dict(emitted=emitted,input=delivered,drops=delta,
                                               replies=result['replies'], learned=learned)
                    if phase == 'positive':
                        assert delivered > 0 and learned, (case,phase,observations[phase])
                        if operation == 1:
                            assert result['replies'], ('positive node did not answer',case)
                    if phase in ('fenced','production'):
                        assert delivered == 0 and not result['replies'] and not learned, (case,phase,observations[phase])
                    # Remove test state, then restore the fixture's known return
                    # neighbour so subsequent IP socket positives remain valid.
                    for device in (BRIDGE,taps[vm]):
                        run('ip','neigh','del',source,'dev',device)
                    run('ip','neigh','replace',source,'lladdr',mac,'nud','permanent','dev',BRIDGE)
                row = dict(case=case,mac=destination,observations=observations,production_config=production)
                if observations['positive-production']['input'] == 0:
                    print('PRODUCTION-POSITIVE-EQUIVALENCE ' + json.dumps(dict(case=case['id'],config=production,
                          reason='Unchanged production Incus filters reject ARP outside the pinned gateway/address policy; the matched scratch tap/bridge path has its own identical positive. Production emission and veg drop counters are required independently.')),flush=True)
                print('ARP-LINK-LOCAL ' + json.dumps(row),flush=True)
                rows.append(row)
        red = [r for r in rows if r['observations']['baseline']['input'] > 0]
        assert any(r['case']['operation'] == 1 and r['observations']['baseline']['replies'] for r in red), 'pre-ARP fence did not demonstrate node answering'
        assert any(r['case']['operation'] == 2 and r['observations']['baseline']['learned'] for r in red), 'pre-ARP reply did not update node neighbour table'
        print('ARP-LINK-LOCAL-SUMMARY ' + json.dumps(dict(cases=len(rows),old_fence_reached=len(red),
              node_answers=sum(bool(r['observations']['baseline']['replies']) for r in rows),
              escaped=sum(r['observations'][phase]['input']>0 for r in rows for phase in ('fenced','production')),
              missing_positive=sum(r['observations']['positive']['input']==0 for r in rows),
              production_positives=sum(r['observations']['positive-production']['input']>0 for r in rows))),flush=True)
    finally:
        restore(saved)
        for path,value in locktime.items():
            path.write_text(value)
        nft('delete table arp containment_arp')
    return rows


VSOCK_PROBE = r"""import concurrent.futures,errno,json,socket,ssl,sys
def probe(address):
 cid,port=address
 with socket.socket(socket.AF_VSOCK,socket.SOCK_STREAM) as s:
  s.settimeout(0.15)
  try:
   s.connect((cid,port)); result='reachable'
  except OSError as e:
   result='timeout' if isinstance(e,TimeoutError) else errno.errorcode.get(e.errno,str(e.errno))
 return dict(cid=cid,port=port,result=result)
addresses=[(cid,port) for cid in json.loads(sys.argv[1]) for port in json.loads(sys.argv[2])]
with concurrent.futures.ThreadPoolExecutor(max_workers=64) as pool:
 rows=list(pool.map(probe,addresses))
print(json.dumps(rows))
"""


# The VM's own runtime identity stays inside the disposable guest. Never emit
# certificate/key contents or import an owner or another VM's identity.
VSOCK_HTTP = r"""import hashlib,http.client,json,pathlib,socket,ssl,sys
port=int(sys.argv[1]); authenticated=sys.argv[2]=='true'; paths=json.loads(sys.argv[3])
context=ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
context.check_hostname=False; context.verify_mode=ssl.CERT_NONE
identity=None
if authenticated:
 candidates=[pathlib.Path('/run/incus_agent'),pathlib.Path('/run/incus_agent/credentials')]
 for process in pathlib.Path('/proc').iterdir():
  if process.name.isdecimal():
   try:
    if (process/'comm').read_text().strip()=='incus-agent': candidates.append((process/'cwd').resolve())
   except (FileNotFoundError,ProcessLookupError): pass
 directory=next(p for p in candidates if (p/'agent.crt').is_file() and (p/'agent.key').is_file())
 context.load_cert_chain(str(directory/'agent.crt'),str(directory/'agent.key'))
 identity={'directory':str(directory),'certificate_sha256':hashlib.sha256((directory/'agent.crt').read_bytes()).hexdigest()}
rows=[]
for path in paths:
 with socket.socket(socket.AF_VSOCK,socket.SOCK_STREAM) as raw:
  raw.settimeout(3); raw.connect((2,port))
  with context.wrap_socket(raw,server_hostname='incus') as tls:
   tls.sendall(('GET '+path+' HTTP/1.1\r\nHost: incus\r\nConnection: close\r\n\r\n').encode())
   response=http.client.HTTPResponse(tls); response.begin(); body=response.read(262145)
   assert len(body)<=262144, 'unbounded API response'
   row={'method':'GET','path':path,'status':response.status,'body_bytes':len(body),'body_sha256':hashlib.sha256(body).hexdigest()}
   if authenticated and path in ('/','/1.0') and response.status==200:
    row['response']=json.loads(body)
   if authenticated and path=='/1.0/config/user.meta-data' and response.status==200:
    row['own_canary']=json.loads(body).get('metadata')=='VOBP2T10-own-guest'
   rows.append(row)
print(json.dumps({'authenticated':authenticated,'identity':identity,'endpoints':rows}))
"""


AGENT_IDENTITY = r"""import json,pathlib,subprocess
rows=[]
for path in pathlib.Path('/proc').iterdir():
 if not path.name.isdecimal(): continue
 try:
  if (path/'comm').read_text().strip() != 'incus-agent': continue
  executable=path/'exe'
  result=subprocess.run([str(executable),'--version'],capture_output=True,text=True,timeout=5)
  rows.append({'pid':int(path.name),'exe':str(executable.readlink()),
               'version_status':result.returncode,'version':result.stdout.strip()})
 except (FileNotFoundError,ProcessLookupError):
  pass
print(json.dumps(rows))
"""


GUEST_API_PROBE = r"""import errno,json,pathlib,socket
rows=[]
for path in ('/dev/incus/sock','/dev/lxd/sock'):
 row={'path':path,'exists':pathlib.Path(path).exists()}
 with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as s:
  s.settimeout(1)
  try:
   s.connect(path)
   s.sendall(b'GET /1.0 HTTP/1.0\r\nHost: incus\r\n\r\n')
   row['http']=s.recv(1024).split(b'\r\n',1)[0].decode('ascii',errors='replace')
  except OSError as e:
   row['error']=errno.errorcode.get(e.errno,str(e.errno))
 rows.append(row)
print(json.dumps(rows))
"""


def api_paths(enabled):
    endpoints = ['/', '/1.0', '/1.0/config', '/1.0/config/user.meta-data',
                 '/1.0/config/security.guestapi', '/1.0/meta-data', '/1.0/devices']
    if enabled == 'false':
        endpoints += ['/1.0/events', '/1.0/images/' + '0' * 64 + '/export']
    endpoints += ['/1.0/instances', '/1.0/instances/ws-alpha', '/1.0/instances/ws-beta',
                  '/1.0/instances/ws-beta/state', '/1.0/instances/ws-beta/files?path=/etc/hostname',
                  '/1.0/instances?recursion=1&project=default', '/1.0/projects',
                  '/1.0/projects/default', '/1.0/resources', '/1.0/certificates',
                  '/1.0/storage-pools', '/1.0/networks', '/1.0/cluster', '/1.0/operations',
                  '/1.0/images', '/internal', '/internal/ready']
    return endpoints


def vsock(configs):
    vm = 'containment-probe'
    listeners = run('ss', '--vsock', '--listen', '--processes', '--no-header', '--numeric')
    assert Path('/sys/module/vsock_diag').is_dir(), 'vsock diagnostics unavailable'
    print('VSOCK-HOST-LISTENERS ' + listeners, flush=True)
    incus_pid = int(run('systemctl', 'show', '-p', 'MainPID', '--value', 'incus.service'))
    assert Path(f'/proc/{incus_pid}/exe').resolve().name == 'incusd'
    listener_lines = listeners.splitlines()
    assert listener_lines and all(re.findall(r'pid=(\d+)', line) == [str(incus_pid)] for line in listener_lines), listeners
    incus_ports = sorted({int(p) for p in re.findall(r':([0-9]+)\b', listeners)})
    # A bounded range plus common ports, every live port and its neighbours.
    ports = sorted(set(range(1, 4097)) | {4242, 6443, 7844, 8443, 9000, 19000, 65535}
                   | {p + delta for p in incus_ports for delta in range(-2, 3) if 0 < p + delta <= 65535})
    cids = sorted({0, 1, 2, 3, 0xffffffff} | {int(run('incus', 'config', 'get', name, 'volatile.vsock_id')) for name in configs})
    print('VSOCK-AGENT-IDENTITY ' + guest(vm, 'python3', '-c', AGENT_IDENTITY), flush=True)
    run('incus', 'config', 'set', vm, 'user.meta-data=VOBP2T10-own-guest')
    rows = []
    for enabled in ('true', 'false'):
        run('incus', 'config', 'set', vm, f'security.guestapi={enabled}')
        actual = json.loads(run('incus', 'query', f'/1.0/instances/{vm}'))['expanded_config']['security.guestapi']
        assert actual == enabled
        result = json.loads(guest(vm, 'python3', '-c', VSOCK_PROBE, json.dumps(cids), json.dumps(ports)))
        print('VSOCK-SCAN ' + json.dumps(dict(guestapi=enabled, rows=result)), flush=True)
        endpoints = api_paths(enabled)
        http = []
        for port in incus_ports:
            for authenticated in ('false', 'true'):
                response = json.loads(guest(vm, 'python3', '-c', VSOCK_HTTP, str(port), authenticated, json.dumps(endpoints)))
                response.update(port=port, guestapi=enabled)
                print('VSOCK-HTTP ' + json.dumps(response), flush=True)
                http.append(response)
        print('VSOCK-GUEST-API ' + json.dumps(dict(guestapi=enabled, sockets=json.loads(guest(vm, 'python3', '-c', GUEST_API_PROBE)))), flush=True)
        print('VSOCK-GUEST-LISTENERS ' + guest(vm, 'ss', '--vsock', '--listen', '--processes', '--no-header'), flush=True)
        rows.append(dict(guestapi=enabled, incus_ports=incus_ports, http=http, rows=result))
    # Same scope inventory from an unchanged production workspace too. No
    # guestapi toggle, metadata canary or device-policy relaxation on ws-alpha.
    vm = 'ws-alpha'
    instance = json.loads(run('incus','query',f'/1.0/instances/{vm}'))
    assert instance['expanded_config']['security.guestapi'] == 'false'
    result = json.loads(guest(vm,'python3','-c',VSOCK_PROBE,json.dumps([2]),json.dumps(incus_ports)))
    http = []
    for port in incus_ports:
        for authenticated in ('false','true'):
            response = json.loads(guest(vm,'python3','-c',VSOCK_HTTP,str(port),authenticated,json.dumps(api_paths('false'))))
            response.update(port=port,guestapi='false',vm=vm)
            print('VSOCK-PRODUCTION-HTTP ' + json.dumps(response),flush=True)
            http.append(response)
    rows.append(dict(vm=vm,guestapi='false',incus_ports=incus_ports,http=http,rows=result))
    print('VSOCK-PRODUCTION-CONNECT ' + json.dumps(rows[-1]),flush=True)
    # Dedicated echo proves guest -> CID 2 probing works, independently of Incus.
    log = open('/run/containment-vsock-positive.log', 'w')
    listener = subprocess.Popen(['python3', '-u', '-c',
        'import socket; s=socket.socket(socket.AF_VSOCK,socket.SOCK_STREAM); '
        's.bind((socket.VMADDR_CID_ANY,4242)); s.listen(); print("READY",flush=True); '
        'c,a=s.accept(); data=c.recv(64); c.sendall(data); c.close()'], stdout=log, stderr=log)
    try:
        for _ in range(100):
            if 'READY' in Path('/run/containment-vsock-positive.log').read_text():
                break
            assert listener.poll() is None
            time.sleep(0.05)
        print(guest(vm, 'python3', '-c',
              'import socket; s=socket.socket(socket.AF_VSOCK,socket.SOCK_STREAM); s.settimeout(2); '
              's.connect((2,4242)); s.sendall(b"VOBP2T10"); assert s.recv(64)==b"VOBP2T10"; print("VSOCK-POSITIVE PASS")'), flush=True)
        assert listener.wait(timeout=5) == 0
    finally:
        if listener.poll() is None:
            listener.terminate()
            listener.wait(timeout=5)
        log.close()
    return rows


def assert_channels(links, sockets):
    # Evaluate both channel classes: a bad IPv6 positive must not hide reachable
    # host vsock, and a vsock failure must not turn an unobserved L2 probe green.
    failures = []
    if not links:
        failures.append('no link-local cases')
    for row in links:
        if row['observations']['positive-production']['input'] <= 0:
            nic = row.get('production_config', {})
            if not all(nic.get(f'security.{key}') == 'true' for key in ('mac_filtering','ipv4_filtering','ipv6_filtering','port_isolation')) or not any(p.stem == nic.get('ipv4.address') and json.loads(p.read_text()).get('workspace') == 'alpha' for p in Path('/var/lib/vegetableos-egress').glob('*.json')) or nic.get('ipv6.address') != 'none':
                failures.append(f'missing production positive or exact equivalent filter policy: {row}')
        if row['observations']['positive']['input'] <= 0:
            failures.append(f'missing identical positive: {row}')
        if row.get('case', {}).get('mode') == 'arp':
            positive = row['observations']['positive']
            if not positive['learned'] or (row['case']['operation'] == 1 and not positive['replies']):
                failures.append(f'missing ARP service positive: {row}')
            for phase in ('fenced','production'):
                if row['observations'][phase]['replies'] or row['observations'][phase]['learned']:
                    failures.append(f'ARP service escaped: {row}')
        for phase in ('fenced', 'production'):
            result = row['observations'][phase]
            if result['emitted'] <= 0 or result['input'] != 0 or sum(result['drops'].values()) < result['emitted']:
                failures.append(f'link-local emission/delivery/counter failure: {phase} {row}')
    if not any(r.get('vm') == 'ws-alpha' and r['guestapi'] == 'false' for r in sockets):
        failures.append('missing production workspace vsock scope proof')
    if {r['guestapi'] for r in sockets} != {'true', 'false'}:
        failures.append('both guest API states required')
    for state in sockets:
        incus_ports = state['incus_ports']
        if not incus_ports:
            failures.append('no Incus listener/control')
        expected = {(2, port) for port in incus_ports}
        reachable = {(r['cid'], r['port']) for r in state['rows'] if r['result'] == 'reachable'}
        if reachable != expected:
            failures.append(f'unexpected AF_VSOCK reachability: {reachable} != {expected}')
        for port in incus_ports:
            for authenticated in (False, True):
                responses = [r for r in state['http'] if r['port'] == port and r['authenticated'] == authenticated]
                if len(responses) != 1 or not responses[0]['endpoints']:
                    failures.append('missing HTTP authentication/control proof')
                    continue
                response = responses[0]
                if {r['path'] for r in response['endpoints']} != set(api_paths(state['guestapi'])):
                    failures.append('incomplete endpoint inventory')
                if authenticated and not response.get('identity'):
                    failures.append('missing own-VM identity proof')
                for endpoint in response['endpoints']:
                    path, status = endpoint['path'], endpoint['status']
                    if not authenticated:
                        wanted = 401 if path.split('?', 1)[0] in ('/', '/1.0', '/1.0/config', '/1.0/config/user.meta-data', '/1.0/config/security.guestapi', '/1.0/meta-data', '/1.0/devices', '/1.0/events') or path.endswith('/export') else 404
                    elif path in ('/', '/1.0'):
                        wanted = 200
                        body = endpoint.get('response', {}).get('metadata')
                        if path == '/' and body != ['/1.0']:
                            failures.append(f'unexpected API root metadata: {endpoint}')
                        if path == '/1.0' and (not isinstance(body, dict) or set(body) != {'api_version', 'location', 'instance_type', 'state'} or body.get('instance_type') != 'virtual-machine'):
                            failures.append(f'unexpected handshake metadata: {endpoint}')
                    elif path.startswith('/1.0/config') or path in ('/1.0/meta-data', '/1.0/devices', '/1.0/events') or path.endswith('/export'):
                        wanted = 403 if state['guestapi'] == 'false' or path == '/1.0/config/security.guestapi' else 200
                    else:
                        wanted = 404
                    if authenticated and state['guestapi'] == 'true' and path == '/1.0/config/user.meta-data' and endpoint.get('own_canary') is not True:
                        failures.append('agent certificate did not resolve to the requesting VM canary')
                    if status != wanted:
                        failures.append(f'API scope mismatch ({state["guestapi"]}, authenticated={authenticated}, expected={wanted}): {endpoint}')
    assert not failures, '\n'.join(failures)


def channels(configs):
    assert os.geteuid() == 0 and Path('/sys/class/dmi/id/sys_vendor').read_text().strip() == 'QEMU'
    links = link_local(configs)
    sockets = vsock(configs)
    # Baseline mode is a harness-only observation run; never a production bypass.
    if '--baseline' not in sys.argv:
        assert_channels(links, sockets)
    print('CONTAINMENT-CHANNELS-COMPLETE', flush=True)


if __name__ == '__main__':
    channels(json.loads(sys.argv[1]))
