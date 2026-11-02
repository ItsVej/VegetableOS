# Node adoption protocol v1 (#VOBP8T1 → #VOBP8T2)

Adoption is a host-only bootstrap. Install success leaves a machine Discovered
or Awaiting approval. Neither discovery nor a join credential authorises it.
Only a node-verified owner passkey assertion commits adoption. No guest receives
any of these credentials. This protocol never opens SSH or T3 access to a host.

## Transport and discovery

`veg-node adopt LAN_IP:4761` runs the console listener on the selected physical
LAN uplink, never a bridge, loopback or wildcard. It advertises `_veg._tcp.local.`
on that uplink with `role=discovered`, `fingerprint=SHA256(node_key)` (lowercase
hex) and `key` (lowercase hex raw X25519 public key). The advertised TCP port is
4761. Console adoption refuses if /var/lib/vegetableos/fleet.json exists;
fleet media must use the fleet path. Discovery is untrusted; the owner compares the console fingerprint.
The existing workspace and runner bridge/inet fences admit only broker/proxy
traffic; adoption gets no exception, including on host LAN addresses.

Each request is one UTF-8 JSON object preceded by a four-byte unsigned big-endian
length, at most 262144 bytes. Byte vectors are JSON arrays of unsigned octets, except the fleet delivery
envelope, which is a standard padded base64 string (no line breaks).
Unknown object fields fail. The console listener reads one request per TCP
connection with a five-second timeout and sends only `OK\n` or `REJECTED\n`.
For typed-code fallback the console also displays LAN address:port. The owner
enters that address, the code and the console fingerprint in the hub UI.
The hub sends the exact framed JSON bytes `{"get_key":true}`; the node replies
with framed JSON `{"node_key":[...]}` and closes that connection. The hub must
compare SHA256(raw returned key) against the console fingerprint before using
the key. This public lookup grants no authority.

A valid request permanently closes the listener; subsequent starts refuse a
pinned owner. A slow peer can delay another peer by at most that read timeout.

The fleet node runs `veg-node adopt-fleet`. It loads the existing private
`/var/lib/vegetableos/fleet.json` written by the installer, not another config.
It browses the same service for exactly one `role=hub` matching `fleet` ID and
connects to its advertised port. T2 must offer the bootstrap exchange there
(or route it before requiring fleet mTLS); the existing mTLS owner API alone
cannot accept an unadopted node. Duplicate discovery fails closed.

## Console cryptography

At each unadopted service start the node generates an X25519 adoption keypair
(OpenSSL CSPRNG) and an independent 32-byte pairing secret (ring SystemRandom).
The first start is first boot's adoption identity. A restart **before commit**
invalidates the previous key and code, requiring comparison/entry again. No
pending secret or private adoption key is persisted. Neither is printed through
stdout, stderr, tracing, journal, command arguments or discovery. Only an explicit
write to `/dev/console` shows the fingerprint and 64 hexadecimal code characters,
grouped into four-character groups, with a friendly line. The owner enters the
code locally in the hub UI; the hub must never transmit the code to the node.
The node's secret buffers and plaintext buffers zeroise on drop.
ring's hmac::Key internal pad state cannot be explicitly zeroised through its API. OpenSSL owns
and clears the private-key allocation. The console itself is a trusted surface;
this does not erase terminal scrollback or a hypervisor console recording.

The hub creates a fresh ephemeral X25519 key for each envelope and derives a
shared secret with the node key. Reject invalid/low-order keys. Key derivation:

- HKDF-SHA256 salt = ASCII `VegetableOS/adoption-encryption/v1` (no NUL).
- IKM = raw 32-byte X25519 shared secret **followed by the raw decoded
  32-byte pairing secret** on the console path (64 bytes total); on the fleet
  path IKM is only the shared secret (32 bytes). The pairing secret is extra
  IKM, not the salt. A substituted node key alone cannot decrypt console data.
- info = ASCII `keys` + NUL + field(node_key) + field(ephemeral_key).
- Output = 32 bytes, used by ChaCha20-Poly1305.
- Nonce = fresh 12 random bytes per ephemeral key; AAD = raw node key.
- Ciphertext includes the appended 16-byte authentication tag.

Here `field(x)` is u64 big-endian byte length followed by exact bytes.
`Provisioning` plaintext is JSON with only `node_credential` (non-null host
credential object), `owner_ssh_keys` (validated public SSH key strings), and
optional `hostname` (absent/null keeps the existing name). Hostname must be a
single RFC 1123 label: 1–63 lowercase ASCII letters/digits/hyphens, beginning
and ending with a letter/digit. The UI lowercases an owner's chosen name before
constructing the signed payload. This display naming convention confers no
authority. After commit (on the fleet path, after the ack flushes) the node writes /etc/hostname and applies it through
hostnamectl with a five-second hard timeout; failure logs a fixed warning and requires idempotent supervisor
retry from the durable receipt, without undoing approval. On the console path
the listener and pending secret are dropped, discovery shutdown is attempted,
and OK is written before hostname application starts. A fleet node that committed but never
flushed an ack before the join expired still reports success: it re-applies the hostname from the durable
receipt and logs "adoption committed; hub ack unconfirmed". Later boots of an adopted node do the same and
never reopen adoption.
T2 must define/validate the node credential's issued identity and TLS material
before activation; T1 retains the exact receipt without activating it.

`Envelope` fields are `ephemeral_key`, `nonce`, `owner`, `ciphertext`, `mac`,
`operation`, `assertion`. `owner` is the existing `authz::Owner` export (RP,
origin, complete WebAuthn public credential and counter metadata).
`mac` is HMAC-SHA256 with the **raw decoded 32-byte pairing secret**, over:

1. ASCII `VegetableOS/adoption-mac/v1` + NUL;
2. field(raw node key);
3. field(UTF-8 compact serde JSON of the typed `authz::Owner` record);
4. field(lowercase ASCII hex SHA256 of ciphertext including tag).

The typed owner serialization uses the pinned webauthn-rs-core 0.5.5 layout;
T2 should use the shared Rust `mac_message` helper, not browser reserialization.
The MAC binds the candidate owner key as well as the node and encrypted payload.
The node checks it using ring's constant-time `hmac::verify` **before** key
agreement/decryption. The AEAD tag also verifies nonce, key agreement and AAD.

## Batch passkey contract

Use the existing `authz::Operation` canonical encoding and WebAuthn verifier
([owner authorisation](owner-authorisation.md)); JSON is transport only.
Kind = `adopt`, node = `batch`, target = `fleet`. Parameters are a `BTreeMap`
of **exactly the selected set**, mapping lowercase SHA256(raw adoption public key)
to lowercase SHA256(exact plaintext provisioning bytes). No extra parameters.
The operation has a random 32-byte ID and Unix-seconds expiry, at most 900
seconds from node verification. Maximum batch size is 1024, with unique entries.
The browser signs `Operation::digest()` using UP+UV and the pinned credential.
Every selected node receives the complete operation and the same assertion.
Each node independently checks its own membership and plaintext digest, validates
all digest encodings, exact RP hash/origin, signature, expiry and single-use ID.
Wrong sets, payloads, owner signatures, origins and expired approvals refuse.

`Store::adopt` uses one immediate SQLite transaction with synchronous FULL to
insert the owner pin, verify the assertion, consume its operation ID and store
the plaintext provisioning receipt in `adoption_receipt`. Failure rolls back
all of them. A second process/adopter loses the unique owner insert. A crash
before commit leaves no approval and a fresh service start creates a different
secret/key; after commit, even before sending `OK`, the persisted owner prevents
reopening. The secret is therefore consumed crash-safely without persisting a
recoverable secret. Never restore/delete the authorization database to retry.
The receipt remains host-private in the existing 0700/0600 authorization store.
Activation is a separate idempotent host-supervisor step; it must never treat an
uncommitted response or a join proof as Ready.

## Fleet media authentication

Fleet bootstrap uses TLS 1.3 without early data or a client credential. Bootstrap
certificates provide encryption and handshake proof of possession, **not hub
authority**: the node requires a separate Ed25519 signature from the hub identity
already pinned by the stick. It sends no join proof before verifying that
signature. T2 must keep this bootstrap endpoint distinct from privileged APIs.

The TLS exporter is 32 bytes with label
`EXPORTER-VegetableOS-adoption-v1`, context = exact fleet ID UTF-8. Both sides
derive it from their live TLS connection, never a JSON-supplied binding.
Framing is the same u32 length + JSON as the console path:

1. Node sends `{version:1,fleet_id,node_key}` (raw key octet array).
   This unauthenticated first frame carries no hardware facts.
2. Hub sends `{signature}`: Ed25519 over ASCII
   `VegetableOS/hub-adoption/v1` + NUL + field(fleet ID UTF-8) +
   field(raw node key) + field(exporter).
3. Node verifies against its stick-pinned hub identity. It sends `{join_proof,model,disk_serial}`:
   model and disk serial come from the installer's fleet.json handoff, trimmed,
   stripped of control characters and limited to 256 Unicode scalars each.
   Older handoffs send empty strings. These are display facts, never authority.
   The join_proof is
   HMAC-SHA256 keyed by SHA256(**ASCII lowercase join secret**, exactly the
   installer verifier), over ASCII `VegetableOS/node-join/v1` + NUL +
   field(the complete signed transcript in step 2).
4. Hub atomically enforces credential expiry, use cap and revocation (T2), and
   lists the machine Awaiting approval. It MUST deduplicate by (stick credential,
   raw node key): the same key is the same use across connections, exporters
   and repeated proofs; only a new node key consumes another use. Only the latest
   authenticated connection for a node key is served; superseded connections
   must be closed and must not receive deliveries. Revocation
   and expiry still apply to every reconnect, including a deduplicated one. Node also checks its local expiry before
   proof and immediately before committing provisioning.
5. While awaiting approval the hub sends framed `{"type":"heartbeat"}` at
   least every 30 seconds. The node resets its 45-second read timeout on each
   complete frame, capped by remaining join credential lifetime. Missing
   heartbeats, socket failures and rejected exchanges trigger reconnect with
   exponential backoff (1, 2, 4, 8, 16, then 30 seconds), until credential expiry.
   The boot service retains the same memory-only adoption key across all retries;
   it never persists the key. Keep this service alive for the boot's adoption
   lifetime: killing/restarting its process loses its memory and creates a new
   identity/use, as does reboot.
6. After owner approval, hub sends
   `{"type":"delivery","envelope":"<base64>","signature":[...]}`.
   **envelope is standard padded base64 of exact UTF-8 JSON bytes**, not a JSON object. The envelope uses
   the same X25519/AEAD and batch contract; `mac` is empty (no console secret).
   Hub signature covers ASCII `VegetableOS/hub-provision/v1` + NUL +
   field(exporter) + field(raw received envelope bytes). In full, the signed byte
   string is ASCII `VegetableOS/hub-provision/v1`, one zero byte, u64-BE(32),
   the 32 exporter bytes, u64-BE(envelope byte length), then those exact bytes.
   The node verifies this signature before parsing the envelope; neither side
   reserializes an envelope to verify it. Whitespace and object order are
   preserved by base64 decoding. The signature covers the decoded raw bytes,
   never the base64 text. Non-empty fleet MACs are rejected.
7. After committing, the node sends framed `{"type":"ack"}` and closes.
   Only this ack signals success to the hub; a delivery write or socket close
   does not. On every deduplicated reconnect the hub re-signs its stored exact
   envelope bytes with the new connection's exporter and resends the delivery
   on the latest connection. If the delivery or ack is lost, retry this process
   until ack or join expiry/revocation. An ack write failure causes node retry
   even after commit. If the ack was written but lost downstream, the hub must
   close the connection and the node's next exchange with the same memory-only
   key accepts the resent envelope and acks again: it compares the committed
   owner and plaintext receipt without applying adoption twice. The boot
   service's normal successful exit ends this retry window; a process restart
   cannot recover that memory-only key. The durable owner still forbids a new
   adoption. No transport can guarantee the hub receives a final ack.

### Size budget

The outer JSON frame cap is **262,144 bytes**, excluding its four-byte prefix.
A fleet delivery's decoded envelope is capped at **192,000 bytes**; padded base64
uses at most 256,000 bytes, leaving 6,144 bytes for the frame fields and signature
(the latter remains a 64-octet array). Base64 is transport encoding only, so it
does not conflict with the exact raw-byte signature rule.

The maximum batch remains **1,024 nodes**. Compact JSON parameters occupy
137,217 bytes at that size (64-character fingerprint and digest per entry),
leaving 54,783 bytes for the rest of the envelope, including owner, assertion
and ciphertext. T2 must enforce both the batch count and the encoded size
before approval/delivery; oversized credentials or payloads require a smaller
batch. Console envelopes still have the 262,144-byte cap without base64 wrapping.

An existing-fleet owner must match all three stick pins: COSE public key,
exact RP ID and exact origin. `Owner::media_pin` emits standard CBOR numeric
COSE labels for ES256/P-256 or Ed25519; `matches_media` compares parsed CBOR
values (map ordering is irrelevant), never a hash of an arbitrary owner record.
An absent pin is allowed only because the local installer handoff records a
new fleet. In that case the candidate owner arrives under the pinned hub's
signature, and still must sign the batch passkey operation. An mDNS advertisement
or shared join secret cannot select/replace an existing owner or authenticate
a hub. The join credential alone can create waiting entries, never approvals.

## Validation and live integration

Rust tests cover MAC/ciphertext tampering, membership and payload substitution,
expiry, channel binding, owner pin substitution, operation replay, second adopter,
closed/restarted adoption, atomic receipt persistence, and tracing/error secrecy.
The successful owner assertion tests use real Ed25519 and P-256 signatures.

Live-only checks require T2's hub endpoint/UI and installed hosts: mDNS on a
physical LAN, real console rendering, hardware passkey ceremonies, concurrent
network adopters, power loss during SQLite commit, and guest packets aimed at
both the LAN and bridge addresses. The node commands are explicit operator
entrypoints; they are not enabled automatically by a generic host service yet.
No image, disk-selection, T3, hub UI or external deployment changes are included.

## Changes since 8f1dc72

- Console HKDF IKM now concatenates shared secret and decoded pairing secret;
  fleet HKDF IKM is unchanged. Hub encryption must supply the code as extra IKM.
- Hardware facts model and disk_serial move to the join-proof frame after hub
  identity verification; hello contains no hardware facts. Both facts remain
  sanitised, bounded and optional in old on-disk handoffs.
- Provisioning adds optional hostname with the lowercase RFC 1123 label rules.
  Console application follows listener/secret drop, shutdown and OK; hostnamectl
  has a five-second hard timeout.
- Typed fallback uses the console address:port and framed exact get_key request;
  the hub must match the returned key to the console fingerprint.
- Awaiting-approval frames are a tagged union: heartbeat or delivery. Heartbeat
  interval is at most 30 s; node read timeout is 45 s, capped by credential expiry.
  Reconnect backoff is 1/2/4/8/16/30 s with the same in-memory key.
- Hub use accounting deduplicates (stick credential, node key), never exporter
  or connection. New key consumes a use; repeats do not bypass expiry/revocation.
- Delivery envelope changes from an object to standard padded base64 of raw
  UTF-8 JSON bytes (192,000 decoded bytes; 262,144-byte outer frame cap);
  batches support up to 1,024 entries within the stated size budget.
  signature input is the exact domain, length-prefixed exporter and raw bytes
  defined above. Fleet mac must be empty.
- Node sends ack only after commit. Hub success requires ack, serves only the
  latest connection per node key, and re-signs/resends stored bytes on every
  deduplicated reconnect. Already committed nodes ack matching resends without
  consuming the operation or applying provisioning again.
- Console refuses fleet media. Discovery shutdown failure after commit still
  yields OK and a non-secret warning. Join verifier/hex/proof buffers zeroise;
  ring HMAC pad-state limitation is documented above.
