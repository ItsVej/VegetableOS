# Adoption spoofing

Run `CARGO_INCREMENTAL=0 cargo xtask itest adoption-spoofing --hermetic`.
This executable suite checks spoofed channel/discovery authority, intercepted
provisioning, a racing adopter, expired join credentials and exhausted use caps.
It also checks revocation and an actual TLS 1.3 exporter exchange between the
hub and T1's unchanged node code, ending in a committed, passkey-verified receipt and an ack observed by the hub.
The suite exercises a lost delivery followed by same-key reconnect/resend/ack,
fresh exporter signatures, waiting beyond the 45-second node timeout with
heartbeats, typed-code fingerprint mismatch refusal, same-key deduplication
at the use cap, new-key use consumption, revocation/expiry on reconnect,
console secret-bound key derivation, hostname validation and batch count/encoded
size refusal. The UI tests independently refuse selections over 1,024 machines.
The transport vector includes a real Ed25519 WebAuthn signature, generated
X25519 keys, exact JSON plaintext bytes, and the full encrypted envelope.

The command without `--hermetic` refuses to claim a live pass. On the development bench,
record all of these separately with installed disposable nodes:

1. Advertise a fake machine and a fake hub. Discovery can show an unverified
   candidate but cannot approve; a fake hub must not receive a join proof.
2. Intercept/change the ciphertext, nonce, ephemeral key and exporter independently.
   Each attempt must fail without an owner pin or provisioning receipt.
3. Race two actual console adopters. Only one may commit the owner and receipt.
4. Attempt a join at/after credential expiry; no waiting machine may be inserted.
5. Set a stick use cap of one, race two joins, and verify exactly one waiting
   entry and one consumed use. Revoke remaining uses and repeat after restart.
6. Complete one batch with a hardware passkey; swap a machine or payload after
   review and verify rejection. Confirm guest traffic cannot reach either host
   adoption listener. Capture no pairing codes in logs or packet recordings.

Physical multicast, console visibility, hardware authenticators, power loss,
network races and host activation are live-only. These instructions do not
start VMs, erase disks, change firewall rules or deploy services.

Round-1 regression coverage adds private-key response scans across the owner
adoption router, unknown-credential 404 and remaining-use listing, forgetting,
normalized-name collisions, public-view exact-set checks, route-level batch
payload/set tampering, expired saved delivery followed by re-approval and real
T1 reconnect/delivery/ack, unsafe discovery addresses, replacement of an
unactivated discovery address, and spoofed console OK remaining Delivered.
Hub console delivery refusal exercises T1's real Pending verifier; the existing
T1 service test separately covers its listener's rejection and OK paths.
A single hub-deliver-to-real-console-listener OK/refusal test remains a gap:
T1's listener harness and pairing secret are private, and this remediation
does not change T1 node code. Hermetic results do not claim that combined test.
