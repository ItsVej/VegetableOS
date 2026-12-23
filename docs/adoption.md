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
## Hub and Canopy integration (T2)

The hub owner plane exposes `/owner/adoption` and the `discover`, `prepare`,
`deliver`, `forget` and `revoke` POST subpaths, plus GET
`/owner/adoption/credentials`. They inherit both Access identity and the
owner passkey sign-in session. Those sessions permit transport only. Neither
these routes nor the fleet MCP replace the node's independent batch verifier.
Preparation returns `machines` keyed by fingerprint: public node ID, certificates
(`ca`, `server`, `client`), owner SSH public keys, name, hostname, model, disk
serial and fingerprint. It returns the hub-computed payload digests in
`operation.parameters`, the operation and its digest. Full plaintext and private
keys stay hub-side; only the hub encrypts them to each node. Canopy checks the
exact selected fingerprint set before signing, without recomputing plaintext
digests. Follow-up: node-generated TLS keys so the payload carries certificates
only; this requires coordinated node/activation changes and is not implemented here.
Pairing codes live only in the entry form and transient delivery request; they
are never returned, stored in SQLite, included in an envelope, or logged.

Enable the host endpoint with root-owned mode-0600
`/var/lib/vegetableos/adoption.json`: fields `fleet_id`, `owner` (the exported
registered public Owner record), `owner_ssh_keys` (public keys), `listen` (the
physical LAN address on port 443, matching existing hub discovery), and
`interface` (physical LAN interface). No private identity is accepted in this
configuration. Root preparation checks the existing `hub-identity.pkcs8` against the installer
fleet identity; the hub receives only the join verifier through LoadCredential. The bootstrap
listener supports only framed adoption TLS 1.3, no early data and no owner API.
Absent configuration leaves adoption disabled. This task does not enable
image services or change network fences.

Stick credential IDs are SHA-256 of the bytes `VegetableOS/join-credential-id/v1\0`
followed by the UTF-8 verifier hex string. Legacy verifier-as-ID rows and their
join accounting migrate together on startup; the verifier stays host-only. Importing the same
credential on restart preserves consumed uses and revocation. Immediate SQLite
transactions couple cap/expiry/revocation enforcement to waiting-entry insertion.
Revocation refuses future joins, deduplicated reconnects and pending deliveries;
it does not undo committed adoption. The host-private adoption database is 0600.

The exact provisioning JSON has `node_credential`, `owner_ssh_keys` and optional `hostname`.
The owner COSE public key, RP ID and origin travel in the envelope's typed
`owner`, as required by T1.
`node_credential` contains `node_id` (`node-` plus the first 58 fingerprint hex characters), `ca`, `server`,
`server_key`, `client`, and `client_key` (DER octet arrays). There is no CA private
key, model credential, SSH private key, Cloudflare token or guest credential.
The client certificate uses a fingerprint-derived internal identity; vegetable
names remain display labels; the lowercase RFC 1123 label is sent as hostname. Host activation must verify
key/certificate matching, fleet issuer, exact issued identity and validity before
installing this receipt; T1 deliberately leaves activation to a host supervisor.

Canopy lists Discovered, Awaiting approval, Delivered, Ready and Offline.
Fleet delivery writes remain Delivering (awaiting approval acknowledgement);
a valid fleet ack or console OK shows Delivered. Neither is authenticated proof
of activation: T1's fleet ack is unauthenticated, a wire limitation for T3.
Only authenticated telemetry from the issued certificate marks Ready.
Console OK and fleet ack remove the stored delivery. Expiry discards stale
envelopes and resets only Delivering machines to Awaiting approval; Delivered
machines remain Delivered until authenticated telemetry arrives.
Delivering and Delivered machines show “Waiting for the machine to check in”
without approval controls.

POST `/owner/adoption/deliver` returns `{"results":{fingerprint:result}}`.
Each console result has `status: "delivered"`, or `status: "failed"` with a
safe `reason` string. Every console machine is attempted, including after a
failure; failed machines immediately return to Awaiting approval. Fleet entries
return `status: "waiting"` while awaiting their separate acknowledgement.
Invalid batch approval still fails the whole request before transport effects.
Canopy shows each result beside its machine.
Telemetry also tracks liveness: after 120 seconds without a report a previously
reporting machine is Offline. Hardware facts come from the join-proof frame,
after the node authenticates the hub. Typed fallback fetches the key using
`get_key` at the console address and rejects a console fingerprint mismatch.
The pairing code then binds the console encryption key and MAC.
Batch count and encoded size are checked before approval and delivery.

Names suggest unused vegetables first, with Pea, Pepper and Pumpkin last to
avoid confusion with scoring models. Copy uses “machine Pea” for the machine.
Owner rotation now binds and displays the candidate's exact RP ID and origin
alongside its credential digest; omitting or replacing either fails verification.

See [adoption spoofing](testing/adoption-spoofing.md) for hermetic and live tests.

The owner credential listing returns `id`, `short_id`, `expires`, `cap`,
`remaining` (cap minus consumed uses) and `revoked`; it never exposes verifiers.
Revoking an unknown ID returns 404. Canopy requires a confirmation per row and
reports the route outcome. Forget accepts a fingerprint for an unactivated
machine and removes its pending preparations, delivery and channel. Ready or
Offline machines cannot be forgotten through adoption:
[removing one](remove-a-machine.md) needs the owner's passkey. Typed fallback can
replace an unactivated record's address after fetching its matching public key.
Names and normalized hostnames must be unique in the batch and existing fleet.

## Adoption signing boundary

Root keeps the fleet CA private key and `hub-identity.pkcs8` root-only. The
unprivileged hub never loads those keys or full `FleetTls`. It calls exactly two
typed operations on the SO_PEERCRED-protected root control socket:
`adoption-mint {node_id}` (only `^node-[0-9a-f]{58}$`, at most 64 per rolling
hour, root-owned journal with certificate fingerprints and no keys), and
`adoption-sign {domain,message}` (only `VegetableOS/hub-adoption/v1\0` and
`VegetableOS/hub-provision/v1\0`, exact framed transcript, existing size caps).
Unknown fields and arbitrary signature domains are refused. Only leaf
certificates and keys leave root. Node leaf keys still pass through the hub during provisioning, including its
retained provisioning database: a compromised hub can steal them. Moving to
node-generated keys is a follow-up, not implemented here.

Root preparation checks the fleet/identity binding. Systemd LoadCredential
passes only the join verifier and adoption configuration, never CA or identity
private keys. The adoption database is hub-owned in veg-hub state and holds no
CA or hub identity private material. The bootstrap listener requires root-owned
systemd socket activation on the chosen LAN address:443. The hub receives the
fd through standard input and has no CAP_NET_BIND_SERVICE.
## Multi-node activation and operation (T3)

The installed node's adoption service waits for the node-verified commit. The
activation supervisor validates both certificate/key pairs, fleet certificate
chains, validity and exact issued node SAN. It atomically installs host-only TLS
material as root mode 0600, without a CA signing key, and retries the hostname
from the durable receipt. It runs again at boot. The authenticated fleet agent
reports liveness/tasks every 30 seconds independently of command execution.
Telemetry reconciles a committed node whose final adoption ack was lost.

The hub's installer role and fleet media enable local adoption configuration
reconciliation. It uses the locally registered public owner record and installed
public SSH keys; it never fabricates an owner when none is registered. A timer
retries after local registration and LAN address changes. No fleet media leaves
the bootstrap endpoint disabled. The configuration service checks a physical
uplink, installs an nftables non-uplink ingress drop for bootstrap/node ports and
binds bootstrap TLS to that uplink's LAN address. The hub receives a root-bound socket and no capabilities; nftables runs in the
separate root configuration service.
Existing workspace/runner fences remain in force.

Remote nodes poll a certificate-bound command queue over TLS 1.3 to port 9443.
The hub routes by immutable internal ID, never a display name or supplied
address. A node can receive and return only its own commands. Only the existing
node control parser executes, and envelope widening still requires that node's
passkey verification. Unknown/offline nodes refuse with explicit errors. A
command is delivered at most once; network loss after dispatch reports an
unknown outcome and must not trigger automatic replay. Pending operations stay
node-authoritative; the hub's bounded queue is not durable across restart.

Remote server certificates use the node's own DNS identity, never
`veg-hub.local`, so a stolen node bundle cannot impersonate the hub. Existing
remote receipts issued before T3 with a hub-name server leaf must be reissued
before using multi-node transport. Replacing the fleet CA needs an owner-managed
workflow; T3 does not distribute a CA private key.

### Member certificates renew themselves

Member certificates last 90 days. From day 60 each machine asks the hub for its
next one over its existing mTLS connection, retrying every ten minutes, and
installs it atomically. The hub accepts any unexpired certificate the fleet CA
issued to a machine since the owner approved it, for as long as the hub still has
that machine. A lost reply, a power cut, a machine's update rolled back or a hub
restored from an older backup therefore strands nobody. Only a machine's newest
certificate can renew, so an old copy stops working when it expires. Releases from
before renewal do not know renewed certificates: a machine that lost its connection
after a rollback to one reconnects when it is updated again.
Renewal extends an approved
machine's identity; it cannot admit another machine or bring back one the owner
removed. The adoption receipt never changes, so activation prefers a newer
installed credential over it.

### Coming back

A machine that was off for longer than its certificate lasts cannot renew. One that
joined after the copy a hub was rebuilt from, or that the owner removed, is unknown
to the hub. The node listener refuses all of them. Within a minute such a machine
connects to the listener where machines join and shows its last certificate there.
Canopy lists it as **Wants to come back**.
[Let a machine back in](remove-a-machine.md#let-a-machine-back-in) has the owner's
steps.

That listener accepts no client certificate, for machines that join, or one that the
fleet CA issued to a machine, whatever its age. TLS proves that the machine holds its
key. The certificate only says who is asking; it permits nothing. The machine sends
the adoption key its identity is derived from, its name and its hardware.

`POST /owner/nodes/{node}/return` queues a `return-machine` operation, checked like a
removal. It names the exact certificate the machine showed, so another certificate
needs another approval. Only a machine's newest known certificate can ask. The hub
remembers the last certificate of a machine the owner removed, so an older copy cannot
ask in its place. The operation also carries the name the machine gets, and the model
and disk serial that it reports.

The hub makes one new certificate when the owner approves, and from then on accepts
only that one and its renewals. The hub keeps it until the machine first uses it, also
if the hub restarts meanwhile. Only the holder of the approved certificate can pick it
up. The machine checks it like a renewal: same CA, same identity, newer. It keeps its
identity, owner pin, used approvals and workspaces.

The hub does not know which passkey a returning machine trusts. If the owner replaced
a lost one meanwhile, `veg owner recover --finish` tells the machine.

Both the hub and the machine must run a release that has this. An older machine needs
that update before the hub stops accepting it, or [locally](remove-a-machine.md#it-does-not-ask).

### Removing a member

`POST /owner/nodes/{node}/remove` queues a `remove-machine` operation for that
node, target `fleet`, for five minutes. The hub issues and checks it itself,
against the owner pinned in its root store, because a machine that is dead or sold
cannot. That adds no authority: the hub already decides which machines it accepts,
and no other machine acts on this operation. It leaves the queue before the check
and its ID is stored with the change, so an approval works at most once, also after
a restart. A machine cannot put one in the queue. Fleet MCP has no route to it.
It works while a passkey replacement is unfinished, and the replacement then
finishes without the removed machine.

The hub then deletes its record of the machine, except for its last certificate,
which keeps older ones from ever counting again. Every request on the node listener
checks that record again, so open connections stop at their next request and close
within five seconds. Renewal needs the record too. Joining needs a new adoption key
and another approval.

The fleet CA has no revocation list. Until its certificate expires, at most 90
days, a removed machine can still open the peer SSH relay on other machines, where
each workspace still asks for its SSH key.

Canopy's overview includes all adoption records plus the local hub, with display
names and icons. `/owner/tasks` and `/owner/completions` project per-node reports;
`/owner/ledgers` returns seven days of node-attributed nightly exports. Exports
remain untrusted data regardless of embedded trust labels. See
[multi-node validation](testing/multinode.md) for hermetic and live evidence.

The root control grammar additionally permits argument-free `activate` and
`adoption-fence` (fixed `inet veg_adoption` table query); panic uses the existing
closed verb. The hub never invokes systemd-run or nft. Root bootstrap reloads
its generated socket and credential preparation on LAN configuration changes.
A missing nft table disables the listener. Local panic keeps its 900-second
root-service budget while concurrent fleet panic responses return within nine
seconds. Ready still comes only from authenticated telemetry.

Residual risks (accepted for the beta):

- The hub unit uses `StandardInput=socket` for the adoption socket. If that socket unit itself fails to start (for example, port 443 already taken on the chosen address), systemd will not start the hub. Bootstrap and fence failures degrade to "adoption disabled" as intended; `FreeBind=yes` and `Wants=` make the remaining case unlikely.
- Unauthenticated LAN hellos and provisioning deliveries share one root signing budget (4 concurrent, 32 per second). A LAN peer can delay adoption deliveries but cannot stall the owner API, the node API or panic.
