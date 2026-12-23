"""Runs in each bench machine, started by the hypervisor. Not part of any image.

It calls the bench and waits for work: VegetableOS runs no workspaces while anything unknown
listens for connections from virtual machines. "s" runs a root shell script; "o" reaches the
hub's owner listener, as cloudflared would.
"""
import shutil
import socket
import subprocess
import threading
import time

PORT = 0  # Filled in by the bench.


def shell(peer):
    script = b"".join(iter(lambda: peer.recv(65536), b""))
    process = subprocess.Popen(["/bin/bash", "-c", script.decode()], stdin=subprocess.DEVNULL,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    shutil.copyfileobj(process.stdout, peer.makefile("wb", 0))
    peer.sendall(b"\n#rc=%d" % process.wait())


def owner(peer):
    hub = socket.create_connection(("127.0.0.1", 9080))
    def forward(source, target):
        try:
            while data := source.recv(65536):
                target.sendall(data)
            target.shutdown(socket.SHUT_WR)
        except OSError:
            for end in (peer, hub):
                try:
                    end.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass
    back = threading.Thread(target=forward, args=(hub, peer))
    back.start()
    forward(peer, hub)
    back.join()
    hub.close()


def wait_for_work():
    while True:
        with socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM) as peer:
            try:
                peer.connect((socket.VMADDR_CID_HOST, PORT))
                if not (kind := peer.recv(1)):
                    continue
            except OSError:
                time.sleep(0.5)
                continue
            threading.Thread(target=wait_for_work).start()  # Another one waits in this one's place.
            try:
                peer.sendall(kind)
                {b"s": shell, b"o": owner}[kind](peer)
            except OSError:
                pass
            return


for _ in range(8):
    threading.Thread(target=wait_for_work).start()
