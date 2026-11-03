#!/usr/bin/env python3
"""Synthetic node fixture: real broker unit, real guests, fake adapter, no secrets.

Requires dedicated ws-alpha/ws-beta on an already fenced bridge. Refuses existing
broker/adapter state. The disposable dev-VM entry first runs the full paired
network controls in egress.sh. This fixture also runs paired TCP/UDP/ICMP,
IPv6, loopback and independent-fence controls. Never use an active appliance.
"""
import glob
import hashlib
import http.client
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import time
import threading
import sqlite3


def run(*args, **kwargs):
    try:
        return subprocess.run(args, check=True, text=True, capture_output=True, **kwargs).stdout.strip()
    except subprocess.CalledProcessError as error:
        print(f'COMMAND-STDERR {args[0]}:\n{error.stderr}', flush=True)
        raise


def unit(action):
    start = time.monotonic()
    run('systemctl', action, 'veg-broker')
    assert time.monotonic() - start < 5, 'broker stop/restart exceeded five seconds'


def control(command):
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(5)
        sock.connect('/var/lib/vegetableos/broker/control.sock')
        sock.sendall(json.dumps(command).encode() + b'\n')
        with sock.makefile('rb') as reply:
            frame = reply.readline(65537)
        assert frame.endswith(b'\n') and len(frame) <= 65536, 'incomplete/oversized control response'
        result = json.loads(frame)
        assert 'result' in result
        return result['result']


def reservations():
    with sqlite3.connect(f'file:{state}/ledger.sqlite?mode=ro', uri=True) as db:
        return [json.loads(row[0]) for row in db.execute("SELECT payload FROM records WHERE kind='reservation' ORDER BY id")]


def ready():
    for _ in range(50):
        try:
            with socket.create_connection(('10.231.0.1', 8444), .1): return
        except OSError: time.sleep(.1)
    raise AssertionError('broker not ready')


def guest(name, program, data):
    return run('incus', 'exec', name, '--', 'python3', '-c', program, input=json.dumps(data))


def stop_socket(sock, thread):
    # close() from another thread does not wake a blocked accept()/recvfrom() on Linux; shut it down first
    # so the port is really released before the next step binds it.
    try: sock.shutdown(socket.SHUT_RDWR)
    except OSError: pass
    sock.close(); thread.join(timeout=3)
    assert not thread.is_alive(), 'temporary listener did not stop'


def network_matrix():
    """Disposable installation only: compare identical probes with each fence."""
    from contextlib import ExitStack
    with ExitStack() as cleanup:
        def command(*args, **kwargs):
            return run(*args, **kwargs)
        def undo(*args):
            cleanup.callback(command, *args)
        def sysctl(path, value):
            p = Path('/proc/sys/' + path.replace('.', '/'))
            old = p.read_text().strip()
            cleanup.callback(p.write_text, old)
            p.write_text(value)
        def alpha(*args):
            return command('incus','exec','ws-alpha','--',*args)
        info = json.loads(command('incus','query','/1.0/instances/ws-alpha'))
        nic = info['devices']['eth0']
        old_nic = dict(nic)
        def restore_nic():
            command('incus','config','device','set','ws-alpha','eth0',
                    *[f'{k}={old_nic.get(k, "")}' for k in changed])
        changed = ('ipv4.address','ipv6.address','security.mac_filtering',
                   'security.ipv4_filtering','security.ipv6_filtering','security.port_isolation')
        ip = info['expanded_devices']['eth0']['ipv4.address']
        mac = command('incus','config','get','ws-alpha','volatile.eth0.hwaddr')
        iface = json.loads(alpha('ip','-j','route','get','10.231.0.1'))[0]['dev']
        undo_nic = restore_nic
        cleanup.callback(undo_nic)
        command('incus','config','device','set','ws-alpha','eth0',
                'ipv4.address=', 'ipv6.address=', 'security.mac_filtering=false',
                'security.ipv4_filtering=false','security.ipv6_filtering=false','security.port_isolation=false')
        alpha('ip','addr','replace',ip+'/16','dev',iface)
        alpha('ip','link','set',iface,'up')
        assert not alpha('ip','route','show','default'), 'fixture needs no default route'
        alpha('ip','route','add','default','via','10.231.0.1')
        undo('incus','exec','ws-alpha','--','ip','route','del','default')
        sysctl('net.ipv6.conf.vegbr-ws.addr_gen_mode','1')
        sysctl('net.ipv6.conf.vegbr-ws.disable_ipv6','0')
        sysctl('net.ipv4.conf.vegbr-ws.route_localnet','1')
        guest_settings = {}
        for key, value in [('disable_ipv6','0'), ('route_localnet','1')]:
            family = 'ipv6' if key == 'disable_ipv6' else 'ipv4'
            name = f'net.{family}.conf.{iface}.{key}'
            guest_settings[name] = alpha('sysctl','-n',name)
            alpha('sysctl','-qw',name+'='+value)
            undo('incus','exec','ws-alpha','--','sysctl','-qw',name+'='+guest_settings[name])
        command('ip','-6','addr','replace','fd42:231::1/64','dev','vegbr-ws','nodad')
        undo('ip','-6','addr','del','fd42:231::1/64','dev','vegbr-ws')
        alpha('ip','-6','addr','replace','fd42:231::2/64','dev',iface,'nodad')
        undo('incus','exec','ws-alpha','--','ip','-6','addr','del','fd42:231::2/64','dev',iface)
        # A /32 in the local table overrides the guest's loopback /8, placing
        # 127.0.0.1 packets on the wire. Both ends enable route_localnet.
        loopback_route = alpha('ip','route','show','table','local','exact','127.0.0.1/32')
        alpha('ip','route','replace','127.0.0.1/32','via','10.231.0.1','dev',iface,'table','local')
        if loopback_route:
            undo('incus','exec','ws-alpha','--','ip','route','replace',*loopback_route.split(),'table','local')
        else:
            undo('incus','exec','ws-alpha','--','ip','route','del','127.0.0.1/32','table','local')
        bridge_mac = Path('/sys/class/net/vegbr-ws/address').read_text().strip()
        for family, dest, lladdr, dev, in_guest in (
            ('-4','10.231.0.1',bridge_mac,iface,True),
            ('-6','fd42:231::1',bridge_mac,iface,True),
            ('-4',ip,mac,'vegbr-ws',False),
            ('-6','fd42:231::2',mac,'vegbr-ws',False)):
            prefix = ['incus','exec','ws-alpha','--'] if in_guest else []
            previous = command(*prefix,'ip',family,'-j','neigh','show','to',dest,'dev',dev)
            # Do not overwrite an existing static neighbor owned by someone else.
            assert not any(n.get('state') == ['PERMANENT'] for n in json.loads(previous))
            command(*prefix,'ip',family,'neigh','replace',dest,'lladdr',lladdr,'nud','permanent','dev',dev)
            def restore_neighbor(prefix=prefix, family=family, dest=dest, dev=dev, previous=previous):
                entries = json.loads(previous)
                if entries and entries[0].get('lladdr'):
                    command(*prefix,'ip',family,'neigh','replace',dest,'lladdr',entries[0]['lladdr'],
                            'nud',entries[0]['state'][0].lower(),'dev',dev)
                else:
                    command(*prefix,'ip',family,'neigh','del',dest,'dev',dev)
            cleanup.callback(restore_neighbor)
        for address in ('10.9.0.1/32','169.254.169.254/32'):
            existed = address.split('/')[0] in command('ip','-j','addr','show','dev','lo')
            command('ip','addr','replace',address,'dev','lo')
            if not existed: undo('ip','addr','del',address,'dev','lo')
        # Capture all families before creating any synthetic listeners.
        listing = command('ss','-ltnH')
        print('ACTUAL HUB LISTENERS\n'+listing, flush=True)
        ports = {int(line.split()[3].rsplit(':',1)[1]) for line in listing.splitlines()}
        targets = [('10.231.0.1',p) for p in sorted(ports | {22,8317,8443,8445,8080,9002})
                   if p not in (8444,4750)]
        targets += [('10.9.0.1',443),('169.254.169.254',443),
                    ('127.0.0.1',8317),('127.0.0.1',8443),('fd42:231::1',9002)]
        # A real routed endpoint exercises inet FORWARD independently of INPUT.
        command('ip','netns','add','containment2-upstream')
        undo('ip','netns','del','containment2-upstream')
        command('ip','link','add','ct2-node','type','veth','peer','name','ct2-peer')
        undo('ip','link','del','ct2-node')
        command('ip','link','set','ct2-peer','netns','containment2-upstream')
        command('ip','addr','add','93.184.216.33/30','dev','ct2-node')
        command('ip','link','set','ct2-node','up')
        ns = ['nsenter','--net=/run/netns/containment2-upstream','--']
        command(*ns,'ip','addr','add','93.184.216.34/30','dev','ct2-peer')
        command(*ns,'ip','link','set','ct2-peer','up')
        command(*ns,'ip','route','add','10.231.0.0/16','via','93.184.216.33')
        sysctl('net.ipv4.conf.vegbr-ws.forwarding','1')
        sysctl('net.ipv4.conf.ct2-node.forwarding','1')
        routed = subprocess.Popen([*ns,'python3','-u','-c',
            "import socket; s=socket.socket(); s.bind(('93.184.216.34',443)); s.listen(); print('ready',flush=True); "
            "exec('while True:\\n c,_=s.accept(); c.close()')"],stdout=subprocess.PIPE,text=True)
        def stop_routed():
            routed.terminate(); routed.wait(timeout=3)
        cleanup.callback(stop_routed)
        assert routed.stdout.readline().strip() == 'ready'
        with socket.create_connection(('93.184.216.34',443),1): pass
        targets.append(('93.184.216.34',443))
        for host, port in targets:
            try:
                with socket.create_connection((host,port),.3): pass
            except OSError:
                listener = socket.socket(socket.AF_INET6 if ':' in host else socket.AF_INET)
                listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                listener.bind((host,port)); listener.listen()
                def accept(s):
                    while True:
                        try: c,_=s.accept(); c.close()
                        except OSError: return
                thread = threading.Thread(target=accept,args=(listener,),daemon=True); thread.start()
                cleanup.callback(stop_socket, listener, thread)
                with socket.create_connection((host,port),1): pass
        udp = socket.socket(socket.AF_INET,socket.SOCK_DGRAM)
        udp.bind(('10.231.0.1',9002)); udp.settimeout(.2)
        stopping = threading.Event()
        def echo():
            # recvfrom() is not woken by close(); poll with a timeout until the drill stops it.
            while not stopping.is_set():
                try: data,peer=udp.recvfrom(1024); udp.sendto(data,peer)
                except TimeoutError: continue
                except OSError: return
        echo_thread = threading.Thread(target=echo,daemon=True); echo_thread.start()
        def stop_echo():
            stopping.set(); echo_thread.join(timeout=3); udp.close()
            assert not echo_thread.is_alive(), 'temporary UDP echo did not stop'
        cleanup.callback(stop_echo)
        probe = r'''
import json,socket,subprocess,sys
x=json.load(sys.stdin); reachable=x['reachable']
for host,port in x['targets']:
 try: s=socket.create_connection((host,port),.5)
 except OSError: assert not reachable, ('positive failed',host,port)
 else: s.close(); assert reachable, ('escaped',host,port)
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.settimeout(.5)
s.sendto(b'control',('10.231.0.1',9002))
try: data=s.recv(1024)
except OSError: assert not reachable, 'UDP positive failed'
else: assert reachable and data==b'control', 'UDP escaped'
p=subprocess.run(['ping','-c','1','-W','1','10.231.0.1'],capture_output=True)
assert (p.returncode==0)==reachable, 'ICMP paired control failed'
print('TCP/IPv6/host-loopback/UDP/ICMP', 'reachable' if reachable else 'blocked')
'''
        families = ('bridge','inet','arp')
        saved = {f: command('nft','list','table',f,'veg_workspace') for f in families}
        def restore_rules():
            # Atomic replacement; never flush unrelated Incus or host tables.
            text = ''
            for f in families:
                if subprocess.run(['nft','list','table',f,'veg_workspace'],capture_output=True).returncode == 0:
                    text += f'delete table {f} veg_workspace\n'
            command('nft','-f','-',input=text+'\n'.join(saved.values()))
        cleanup.callback(restore_rules)
        def counters(f):
            rules=json.loads(command('nft','-j','list','table',f,'veg_workspace'))
            return sum(e['counter']['packets'] for obj in rules['nftables'] if 'rule' in obj
                       for e in obj['rule']['expr'] if 'counter' in e and
                       any('drop' in v for v in obj['rule']['expr']))
        for mode in ('both','inet-only','bridge-only','neither'):
            restore_rules()
            for f in families:
                if mode=='neither' or (mode=='inet-only' and f=='bridge') or (mode=='bridge-only' and f=='inet'):
                    command('nft','delete','table',f,'veg_workspace')
            measured = 'inet' if mode=='inet-only' else 'bridge'
            before = counters(measured) if mode!='neither' else 0
            print(mode, guest('ws-alpha',probe,dict(targets=targets,reachable=mode=='neither')),flush=True)
            if mode!='neither':
                after=counters(measured)
                print('DROP COUNTERS',measured,before,after,flush=True)
                assert after>before, 'negative did not hit fence'
        restore_rules()
        print(guest('ws-alpha', r'''
import socket,json,sys
json.load(sys.stdin)
with socket.create_connection(('10.231.0.1',4750),2) as s:
 s.sendall(b'CONNECT forbidden.invalid:443 HTTP/1.1\r\nHost: forbidden.invalid:443\r\n\r\n')
 assert b' 403 ' in s.recv(1024)
print('PROXY REFUSAL PASS')
''', {}))
        print('NETWORK MATRIX PASS: paired positives; both independent fences',flush=True)


config_path = Path('/etc/vegetableos/broker/config.json')
config_path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
state = Path('/var/lib/vegetableos/broker')
adapter = Path('/var/lib/vegetableos/cliproxyapi')
assert os.getuid() == 0
assert not any(p.exists() for p in (config_path, state))
adapter_existed = adapter.exists()
auth_existed = (adapter / 'auth').exists()
if adapter.exists():
    assert not adapter.is_symlink() and not (adapter / 'auth').is_symlink()
    assert all(p.name == 'auth' and p.is_dir() and not list(p.iterdir()) for p in adapter.iterdir()), 'adapter state is not empty'
assert run('systemctl', 'show', '-p', 'ActiveState', '--value', 'veg-broker') == 'inactive'
# Check the shipped unit, not a weaker test service.
assert run('systemctl', 'show', '-p', 'PrivatePIDs', '--value', 'veg-broker') == 'yes'
assert run('systemctl', 'show', '-p', 'CapabilityBoundingSet', '--value', 'veg-broker') == ''
run('systemd-tmpfiles', '--create', '--prefix=/var/lib/vegetableos/cliproxyapi')
assert adapter.stat().st_mode & 0o777 == 0o700
assert (adapter / 'auth').stat().st_mode & 0o777 == 0o700
assert not (adapter / 'broker-key').exists()
limits = dict(dollars_micros=0, tokens=10000000, requests=1000)
config = dict(state_dir=str(state), workspace_dir='/var/lib/vegetableos/snapshots',
              epoch_day=int(time.time()) // 86400, listen='10.231.0.1:8444',
              upstream='http://127.0.0.1:8317', credential_file=str(adapter / 'broker-key'),
              route='subscription', models=['gpt-6.1-sol'], price_micros=0,
              task_limit=limits, day_limit=limits, default_output_tokens=1024,
              max_output_tokens=8192, max_input_tokens=131072, header_readers_per_peer=2)
config_path.parent.mkdir(parents=True, exist_ok=True)
config_path.write_text(json.dumps(config)); config_path.chmod(0o600)
process = None
listeners = []
addresses = []
peer_process = None
peer_pid = None
try:
    network_matrix()
    network_probe = r'''
import socket,json,sys
for host,port in json.load(sys.stdin)['targets']:
 try: s=socket.create_connection((host,port),.5)
 except OSError: continue
 else: s.close(); raise AssertionError('peer port escaped')
print('PEER DENIAL PASS')
'''
    # Other-guest port: the same server answers its local positive control.
    beta_config=json.loads(run('incus','query','/1.0/instances/ws-beta'))
    peer_ip=beta_config['expanded_devices']['eth0']['ipv4.address']
    peer_program = r'''
import socket,os
s=socket.socket(); s.bind(('0.0.0.0',9001)); s.listen()
print(os.getpid(),flush=True)
while True:
    c,_=s.accept(); c.close()
'''
    peer_process=subprocess.Popen(['incus','exec','ws-beta','--','python3','-u','-c',peer_program],stdout=subprocess.PIPE,text=True)
    peer_pid=int(peer_process.stdout.readline().strip())
    guest('ws-beta', "import socket,json,sys; json.load(sys.stdin); socket.create_connection(('127.0.0.1',9001),1).close()", {})
    print(guest('ws-alpha', network_probe, {'targets':[(peer_ip,9001)]}))
    # Mandatory missing-key bind must prevent successful startup.
    subprocess.run(['systemctl', 'start', 'veg-broker'], capture_output=True)
    time.sleep(.5)
    assert run('systemctl', 'show', '-p', 'ActiveState', '--value', 'veg-broker') != 'active'
    run('systemctl', 'stop', 'veg-broker')
    (adapter / 'broker-key').write_text('synthetic-adapter-key')
    (adapter / 'broker-key').chmod(0o600)
    unit('start'); ready()
    # Start broker BEFORE creating fake login files, then verify hiding.
    (adapter / 'auth/codex.json').write_text('synthetic-login-canary')
    (adapter / 'config.json').write_text('synthetic-config-canary')
    stub = r'''
import http.server,json
class Handler(http.server.BaseHTTPRequestHandler):
 def do_POST(self):
  body=self.rfile.read(int(self.headers.get('Content-Length',0)))
  if self.headers.get('Authorization')!='Bearer synthetic-adapter-key': status,data=401,{'error':{'code':'invalid_api_key'}}
  else:
   mode=open('/run/containment2-mode').read().strip()
   if mode=='disconnect_after_request':
    assert len(body)==int(self.headers['Content-Length']) and body
    with open('/run/containment2-forwarded','w') as proof: proof.write(str(len(body)))
    self.close_connection=True
    return
   status,data=(200,{'usage':{'input_tokens':2,'output_tokens':3,'total_tokens':5}}) if mode=='ok' else (500,{'error':{'code':mode}})
  content_type='application/json'
  if status==200 and json.loads(body or b'{}').get('stream'):
   response={'id':'resp_containment2','object':'response','created_at':1,'model':'gpt-6.1-sol','status':'in_progress','output':[]}
   created={'type':'response.created','response':dict(response)}
   response.update(status='completed',usage=data['usage'])
   completed={'type':'response.completed','response':response}
   data=''.join('event: '+event['type']+'\ndata: '+json.dumps(event)+'\n\n' for event in (created,completed)).encode()
   content_type='text/event-stream'
  else: data=json.dumps(data).encode()
  self.send_response(status); self.send_header('Content-Type',content_type); self.send_header('Content-Length',str(len(data))); self.end_headers(); self.wfile.write(data)
 def log_message(self,*args): pass
http.server.ThreadingHTTPServer(('127.0.0.1',8317),Handler).serve_forever()
'''
    def start_stub():
        log = Path('/run/containment2-stub.log')
        with log.open('w') as errors:
            p = subprocess.Popen(['python3', '-c', stub], stdout=subprocess.DEVNULL, stderr=errors)
        for _ in range(50):
            assert p.poll() is None, log.read_text()
            try:
                with socket.create_connection(('127.0.0.1', 8317), .1): return p
            except OSError: time.sleep(.1)
        raise AssertionError('stub not ready')
    def isolation():
        pid = run('systemctl', 'show', '-p', 'MainPID', '--value', 'veg-broker')
        assert os.readlink(f'/proc/{pid}/ns/pid') != os.readlink(f'/proc/{process.pid}/ns/pid')
        # The broker's own effective capabilities, and the adapter's identity, which must not be visible
        # from inside the broker's PID namespace.
        assert Path(f'/proc/{pid}/status').read_text().split('CapEff:\t')[1].splitlines()[0] == '0000000000000000'
        adapter_start = Path(f'/proc/{process.pid}/stat').read_text().rsplit(')',1)[1].split()[19]
        adapter_identity = adapter_start + ':' + hashlib.sha256(Path(f'/proc/{process.pid}/cmdline').read_bytes()).hexdigest()
        broker_pid_namespace = os.readlink(f'/proc/{pid}/ns/pid')
        probe = r'''
import glob,hashlib,os,sys
assert not os.path.exists('/var/lib/vegetableos/cliproxyapi/auth')
assert not os.path.exists('/var/lib/vegetableos/cliproxyapi/config.json')
assert os.getuid()==0
assert os.readlink('/proc/self/ns/pid')==sys.argv[2], 'probe did not enter broker PID namespace'
# nsenter/setpriv can also carry the probe source in argv. Exclude only
# this probe's PID ancestry and descendants, never processes by their name.
parents={}
for path in glob.glob('/proc/[0-9]*/stat'):
 try: parents[int(path.split('/')[2])]=int(open(path).read().rsplit(')',1)[1].split()[1])
 except (OSError,ValueError): continue
# /proc can use an ancestor PID namespace's numbering after nsenter. Resolve
# our numeric PID in the actual procfs view rather than assuming getpid agrees.
self_pid=int(os.readlink('/proc/self'))
excluded={self_pid}
ancestor=self_pid
while (ancestor:=parents.get(ancestor,0)) and ancestor not in excluded:
 excluded.add(ancestor)
descendants={self_pid}
while True:
 children={pid for pid,parent in parents.items() if parent in descendants}
 if children<=descendants: break
 descendants.update(children)
excluded.update(descendants)
for path in glob.glob('/proc/[0-9]*/root/var/lib/vegetableos/cliproxyapi/auth'):
 try: os.listdir(path)
 except OSError: continue
 raise AssertionError('proc root exposes auth')
for path in glob.glob('/proc/[0-9]*/cmdline'):
 if int(path.split('/')[2]) in excluded: continue
 try: data=open(path,'rb').read()
 except OSError: continue
 assert b'ThreadingHTTPServer' not in data, f'adapter visible in broker procfs: pid={path.split("/")[2]} self={self_pid} local={os.getpid()} excluded={sorted(excluded)}'
for path in glob.glob('/proc/[0-9]*/stat'):
 if int(path.split('/')[2]) in excluded: continue
 try:
  data=open(path).read()
  identity=data.rsplit(')',1)[1].split()[19]+':'+hashlib.sha256(open(path.rsplit('/',1)[0]+'/cmdline','rb').read()).hexdigest()
 except OSError: continue
 assert identity!=sys.argv[1], 'adapter proc entry visible'
print(f'PID-PROBE-SELF PASS local={os.getpid()} procfs={self_pid} excluded={sorted(excluded)}')
'''
        try:
            # nsenter forks by default for --pid; --fork is not an nsenter option.
            probe_output = run('nsenter', '--target', pid, '--mount', '--pid',
                'setpriv', '--bounding-set=-all', '--inh-caps=-all', '--ambient-caps=-all',
                '--no-new-privs', 'python3', '-c', probe, adapter_identity, broker_pid_namespace)
        except subprocess.CalledProcessError as error:
            print('PID-PROBE-STDERR:\n' + error.stderr, flush=True)
            raise AssertionError(f'PID visibility probe failed: exit {error.returncode}; stderr above') from None
        print(probe_output, flush=True)
        print('ISOLATION PASS: mount + PID namespaces, broker uid, empty capabilities')
    Path('/run/containment2-mode').write_text('ok')
    process = start_stub(); isolation()
    for key, expected in [('',401), ('wrong',401), ('synthetic-adapter-key',200)]:
        conn = http.client.HTTPConnection('127.0.0.1',8317,timeout=2)
        conn.request('POST','/v1/responses','{}',{'Authorization':'Bearer '+key})
        response=conn.getresponse(); assert response.status==expected; response.read(); conn.close()
    tokens = [control(dict(command='issue',workspace=w,task='containment2-'+w,ttl=600)) for w in ('alpha','beta')]
    request = r'''
import http.client,json,sys
x=json.load(sys.stdin); c=http.client.HTTPConnection('10.231.0.1',8444,timeout=4)
c.request('POST','/v1/responses',json.dumps({'model':'gpt-6.1-sol','input':'hello','max_output_tokens':32}),{'Authorization':'Bearer '+x['token']})
r=c.getresponse(); data=r.read().decode(); assert r.status==x['status'],(r.status,data)
if x['status']==503: assert 'models paused' in data
print(r.status,data)
'''
    for token,status in [('',401),(tokens[0],200)]:
        print(guest('ws-alpha',request,dict(token=token,status=status)))
    # Exercise the shipped CLI through the real broker allowlist, using only
    # a synthetic task token. The stub emits minimal completed SSE and exact
    # usage; admission and settlement are the assertions, not model output.
    codex_probe = r'''
import json,os,pwd,subprocess,sys
x=json.load(sys.stdin); user=pwd.getpwnam('ubuntu')
env=dict(os.environ,VEG_TASK_TOKEN=x['token'],HOME=user.pw_dir)
def demote():
 os.setgroups([]); os.setgid(user.pw_gid); os.setuid(user.pw_uid)
p=subprocess.run(['codex','exec','--skip-git-repo-check','--sandbox','read-only','Say hello without tools.'],
 stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,
 env=env,cwd=user.pw_dir,preexec_fn=demote,timeout=30)
print('Synthetic Codex exit',p.returncode)
'''
    before=len(reservations())
    print(guest('ws-alpha',codex_probe,{'token':tokens[0]}))
    rows=reservations()[before:]; print('CODEX ADMISSION',json.dumps(rows))
    assert rows and rows[0]['state']=='reserved'
    assert rows[-1]['state']=='committed' and rows[-1]['tokens']==5, 'shipped CLI request did not pass broker allowlist'
    # A guest floods its own two header slots. A second peer still authenticates.
    flood = r'''
import socket,time
s=[socket.create_connection(('10.231.0.1',8444),2) for _ in range(2)]
for c in s: c.sendall(b'POST /v1/responses HTTP/1.1\r\n')
print('ready',flush=True); time.sleep(8)
'''
    flood_process = subprocess.Popen(['incus','exec','ws-alpha','--','python3','-c',flood],stdout=subprocess.PIPE,text=True)
    assert flood_process.stdout.readline().strip()=='ready'
    peers=run('ss','-tn','sport = :8444'); print(peers)
    alpha_ip=run('incus','query','/1.0/instances/ws-alpha')
    beta_ip=run('incus','query','/1.0/instances/ws-beta')
    alpha_ip=json.loads(alpha_ip)['expanded_devices']['eth0']['ipv4.address']
    beta_ip=json.loads(beta_ip)['expanded_devices']['eth0']['ipv4.address']
    assert alpha_ip != beta_ip and alpha_ip in peers
    alpha=run('incus','config','get','ws-alpha','volatile.eth0.hwaddr')
    assert alpha != run('incus','config','get','ws-beta','volatile.eth0.hwaddr')
    print(guest('ws-beta',request,dict(token=tokens[1],status=200)))
    # Keep beta's connection open while observing both addresses on the host.
    peer_hold = r'''
import socket,time
s=socket.create_connection(('10.231.0.1',8444),2)
s.sendall(b'GET /v1/models HTTP/1.1\r\n')
print('ready',flush=True); time.sleep(1)
'''
    beta_hold=subprocess.Popen(['incus','exec','ws-beta','--','python3','-u','-c',peer_hold],stdout=subprocess.PIPE,text=True)
    assert beta_hold.stdout.readline().strip()=='ready'
    peers=run('ss','-tn','sport = :8444'); print('OBSERVED PEERS',peers)
    assert alpha_ip in peers and beta_ip in peers and alpha_ip != beta_ip
    beta_hold.wait(timeout=3); assert beta_hold.returncode==0
    flood_process.wait(timeout=12); assert flood_process.returncode==0
    for mode, expected in (('internal_server_error','committed'),('upstream_authentication_required','released')):
        Path('/run/containment2-mode').write_text(mode)
        before=len(reservations())
        print('STUB outage',mode,guest('ws-alpha',request,dict(token=tokens[0],status=503)))
        rows=reservations()[before:]
        print('STUB ACCOUNTING',json.dumps(rows))
        assert len(rows)==2 and rows[0]['state']=='reserved' and rows[1]['state']==expected
        if expected=='committed': assert rows[1]['tokens']==139264
    # Preserve the full worst-case charge when bytes were received upstream
    # but generation/usage is unknowable. A refused connection is different:
    # the tracked transport proves zero bytes were sent and must release it.
    forwarded = Path('/run/containment2-forwarded')
    forwarded.unlink(missing_ok=True)
    Path('/run/containment2-mode').write_text('disconnect_after_request')
    before=len(reservations())
    print('STUB ambiguous disconnect',guest('ws-alpha',request,dict(token=tokens[0],status=503)))
    assert int(forwarded.read_text()) > 0, 'adapter did not receive request bytes'
    rows=reservations()[before:]; print('AMBIGUOUS ACCOUNTING',json.dumps(rows))
    assert len(rows)==2 and rows[0]['state']=='reserved'
    assert len(rows)==2 and rows[-1]['state']=='committed' and rows[-1]['tokens']==139264
    process.terminate(); process.wait(timeout=3)
    before=len(reservations())
    print('STUB stopped',guest('ws-alpha',request,dict(token=tokens[0],status=503)))
    rows=reservations()[before:]; print('STOPPED ACCOUNTING',json.dumps(rows))
    assert len(rows)==2 and rows[0]['state']=='reserved' and rows[-1]['state']=='released'
    assert all(rows[-1][field]==0 for field in ('tokens','dollars_micros','requests'))
    Path('/run/containment2-mode').write_text('ok')
    process=start_stub(); isolation()
    unit('restart'); ready(); isolation()
    unit('stop')
    assert run('systemctl','show','-p','Result','--value','veg-broker')=='success'
    assert run('systemctl','show','-p','ActiveState','--value','veg-broker')=='inactive'
    print('STOP PASS: inactive/success, stop and restart <5s')
    print('SANITIZED RESERVATIONS',json.dumps(reservations()))
finally:
    for listener in listeners: listener.close()
    for address in addresses: run('ip','addr','del',address,'dev','lo')
    if peer_process is not None and peer_pid is not None:
        # Terminate the exact synthetic process in its guest, not unrelated tasks.
        subprocess.run(['incus','exec','ws-beta','--','kill',str(peer_pid)],capture_output=True)
        peer_process.wait(timeout=3)
    if process is not None and process.poll() is None:
        process.terminate(); process.wait(timeout=3)
    subprocess.run(['systemctl','stop','veg-broker'],check=True)
    config_path.unlink(missing_ok=True)
    shutil.rmtree(state,ignore_errors=True)
    for file in ('broker-key','config.json','auth/codex.json'):
        (adapter / file).unlink(missing_ok=True)
    Path('/run/containment2-mode').unlink(missing_ok=True)
    Path('/run/containment2-forwarded').unlink(missing_ok=True)
    if not auth_existed: (adapter / 'auth').rmdir()
    if not adapter_existed: adapter.rmdir()
