#!/usr/bin/python3
"""Source-authorized TCP relay for DNAT'd Cloudflare edge tuples, without IP forwarding."""
import ipaddress
import json
import pathlib
import re
import selectors
import socket
import socketserver
import struct
import threading

STATE = pathlib.Path('/var/lib/vegetableos-egress')
GRANTS = pathlib.Path('/etc/vegetableos/egress/workspaces/t3-connect')
EDGES = tuple(map(ipaddress.ip_network, ('198.41.192.0/24', '198.41.200.0/24')))


def approved(address):
    identity = json.loads((STATE / f'{address}.json').read_text())
    workspace = identity['workspace']
    if not re.fullmatch(r'[a-z][a-z0-9-]{0,39}', workspace):
        return False
    grant = json.loads((GRANTS / f'{workspace}.json').read_text())
    return grant['address'] == address


def destination(channel):
    # Linux SO_ORIGINAL_DST returns sockaddr_in (native family, network port/IP).
    raw = channel.getsockopt(socket.SOL_IP, 80, 16)
    family = struct.unpack_from('H', raw)[0]
    port = struct.unpack_from('!H', raw, 2)[0]
    address = socket.inet_ntoa(raw[4:8])
    if family != socket.AF_INET or port != 7844 or not any(ipaddress.ip_address(address) in net for net in EDGES):
        raise ValueError('unapproved original destination')
    return address, port


def relay(client, upstream, authorized):
    # Bounded per-connection memory and idle lifetime; recheck revocation every second.
    with selectors.DefaultSelector() as events:
        for channel, peer in ((client, upstream), (upstream, client)):
            channel.settimeout(10)
            events.register(channel, selectors.EVENT_READ, peer)
        idle = 0
        while events.get_map() and authorized():
            ready = events.select(1)
            idle = 0 if ready else idle + 1
            if idle >= 120:
                return
            for event, _ in ready:
                data = event.fileobj.recv(65536)
                if data:
                    event.data.sendall(data)
                else:
                    events.unregister(event.fileobj)
                    event.data.shutdown(socket.SHUT_WR)


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        try:
            if not approved(self.client_address[0]):
                return
            target = destination(self.request)
            with socket.create_connection(target, timeout=10) as upstream:
                relay(self.request, upstream, lambda: approved(self.client_address[0]))
        except (OSError, ValueError, KeyError, struct.error):
            return


class Server(socketserver.ThreadingMixIn, socketserver.TCPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, *args, **kwargs):
        self.slots = threading.BoundedSemaphore(128)
        super().__init__(*args, **kwargs)

    def server_bind(self):
        self.socket.setsockopt(socket.SOL_IP, socket.IP_FREEBIND, 1)
        super().server_bind()

    def verify_request(self, request, client_address):
        return self.slots.acquire(blocking=False)

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.slots.release()


if __name__ == '__main__':
    with Server(('10.231.0.1', 7844), Handler) as server:
        server.serve_forever()
