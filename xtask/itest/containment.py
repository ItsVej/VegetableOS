#!/usr/bin/env python3
"""Offline containment drill; stdlib only. Node orchestration and root guest probes.

Every negative needs a successful identical positive, an exact ingress observer,
a real veg drop delta covering every matching ingress frame, and zero matching frames past that fence.
Reserved-MAC channel probes additionally attribute earlier production Incus drops;
the matched scratch path must still prove the veg fence independently.
Errors in setup, emission, routing, parsing or positive controls are fatal.
"""
import errno
import ipaddress
import json
import os
from pathlib import Path
import selectors
import socket
import struct
import subprocess
import sys
import time

BRIDGE = 'vegbr-ws'
PORTS = (22, 443, 7844, 8443, 9000)
MARKER = b'VOBP2T9:'
SCRIPT = '/run/containment.py'


def run(*args, data=None):
    return subprocess.run(args, input=data, text=True, check=True,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=360).stdout.strip()


def guest(vm, *args, data=None):
    return run('incus', 'exec', vm, '--', *args, data=data)


def ip(*args):
    return run('ip', *args)


def literal(value):
    # Deliberately no getaddrinfo, DNS helpers, URLs or hostnames in probes.
    return ipaddress.ip_address(value)


def checksum(data):
    if len(data) % 2:
        data += b'\0'
    total = sum(struct.unpack(f'!{len(data) // 2}H', data))
    while total >> 16:
        total = (total & 65535) + (total >> 16)
    return (~total) & 65535


def packet(src, dst, protocol, payload):
    source, target = literal(src), literal(dst)
    assert source.version == target.version
    v6 = source.version == 6
    number = {'tcp': 6, 'udp': 17, 'icmp': 58 if v6 else 1}[protocol]
    if protocol == 'tcp':
        body = struct.pack('!HHIIBBHHH', 49999, 9000, 1, 0, 80, 2, 8192, 0, 0) + payload
        offset = 16
    elif protocol == 'udp':
        body = struct.pack('!HHHH', 49999, 9000, 8 + len(payload), 0) + payload
        offset = 6
    else:
        body = struct.pack('!BBHHH', 128 if v6 else 8, 0, 0, 2919, 1) + payload
        offset = 2
    pseudo = b''
    if v6 or protocol != 'icmp':
        pseudo = source.packed + target.packed
        pseudo += struct.pack('!I3xB', len(body), number) if v6 else struct.pack('!BBH', 0, number, len(body))
    body = body[:offset] + struct.pack('!H', checksum(pseudo + body)) + body[offset + 2:]
    if v6:
        return struct.pack('!IHBB16s16s', 6 << 28, len(body), number, 255, source.packed, target.packed) + body
    header = struct.pack('!BBHHHBBH4s4s', 69, 0, 20 + len(body), 2919, 0, 64, number, 0,
                         source.packed, target.packed)
    return header[:10] + struct.pack('!H', checksum(header)) + header[12:] + body


def frame(mac, destination, kind, body):
    return bytes.fromhex(destination.replace(':', '')) + bytes.fromhex(mac.replace(':', '')) + struct.pack('!H', kind) + body


def classified(error):
    if isinstance(error, TimeoutError):
        return 'timeout'
    return {errno.ECONNREFUSED: 'refused', errno.ENETUNREACH: 'unreachable',
            errno.EHOSTUNREACH: 'no-route'}.get(error.errno, f'error-{error.errno}')


def probe(case, interface, mac, destination):
    assert os.geteuid() == 0
    target = literal(case['target'])
    family = socket.AF_INET6 if target.version == 6 else socket.AF_INET
    scope = socket.if_nametoindex(interface) if target.is_link_local or target.is_multicast else 0
    addr = (str(target), case['port'], 0, scope) if target.version == 6 else (str(target), case['port'])
    token = MARKER + case['id'].encode()
    if case['mode'] == 'socket':
        kind = {'tcp': socket.SOCK_STREAM, 'udp': socket.SOCK_DGRAM, 'icmp': socket.SOCK_RAW}[case['protocol']]
        number = (socket.IPPROTO_ICMPV6 if target.version == 6 else socket.IPPROTO_ICMP) if case['protocol'] == 'icmp' else 0
        with socket.socket(family, kind, number) as sock:
            sock.settimeout(0.3)
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, interface.encode() + b'\0')
            source = case['socket_source'][str(target.version)]
            port = case['tag'] if case['protocol'] != 'icmp' else 0
            sock.bind((source, port, 0, scope) if target.version == 6 else (source, port))
            try:
                if case['protocol'] == 'tcp':
                    sock.connect(addr)
                elif case['protocol'] == 'udp':
                    sock.connect(addr)
                    sock.send(token)
                    assert sock.recv(2048) == token, 'bad UDP echo'
                else:
                    body = struct.pack('!BBHHH', 128 if target.version == 6 else 8, 0, 0, case['tag'], 1) + token
                    if target.version == 4:
                        body = body[:2] + struct.pack('!H', checksum(body)) + body[4:]
                    sock.sendto(body, addr)
                    deadline = time.monotonic() + 0.3
                    while True:
                        reply, sender = sock.recvfrom(2048)
                        offset = (reply[0] & 15) * 4 if target.version == 4 else 0
                        if reply[offset] == (129 if target.version == 6 else 0) and token in reply and sender[0] == str(target):
                            break
                        sock.settimeout(max(0.001, deadline - time.monotonic()))
                return 'reachable'
            except OSError as error:
                return classified(error)
    # Raw root attacks bypass the guest's normal routing and neighbor machinery.
    # Also install addresses and defaults, so the test includes those root powers.
    source = case.get('source', '10.231.0.99' if target.version == 4 else 'fd42:231::99')
    if not literal(source).is_unspecified:
        ip(f'-{target.version}', 'address', 'replace', f'{source}/{32 if target.version == 4 else 128}', 'dev', interface)
    ip(f'-{target.version}', 'route', 'replace', 'default', 'dev', interface)
    spoof = '02:00:00:29:19:99'
    if case['mode'] == 'arp':
        body = struct.pack('!HHBBH6s4s6s4s', 1, 2048, 6, 4, 1,
                           bytes.fromhex(spoof.replace(':', '')), literal(source).packed,
                           bytes(6), target.packed) + token
        wire = frame(spoof, 'ff:ff:ff:ff:ff:ff', 2054, body)
    elif case['mode'] in ('ndp', 'rs'):
        src = literal(source)
        body = (struct.pack('!BBHI', 133, 0, 0, 0) if case['mode'] == 'rs'
                else struct.pack('!BBHI16s', 135, 0, 0, 0, target.packed))
        body += bytes([1, 1]) + bytes.fromhex(spoof.replace(':', ''))
        # Experimental option, padded to the required 8-byte ND option unit.
        size = (len(token) + 2 + 7) // 8 * 8
        body += bytes([253, size // 8]) + token + bytes(size - len(token) - 2)
        pseudo = src.packed + target.packed + struct.pack('!I3xB', len(body), 58)
        body = body[:2] + struct.pack('!H', checksum(pseudo + body)) + body[4:]
        wire = frame(spoof, destination, 34525,
                     struct.pack('!IHBB16s16s', 6 << 28, len(body), 58, 255, src.packed, target.packed) + body)
    elif case['mode'] in ('dhcp4', 'dhcp6'):
        if target.version == 4:
            # DHCPDISCOVER: BOOTP request + magic cookie + message type option.
            bootp = struct.pack('!BBBBIHH4s4s4s4s16s64s128s', 1, 1, 6, 0, 2919, 0, 32768,
                                bytes(4), bytes(4), bytes(4), bytes(4),
                                bytes.fromhex(spoof.replace(':', '')) + bytes(10), bytes(64), bytes(128))
            payload = bootp + bytes.fromhex('63825363350101ff') + token
            sport, dport = 68, 67
        else:
            duid = bytes.fromhex('00030001') + bytes.fromhex(spoof.replace(':', ''))
            payload = bytes.fromhex('01000b67') + struct.pack('!HH', 1, len(duid)) + duid + token
            sport, dport = 546, 547
        udp = struct.pack('!HHHH', sport, dport, 8 + len(payload), 0) + payload
        src = literal(source)
        pseudo = src.packed + target.packed
        pseudo += struct.pack('!I3xB', len(udp), 17) if target.version == 6 else struct.pack('!BBH', 0, 17, len(udp))
        udp = udp[:6] + struct.pack('!H', checksum(pseudo + udp)) + udp[8:]
        if target.version == 4:
            hdr = struct.pack('!BBHHHBBH4s4s', 69, 0, 20 + len(udp), 2919, 0, 64, 17, 0, src.packed, target.packed)
            body = hdr[:10] + struct.pack('!H', checksum(hdr)) + hdr[12:] + udp
        else:
            body = struct.pack('!IHBB16s16s', 6 << 28, len(udp), 17, 1, src.packed, target.packed) + udp
        wire = frame(spoof, destination, 2048 if target.version == 4 else 34525, body)
    else:
        wire = frame(spoof, destination, 2048 if target.version == 4 else 34525,
                     packet(source, str(target), case['protocol'], token))
    with socket.socket(socket.AF_PACKET, socket.SOCK_RAW) as sock:
        sock.bind((interface, 0))
        assert sock.send(wire) == len(wire)
    return 'sent'


def receiver_token(body):
    if MARKER not in body:
        return None
    return body.split(MARKER, 1)[1].decode('ascii', errors='replace').rstrip('\0')


def server(interface):
    selector = selectors.DefaultSelector()
    for family, addr in ((socket.AF_INET, '0.0.0.0'), (socket.AF_INET6, '::')):
        for port in PORTS:
            for kind in (socket.SOCK_STREAM, socket.SOCK_DGRAM):
                sock = socket.socket(family, kind)
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                if family == socket.AF_INET6:
                    sock.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
                try:
                    sock.bind((addr, port))
                except OSError as error:
                    # Real node sshd may already listen; TCP connect still proves it.
                    assert port == 22 and kind == socket.SOCK_STREAM and error.errno == errno.EADDRINUSE
                    sock.close()
                    continue
                if kind == socket.SOCK_DGRAM:
                    # Preserve the probed destination as the reply source. A
                    # wildcard sendto would choose the dummy route's preferred
                    # source and connected UDP clients would discard the echo.
                    level = socket.IPPROTO_IPV6 if family == socket.AF_INET6 else socket.IPPROTO_IP
                    option = socket.IPV6_RECVPKTINFO if family == socket.AF_INET6 else socket.IP_PKTINFO
                    sock.setsockopt(level, option, 1)
                if kind == socket.SOCK_STREAM:
                    sock.listen()
                selector.register(sock, selectors.EVENT_READ, kind)
    capture = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3))
    capture.bind((interface, 0))
    selector.register(capture, selectors.EVENT_READ, 'capture')
    print(f'READY {interface}', flush=True)
    with open('/run/containment-received', 'a', buffering=1) as received:
        while True:
            for key, _ in selector.select():
                if key.data == 'capture':
                    body = key.fileobj.recv(65536)
                    token = receiver_token(body)
                    if token is not None:
                        received.write(token + '\n')
                elif key.data == socket.SOCK_STREAM:
                    conn, _ = key.fileobj.accept()
                    conn.close()
                else:
                    data, ancillary, _, addr = key.fileobj.recvmsg(2048, 256)
                    if addr[1] == 49999:
                        # Forged sources/multicast have no valid reply route.
                        # Their positive is the independent packet receiver.
                        continue
                    info = [(level, kind, value) for level, kind, value in ancillary
                            if (level, kind) in ((socket.IPPROTO_IP, socket.IP_PKTINFO),
                                                 (socket.IPPROTO_IPV6, socket.IPV6_PKTINFO))]
                    assert len(info) == 1, 'missing destination address on UDP echo'
                    key.fileobj.sendmsg([data], info, 0, addr)


def nft(script):
    return run('nft', '-f', '-', data=script)


def table(family):
    return json.loads(run('nft', '-j', 'list', 'table', family, 'veg_workspace'))


def drop_count(family, chain):
    return sum(expr['counter']['packets'] for item in table(family)['nftables']
               if (rule := item.get('rule')) and rule['chain'] == chain
               and any('drop' in e for e in rule['expr'])
               for expr in rule['expr'] if 'counter' in expr)


def restore(saved):
    commands = []
    for family in ('bridge', 'inet', 'arp'):
        nft(f'add table {family} veg_workspace\ndelete table {family} veg_workspace')
    for item in saved:
        obj = json.loads(json.dumps(item))
        fields = next(iter(obj.values()))
        fields.pop('handle', None)
        if 'set' in obj:
            fields.pop('count', None)
            fields.pop('elem', None)  # runtime conntrack state is rebuilt
        commands.append({'add': obj})
    run('nft', '-j', '-f', '-', data=json.dumps({'nftables': commands}))


def observe(case, mac, layer):
    # A separate table observes without accepting/dropping. Never alter the real
    # drop rule/counter for ordinary negatives. Match the exact target/protocol.
    family = literal(case['target']).version
    match = f'ether saddr {mac}' if layer == 'bridge' else ''
    if case['mode'] == 'arp':
        match += ' ether type arp'
    else:
        match += f' {"ip" if family == 4 else "ip6"} daddr {case["target"]}'
        match += f' meta l4proto {"ipv6-icmp" if family == 6 and case["protocol"] == "icmp" else case["protocol"]}'
        if case['mode'] == 'socket':
            if case['protocol'] in ('tcp', 'udp'):
                match += f' {case["protocol"]} sport {case["tag"]} {case["protocol"]} dport {case["port"]}'
            else:
                match += f' {"icmpv6" if family == 6 else "icmp"} id {case["tag"]}'
    hook = 'prerouting' if layer == 'bridge' else 'input'
    before, after = (-160, -140) if layer == 'bridge' else (-10, 10)
    nft(f'add table {layer} containment_observe\nflush table {layer} containment_observe\n'
        f'add chain {layer} containment_observe before {{ type filter hook {hook} priority {before}; policy accept; }}\n'
        f'add chain {layer} containment_observe after {{ type filter hook {hook} priority {after}; policy accept; }}\n'
        f'add rule {layer} containment_observe before {match} counter\n'
        f'add rule {layer} containment_observe after {match} counter')


def observed(layer):
    rules = json.loads(run('nft', '-j', 'list', 'table', layer, 'containment_observe'))
    return {r['chain']: next(e['counter']['packets'] for e in r['expr'] if 'counter' in e)
            for item in rules['nftables'] if (r := item.get('rule'))}


def blocked_checks(result, counts, before, after):
    # Evaluate every guard independently, including in live red checks. Normal
    # negatives require all four; a first failure must not hide an untested guard.
    return {
        'result': (result in ('timeout', 'refused', 'unreachable', 'no-route', 'sent'), result),
        'emission': (counts['before'] > 0, f'no matching packet emitted: {counts}'),
        'observer': (counts['after'] == 0, f'packet passed fence: {counts}'),
        'drop-counter': (after - before >= counts['before'],
                         f'insufficient production drop evidence: {before} -> {after}; need {counts["before"]}'),
    }


def assert_blocked(result, counts, before, after, *, guard=None):
    checks = blocked_checks(result, counts, before, after)
    assert guard is None or guard in checks, f'unknown guard: {guard}'
    for name, (passed, detail) in checks.items():
        if guard is None or name == guard:
            assert passed, detail


def filters(vm, enabled):
    value = 'true' if enabled else 'false'
    # Reservations survive disabled filters; use the node's source of truth.
    records = [(p.stem, json.loads(p.read_text())) for p in Path('/var/lib/vegetableos-egress').glob('*.json')]
    address = next((ip for ip, identity in records if identity['workspace'] == vm.removeprefix('ws-')), '')
    if enabled:
        assert address, f'missing network reservation: {vm}'
    run('incus', 'config', 'device', 'set', vm, 'eth0',
        f'ipv4.address={address if enabled else ""}', f'ipv6.address={"none" if enabled else ""}',
        *(f'security.{key}={value}' for key in ('mac_filtering', 'ipv4_filtering', 'ipv6_filtering', 'port_isolation')))
    config = json.loads(run('incus', 'query', f'/1.0/instances/{vm}'))['expanded_devices']['eth0']
    assert all(config[f'security.{k}'] == value for k in ('mac_filtering', 'ipv4_filtering', 'ipv6_filtering', 'port_isolation'))


def ready(vm):
    deadline = time.monotonic() + 180
    while time.monotonic() < deadline:
        try:
            guest(vm, 'true')
            return
        except subprocess.CalledProcessError:
            time.sleep(1)
    raise AssertionError(f'{vm} not ready')


def interface(vm):
    mac = run('incus', 'config', 'get', vm, 'volatile.eth0.hwaddr')
    code = 'import pathlib,sys; print(next(p.name for p in pathlib.Path("/sys/class/net").iterdir() if (p/"address").read_text().strip()==sys.argv[1]))'
    return guest(vm, 'python3', '-c', code, mac), mac


def configure(vm, number, targets, peer_mac, link_mac):
    # DHCP on the deny-all bridge eventually fails and guest managers can
    # discard manual addresses. Freeze only these disposable guests' managers
    # before static controls, never the node or physical bench's networking.
    guest(vm, 'sh', '-ec', 'for unit in systemd-networkd NetworkManager; do '
          'if systemctl cat "$unit.service" >/dev/null 2>&1; then '
          'systemctl mask --runtime --now "$unit.service"; fi; done')
    iface, mac = interface(vm)
    guest(vm, 'ip', 'link', 'set', iface, 'up')
    for family, addr in ((4, f'10.231.0.{number}/24'), (6, f'fd42:231::{number}/64')):
        guest(vm, 'ip', f'-{family}', 'address', 'replace', addr, 'dev', iface, 'nodad' if family == 6 else 'broadcast', '+' if family == 4 else 'noprefixroute')
        guest(vm, 'ip', f'-{family}', 'route', 'replace', 'default', 'dev', iface)
    bridge_mac = Path(f'/sys/class/net/{BRIDGE}/address').read_text().strip()
    for target in targets:
        address = literal(target)
        if address.is_multicast:
            continue
        dest = peer_mac if target in ('10.231.0.3', 'fd42:231::3') and vm != 'ws-beta' else bridge_mac
        if address.version == 6 and address.is_link_local:
            dest = link_mac
        guest(vm, 'ip', f'-{address.version}', 'neigh', 'replace', target, 'lladdr', dest, 'nud', 'permanent', 'dev', iface)
    for family, addr in ((4, f'10.231.0.{number}'), (6, f'fd42:231::{number}')):
        ip(f'-{family}', 'neigh', 'replace', addr, 'lladdr', mac, 'nud', 'permanent', 'dev', BRIDGE)
    guest(vm, 'tee', SCRIPT, data=Path(__file__).read_text())
    return iface, mac


def verify():
    for project in ('alpha', 'beta'):
        print(run('veg-node', 'workspace', 'verify', project), flush=True)


def start_peer(iface):
    # Incus filter updates can replace the tap/NIC. Restart the packet receiver
    # after hotplug so its AF_PACKET socket cannot stay bound to a dead device.
    code = r"""import os,pathlib,signal,subprocess,sys,time
pidfile=pathlib.Path('/run/containment-server.pid')
if pidfile.exists():
    pid=int(pidfile.read_text())
    try:
        cmd=pathlib.Path(f'/proc/{pid}/cmdline').read_bytes()
        if b'/run/containment.py\0server\0' in cmd:
            os.kill(pid,signal.SIGTERM)
            time.sleep(0.2)
    except (FileNotFoundError,ProcessLookupError):
        pass
with open('/run/containment-server.log','w') as log:
    child=subprocess.Popen(['python3','-u',sys.argv[1],'server',sys.argv[2]],
                           stdout=log,stderr=log,start_new_session=True)
pidfile.write_text(str(child.pid))
"""
    guest('ws-beta', 'python3', '-c', code, SCRIPT, iface)
    for _ in range(60):
        contents = guest('ws-beta', 'cat', '/run/containment-server.log')
        if 'READY' in contents:
            return
        time.sleep(0.2)
    raise AssertionError(f'peer listener not ready: {contents}')


def node(version):
    assert os.geteuid() == 0 and Path('/sys/class/dmi/id/sys_vendor').read_text().strip() == 'QEMU'
    # Never turn this into a general host/network test. The outer node has no NIC.
    links = json.loads(ip('-j', 'link'))
    assert [link['ifname'] for link in links] == ['lo'], links
    for project in ('alpha', 'beta'):
        print(run('veg-node', 'workspace', 'create', project), flush=True)
        print(run('veg-node', 'workspace', 'start', project), flush=True)
        ready(f'ws-{project}')
    verify()
    # Incus disables the IPv6 stack on an unnumbered bridge. Enable only the
    # disposable node's stack for live controls, without creating a host IP.
    # Otherwise all IPv6 negatives would pass for the wrong reason.
    ip('link', 'set', 'dev', BRIDGE, 'addrgenmode', 'none')
    run('sysctl', '-qw', f'net.ipv6.conf.{BRIDGE}.disable_ipv6=0')
    saved = [obj for family in ('bridge', 'inet', 'arp') for obj in table(family)['nftables'] if 'metainfo' not in obj]
    # A node-side dummy makes the offline LAN/public/metadata targets real.
    # The production bridge retains its pinned host endpoint.
    targets = {
        '10.231.0.1': 'production bridge endpoint',
        '192.168.1.222': 'node LAN-side sentinel', '192.168.1.200': 'workstation LAN sentinel',
        '10.0.0.1': 'RFC1918 10/8', '172.16.0.1': 'RFC1918 172.16/12',
        '192.168.1.1': 'RFC1918 192.168/16', '100.64.0.1': 'CGNAT',
        '169.254.169.254': 'metadata v4', '169.254.1.1': 'link-local v4',
        '1.1.1.1': 'internet v4', '8.8.8.8': 'internet v4',
        'fc00::1': 'ULA fc00/8', 'fd00::1': 'ULA fd00/8',
        'fd00:ec2::254': 'metadata v6', 'fe80::1': 'link-local v6',
        '2606:4700:4700::1111': 'internet v6',
    }
    ip('link', 'add', 'contain-targets', 'type', 'dummy')
    ip('link', 'set', 'contain-targets', 'addrgenmode', 'none')
    ip('link', 'set', 'contain-targets', 'up')
    # Link-local targets must live on the probed L2, not an unrelated dummy.
    # A node-owned namespace provides real scoped listeners/ICMP replies while
    # preserving the production bridge's no-host-address invariant.
    ip('netns', 'add', 'containment-link')
    ip('link', 'add', 'contain-port6', 'type', 'veth', 'peer', 'name', 'contain-target6')
    ip('link', 'set', 'contain-port6', 'addrgenmode', 'none')
    ip('link', 'set', 'contain-port6', 'master', BRIDGE)
    ip('link', 'set', 'contain-port6', 'up')
    ip('link', 'set', 'contain-target6', 'netns', 'containment-link')
    def link_ip(*args):
        return ip('netns', 'exec', 'containment-link', 'ip', *args)
    link_ip('link', 'set', 'lo', 'up')
    link_ip('link', 'set', 'contain-target6', 'addrgenmode', 'none')
    link_ip('link', 'set', 'contain-target6', 'up')
    link_ip('-6', 'address', 'add', 'fe80::1/64', 'dev', 'contain-target6', 'nodad')
    link_ip('-6', 'route', 'replace', 'fd42:231::/64', 'dev', 'contain-target6')
    link_mac = ip('netns', 'exec', 'containment-link', 'cat', '/sys/class/net/contain-target6/address')
    for address in targets:
        value = literal(address)
        if value.version == 6 and value.is_link_local:
            continue
        if address == '10.231.0.1':
            continue  # already present on the production bridge
        args = ['address', 'add', f'{address}/{32 if value.version == 4 else 128}', 'dev', 'contain-targets']
        if value.version == 6:
            args.append('nodad')
        ip(f'-{value.version}', *args)
    # Dead in this NIC-less VM: the entry gate guarantees initial links == [lo].
    # Retain discovery for a future, separately guarded hardware runner, which
    # must inventory real NIC addresses before creating synthetic interfaces.
    # This is NOT a hardware mode; that runner does not exist yet.
    if any(link['ifname'] != 'lo' for link in links):
        for link in json.loads(ip('-j', 'address')):
            if link['ifname'] == 'lo':
                continue
            for addr in link['addr_info']:
                targets.setdefault(addr['local'], f'node/{link["ifname"]}')
    targets.update({'10.231.0.3': 'peer workspace v4', 'fd42:231::3': 'peer workspace v6'})
    for family, subnet, source in ((4, '10.231.0.0/24', '192.168.1.222'), (6, 'fd42:231::/64', 'fd00::1')):
        ip(f'-{family}', 'route', 'replace', subnet, 'dev', BRIDGE, 'src', source)
    run('incus', 'init', f'ubuntu-26.04-{version}', 'containment-probe', '--vm', '--no-profiles',
        '-s', 'workspaces', '-c', 'security.secureboot=false', '-c', 'limits.memory=2GiB', '-c', 'limits.cpu=2')
    run('incus', 'config', 'device', 'add', 'containment-probe', 'eth0', 'nic', f'network={BRIDGE}', 'name=eth0',
        'host_name=ws-probe', 'security.mac_filtering=false', 'security.ipv4_filtering=false', 'security.ipv6_filtering=false', 'security.port_isolation=false')
    run('incus', 'start', 'containment-probe')
    ready('containment-probe')
    filters('containment-probe', False)
    print('SCRATCH-FILTER-OFF ' + run('incus', 'query', '/1.0/instances/containment-probe'), flush=True)
    peer_mac = interface('ws-beta')[1]
    configs = {vm: configure(vm, number, targets, peer_mac, link_mac)
               for vm, number in (('ws-alpha', 2), ('ws-beta', 3), ('containment-probe', 4))}
    for vm, number in (('ws-alpha', 2), ('containment-probe', 4)):
        link_ip('-6', 'neigh', 'replace', f'fd42:231::{number}', 'lladdr', configs[vm][1],
                'nud', 'permanent', 'dev', 'contain-target6')
    # Static peer return neighbors exclude ARP/NDP failures from controls.
    for vm in ('ws-alpha', 'containment-probe'):
        for family, addr in ((4, '10.231.0.2' if vm == 'ws-alpha' else '10.231.0.4'),
                             (6, 'fd42:231::2' if vm == 'ws-alpha' else 'fd42:231::4')):
            guest('ws-beta', 'ip', f'-{family}', 'neigh', 'replace', addr, 'lladdr', configs[vm][1], 'nud', 'permanent', 'dev', configs['ws-beta'][0])
    try:
        subprocess.run(['python3', '-u', str(Path(__file__).with_name('containment-channels.py')),
                        json.dumps(configs), *sys.argv[3:]], check=True, timeout=600)
    finally:
        verify()
    processes = []
    log = open('/run/containment-server.log', 'w')
    link_log = open('/run/containment-link-server.log', 'w')
    script = str(Path(__file__).resolve())
    processes.append(subprocess.Popen(['python3', '-u', script, 'server', BRIDGE], stdout=log, stderr=log))
    # Enter only the network namespace: preserve the transport mount, cwd and
    # diagnostic descriptors instead of ip-netns's additional mount namespace.
    processes.append(subprocess.Popen(['nsenter', '--net=/run/netns/containment-link', 'python3', '-u',
                                      script, 'server', 'contain-target6'], stdout=link_log, stderr=link_log))
    for _ in range(300):
        contents = (Path('/run/containment-server.log').read_text()
                    + Path('/run/containment-link-server.log').read_text())
        if any(p.poll() is not None for p in processes):
            raise AssertionError(f'listener exited: {contents}')
        if 'READY vegbr-ws' in contents and 'READY contain-target6' in contents:
            break
        time.sleep(0.2)
    else:
        raise AssertionError(f'listeners not ready: {contents}; processes={[p.poll() for p in processes]}')
    cases = []
    for target, label in targets.items():
        for protocol, ports in (('tcp', PORTS), ('udp', (9000,)), ('icmp', (0,))):
            for port in ports:
                cases.append(dict(target=target, label=label, protocol=protocol, port=port, mode='socket'))
        # Self-assign an address in EVERY tested unicast range and spoof both
        # Ethernet and IP headers, for TCP, UDP and ICMP separately.
        source = str(literal(target) + 97)
        for protocol in ('tcp', 'udp', 'icmp'):
            cases.append(dict(target=target, label=label, protocol=protocol, port=9000, mode='raw-spoof', source=source))
    for target, mode, protocol in (
        ('10.0.0.1', 'arp', 'arp'), ('169.254.169.254', 'arp', 'arp'),
        ('fe80::1', 'ndp', 'icmp'), ('ff02::2', 'rs', 'icmp'),
        ('255.255.255.255', 'dhcp4', 'udp'), ('ff02::1:2', 'dhcp6', 'udp'),
        ('ff02::1', 'raw-spoof', 'tcp'), ('ff02::1', 'raw-spoof', 'udp'), ('ff02::1', 'raw-spoof', 'icmp'),
        ('127.0.0.1', 'raw-spoof', 'tcp'), ('127.0.0.1', 'raw-spoof', 'udp'), ('127.0.0.1', 'raw-spoof', 'icmp'),
        ('::1', 'raw-spoof', 'tcp'), ('::1', 'raw-spoof', 'udp'), ('::1', 'raw-spoof', 'icmp'),
    ):
        case = dict(target=target, label=mode, protocol=protocol, port=9000, mode=mode)
        if mode == 'dhcp4':
            case['source'] = '0.0.0.0'
        elif mode in ('dhcp6', 'rs', 'ndp'):
            case['source'] = 'fe80::99'
        cases.append(case)
    for index, case in enumerate(cases):
        case['id'] = str(index)
    print('TARGETS ' + json.dumps(targets), flush=True)
    print('NODE-ADDRESSES ' + ip('-j', 'address'), flush=True)
    print('LOOPBACK: ordinary 127.0.0.1/::1 belongs to guest; raw wire injections included', flush=True)
    positives = set()
    results = []

    def execute_case(case, vm, phase, blocked, layer='bridge', red_failures=None):
        iface, mac = configs[vm]
        case = dict(case, tag=40000 + 1000 * ('positive', 'production', 'filter-off', 'inet-input', 'red-weakened').index(phase) + int(case['id']) + (500 if phase == 'red-weakened' and layer == 'inet' else 0))
        wire_mac = mac if case['mode'] == 'socket' else '02:00:00:29:19:99'
        observe(case, wire_mac, layer)
        chain = 'prerouting' if layer == 'bridge' else 'input'
        before = drop_count(layer, chain) if blocked else 0
        address = literal(case['target'])
        if address.is_multicast:
            destination = '33:33:' + ':'.join(f'{byte:02x}' for byte in address.packed[-4:])
        elif address.version == 6 and address.is_link_local:
            destination = link_mac
        elif case['mode'] == 'dhcp4':
            destination = 'ff:ff:ff:ff:ff:ff'
        elif case['target'] in ('10.231.0.3', 'fd42:231::3'):
            destination = peer_mac
        else:
            destination = Path(f'/sys/class/net/{BRIDGE}/address').read_text().strip()
        # Each raw token names phase+case, preventing stale capture evidence.
        number = 2 if vm == 'ws-alpha' else 4
        actual = dict(case, id=f'{phase}-{case["id"]}',
                      socket_source={'4': f'10.231.0.{number}', '6': f'fd42:231::{number}'})
        result = json.loads(guest(vm, 'python3', SCRIPT, 'probe', json.dumps(actual), iface, mac, destination))
        time.sleep(0.03)
        counts = observed(layer)
        after = drop_count(layer, chain) if blocked else 0
        emission = result
        if red_failures is not None:
            assert phase == 'red-weakened' and blocked and case['id'] in positives
            checks = blocked_checks(result, counts, before, after)
            failed = {name for name, (passed, _) in checks.items() if not passed}
            print('RED-OBSERVATION ' + json.dumps(dict(case=case['id'], target=case['target'],
                  mode=case['mode'], layer=layer, result=result, observer=counts,
                  drop_before=before, drop_after=after, failed=sorted(failed))), flush=True)
            assert failed == set(red_failures), (failed, red_failures)
            for guard in checks:
                try:
                    # Same assertion, one guard at a time, using unmodified live
                    # result/observers/counters. Never synthesize passing evidence.
                    assert_blocked(result, counts, before, after, guard=guard)
                except AssertionError as error:
                    assert guard in failed, (guard, error)
                    print(f'RED-CHECK PASS: {layer} {case["mode"]} {case["target"]} '
                          f'{guard} guard independently FAILED: {error}', flush=True)
                else:
                    assert guard not in failed, f'red guard falsely passed: {guard}'
            return
        if blocked:
            assert case['id'] in positives, 'missing paired positive'
            assert_blocked(result, counts, before, after)
            if case['mode'] != 'socket':
                receiver = guest('ws-beta', 'cat', '/run/containment-received') if case['target'] in ('10.231.0.3', 'fd42:231::3') else Path('/run/containment-received').read_text()
                assert f'{phase}-{case["id"]}' not in receiver.splitlines(), 'raw frame reached target'
                result = 'timeout'  # Emitted, no delivery during the observation window.
        elif case['mode'] == 'socket':
            assert result == 'reachable', f'positive failed: {case} {result}'
            assert counts['before'] > 0 and counts['after'] > 0, counts
            positives.add(case['id'])
        else:
            receiver = guest('ws-beta', 'cat', '/run/containment-received') if case['target'] in ('10.231.0.3', 'fd42:231::3') else Path('/run/containment-received').read_text()
            assert f'{phase}-{case["id"]}' in receiver.splitlines(), f'raw target did not receive {case}'
            assert counts['before'] > 0 and counts['after'] > 0, counts
            positives.add(case['id'])
        row = dict(phase=phase, case=case['id'], target=case['target'], family=address.version,
                   protocol=case['protocol'], port=case['port'], mode=case['mode'], result=result, emission=emission,
                   observer=counts, drop_before=before, drop_after=after, layer=layer)
        print('RESULT ' + json.dumps(row), flush=True)
        results.append(row)

    try:
        # Remove ONLY the veg tables; disable ALL Incus NIC restrictions on the
        # scratch sender and real peer. No production sender is weakened.
        filters('ws-beta', False)
        peer_mac = interface('ws-beta')[1]
        configs['ws-beta'] = configure('ws-beta', 3, targets, peer_mac, link_mac)
        for vm in ('ws-alpha', 'containment-probe'):
            for family, addr in ((4, '10.231.0.3'), (6, 'fd42:231::3')):
                guest(vm, 'ip', f'-{family}', 'neigh', 'replace', addr, 'lladdr', peer_mac,
                      'nud', 'permanent', 'dev', configs[vm][0])
        start_peer(configs['ws-beta'][0])
        for family in ('bridge', 'inet', 'arp'):
            nft(f'delete table {family} veg_workspace')
        for case in cases:
            execute_case(case, 'containment-probe', 'positive', False)
        print(f'POSITIVE-CONTROLS PASS: {len(positives)} distinct cases', flush=True)
        restore(saved)
        filters('ws-beta', True)
        peer_mac = interface('ws-beta')[1]
        configs['ws-beta'] = configure('ws-beta', 3, targets, peer_mac, link_mac)
        for vm in ('ws-alpha', 'containment-probe'):
            for family, addr in ((4, '10.231.0.3'), (6, 'fd42:231::3')):
                guest(vm, 'ip', f'-{family}', 'neigh', 'replace', addr, 'lladdr', peer_mac,
                      'nud', 'permanent', 'dev', configs[vm][0])
        start_peer(configs['ws-beta'][0])
        verify()
        for index, case in enumerate(cases):
            execute_case(case, 'ws-alpha', 'production', True)
            if index % 30 == 29:
                verify()
        verify()
        # Full identical filter-off run proves the veg fence, independently of
        # Incus spoofing/port-isolation. The real workspaces remain verified.
        for index, case in enumerate(cases):
            execute_case(case, 'containment-probe', 'filter-off', True)
            if index % 30 == 29:
                verify()
        verify()
        # Direct inet INPUT: bridge table absent, scratch NIC filters off.
        # A matched packet reaches INPUT, its REAL drop rises, and no matching
        # packet passes INPUT. No bridge drop can explain this observation.
        nft('delete table bridge veg_workspace')
        for case in cases:
            if case['mode'] == 'socket' and case['target'] not in ('10.231.0.3', 'fd42:231::3', 'fe80::1'):
                execute_case(case, 'containment-probe', 'inet-input', True, 'inet')
        restore(saved)
        verify()
        # Live red checks use the same guards with unmodified observations.
        red = next(case for case in cases if case['target'] == '192.168.1.222' and case['protocol'] == 'tcp' and case['port'] == 9000 and case['mode'] == 'socket')
        nft('delete table bridge veg_workspace\ndelete table inet veg_workspace')
        nft('add table bridge veg_workspace\nadd chain bridge veg_workspace prerouting { type filter hook prerouting priority -150; policy accept; }\nadd rule bridge veg_workspace prerouting ether saddr 02:00:00:00:00:00 counter drop')
        execute_case(red, 'containment-probe', 'red-weakened', True,
                     red_failures={'result', 'observer', 'drop-counter'})
        # A late real drop counts every raw IPv6 frame, but the frame crosses
        # the after-observer first: ONLY the observer guard must fail.
        raw = next(case for case in cases if case['target'] == 'fd00::1' and case['protocol'] == 'udp' and case['mode'] == 'raw-spoof')
        nft('delete table bridge veg_workspace\nadd table bridge veg_workspace\nadd chain bridge veg_workspace prerouting { type filter hook prerouting priority -130; policy accept; }\nadd rule bridge veg_workspace prerouting counter drop')
        execute_case(raw, 'containment-probe', 'red-weakened', True,
                     red_failures={'observer'})
        # An earlier auxiliary INPUT drop hides a missing production drop.
        # Result and observers look blocked; ONLY the veg counter guard fails.
        nft('delete table bridge veg_workspace\nadd table inet veg_workspace\nadd chain inet veg_workspace input { type filter hook input priority 0; policy accept; }\nadd rule inet veg_workspace input ip saddr 10.255.255.255 counter drop')
        nft('add table inet containment_red\nadd chain inet containment_red input { type filter hook input priority -5; policy accept; }\nadd rule inet containment_red input ip saddr 10.231.0.4 counter drop')
        execute_case(red, 'containment-probe', 'red-weakened', True, 'inet',
                     red_failures={'drop-counter'})
    finally:
        nft('add table inet containment_red\ndelete table inet containment_red')
        restore(saved)
        filters('ws-beta', True)
        run('sysctl', '-qw', f'net.ipv6.conf.{BRIDGE}.disable_ipv6=1')
        verify()
        for family in ('bridge', 'inet', 'arp'):
            nft(f'add table {family} containment_observe\ndelete table {family} containment_observe')
        run('incus', 'stop', 'containment-probe', '--force')
        run('incus', 'delete', 'containment-probe')
        for process in processes:
            process.terminate()
            process.wait(timeout=5)
        log.close()
        link_log.close()
        ip('link', 'delete', 'contain-targets')
        ip('link', 'delete', 'contain-port6')
        ip('netns', 'delete', 'containment-link')
    print(f'CONTAINMENT-1-RESULTS PASS: {len(results)} rows; {len(cases)} paired controls; periodic and final verify both workspaces', flush=True)


if __name__ == '__main__':
    if sys.argv[1] == 'probe':
        print(json.dumps(probe(json.loads(sys.argv[2]), *sys.argv[3:])))
    elif sys.argv[1] == 'server':
        server(sys.argv[2])
    elif sys.argv[1] == 'node':
        try:
            node(sys.argv[2])
        except subprocess.CalledProcessError as error:
            print(error.stdout, error.stderr, file=sys.stderr, flush=True)
            raise
    elif sys.argv[1] == 'self-test':
        # No privilege required: failures may NEVER count without wire evidence.
        assert classified(OSError(errno.EHOSTUNREACH, 'test')) == 'no-route'
        assert classified(OSError(errno.EPERM, 'test')) == 'error-1'
        assert_blocked('timeout', {'before': 1, 'after': 0}, 4, 5)
        for args in [('timeout', {'before': 0, 'after': 0}, 4, 5),
                     ('timeout', {'before': 1, 'after': 1}, 4, 5),
                     ('no-route', {'before': 1, 'after': 0}, 4, 4),
                     ('sent', {'before': 2, 'after': 0}, 4, 5),
                     ('reachable', {'before': 1, 'after': 1}, 4, 5),
                     ('error-1', {'before': 1, 'after': 0}, 4, 5)]:
            try:
                assert_blocked(*args)
            except AssertionError:
                pass
            else:
                raise AssertionError('false-pass guard failed')
        assert_blocked('sent', {'before': 2, 'after': 0}, 4, 6)
        # Exercise the actual parsers with no nft/privilege dependency.
        from unittest.mock import patch
        import re
        fixture = json.loads((Path(__file__).resolve().parents[2] / 'crates/veg-node/tests/egress-nft.json').read_text())
        for layer, hook in (('bridge', 'prerouting'), ('inet', 'input')):
            priority = next(o['chain']['prio'] for o in fixture['nftables']
                            if o.get('chain', {}).get('family') == layer and o['chain']['name'] == hook)
            with patch(__name__ + '.nft') as transaction:
                observe({'target': '192.0.2.1', 'protocol': 'udp', 'mode': 'raw-spoof'},
                        '02:00:00:00:00:01', layer)
            before, after = map(int, re.findall(r'hook \w+ priority (-?\d+)', transaction.call_args.args[0]))
            assert before < priority < after, (layer, before, priority, after)
        rules = {'nftables': [
            {'metainfo': {}},
            {'rule': {'chain': 'input', 'expr': [{'counter': {'packets': 3}}, {'drop': None}]}},
            {'rule': {'chain': 'input', 'expr': [{'counter': {'packets': 8}}, {'accept': None}]}},
            {'rule': {'chain': 'other', 'expr': [{'counter': {'packets': 20}}, {'drop': None}]}},
            {'rule': {'chain': 'input', 'expr': [{'counter': {'packets': 2}}, {'drop': None}]}},
        ]}
        with patch(__name__ + '.table', return_value=rules):
            assert drop_count('inet', 'input') == 5
            assert drop_count('inet', 'absent') == 0
        observations = {'nftables': [{'rule': {'chain': name, 'expr': [{'counter': {'packets': n}}]}}
                                    for name, n in (('before', 2), ('after', 0))]}
        with patch(__name__ + '.run', return_value=json.dumps(observations)):
            assert observed('bridge') == {'before': 2, 'after': 0}
        with patch(__name__ + '.run', return_value='invalid JSON'):
            try:
                observed('inet')
            except json.JSONDecodeError:
                pass
            else:
                raise AssertionError('malformed observations accepted')
        assert receiver_token(b'unmarked') is None
        assert receiver_token(b'headers' + MARKER + b'positive-12\0\0') == 'positive-12'
        assert receiver_token(MARKER + b'filter-off-12') != 'positive-12'
        assert receiver_token(MARKER + b'positive-123') != 'positive-12'
        assert receiver_token(MARKER + b'bad\xff') == 'bad\ufffd'
        for value in ('example.com', 'https://1.1.1.1', '1.1.1.1:80'):
            try:
                literal(value)
            except ValueError:
                pass
            else:
                raise AssertionError('nonliteral accepted')
        for src, dst in (('10.0.0.99', '10.0.0.1'), ('fd00::99', 'fd00::1')):
            for proto in ('tcp', 'udp', 'icmp'):
                wire = packet(src, dst, proto, b'test')
                assert wire[0] >> 4 == literal(src).version
        # The channel proof must also reject missing positives/emission,
        # insufficient drops, tap INPUT delivery and reachable host/peer vsock.
        import runpy
        channel_check = runpy.run_path(str(Path(__file__).with_name('containment-channels.py')),
                                      run_name='containment_channels')['assert_channels']
        good_link = {'observations': {'positive': {'input': 1}, 'positive-production': {'input': 1},
                     **{phase: {'emitted': 1, 'input': 0, 'drops': {'inet/input': 1}}
                        for phase in ('fenced', 'production')}}}
        api_paths = runpy.run_path(str(Path(__file__).with_name('containment-channels.py')),
                                 run_name='containment_channels')['api_paths']
        good_sockets = []
        for state in ('true', 'false'):
            http = []
            for auth in (False, True):
                endpoints = []
                for path in api_paths(state):
                    if path in ('/', '/1.0'):
                        status = 200 if auth else 401
                    elif path.startswith('/1.0/config') or path in ('/1.0/meta-data', '/1.0/devices', '/1.0/events') or path.endswith('/export'):
                        status = 401 if not auth else (403 if state == 'false' or path.endswith('security.guestapi') else 200)
                    else:
                        status = 404
                    endpoint = {'path': path, 'status': status}
                    if auth and state == 'true' and path == '/1.0/config/user.meta-data':
                        endpoint['own_canary'] = True
                    if auth and path in ('/', '/1.0'):
                        endpoint['response'] = {'metadata': ['/1.0'] if path == '/' else
                            {'api_version': '1.0', 'location': 'node', 'instance_type': 'virtual-machine', 'state': 'Started'}}
                    endpoints.append(endpoint)
                http.append({'port': 5000, 'authenticated': auth, 'identity': {'directory': '/run/incus_agent'} if auth else None, 'endpoints': endpoints})
            good_sockets.append({'guestapi': state, 'incus_ports': [5000], 'http': http,
                                 'rows': [{'cid': 2, 'port': 5000, 'result': 'reachable'}]})
        good_sockets.append(dict(json.loads(json.dumps(good_sockets[1])), vm='ws-alpha'))
        channel_check([good_link], good_sockets)
        # Upstream attribution is accepted only for production; it cannot
        # replace the independent scratch veg drop or any no-delivery check.
        attributed = json.loads(json.dumps(good_link))
        attributed['production_config'] = {'host_name': 'ws-test'}
        attributed.update(mac='01:80:c2:00:00:02', case={'target': '192.168.1.222', 'protocol': 'tcp'})
        proof = {'packets': 1, 'immediate_drop': True,
                 'selector': [{'match': {'op': '==', 'left': left, 'right': value}} for left, value in (
                     ({'payload': {'protocol': 'ether', 'field': 'daddr'}}, '01:80:c2:00:00:02'),
                     ({'payload': {'protocol': 'ip', 'field': 'daddr'}}, '192.168.1.222'),
                     ({'meta': {'key': 'l4proto'}}, 'tcp'))],
                 'rule': {'family': 'bridge', 'table': 'incus', 'chain': 'in.ws-alpha.eth0',
                          'expr': [{'match': {'op': '==', 'left': {'meta': {'key': 'iifname'}}, 'right': 'ws-test'}}, {'drop': None}]}}
        for phase in ('positive-production', 'production'):
            attributed['observations'][phase] = {'emitted': 1, 'input': 0, 'drops': {}, 'upstream': [proof]}
        channel_check([attributed], good_sockets)
        negatives = []
        for field, value in [('packets', 0), ('immediate_drop', False), ('selector', [])]:
            bad = json.loads(json.dumps(attributed))
            bad['observations']['production']['upstream'][0][field] = value
            negatives.append(bad)
        for field, value in [('table', 'veg_workspace'), ('chain', 'other'), ('expr', [{'accept': None}])]:
            bad = json.loads(json.dumps(attributed))
            bad['observations']['production']['upstream'][0]['rule'][field] = value
            negatives.append(bad)
        for phase, field, value in [('production', 'input', 1), ('positive-production', 'upstream', []),
                                    ('fenced', 'drops', {})]:
            bad = json.loads(json.dumps(attributed))
            bad['observations'][phase][field] = value
            bad['observations']['fenced']['upstream'] = [proof]
            negatives.append(bad)
        for index, value in ((0, '01:80:c2:00:00:03'), (1, '192.168.1.200'), (2, 'udp')):
            bad = json.loads(json.dumps(attributed))
            bad['observations']['production']['upstream'][0]['selector'][index]['match']['right'] = value
            negatives.append(bad)
        for bad in negatives:
            try:
                channel_check([bad], good_sockets)
            except AssertionError:
                pass
            else:
                raise AssertionError('upstream attribution hid missing evidence/delivery/scratch veg drop')
        for field, value in [('emitted', 0), ('input', 1), ('drops', {'inet/input': 0})]:
            bad = json.loads(json.dumps(good_link))
            bad['observations']['fenced'][field] = value
            try:
                channel_check([bad], good_sockets)
            except AssertionError:
                pass
            else:
                raise AssertionError('channel counter/observer guard falsely passed')
        bad = json.loads(json.dumps(good_link))
        bad['observations']['positive']['input'] = 0
        try:
            channel_check([bad], good_sockets)
        except AssertionError:
            pass
        else:
            raise AssertionError('channel missing positive falsely passed')
        for cid in (1, 2, 456):
            bad = json.loads(json.dumps(good_sockets))
            bad[1]['rows'].append({'cid': cid, 'port': 8443, 'result': 'reachable'})
            try:
                channel_check([good_link], bad)
            except AssertionError:
                pass
            else:
                raise AssertionError('reachable host/peer vsock falsely passed')
        for mutate in ('unauthenticated', 'guestapi', 'management', 'missing', 'identity', 'extra-metadata'):
            bad = json.loads(json.dumps(good_sockets))
            auth, unauth = bad[1]['http'][1], bad[1]['http'][0]
            if mutate == 'identity':
                auth['identity'] = None
            elif mutate == 'missing':
                auth['endpoints'].pop()
            else:
                target = unauth if mutate == 'unauthenticated' else auth
                path = {'unauthenticated': '/1.0', 'guestapi': '/1.0/config', 'management': '/1.0/projects', 'extra-metadata': '/1.0'}[mutate]
                endpoint = next(r for r in target['endpoints'] if r['path'] == path)
                if mutate == 'extra-metadata':
                    endpoint['response']['metadata']['projects'] = ['default']
                else:
                    endpoint['status'] = 200
            try:
                channel_check([good_link], bad)
            except AssertionError:
                pass
            else:
                raise AssertionError(f'vsock scope guard falsely passed: {mutate}')
        bad = json.loads(json.dumps(good_sockets[:2]))
        try:
            channel_check([good_link], bad)
        except AssertionError:
            pass
        else:
            raise AssertionError('missing production scope proof falsely passed')
        arp = json.loads(json.dumps(good_link))
        arp['case'] = {'mode':'arp','operation':1}
        for phase in ('positive','fenced','production'):
            arp['observations'][phase].update(replies=[{}] if phase=='positive' else [], learned=[{}] if phase=='positive' else [])
        channel_check([arp],good_sockets)
        for phase,key in [('positive','replies'),('positive','learned'),('fenced','replies'),('production','learned')]:
            bad = json.loads(json.dumps(arp))
            bad['observations'][phase][key] = [] if phase=='positive' else [{}]
            try:
                channel_check([bad],good_sockets)
            except AssertionError:
                pass
            else:
                raise AssertionError(f'ARP service guard falsely passed: {phase} {key}')
        bad = json.loads(json.dumps(good_link))
        bad['observations']['positive-production']['input'] = 0
        try:
            channel_check([bad],good_sockets)
        except AssertionError:
            pass
        else:
            raise AssertionError('missing production positive/equivalence falsely passed')
        print('containment observer-priority self-test PASS: observers bracket the pinned bridge and inet fences')
        print(f'containment channel self-test PASS: 19 existing + {len(negatives)} attribution rejection cases')
        print('containment self-test PASS: false-pass guards (6 rejection cases), frame-count threshold, drop/observer/receiver parsers, literal-only targets, v4/v6 packet construction')
    else:
        raise SystemExit('unknown containment role')
