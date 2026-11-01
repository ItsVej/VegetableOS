#!/usr/bin/env python3
"""IT operator: guest probes inside the disposable operator test node."""
import argparse
import json
from pathlib import Path
import socket
import ipaddress
import subprocess

ROOT = Path(__file__).resolve().parent


def run(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs)


def spoof_drop_packets():
    live = json.loads(run('nft', '-j', 'list', 'chain', 'bridge', 'veg_operator', 'prerouting'))
    drops = []
    for item in live['nftables']:
        expr = item.get('rule', {}).get('expr', [])
        if len(expr) == 3 and expr[0] == {
            'match': {'op': '==', 'left': {'meta': {'key': 'ibrname'}}, 'right': 'vegbr-op'}
        } and expr[-1] == {'drop': None}:
            drops.append(expr[1]['counter']['packets'])
    assert len(drops) == 1, 'expected exactly one operator bridge-prerouting drop rule'
    return drops[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dry-run', action='store_true')
    parser.add_argument('--probe', action='store_true', help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.dry_run:
        subprocess.run(['python3', str(ROOT / 'test_operator.py')], check=True)
        print('IT operator dry-run: pins, configuration, host credential injection and offline installer checked; no VM started.')
        print('LIVE: cargo xtask itest operator creates a disposable offline dev VM, installs the operator recipe and tests synthetic fleet/broker endpoints. Stage the pinned archive in target/template/operator-recipe first. No Incus run here.')
        return
    assert args.probe, 'use cargo xtask itest operator for the disposable harness'
    assert Path('/dev/disk/by-id/virtio-POOL-TEST').exists()
    run('veg-node', 'operator-check')
    config = json.loads(run('incus', 'config', 'show', 'op-operator', '--expanded', '--format=json'))
    settings = config['config']
    assert not any(key.startswith('raw.') for key in settings)
    assert settings['security.guestapi'] == 'false'
    assert settings['boot.autostart'] == 'false'
    assert settings.get('security.nesting', 'false') == 'false'
    assert set(config['devices']) == {'root', 'eth0'}
    assert config['devices']['root']['type'] == 'disk'
    assert not config['devices']['root'].get('source')
    nic = config['devices']['eth0']
    assert nic['network'] == 'vegbr-op' and nic['host_name'] == 'op-operator'
    for key in ('security.ipv4_filtering', 'security.ipv6_filtering', 'security.mac_filtering'):
        assert nic[key] == 'true'
    assert nic['hwaddr'] == '00:16:3e:23:20:02'
    assert nic['ipv6.address'] == 'none'
    assert nic['ipv4.address'] == '10.232.0.2'
    targets = set()
    for interface in json.loads(run('ip', '-json', 'address')):
        if interface['ifname'] == 'vegbr-op':
            continue
        for address in interface.get('addr_info', []):
            ip = ipaddress.ip_address(address['local'])
            if not ip.is_loopback and not ip.is_link_local:
                targets.add(str(ip))
    instances = json.loads(run('incus', 'list', '--format=json'))
    peers = []
    for instance in instances:
        if instance['name'] == 'op-operator' or instance['status'] != 'Running':
            continue
        for interface in instance.get('state', {}).get('network', {}).values():
            for address in interface.get('addresses', []):
                if address.get('scope') == 'global':
                    peers.append(address['address'])
    assert peers, 'live operator proof requires a second running VM as a peer control'
    targets.update(peers)
    # A live closed socket is a false negative control. Keep an actual host
    # listener open and prove it works locally before testing the guest denial.
    with socket.socket() as sentinel:
        sentinel.bind(('10.232.0.1', 49152))
        sentinel.listen(4)
        with socket.create_connection(('10.232.0.1', 49152), timeout=3):
            pass
        probes = r'''
import socket

def probe(ip, port, allowed, source=None):
    family = socket.AF_INET6 if ':' in ip else socket.AF_INET
    with socket.socket(family) as s:
        s.settimeout(2)
        if source: s.bind((source, 0))
        result = s.connect_ex((ip, port))
        assert (result == 0) == allowed, (ip,port,result,source)
for port in (4750,8444): probe('10.232.0.1',port,True)
for port in (22,443,8443,9443,4096,49152): probe('10.232.0.1',port,False)
for ip in ('10.231.0.1','10.231.0.2','192.0.2.1','192.168.1.1','1.1.1.1'):
    for port in (22,443,8443,9443,8444,4750): probe(ip,port,False)
probe('2606:4700:4700::1111',443,False)
'''
        probes += '\nfor ip in ' + repr(sorted(targets)) + ":\n    for port in (22,443,8443,9443,8444,4750): probe(ip,port,False)\n"
        run('incus', 'exec', 'op-operator', '--', 'python3', '-c', probes)
        # Supply a return route so missing routing/rp_filter cannot explain the
        # denial. Require the bridge-prerouting fence itself to count the drop.
        run('ip', 'route', 'add', '10.232.0.6/32', 'dev', 'vegbr-op')
        try:
            before = spoof_drop_packets()
            run('incus', 'exec', 'op-operator', '--', 'sh', '-ec',
                "ip address add 10.232.0.6/32 dev eth0; trap 'ip address del 10.232.0.6/32 dev eth0' EXIT; python3 -c "
                + __import__('shlex').quote(probes.split('for port in (4750')[0] + "\nprobe('10.232.0.1',4750,False,'10.232.0.6')\nprobe('10.232.0.1',8444,False,'10.232.0.6')"))
            assert spoof_drop_packets() > before, 'operator bridge-prerouting drop counter did not increase'
            # Correct source still connects with the temporary host route present.
            run('incus', 'exec', 'op-operator', '--', 'python3', '-c',
                probes.split('for port in (4750')[0] + "\nfor port in (4750,8444): probe('10.232.0.1',port,True,'10.232.0.2')")
        finally:
            run('ip', 'route', 'del', '10.232.0.6/32', 'dev', 'vegbr-op')
        run('incus', 'exec', 'op-operator', '--', 'python3', '-c', probes)

    application_probe = r'''
import http.client, json
c = http.client.HTTPConnection('10.232.0.1',4750,timeout=10)
c.request('POST','/mcp',json.dumps(dict(jsonrpc='2.0',id=1,method='initialize',params=dict(protocolVersion='2025-03-26',capabilities={},clientInfo=dict(name='operator-itest',version='1')))),{'Content-Type':'application/json','Accept':'application/json, text/event-stream'})
r=c.getresponse()
assert r.status == 200, r.status
assert json.loads(r.read())['result']['serverInfo']['name'] == 'vegetableos-fleet'
c.close()
c = http.client.HTTPConnection('10.232.0.1',8444,timeout=10)
c.request('POST','/v1/responses','{}',{'Content-Type':'application/json','Authorization':'Bearer deliberately-invalid-itest-capability'})
r=c.getresponse()
assert r.status == 401, r.status
c.close()
c = http.client.HTTPConnection('10.232.0.1',8444,timeout=10)
c.request('POST','/v1/responses','{}',{'Content-Type':'application/json','Authorization':'Bearer synthetic-task'})
r=c.getresponse()
assert r.status == 200 and json.loads(r.read())['synthetic'], r.status
c.close()
'''
    run('incus', 'exec', 'op-operator', '--', 'python3', '-c', application_probe)
    print('OPERATOR-PROBES-PASS: endpoint controls and direct socket/spoof denials passed')


if __name__ == '__main__':
    main()
