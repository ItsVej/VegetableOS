"""The owner of the fake fleet: a software passkey and an offline Cloudflare Access issuer."""
import base64
import hashlib
import json
import time

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, ed25519, padding, rsa

from vm import PUSH_SERVICE

RP, ORIGIN, EMAIL = "vegos.example.com", "https://vegos.example.com", "owner@example.org"
AUDIENCE = "0" * 64
PEM = (serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def sha256(data):
    return hashlib.sha256(data).digest()


def cbor(value):
    """The few CBOR shapes WebAuthn needs."""
    def head(major, n):
        if n < 24:
            return bytes([major << 5 | n])
        return bytes([major << 5 | 24, n]) if n < 256 else bytes([major << 5 | 25]) + n.to_bytes(2, "big")
    if isinstance(value, int):
        return head(0, value) if value >= 0 else head(1, -1 - value)
    if isinstance(value, bytes):
        return head(2, len(value)) + value
    if isinstance(value, str):
        return head(3, len(value.encode())) + value.encode()
    return head(5, len(value)) + b"".join(cbor(k) + cbor(v) for k, v in value.items())


class Owner:
    def __init__(self, directory):
        def key(path, generate):
            if not path.exists():
                path.write_bytes(generate().private_bytes(*PEM))
                path.chmod(0o600)
            return serialization.load_pem_private_key(path.read_bytes(), None)
        self.key = key(directory / "passkey.pem", ed25519.Ed25519PrivateKey.generate)
        self.release = key(directory / "release.pem", ed25519.Ed25519PrivateKey.generate)
        self.issuer = key(directory / "access.pem", lambda: rsa.generate_private_key(65537, 2048))
        self.public = self.key.public_key().public_bytes(
            serialization.Encoding.Raw, serialization.PublicFormat.Raw)
        self.id, self.used = sha256(self.public), 0
        self.release_public = self.release.public_key().public_bytes(
            serialization.Encoding.Raw, serialization.PublicFormat.Raw).hex()

    def sign_release(self, tag, digest, iso=None, veg=None):
        """A signed release of an image in the bench registry, as `cargo xtask release` writes it."""
        size, checksum = 1, "0" * 64
        if iso:
            size = iso.stat().st_size
            with iso.open("rb") as file:
                checksum = hashlib.file_digest(file, "sha256").hexdigest()
        url, platform = f"https://github.com/ItsVej/VegetableOS/releases/download/{tag}", "x86_64-unknown-linux-musl"
        cli = {"cli": [{"platform": platform, "size": len(veg), "sha256": hashlib.sha256(veg).hexdigest(),
                        "url": f"{url}/veg-{platform}"}]} if veg else {}
        manifest = json.dumps({
            "format": 2 if cli else 1, "tag": tag, "commit": "0" * 40,
            "iso": {"name": "vegetableos-live.iso", "size": size, "sha256": checksum,
                    "url": f"{url}/vegetableos-live.iso"},
            "image": {"ref": f"ghcr.io/itsvej/vegetableos:{tag}", "digest": digest},
            "created": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), **cli}, separators=(",", ":"))
        return manifest, self.release.sign(manifest.encode()).hex()

    def phone(self):
        """A browser push subscription, as Canopy registers it from the owner's phone."""
        key = ec.generate_private_key(ec.SECP256R1()).public_key().public_bytes(
            serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint)
        return {"endpoint": f"https://{PUSH_SERVICE}/wpush/v2/bench", "keys": {"p256dh": b64(key), "auth": b64(bytes(16))}}

    def _authenticator(self, flags):
        # Like a security key, count every use. Each new fleet copies this key, so never start again.
        self.used = max(self.used + 1, int(time.time()))
        return sha256(RP.encode()) + bytes([flags]) + self.used.to_bytes(4, "big")

    def register(self, options):
        client = json.dumps({"type": "webauthn.create", "challenge": options["publicKey"]["challenge"],
                             "origin": ORIGIN}).encode()
        data = (self._authenticator(0x45) + bytes(16) + len(self.id).to_bytes(2, "big") + self.id
                + cbor({1: 1, 3: -8, -1: 6, -2: self.public}))
        return {"id": b64(self.id), "rawId": b64(self.id), "type": "public-key", "extensions": {},
                "response": {"clientDataJSON": b64(client),
                             "attestationObject": b64(cbor({"fmt": "none", "attStmt": {}, "authData": data}))}}

    def sign(self, challenge):
        """Sign a base64url challenge with user presence and verification."""
        client = json.dumps({"type": "webauthn.get", "challenge": challenge, "origin": ORIGIN}).encode()
        data = self._authenticator(5)
        return {"id": b64(self.id), "rawId": b64(self.id), "type": "public-key", "extensions": {},
                "response": {"clientDataJSON": b64(client), "authenticatorData": b64(data),
                             "signature": b64(self.key.sign(data + sha256(client)))}}

    def approve(self, digest_hex):
        return self.sign(b64(bytes.fromhex(digest_hex)))

    # Cloudflare Access

    def access_config(self):
        return {"hostname": RP, "team": "bench", "audience": AUDIENCE, "email": EMAIL}

    def jwks(self):
        numbers = self.issuer.public_key().public_numbers()
        def integer(n):
            return b64(n.to_bytes((n.bit_length() + 7) // 8, "big"))
        return {"keys": [{"kty": "RSA", "kid": "bench", "alg": "RS256", "use": "sig",
                          "n": integer(numbers.n), "e": integer(numbers.e)}]}

    def access_token(self):
        now = int(time.time())
        claims = {"iss": "https://bench.cloudflareaccess.com", "aud": [AUDIENCE], "email": EMAIL,
                  "sub": "bench-owner", "nbf": now - 60, "iat": now - 60, "exp": now + 3600}
        message = ".".join(b64(json.dumps(p).encode()) for p in ({"alg": "RS256", "kid": "bench"}, claims))
        signature = self.issuer.sign(message.encode(), padding.PKCS1v15(), hashes.SHA256())
        return f"{message}.{b64(signature)}"
