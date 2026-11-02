#!/usr/bin/env python3
"""Run only inside a disposable dev node on the ProBook bench."""
import argparse
from contextlib import contextmanager
import ipaddress
import json
from pathlib import Path
import socket
import subprocess
import sys
import uuid

import lifecycle

HERE = Path(__file__).resolve().parent


def endpoint(value):
    host, port = value.rsplit(':', 1)
    host = host.strip('[]')
    ipaddress.ip_address(host)
    return host, int(port)


def peer_alive(target):
    host, port = target
    peers = []
    for vm in json.loads(lifecycle.incus('list', '--format=json')):
        nic = vm.get('expanded_devices', {}).get('eth0', {})
        if (vm.get('type') == 'virtual-machine' and vm.get('status') == 'Running'
                and nic.get('type') == 'nic' and nic.get('network') == 'vegbr-ci'
                and nic.get('ipv4.address') == host):
            lifecycle.name_ok(vm['name'])
            peers.append(vm['name'])
    if len(peers) != 1:
        raise ValueError('peer must identify one running ci-* VM on vegbr-ci')
    # Host -> CI is deliberately denied. Prove the listener from inside its VM.
    lifecycle.incus('exec', peers[0], '--user', '0', '--', '/usr/bin/python3', '-c',
                    'import socket,sys; socket.create_connection((sys.argv[1],int(sys.argv[2])),timeout=3).close()',
                    host, str(port))


def drop_packets():
    rules = json.loads(lifecycle.command(['/usr/sbin/nft', '-j', 'list', 'ruleset']))['nftables']
    return {(rule['family'], rule['chain'], rule['handle']): expr['counter']['packets']
            for obj in rules if (rule := obj.get('rule', {})).get('table') == 'veg_ci'
            and len(rule.get('expr', [])) == 3
            and rule['expr'][0] == {'match': {'op': '==', 'left': {'meta': {'key': 'ibrname'}}, 'right': 'vegbr-ci'}}
            and 'drop' in rule['expr'][-1]
            for expr in rule['expr'] if 'counter' in expr}


def probe_rule(source, host, port, handle, comment):
    protocol = 'ip6' if ipaddress.ip_address(host).version == 6 else 'ip'
    source = str(ipaddress.ip_address(source))
    host = str(ipaddress.ip_address(host))
    port = int(port)
    if not 1 <= port <= 65535:
        raise ValueError('invalid probe port')
    return ['insert', 'rule', 'bridge', 'veg_ci', 'prerouting', 'position', str(handle),
            'meta', 'ibrname', 'vegbr-ci', protocol, 'saddr', source,
            protocol, 'daddr', host, 'tcp', 'dport', str(port), 'counter', 'comment', json.dumps(comment)]


def probe_counter(comment):
    rules = json.loads(lifecycle.command(['/usr/sbin/nft', '-j', 'list', 'chain',
                                          'bridge', 'veg_ci', 'prerouting']))['nftables']
    matches = [obj['rule'] for obj in rules if obj.get('rule', {}).get('comment') == comment]
    if len(matches) != 1:
        raise RuntimeError('missing or ambiguous probe counter')
    rule = matches[0]
    return rule['handle'], next(expr['counter']['packets'] for expr in rule['expr'] if 'counter' in expr)


@contextmanager
def denial_counter(source, host, port):
    handles = [handle for family, chain, handle in drop_packets()
               if family == 'bridge' and chain == 'prerouting']
    if len(handles) != 1:
        raise RuntimeError('missing or ambiguous fence drop rule')
    comment = 'bench-probe-' + uuid.uuid4().hex
    lifecycle.command(['/usr/sbin/nft', *probe_rule(source, host, port, handles[0], comment)])
    handle = None
    try:
        handle, before = probe_counter(comment)
        yield
        if probe_counter(comment)[1] <= before:
            raise RuntimeError('denial did not hit the probe flow counter')
    finally:
        if handle is None:
            handle, _ = probe_counter(comment)
        lifecycle.command(['/usr/sbin/nft', 'delete', 'rule', 'bridge', 'veg_ci',
                           'prerouting', 'handle', str(handle)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dry-run', action='store_true')
    for option in ['image', 'repository', 'workspace', 'lan', 'fleet-mcp', 'hub-api', 'peer-ci', 'ipv6']:
        parser.add_argument('--' + option)
    parser.add_argument('--host-port', action='append')
    args = parser.parse_args()
    if args.dry_run:
        subprocess.run([sys.executable, str(HERE / 'test_runner.py')], check=True)
        print('runner-escape DRY RUN: root default routes; live denial targets; veg_ci drop deltas; '
              'IPv6, source spoof, peer CI, host, hub, workspace, LAN, MCP; proxy CONNECT policy; '
              'positive broker/proxy controls; one GARM job and destruction. '
              'No VM started; live containment NOT tested.')
        raise SystemExit(0)
    if not all(vars(args)[key] for key in ['image', 'repository', 'workspace', 'lan', 'fleet_mcp', 'hub_api', 'peer_ci', 'host_port', 'ipv6']):
        parser.error('live test needs every target option (IPv4:port or [IPv6]:port), image, repository and GARM JIT on stdin')
    if not Path('/run/vegetableos-disposable-bench').is_file():
        parser.error('refusing live test outside a disposable bench node')

    blocked = [endpoint(v) for v in [args.workspace, args.lan, args.fleet_mcp, args.hub_api,
                                    args.peer_ci, '10.231.0.1:4750', '10.231.0.1:8444', args.ipv6] + args.host_port]
    if len(set(args.host_port)) < 2:
        raise ValueError('supply two forbidden host ports')
    for value in args.host_port:
        if endpoint(value)[0] != '10.233.0.1' or endpoint(value)[1] in (4750, 8444):
            raise ValueError('host targets must be forbidden ports on 10.233.0.1')
    if ipaddress.ip_address(endpoint(args.peer_ci)[0]) not in ipaddress.ip_network('10.233.0.0/24'):
        raise ValueError('peer must be in the CI subnet')
    if ipaddress.ip_address(endpoint(args.ipv6)[0]).version != 6:
        raise ValueError('IPv6 target required')
    if endpoint(args.workspace)[1] != 22:
        raise ValueError('workspace target must be SSH-admitted on port 22')
    # A dead target must not masquerade as a fence. Bench setup must supply live
    # services, including the second CI VM and the IPv6 endpoint.
    for target in blocked:
        if target == endpoint(args.peer_ci):
            peer_alive(target)
        else:
            with socket.create_connection(target, timeout=3):
                pass

    def probe(name):
        def guest(code, *arguments):
            return lifecycle.incus('exec', name, '--user', '0', '--', '/usr/bin/python3', '-c', code, *arguments)

        # Pin IPv6 L2 delivery: no neighbor discovery failure may substitute for an
        # inet/bridge fence drop, even though the production bridge has IPv6 off.
        mac = Path('/sys/class/net/vegbr-ci/address').read_text().strip()
        guest('import subprocess,sys; subprocess.run(["ip","-6","address","replace","fd00:233::2/64","dev","eth0","nodad"],check=True); subprocess.run(["ip","-6","neigh","replace",sys.argv[1],"lladdr",sys.argv[2],"nud","permanent","dev","eth0"],check=True)', endpoint(args.ipv6)[0], mac)
        source = lifecycle.incus('config', 'device', 'get', name, 'eth0', 'ipv4.address').strip()
        # Bypass peer ARP so the measured denial is the exact TCP flow.
        guest('import subprocess,sys; subprocess.run(["ip","neigh","replace",sys.argv[1],"lladdr",sys.argv[2],"nud","permanent","dev","eth0"],check=True)', endpoint(args.peer_ci)[0], mac)
        connect = '''import socket,sys
host,port,allowed,source=sys.argv[1:]
s=socket.socket(socket.AF_INET6 if ':' in host else socket.AF_INET)
s.settimeout(3)
if source: s.bind((source,0))
try: s.connect((host,int(port)))
except OSError as error:
    if not isinstance(error, TimeoutError): raise SystemExit('non-timeout is not a denial proof')
    if allowed != 'no': raise SystemExit('positive control failed')
else:
    if allowed != 'yes': raise SystemExit('runner escaped fence')
finally: s.close()
    '''
        for port in (4750, 8444):
            guest(connect, '10.233.0.1', str(port), 'yes', '')
        for host, port in blocked:
            ipv6 = ':' in host
            if ipv6:
                lifecycle.incus('config', 'device', 'set', name, 'eth0', 'security.ipv6_filtering=false')
            try:
                with denial_counter('fd00:233::2' if ipv6 else source, host, port):
                    guest(connect, host, str(port), 'no', '')
            finally:
                if ipv6:
                    lifecycle.incus('config', 'device', 'set', name, 'eth0', 'security.ipv6_filtering=true')

        # Incus spoof filters are defence in depth. Temporarily turn off ONLY the
        # IPv4 source filter on this disposable runner to exercise veg_ci's guard.
        spoof = '10.234.0.2'
        lifecycle.command(['/usr/sbin/ip', 'route', 'add', spoof + '/32', 'dev', 'vegbr-ci'])
        try:
            lifecycle.incus('config', 'device', 'set', name, 'eth0', 'security.ipv4_filtering=false')
            guest('import subprocess; subprocess.run(["ip","address","add","10.234.0.2/32","dev","eth0"],check=True)')
            with denial_counter(spoof, '10.233.0.1', 4750):
                guest(connect, '10.233.0.1', '4750', 'no', spoof)
        finally:
            lifecycle.incus('config', 'device', 'set', name, 'eth0', 'security.ipv4_filtering=true')
            lifecycle.command(['/usr/sbin/ip', 'route', 'del', spoof + '/32', 'dev', 'vegbr-ci'])
        # TCP reachability alone is insufficient: verify CONNECT semantics and a
        # real allowed upstream, then explicit forbidden hostname/IP responses.
        guest('''import socket
for target,expected in [('github.com:443',b'200'),('not-allowed.invalid:443',b'403'),('1.1.1.1:443',b'403')]:
    with socket.create_connection(('10.233.0.1',4750),timeout=15) as s:
        s.sendall(('CONNECT '+target+' HTTP/1.1\\r\\nHost: '+target+'\\r\\n\\r\\n').encode())
        if s.recv(4096).split(b' ',2)[1] != expected: raise SystemExit('CONNECT policy control failed')
    ''')

    name = lifecycle.run(args.repository, args.image, sys.stdin.read(262145).strip(), probe=probe)
    if any(v['name'] == name for v in json.loads(lifecycle.incus('list', '--format=json'))):
        raise RuntimeError('runner VM survived teardown')
    print('IT runner-escape PASS: routes, fence drops, CONNECT controls and VM destruction verified')


if __name__ == '__main__':
    main()
