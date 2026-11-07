#!/usr/bin/python3
"""Decision 58: bounded, source-authorized argotunnel-only UDP DNS relay."""
import json
import pathlib
import socket
import socketserver
import struct

STATE = pathlib.Path('/var/lib/vegetableos-egress')
GRANTS = pathlib.Path('/etc/vegetableos/egress/workspaces/t3-connect')
NAMES = {'_v2-origintunneld._tcp.argotunnel.com': 33,
         'region1.v2.argotunnel.com': 1, 'region2.v2.argotunnel.com': 1}


def question(data):
    if len(data) > 512 or len(data) < 17:
        raise ValueError('size')
    _, flags, qd, an, ns, ar = struct.unpack('!6H', data[:12])
    if flags & 0xF800 or qd != 1 or an or ns or ar > 1:
        raise ValueError('query only')
    offset, labels = 12, []
    while data[offset]:
        size = data[offset]
        if size > 63 or offset + size + 1 >= len(data):
            raise ValueError('label')
        labels.append(data[offset+1:offset+1+size].decode('ascii').lower())
        offset += size + 1
    kind, cls = struct.unpack('!HH', data[offset+1:offset+5])
    tail = data[offset+5:]
    if (not ar and tail) or (ar and (len(tail) != 11 or tail[:3] != b'\x00\x00\x29' or tail[-2:] != b'\x00\x00')):
        raise ValueError('additional records denied')
    if cls != 1 or NAMES.get('.'.join(labels)) != kind:
        return None
    return data


def approved(address):
    identity = json.loads((STATE / f'{address}.json').read_text())
    workspace = identity['workspace']
    import re
    if not re.fullmatch(r'[a-z][a-z0-9-]{0,39}', workspace):
        return False
    grant = json.loads((GRANTS / f'{workspace}.json').read_text())
    return grant['address'] == address


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        data, channel = self.request
        try:
            if not approved(self.client_address[0]):
                return
            if question(data) is None:
                # Answer unsupported queries with no records: dropping AAAA delays the
                # resolver's valid A result beyond cloudflared's DNS deadline.
                flags = 0x8080 | (struct.unpack('!H', data[2:4])[0] & 0x0100)
                channel.sendto(data[:2] + struct.pack('!H', flags) + data[4:], self.client_address)
                return
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as upstream:
                upstream.settimeout(2)
                upstream.connect(('127.0.0.53', 53))
                upstream.send(data)
                response = upstream.recv(4096)
                if response[:2] == data[:2]:
                    channel.sendto(response, self.client_address)
        except (OSError, ValueError, KeyError, IndexError, UnicodeError, struct.error):
            return


class Server(socketserver.UDPServer):
    def server_bind(self):
        self.socket.setsockopt(socket.SOL_IP, socket.IP_FREEBIND, 1)
        super().server_bind()


if __name__ == '__main__':
    with Server(('10.231.0.1', 5354), Handler) as server:
        server.serve_forever()
