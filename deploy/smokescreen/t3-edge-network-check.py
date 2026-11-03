#!/usr/bin/python3
"""Isolated kernel regression fixture; invoked only inside unshare -Urn by net.rs."""
import importlib.util,json,os,pathlib,socket,subprocess,sys,threading,tempfile
if len(sys.argv) != 2 or os.readlink("/proc/self/ns/net") == sys.argv[1]:
    raise SystemExit("refusing to run outside an isolated network namespace")
root=pathlib.Path(__file__).resolve().parents[2]
fixture=tempfile.TemporaryDirectory(dir=root/"target")
fixture_root=pathlib.Path(fixture.name)
def run(*args): subprocess.run(args,check=True,stdout=subprocess.DEVNULL)
spec=importlib.util.spec_from_file_location('edge',root/'deploy/smokescreen/t3-edge.py')
edge=importlib.util.module_from_spec(spec);spec.loader.exec_module(edge)
state=fixture_root/'state';grants=fixture_root/'grants';state.mkdir(exist_ok=True);grants.mkdir(exist_ok=True)
(state/'10.231.2.3.json').write_text(json.dumps({'workspace':'demo'}))
(grants/'demo.json').write_text(json.dumps({'address':'10.231.2.3'}))
edge.STATE=state;edge.GRANTS=grants
run('ip','link','set','lo','up')
run('ip','link','add','vegbr-ws','type','bridge');run('ip','addr','add','10.231.0.1/16','dev','vegbr-ws');run('ip','link','set','vegbr-ws','up')
run('sysctl','-w','net.ipv4.conf.vegbr-ws.forwarding=0')
run('ip','addr','add','198.41.192.1/32','dev','lo')
run('ip','addr','add','192.168.1.200/32','dev','lo')
policy=json.load(sys.stdin)
objects=policy['nftables']
print('bridge netfilter modules:', {name: pathlib.Path('/sys/module', name).exists() for name in ('br_netfilter', 'nf_conntrack_bridge')}, flush=True)
assert pathlib.Path('/sys/module/nf_conntrack_bridge').exists(), 'bridge conntrack module required'
if not pathlib.Path('/sys/module/br_netfilter').exists():
 print('COVERAGE GAP: br_netfilter absent; production br_netfilter path requires bench validation', flush=True)
enabled=any(o.get('rule',{}).get('chain')=='connect_nat' for o in objects)
commands=[{'add':o} for o in objects]
subprocess.run(['nft','-j','-f','-'],input=json.dumps({'nftables':commands}),text=True,check=True)
run('ip','link','add','ws-probe','type','veth','peer','name','guest0');run('ip','link','set','ws-probe','master','vegbr-ws');run('ip','link','set','ws-probe','up')
cloud=socket.socket();cloud.bind(('198.41.192.1',7844));cloud.listen()
def respond():
 c,_=cloud.accept()
 with c:
  while c.recv(100): c.sendall(b'opaque TLS reply')
threading.Thread(target=respond,daemon=True).start()
server=edge.Server(('10.231.0.1',7844),edge.Handler);threading.Thread(target=server.serve_forever,daemon=True).start()
broker=socket.socket();broker.bind(('10.231.0.1',8444));broker.listen()
def broker_reply():
 c,_=broker.accept()
 with c: c.sendall(b'legacy workspace broker reachable')
threading.Thread(target=broker_reply,daemon=True).start()
# Live UDP listeners ensure denial cannot pass merely because a port is closed.
def udp_echo(address):
 channel=socket.socket(socket.AF_INET,socket.SOCK_DGRAM);channel.bind(address)
 def echo():
  while True:
   data,peer=channel.recvfrom(512);channel.sendto(data,peer)
 threading.Thread(target=echo,daemon=True).start()
 return channel
udp_edge=udp_echo(('198.41.192.1',7844));udp_dns=udp_echo(('10.231.0.1',5354))
run('ip','-6','addr','add','fd00::1/64','dev','vegbr-ws','nodad')
v6=socket.socket(socket.AF_INET6);v6.bind(('fd00::1',7844));v6.listen()
# Another VM on the same bridge, with a real listening socket.
run('ip','link','add','ws-other','type','veth','peer','name','other0')
run('ip','link','set','ws-other','master','vegbr-ws');run('ip','link','set','ws-other','up')
peer_code="""import socket,subprocess,sys
print('ready',flush=True);sys.stdin.readline()
for args in [('ip','link','set','other0','up'),('ip','addr','add','10.231.2.5/16','dev','other0')]: subprocess.run(args,check=True)
s=socket.socket();s.bind(('10.231.2.5',7844));s.listen();print('listening',flush=True);sys.stdin.readline()
"""
peer=subprocess.Popen(['unshare','-n','python3','-c',peer_code],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
assert peer.stdout.readline().strip()=='ready'
run('ip','link','set','other0','netns',str(peer.pid));peer.stdin.write('go\n');peer.stdin.flush()
assert peer.stdout.readline().strip()=='listening'
code='''import subprocess,socket,sys,time
print('ready',flush=True);sys.stdin.readline()
def run(*args): subprocess.run(args,check=True,stdout=subprocess.DEVNULL)
run('ip','link','set','lo','up');run('ip','addr','add','10.231.2.3/16','dev','guest0');run('ip','link','set','guest0','up');run('ip','route','add','default','via','10.231.0.1')
with socket.create_connection(('10.231.0.1',8444),timeout=3) as c:
 assert c.recv(100)==b'legacy workspace broker reachable'
print('legacy broker access with forwarding=0 PASS',flush=True)
run('ip','-6','addr','add','fd00::3/64','dev','guest0','nodad')
def udp_denied(address):
 with socket.socket(socket.AF_INET,socket.SOCK_DGRAM) as channel:
  channel.settimeout(.3);channel.sendto(b'probe',address)
  try: channel.recv(512);raise AssertionError(address)
  except TimeoutError: pass
udp_denied(('198.41.192.1',7844))
try:
 c=socket.create_connection(('fd00::1',7844),timeout=.3);c.close();raise AssertionError('IPv6')
except (TimeoutError,ConnectionRefusedError): pass
print('UDP 7844 and IPv6 denial PASS',flush=True)
if sys.argv[1]=='true':
 c=socket.create_connection(('198.41.192.1',7844),timeout=3)
 c.sendall(b'opaque TLS request');assert c.recv(100)==b'opaque TLS reply'
 live=c
 print('approved edge TCP PASS',flush=True)
else:
 try:
  c=socket.create_connection(('198.41.192.1',7844),timeout=.3);c.close();raise AssertionError('no grant')
 except (TimeoutError,ConnectionRefusedError):pass
 print('no grant edge denial PASS',flush=True)
for target in [('10.231.0.1',7844),('192.168.1.200',7844),('198.41.192.1',443),('10.231.0.1',8080),('10.231.2.5',7844)]:
 try:
  c=socket.create_connection(target,timeout=.3);c.close();raise AssertionError(target)
 except (TimeoutError,ConnectionRefusedError): pass
print('direct host/LAN/wrong-port denial PASS',flush=True)
run('ip','addr','del','10.231.2.3/16','dev','guest0');run('ip','addr','add','10.231.2.4/16','dev','guest0');run('ip','route','replace','default','via','10.231.0.1')
try:
 c=socket.create_connection(('198.41.192.1',7844),timeout=.3);c.close();raise AssertionError('unapproved source')
except (TimeoutError,ConnectionRefusedError):pass
udp_denied(('10.231.0.1',5354))
print('unapproved source TCP and DNS denial PASS',flush=True)
if sys.argv[1]=='true':
 run('ip','addr','del','10.231.2.4/16','dev','guest0');run('ip','addr','add','10.231.2.3/16','dev','guest0');run('ip','route','replace','default','via','10.231.0.1')
 print('REVOKE',flush=True);sys.stdin.readline();time.sleep(2)
 live.settimeout(.5)
 try:
  live.sendall(b'after revoke')
  assert live.recv(100)!=b'opaque TLS reply','revoked stream still works'
 except (TimeoutError,ConnectionError): pass
 live.close()
 print('live connection cut on revoke PASS',flush=True)
'''
child=subprocess.Popen(['unshare','-n','python3','-c',code,str(enabled).lower()],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
assert child.stdout.readline().strip()=='ready'
run('ip','link','set','guest0','netns',str(child.pid));child.stdin.write('go\n');child.stdin.flush()
for line in child.stdout:
 print(line,end='',flush=True)
 if line.strip()=='REVOKE':
  (grants/'demo.json').unlink()
  commands=[]
  for family in ('bridge','inet','arp'):
   commands.extend([{'add':{'table':{'family':family,'name':next(o['table']['name'] for o in objects if 'table' in o)}}},{'delete':{'table':{'family':family,'name':next(o['table']['name'] for o in objects if 'table' in o)}}}])
  commands.extend({'add':o} for o in policy['revoked'])
  subprocess.run(['nft','-j','-f','-'],input=json.dumps({'nftables':commands}),text=True,check=True)
  child.stdin.write('revoked\n');child.stdin.flush()
assert child.wait(timeout=15)==0
peer.stdin.close();assert peer.wait(timeout=5)==0
assert pathlib.Path('/proc/sys/net/ipv4/conf/vegbr-ws/forwarding').read_text().strip()=='0'
print('forwarding remains zero PASS')

fixture.cleanup()
