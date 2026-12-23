#!/usr/bin/env python3
"""A bench hub in a real browser: Cloudflare and TLS for the owner listener, on https://127.0.0.1:8443.

Reaches the hub through the running bench, so its LAN stays closed. /bench/sign-in signs in with the
software passkey; /bench/passkey is that passkey, for a browser's virtual authenticator to approve with.
"""
import datetime
import http.client
import json
import pathlib
import socket
import ssl
import sys
import tempfile
import threading
import time

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID

from owner import ORIGIN, RP, Owner, b64
from vm import pump


def certificate():
    key = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, RP)])
    now = datetime.datetime.now(datetime.timezone.utc)
    signed = (x509.CertificateBuilder().subject_name(name).issuer_name(name).public_key(key.public_key())
              .serial_number(x509.random_serial_number()).not_valid_before(now - datetime.timedelta(days=1))
              .not_valid_after(now + datetime.timedelta(days=30))
              .add_extension(x509.SubjectAlternativeName([x509.DNSName(RP)]), False).sign(key, hashes.SHA256()))
    with tempfile.NamedTemporaryFile(suffix=".pem") as file:
        file.write(signed.public_bytes(serialization.Encoding.PEM) + key.private_bytes(
            serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
        file.flush()
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(file.name)
    return context


class Hub(http.client.HTTPConnection):
    def __init__(self, path):
        super().__init__("127.0.0.1", 9080, timeout=30)
        self.path = path

    def connect(self):
        self.sock = dial(self.path)


def dial(path):
    hub = socket.socket(socket.AF_UNIX)
    hub.settimeout(30)
    hub.connect(path)
    hub.sendall(b"o")
    return hub


def sign_in(owner, hub_path):
    def post(path, body):
        hub = Hub(hub_path)
        hub.request("POST", path, body and json.dumps(body),
                    {"cf-access-jwt-assertion": owner.access_token(), "content-type": "application/json",
                     "origin": ORIGIN, "host": RP})
        response = hub.getresponse()
        return response, response.read()
    options = json.loads(post("/auth/start", None)[1])
    response, _ = post("/auth/finish", {"id": options["id"], "assertion": owner.sign(options["publicKey"]["challenge"])})
    return response.getheader("set-cookie")


def passkey(owner):
    return {"credentialId": b64(owner.id), "rpId": RP, "isResidentCredential": False, "signCount": int(time.time()),
            "privateKey": b64(owner.key.private_bytes(
                serialization.Encoding.DER, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))}


def handle(browser, owner, hub_path):
    """One request per connection; an upgraded one stays open."""
    head = b""
    while b"\r\n\r\n" not in head:
        if not (data := browser.recv(65536)):
            return
        head += data
    head, _, body = head.partition(b"\r\n\r\n")
    first, *lines = head.decode("latin-1").split("\r\n")
    path = first.split(" ")[1]
    if path.startswith("/bench/"):
        if path == "/bench/sign-in":
            answer = f"HTTP/1.1 302 Found\r\nLocation: /\r\nSet-Cookie: {sign_in(owner, hub_path)}\r\n"
            text = ""
        else:
            answer, text = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n", json.dumps(passkey(owner))
        return browser.sendall(f"{answer}Content-Length: {len(text)}\r\nConnection: close\r\n\r\n{text}".encode())
    headers = [line for line in lines if not line.lower().startswith(("cf-access", "connection:"))]
    upgrade = any(line.lower().startswith("upgrade:") for line in lines)
    headers += [f"Cf-Access-Jwt-Assertion: {owner.access_token()}", f"Connection: {'Upgrade' if upgrade else 'close'}"]
    try:
        hub = dial(hub_path)
    except OSError:  # What Cloudflare shows while the hub is away.
        return browser.sendall(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    with hub:
        hub.sendall("\r\n".join([first, *headers, "", ""]).encode("latin-1") + body)
        hub.settimeout(None)
        threading.Thread(target=pump, args=(browser, hub), daemon=True).start()
        pump(hub, browser)


def main(work):
    opened = pathlib.Path(work) / "open.json"
    while not opened.exists():
        time.sleep(1)
    directory = pathlib.Path(json.loads(opened.read_text())["directory"])
    owner, context = Owner(directory), certificate()

    def serve(peer):
        try:
            with context.wrap_socket(peer, server_side=True) as browser:
                handle(browser, owner, str(directory / "hub.sock"))
        except OSError:
            pass
    with socket.create_server(("0.0.0.0", 8443)) as server:
        print("Canopy: https://127.0.0.1:8443/bench/sign-in, as " + ORIGIN, flush=True)
        while True:
            threading.Thread(target=serve, args=(server.accept()[0],), daemon=True).start()


main(sys.argv[1])
