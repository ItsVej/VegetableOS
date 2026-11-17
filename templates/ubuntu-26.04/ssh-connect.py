#!/usr/bin/python3
"""OpenSSH ProxyCommand: GitHub through the CONNECT proxy, peers through the host relay."""
import re
import socket
import sys
import threading


def connect(host, port):
    if port != '443' or not re.fullmatch(r'[a-z0-9-]+(?:\.[a-z0-9-]+)+', host):
        raise ValueError('SSH proxy requires a hostname and port 443')
    channel = socket.create_connection(('10.231.0.1', 4750), timeout=10)
    channel.sendall(f'CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n'.encode())
    response = b''
    while not response.endswith(b'\r\n\r\n'):
        part = channel.recv(1)
        if not part or len(response) >= 8192:
            channel.close()
            raise ValueError('SSH proxy response unavailable')
        response += part
    if response.split(b' ', 2)[1:2] != [b'200']:
        channel.close()
        raise ValueError('SSH destination blocked by workspace network settings')
    channel.settimeout(None)
    return channel


def peer(host):
    """Decision 79: `ssh ws-NAME` reaches workspace NAME on any reachable fleet node."""
    if not re.fullmatch(r'ws-[a-z](?:[a-z0-9-]{0,38}[a-z0-9])?(?:\.[a-z0-9][a-z0-9-]{0,62})?', host):
        raise ValueError('peer SSH requires a workspace name such as ws-demo')
    channel = socket.create_connection(('10.231.0.1', 4763), timeout=30)
    channel.sendall(host.encode() + b'\n')
    response = b''
    while not response.endswith(b'\n'):
        part = channel.recv(1)
        if not part or len(response) >= 512:
            channel.close()
            raise ValueError('peer SSH relay unavailable')
        response += part
    if response != b'OK\n':
        channel.close()
        raise ValueError(response.decode(errors='replace').strip().removeprefix('NO ') or 'peer SSH refused')
    channel.settimeout(None)
    return channel


def relay(channel):
    def upload():
        try:
            while data := sys.stdin.buffer.read1(65536):
                channel.sendall(data)
            channel.shutdown(socket.SHUT_WR)
        except OSError:
            pass
    threading.Thread(target=upload, daemon=True).start()
    while data := channel.recv(65536):
        sys.stdout.buffer.write(data)
        sys.stdout.buffer.flush()


if __name__ == '__main__':
    try:
        host, port = sys.argv[1:]
        with (peer(host) if host.startswith('ws-') and port == '22' else connect(host, port)) as channel:
            relay(channel)
    except (OSError, ValueError, TypeError) as error:
        sys.exit(str(error))
