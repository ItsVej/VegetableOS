# Review record: #VOBP8T1

- Branch: `vob/p8/t1-adopt-node`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `0c30b22953f87ad14fbd03918b793eb90bfc7f04`.
- Restacked reviewed SHA before review-record insertion: `e7d7bec602747c3da9a71af5fc722c2f1929ab32` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

Real LAN and installed hardware adoption, hardware passkey, physical power-loss/restart drills and live T2 interoperability. Hermetic exchanges do not replace these runs.

Integration changes and their independent review: `reviews/p8/restack-p6-p8.md` (added by P8T3).

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP8T1.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP8T1 (node-side adoption) in ItsVej/VegetableOS. Load and apply repository guidance (CLAUDE.md, AGENTS.md; invariants 1-4; decisions 40, 42, 46) and the code-review, security-review and tdd skills directly (no subagents). Inspect only git diff dc141a0 8f1dc72, the plan entries #VOBP8T1 and #VOBP8T2 in plans/beta-phased-plan.md, docs/adoption.md and the handoff /tmp/vob-p8t1-handoff.md. Focus: protocol soundness (console path: X25519+HKDF+ChaCha20-Poly1305, HMAC keyed by the pairing secret over node key, owner key and payload digest; fleet path: hub identity pinned from the stick, TLS 1.3 exporter channel binding, join-credential proof node-to-hub only, owner key/RP ID/origin pinned for existing fleets and rejection of hub replacements, new-fleet candidate owner only under the pinned hub identity, batch membership, provisioning digest, expiry, single-use operation ID; the credential can never approve); secret handling (never logged/journaled/networked, zeroised, constant-time comparison); race resistance and crash safety (atomic consumption, second adopter, restart before/after commit, endpoint closes permanently); network exposure (mDNS LAN-only, adoption endpoint never reachable from guests, framing limits, DoS); test adequacy including negative tests listed in the plan; and whether the doc is a complete contract for the hub side. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-common --all-features --locked --offline'. Report findings by severity with file:line. If none actionable remain apart from live runs, state 'CLEAN REVIEW apart from the live runs'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T1.round1.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Verdict line (quoted):

> **Verdict: not clean.** There are no High findings, but three Medium and three Low findings need action before T2 builds on this.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# Independent review of #VOBP8T1: node-side adoption (`dc141a0..8f1dc72`)

**Verdict: not clean.** There are no High findings, but three Medium and three Low findings need action before T2 builds on this.

I applied the three skills directly, without subagents. I read only what you scoped: the diff, the plan entries for T1 and T2, `docs/adoption.md` and the handoff. The test command you allowed ran in this worktree with `--all-features --locked --offline` and passed: 251 tests in 7 binaries, 0 failed.

## What holds up
- **Hub authentication on the fleet path:** the bootstrap TLS certificate is deliberately not trusted. Instead the hub must sign the TLS 1.3 exporter with its stick-pinned Ed25519 key, and the node checks that before sending any join proof. A man-in-the-middle ends up with a different exporter, so its relayed signature fails. TLS 1.3 is enforced both in the client config and in `Session::authenticate`.
- **Join credential:** the proof covers the hub-signed transcript, goes from node to hub only, and is checked against expiry at the proof and again before commit. It never reaches `Store::adopt`, so it cannot approve.
- **Owner pins:**
  - Existing fleet: the COSE key, RP ID and origin are compared exactly, by parsed CBOR value. A hub-supplied replacement fails.
  - New fleet: the owner is accepted only when `owner_passkey` is absent. That matches the installer's meaning at `install_config/fleet.rs:28`.
- **Console MAC:** checked with ring's constant-time `hmac::verify` before key agreement. It covers the node key, the typed owner record and the ciphertext digest. Because the digest includes the AEAD tag, it also pins the nonce and ephemeral key.
- **Atomic commit:** `Store::adopt` runs one immediate transaction that inserts the owner, verifies the assertion through the existing verifier, consumes the operation ID and stores the receipt.
  - A second adopter loses on the unique owner row.
  - A restart before commit rotates the key and code.
  - After commit, `has_owner` stops the endpoint from reopening.
  - The tests cover replay, a recreated owner row, and concurrent adopters with real signatures.
- **Secrets:** the pairing secret appears only on `/dev/console`. Errors are a fixed static string, and the console reply is only `OK` or `REJECTED`.
- **Exposure:** framing is capped at 256 KiB with a 5-second deadline and `deny_unknown_fields`. mDNS is bound to the LAN uplink, and the listener's IP is checked against that interface.

## Medium

**M1. Console path: the encryption key is not bound to the pairing secret** (`crates/veg-node/src/adopt/mod.rs:179`, `mod.rs:87-110`)
- **Problem:** the key comes only from X25519 with the node key the hub learned through untrusted mDNS. The secret protects integrity (the MAC) but not confidentiality.
- **Scenario:** a LAN attacker advertises its own `key`. If the owner skips or misreads the fingerprint, the hub encrypts the provisioning payload (the node credential and SSH keys) to the attacker, who decrypts it. The MAC still fails at the real node, but the credential has already leaked.
- **Fix:** mix the 32-byte secret into HKDF (as salt or extra IKM) on the console path. Interception then fails by construction rather than relying on a human comparison, which also settles T2's "intercepted provisioning" check. Update `docs/adoption.md` and add a test where the envelope is encrypted to a substituted key.

**M2. Fleet path: one 300-second connection does not fit batch approval** (`crates/veg-node/src/adopt/fleet.rs:427`, with `run` and `exchange`)
- **Problem:** after sending its join proof, the node waits on a single socket read of at most 300 seconds for the delivery. The protocol has no keepalive, and on timeout the command exits.
- **Effect:** a re-run generates a new adoption key, so the hub's Awaiting approval entry goes stale. It also sends a fresh join proof, which spends another use of the stick credential under T2's use cap. Installing machines over time and approving them together (decision 40) would exhaust the cap or strand the earliest nodes.
- **Fix:** define a heartbeat frame or a long-wait/reconnect step in the contract. Alternatively keep the adoption key stable across retries within one boot, and say whether the hub deduplicates a re-join or counts it as a use.

**M3. `docs/adoption.md` is not a complete contract for the hub side**
- The node's opening message `{version, fleet_id, node_key}` (`fleet.rs:319`) carries no model or disk serial. T2 and decision 42 need both for the joined-machine list and `veg-<model>-NN` naming. `Provisioning` uses `deny_unknown_fields`, so T2 cannot add a hostname without changing the node.
- The typed-code fallback is undefined: the console shows only the fingerprint, so the hub cannot get the node key or address without mDNS.
- The rules for re-join, use counting and retries are missing (M2).
- The signature in step 5 is checked over the node's own re-serialisation of `Envelope` (`fleet.rs:99`), including `assertion: serde_json::Value`. That depends on matching serde layout, and on `preserve_order` never being enabled anywhere in the workspace (it is off today). Signing the raw received envelope bytes would be safer.

## Low

**L1. Tests don't reach the fleet delivery path or the listener.**
- No test covers `Session::accept`:
  - a bad hub provisioning signature;
  - a wrong binding at delivery;
  - the new-fleet branch where `media_owner` is `None`.
- No test runs `exchange` or `authenticate` with a real rustls exporter.
- No test covers `serve` itself: the length cap, `REJECTED` followed by a valid request, and refusal after closing.
- **Plan coverage:** the listed negatives (wrong MAC, replay, second adopter, closed endpoint) are only covered at the `Pending` and `Store` level. An in-process rustls pair plus a loopback-variant listener test would close this.

**L2. Console adoption ignores fleet media pins** (`service.rs:15`)
- **Problem:** on a node installed from existing-fleet media, `veg-node adopt` accepts any owner who reads the console code, bypassing the stick's owner pin.
- **Impact:** limited, because it needs root plus physical console access.
- **Fix:** refuse when `/var/lib/vegetableos/fleet.json` exists, or enforce the pin there too.

**L3. Some secret copies are not zeroised, and a few edge cases fail awkwardly**
- **Not zeroised:**
  - the join verifier from `digest_hex` (`fleet.rs:78`), which is effectively the HMAC key;
  - `identity::hex` and the intermediate `join` buffers;
  - ring's `hmac::Key` pad state, which ring never zeroises.

  This falls short of the plan's "zeroised" wording; the fix is `Zeroizing` wrappers plus one sentence in the doc.
- **Shutdown after commit:** if `daemon.shutdown()` fails after a successful commit (`service.rs:95`), the code returns `Err` and never sends `OK`.
- **Empty `mac`:** the fleet path doesn't check that `mac` is empty, as the doc requires.

## Two-axis summary
- **Standards:** 2 findings (L3 and the re-serialisation point in M3). The worst is the incomplete zeroisation.
- **Spec:** 5 findings (M1, M2, M3, L1, L2). The worst is M2: batch approval doesn't fit the 300-second single-connection wait, and retries burn the use cap.
- **Security filter:** M1 is the only finding that clears the security-review confidence bar. It is credential confidentiality against a LAN attacker when the owner skips the fingerprint comparison.

I made no changes. The live checks listed in the handoff remain unrun.
````

### Round 2

[Raw Opus output](VOBP8T1.round2.opus.txt).

```bash
claude -p "Round 2 confirmation of PR #VOBP8T1 (node-side adoption) in ItsVej/VegetableOS. Apply code-review, security-review and tdd directly (no subagents). Round 1 findings: /home/lode/.t3/vob-review-archive/VOBP8T1.round1.opus.txt (M1 console key not bound to the pairing secret; M2 300 s single connection vs batch approval; M3 incomplete hub contract: model/serial, hostname, typed-code fallback, raw-bytes signatures; L1 test gaps; L2 console adoption ignores fleet media pins; L3 zeroisation and edge cases). Amended commit c644685: review git diff 8f1dc72 c644685 and docs/adoption.md (including 'Changes since 8f1dc72'); notes under 'Round 1 remediation' in /tmp/vob-p8t1-handoff.md. Verify each fix, that no regressions were introduced to round-1 properties, and the soundness of the new reconnect/heartbeat/dedup rules (no use-cap bypass, no key confusion), hostname validation, and the typed-code fallback (fingerprint must bind the fetched key). You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-common --all-features --locked --offline'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T1.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
The review is **not clean**, but nothing is serious: three Low findings remain, all in the hub-facing contract or ordering, with no Medium or High. All six round-1 findings are fixed and I found no regressions in the round-1 properties.

I applied code-review, security-review and tdd directly, with no subagents. I read `git diff 8f1dc72 c644685`, all of `docs/adoption.md` including "Changes since 8f1dc72", and the "Round 1 remediation" section of the handoff. The allowed command `CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-common --all-features --locked --offline` passed on db-xps-02: 257 tests, 0 failed.

## Round-1 fixes

- **M1 (console key not bound to the secret):** fixed. The console key now mixes the 32-byte pairing secret into the key derivation alongside the X25519 shared secret (`mod.rs:210-235`), and the fleet path uses the shared secret alone. The function refuses wrong lengths. `substituted_key_cannot_decrypt_without_console_secret` shows an attacker's key can't decrypt the payload and the real node rejects it.
- **M2 (300 s single connection):** fixed on the node side. Frames are now heartbeat or delivery, with a 45 s deadline per frame capped by the join expiry. Reconnects back off 1→30 s and reuse the same in-memory key. If an error arrives after commit, `has_owner` turns it into success (`fleet.rs:505-515`). The TLS loopback test covers a missed heartbeat, a reconnect with the same key, and liveness across several timeout intervals.
- **M3 (incomplete hub contract):** mostly fixed.
  - The node's first message now carries model and disk serial, both sanitised.
  - Provisioning has an optional `hostname`. It is validated and part of the plaintext digest the owner signs.
  - The typed-code fallback now has a `get_key` lookup.
  - The delivery signature is checked over the raw received bytes before parsing; the test uses pretty-printed JSON to prove it.
  - The re-join and use-count rules are now written down. See L-a for what is still missing.
- **L1 (test gaps):** fixed. There are tests for a real rustls exporter, a bad signature, a wrong binding, a non-empty MAC, the new-fleet branch, and the listener (length cap, rejected then valid, refusal after close).
- **L2 (console ignores fleet media):** fixed. `refuse_fleet_media` refuses on any metadata result except not-found, so an unreadable or symlinked file also refuses.
- **L3 (zeroisation and edge cases):** fixed. The join verifier, its hex form and the proof buffers are now zeroised; ring's limitation is documented. A shutdown failure after commit still sends `OK`, and an empty fleet MAC is enforced.

## New rules

- **Use cap:** sound. The cap is enforced by the hub, and deduplicating on (stick credential, node key) gives nothing to anyone without the stick. A stick holder could already mint new keys. Replaying the same key gains nothing, because the delivery is encrypted to a key they don't hold and every reconnect gets a fresh join proof and signature tied to its own channel.
- **Key confusion:** none found. The console and fleet paths use different `Pending` instances and keying material of different lengths. Console MACs are keyed by the secret, fleet envelopes need the hub signature, and each path refuses the other's media.
- **Typed-code fallback:** sound. The `get_key` answer is unauthenticated, but the hub must check SHA256 of the returned key against the console fingerprint. Even if the hub skips that check, the M1 fix means a substituted key learns nothing.
- **Hostname validation:** correct. It accepts exactly one lowercase RFC 1123 label, with tests. The value is owner-signed, and a failure to apply it doesn't undo approval.

## Findings

**L-a. The fleet path still doesn't say how delivery completes or when to resend it** (`docs/adoption.md:166-175`, `fleet.rs:417-436`)
- **Problem:** after committing, the node breaks out and closes without sending any acknowledgement. The contract never says what the hub should do if the delivery is lost.
- **Scenario:** in a batch approval, the delivery is written just as the node's 45 s deadline fires, or the socket drops. The node reconnects with the same key, but a hub that sends once and treats the close as success leaves that node stranded until the credential expires.
- **Also undefined:** which connection gets the delivery when two are open for the same key.
- **Fix:** document that on every deduplicated reconnect the hub re-signs the stored envelope with the new exporter and resends it, and that only the latest connection for a key is served. Either name the hub's success signal (such as the node's first connection with the issued credential) or add a `{"type":"ack"}` frame from node to hub after commit.

**L-b. The console path sets the hostname before closing the listener and dropping the secret** (`service.rs:121-130`)
- **Problem:** `apply_hostname` writes `/etc/hostname` and then runs `hostnamectl` with no timeout, before `drop(listener)` and `drop(pending)`. That contradicts the comment at `service.rs:121`.
- **Effect:** if D-Bus or `hostnamectl` stalls, the secret and listener stay alive and the hub never gets `OK`, even though the commit succeeded.
- **Fix:** move the call to after the drops and the shutdown, ideally after writing `OK`. The fleet path has no secret, so only the ordering matters there.

**L-c. Hub contract details still missing** (`docs/adoption.md:135-143`, 176-179)
1. **Pre-auth disclosure:** the node sends model and disk serial in its first message, before the hub has proved its identity (`fleet.rs:375-379`), and repeats it on every retry. A LAN peer that advertises the fleet's mDNS name collects the disk serial. Either move these facts into the join-proof frame or document the exposure.
2. **Size budget:** the fleet envelope is JSON octets inside a JSON octet array, so it grows about 10× against the 262,144-byte outer cap. That leaves roughly 20–24 KiB for the inner envelope, including the batch list of fingerprints and digests. T2 needs that budget stated, or a denser encoding.

Live checks (real LAN and mDNS, hardware passkeys, T2 interoperability, power loss, guest packets) are still not run. I made no changes.
````

### Round 3

[Raw Opus output](VOBP8T1.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP8T1 (node-side adoption) in ItsVej/VegetableOS. Apply code-review, security-review and tdd directly (no subagents). Round 2 (/home/lode/.t3/vob-review-archive/VOBP8T1.round2.opus.txt) left L-a (no ack / resend rules), L-b (hostname applied before secret/listener drop), L-c (pre-auth hardware facts; size budget). Amended commit db3680f: review git diff c644685 db3680f and docs/adoption.md; notes under 'Round 2 remediation' in /tmp/vob-p8t1-handoff.md. Verify each fix and no regressions. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-common --all-features --locked --offline'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T1.round3.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not a clean review.** One new Low finding came out of the L-a fix. There is nothing Medium or High, and all three round-2 findings are fixed.

I applied code-review, security-review and tdd myself, with no subagents. I read `git diff c644685 db3680f`, the changed parts of `docs/adoption.md` and the "Round 2 remediation" notes in the handoff. `CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-common --all-features --locked --offline` passed on db-xps-02: 258 tests, 0 failed.

## Round-2 fixes

- **L-a (no ack or resend rules): fixed.**
  - The node sends `{"type":"ack"}` only after a durable commit (`fleet.rs:463`). An ack write failure makes it retry, now that the `has_owner` early exits are gone.
  - On a resend after commit, the signature check, the empty-MAC check, the owner check and decryption all still run first (`fleet.rs:100-114`). Then the node compares the stored owner pin and the exact receipt bytes, and never calls `Store::adopt` again (`fleet.rs:115-132`).
  - A fresh process has a new key and still refuses at start (`fleet.rs:534`), so a resend can't reopen adoption.
  - The docs now cover latest-connection-only serving, re-signing on every reconnect and ack as the only success signal.
  - The TLS test's third connection proves the resend path: a second `adopt` would fail on the existing owner, but the test expects success.
- **L-b (hostname before secret drop): fixed.** The listener and the secret are dropped and shutdown is attempted before `OK`, and the hostname is applied only after `OK` (`service.rs:131-139`). `hostnamectl` now runs under a 5-second `timeout --signal=KILL`. The test blocks the hostname callback until the client has read `OK`, and checks inside the callback that shutdown ran and the listener refuses connections.
- **L-c (pre-auth facts and size budget): fixed.**
  - The hello carries only version, fleet ID and node key. The hardware facts move to the join-proof frame, after the hub's pinned signature is verified. The test checks both sides.
  - The envelope is now base64. The signature still covers the decoded raw bytes before parsing, so base64 malleability doesn't matter.
  - The 192,000-byte decoded cap is checked, `write_frame` gained an outer cap, and the batch limit of 1,024 is enforced at `mod.rs:188`.
  - The budget arithmetic is correct: 137,217 bytes of parameters, 256,000 bytes of base64, 6,144 bytes left over.

I found no regressions in the round-1 properties: console key binding, refusing fleet media, zeroisation, the heartbeat deadline and the key kept across reconnects.

## Findings

**L-1 (Low). A committed node that never gets its ack through exits with an error and never applies its hostname** (`crates/veg-node/src/adopt/fleet.rs:539-547`, `463-467`)
- **Problem:** dropping the `has_owner` exit from the retry loop means `run()` only returns `Ok` when an ack flushes. On the fleet path, `apply_hostname` now runs only after a successful ack.
- **Scenario:** the commit succeeds, then the ack write fails, or the hub never resends before the join expires. The loop retries until expiry and returns `Err(ERROR)` even though adoption is durable.
  - In round 1 this case returned `Ok`.
  - The hostname is never applied, and the "hostname application requires retry" warning is never printed.
  - Every later boot also exits with `Err` because of the start check at `fleet.rs:534`, so a supervisor sees a permanently failed unit on an adopted node.
  - `docs/adoption.md:77` still says the hostname is written "after commit".
- **Fix:** after the loop, if `store.has_owner()` is true:
  1. apply the hostname from `store.adoption_receipt()`, printing the fixed warning if it fails;
  2. print a non-secret "adoption committed; hub ack unconfirmed" warning;
  3. return `Ok`.

  Add a unit test for "commit, then ack write fails, then expiry gives `Ok` with the receipt present", and note in the docs that on the fleet path the hostname is applied after the ack.

This is safe to fix in place. It doesn't affect security: no secret or authority leaks, and nothing re-adopts.

The live checks are still not run: real LAN and mDNS, hardware passkeys, T2 interoperability, physical power loss and real guest packets. I made no changes.
````

### Round 4

[Raw Opus output](VOBP8T1.round4.opus.txt).

```bash
claude -p "Round 4 confirmation of PR #VOBP8T1 in ItsVej/VegetableOS. Apply code-review, security-review and tdd directly. Round 3 (/home/lode/.t3/vob-review-archive/VOBP8T1.round3.opus.txt) left L-1: a committed node whose ack never flushed exits with an error and never applies its hostname. Review git diff db3680f HEAD (crates/veg-node/src/adopt/fleet.rs settle_committed and run(), docs/adoption.md). Check that adoption can never reopen, the start path for an adopted node is safe, and the test is meaningful. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline adopt'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T1.round4.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Verdict line (quoted):

> **CLEAN REVIEW apart from the live runs.**

Findings, reviewer-verified fixes and checks (verbatim):

````text
**CLEAN REVIEW apart from the live runs.**

Round 3's L-1 is fixed in `crates/veg-node/src/adopt/fleet.rs:548-553` and `:556-567`, and `docs/adoption.md` now matches the behaviour.

**Adoption can never reopen**
- `run()` calls `settle_committed` before it creates `Pending` or touches the network (`fleet.rs:535`). On an adopted node no listener, discovery or join proof ever happens.
- `settle_committed` fails closed. A storage error in `has_owner` or `adoption_receipt` returns `Err`, not `Ok(false)`, so a broken database can't fall through into adoption.
- After a commit, a reconnect inside the loop can only re-acknowledge the exact committed receipt (`fleet.rs:115-131`: owner must match the media pin, plaintext must be byte-identical). It never re-pins and never uses the operation a second time.

**Start path for an adopted node**
- `Media::load()` runs before the check, but it doesn't test expiry against the clock. `join.validate()` (`install_config/fleet.rs:265`) only checks that `expires_at` is non-zero and in range, so a reboot after expiry still reaches `settle_committed` and returns `Ok`.
- A failed hostname application logs the fixed warning and still returns `Ok(true)`. A supervisor won't see a permanently failed unit.
- Nothing secret is logged: both messages are fixed strings.

**The test** (`fleet.rs:889-903`)
- It runs against a store committed by the real TLS exchange, not a hand-made fixture.
- It checks three things: a failing hostname apply still gives `Ok(true)`, the apply closure receives exactly the stored receipt, and an empty store gives `Ok(false)` without calling apply (`unreachable!`).
- It doesn't exercise how `run()` wires this in, because that needs `/var/lib` and the LAN. That gap is what the live runs are for.

**Two notes, not blocking:**
1. When an ack never gets through, the hostname is first applied only when the join expires. Until then the node keeps reconnecting, and with a long join window that can take days. The fleet path already applies the hostname only after an ack, so this is a choice, not a regression. It's worth remembering if node naming starts to matter before telemetry reconciliation exists.
2. The doc says the node "re-applies the hostname" when the ack is unconfirmed. In that case it's actually the first time the hostname is applied. The wording is slightly off but nothing in it is wrong.

**Validation:** `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline adopt` ran locally in this worktree and passed: 13 library tests, plus 1 in the binary and 0 in `tests/fleet.rs`. I didn't do any live hardware or LAN runs.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# #VOBP8T1 implementation handoff

Commit: 8f1dc7206aad13fd513abb7b503f729b32edcb62
Subject: #VOBP8T1: Add node-side pairing-secret adoption
Branch: vob/p8/t1-adopt-node
Base: dc141a0
Worktree: /home/lode/.t3/worktrees/vegetableos/t3-2dfe15e1
Host observed: db-xps-02 (Linux). All work and validation ran here; no SSH,
pushes, external credentials, extra checkouts or target copies. Worktree clean.

## Changes

- crates/veg-node/src/adopt/{mod,fleet,service,tests}.rs: X25519 adoption
  identities, console-only 256-bit grouped pairing codes, authenticated encrypted
  provisioning, LAN-only mDNS advertisement and bounded framed TCP listener.
- veg-node adopt LAN_IP:4761 and veg-node adopt-fleet operator entrypoints.
- Fleet path consumes the installer fleet.json handoff and existing join
  credential verifier convention. TLS 1.3 exporter binds pinned hub identity
  signatures and node join proofs to the same channel. Existing owner COSE,
  exact RP ID and origin are enforced before accepting a hub delivery.
- Shared authz Store::adopt verifies the existing WebAuthn Operation in one
  immediate FULL synchronous SQLite transaction with owner pin, operation-ID
  consumption and provisioning receipt. Store::adoption_receipt exposes only
  the committed host-side receipt. Owner::media_pin/matches_media adapt standard
  numeric-label CBOR COSE to the existing installer pin format.
- No pairing secret/private adoption key is persisted. Pre-commit restart
  invalidates both and requires a new fingerprint/code. Post-commit restart
  finds the durable owner pin and cannot reopen adoption. Listener and secret
  are dropped before sending the success response.
- Existing workspace and runner nftables rules remain unchanged; an added test
  checks adoption ports never become guest exceptions.
- docs/adoption.md defines the T2 protocol; owner-authorisation.md links to it.
- Dependencies reuse existing ring/OpenSSL/CBOR crates; tracing/subscriber are
  test-only. Dependency gate passes without relaxing deny.toml.

## Exact validation

CARGO_INCREMENTAL=0 was exported for Rust and mise validation.

- mise run install: PASS, exit 0; /tmp/vob-p8t1-install.log.
- mise run check (final staged source): PASS, exit 0, 66.39 seconds;
  /tmp/vob-p8t1-gate.log. All fmt, lint, typecheck, workspace Rust/JS tests,
  builds, cargo-deny, JS licences, Markdown links and script tests passed.
- mise run deny (separate, final): PASS, exit 0;
  /tmp/vob-p8t1-deny-final.log; advisories/bans/licenses/sources all OK.
- cargo test -p veg-node --lib adopt: PASS after fixing fixture setup;
  /tmp/vob-p8t1-test.log. Final full gate also includes the subsequently added
  hub owner-replacement test (six adoption tests total).
- cargo test -p veg-common --features authz adoption_transaction: PASS;
  /tmp/vob-p8t1-authz-test.log.
- cargo test -p veg-common --features authz concurrent_adopters: PASS;
  /tmp/vob-p8t1-race.log. Also passed in final workspace gate.
- cargo clippy -p veg-node -p veg-common --all-targets --locked -- -D warnings:
  PASS; /tmp/vob-p8t1-clippy.log. Final workspace clippy also passed.
- git diff --cached --check: PASS before commit.
- Commit's normal pre-commit gate: PASS (fmt and lint).

Existing nonfatal Biome warnings/infos (including the image issue-file symlink)
and cargo-deny dependency notices remain; no unrelated fixes were made.
Initial targeted tests caught incorrect fixture directory permissions and an
empty SSH key list; both fixtures were corrected before the passing gates.

Negative/positive coverage includes wrong MAC, ciphertext interception, own
batch membership/digest/action/expiry, wrong channel binding, expired join,
hub-supplied owner-key/RP/origin replacement, operation reuse, a second adopter,
closed adoption after reopening the database, secret absence in captured tracing
and errors, and concurrent real-signature adopters with exactly one durable
owner/receipt winner. Shared successful assertion tests use P-256 and Ed25519.

## Protocol summary for T2

See docs/adoption.md for exact domains, lengths and serialization. Request
framing is u32 big-endian length plus JSON (262144 bytes maximum). Vectors are
JSON octet arrays. Console uses HMAC-SHA256(raw code bytes) over node public key,
typed owner JSON and ciphertext digest. X25519 + HKDF-SHA256 derives a
ChaCha20-Poly1305 key; AAD is the raw node key. The signed Operation is kind
adopt, node batch, target fleet, with sorted fingerprint -> exact plaintext
SHA256 entries, random ID and expiry <= 900 seconds. Every node recomputes its
own membership and provisioning digest before WebAuthn verification.

Fleet bootstrap uses exporter EXPORTER-VegetableOS-adoption-v1, context fleet ID.
Hub signs the exporter/fleet/node-key transcript with the stick-pinned identity
before the node sends an HMAC proof using the installer's existing SHA256(ASCII
join secret) verifier as key. The final envelope is signed by that hub identity
on the same channel. It has no console MAC. Only local absence of the media
owner pin permits a new-fleet candidate owner; its passkey must still approve.

## Open integration questions / authority boundaries

- T2 must provide a bootstrap TLS exchange at the hub's advertised port (or
  dispatch bootstrap before fleet mTLS). The existing owner API's mandatory
  client authentication cannot accept an unadopted node. The bootstrap
  certificate itself is deliberately NOT an authority; the independent pinned
  identity signature over the exporter authenticates it before any join proof.
- T2 owns atomic join use-cap/revocation enforcement and the waiting-list/UI
  ceremony. Node expiry checks do not replace these hub checks.
- Provisioning.node_credential is retained as a non-null JSON object in the
  committed host-private receipt. T2 must settle its exact issued identity/TLS
  schema and validate/apply it with an idempotent host-supervisor step. T1 does
  not activate arbitrary receipt material or mark a node Ready.
- Commands are explicit operator entrypoints. Image/firstboot auto-start units
  are not enabled in this task; hook them up with the hub/activation lifecycle.
- Pending keys/fingerprints rotate on a pre-commit restart by design; the UI
  must require comparison/entry again. No recovery should delete/restore the
  authorization database.
- Opus review/PR publication was not performed by this implementation sub-agent.

## Live-only validation

Not claimed by the local gate: real LAN multicast and installed-node routing,
console rendering/console recording exposure, hardware passkey ceremonies,
full T2 UI and hub protocol interoperability, credential issuance/activation,
physical power-loss injection during commit, live network racing adopters, and
real guest packets to host LAN/bridge addresses. These need T2 and the installed
hosts. No live jobs or cleanup on another machine remain.

## Round 1 remediation

The round-1 Opus findings M1–M3 and L1–L3 were addressed on db-xps-02
(Linux), solely in the assigned t3-2dfe15e1 worktree. No SSH, pushes,
credentials, extra worktrees or delegated work. This section supersedes the
original protocol/retry notes above.

### Exact protocol deltas


- Console HKDF IKM now concatenates shared secret and decoded pairing secret;
  fleet HKDF IKM is unchanged. Hub encryption must supply the code as extra IKM.
- Hello adds model and disk_serial from the installer handoff (sanitised, bounded,
  optional in old on-disk handoffs). Provisioning adds optional hostname with
  the single lowercase RFC 1123 label rules above; it is applied after commit.
- Typed fallback uses the console address:port and framed exact get_key request;
  the hub must match the returned key to the console fingerprint.
- Awaiting-approval frames are a tagged union: heartbeat or delivery. Heartbeat
  interval is at most 30 s; node read timeout is 45 s, capped by credential expiry.
  Reconnect backoff is 1/2/4/8/16/30 s with the same in-memory key.
- Hub use accounting deduplicates (stick credential, node key), never exporter
  or connection. New key consumes a use; repeats do not bypass expiry/revocation.
- Delivery envelope changes from an object to an array of raw UTF-8 JSON octets;
  signature input is the exact domain, length-prefixed exporter and raw bytes
  defined above. Fleet mac must be empty.
- Console refuses fleet media. Discovery shutdown failure after commit still
  yields OK and a non-secret warning. Join verifier/hex/proof buffers zeroise;
  ring HMAC pad-state limitation is documented above.

Exact wire details for T2:
- Console HKDF fixed salt stays ASCII VegetableOS/adoption-encryption/v1;
  IKM becomes 32-byte raw X25519 shared secret || raw decoded 32-byte pairing
  secret. Fleet uses just the shared secret. Info/AAD/MAC domains unchanged.
- Typed key lookup request is the exact framed UTF-8 {"get_key":true};
  response is framed {"node_key":[raw public-key octets]}. The hub compares
  SHA256(key) with the console fingerprint before accepting it. Console now
  shows LAN address:port alongside fingerprint/code.
- Hello is {version:1,fleet_id,node_key,model,disk_serial}. Installer State now
  retains model/disk_serial; old on-disk handoffs default to empty strings.
  Node trims, removes controls and caps each field at 256 Unicode scalars.
- After join proof: {"type":"heartbeat"} at most 30 seconds apart, or
  {"type":"delivery","envelope":[UTF-8 JSON octets],"signature":[octets]}.
  Both use existing u32-BE framing, 262144-byte outer JSON limit.
- Delivery signature bytes are ASCII VegetableOS/hub-provision/v1 || NUL ||
  u64-BE(32) || exporter[32] || u64-BE(raw envelope length) || raw envelope.
  Signature is checked before parsing; never verify a reserialization.
  Fleet envelopes with non-empty mac fail.
- Waiting read deadline: 45 seconds from the preceding complete frame,
  capped by join expiry. Production reconnect backoff: 1,2,4,8,16,30 seconds,
  capped by remaining credential lifetime. Same Pending/key is retained through
  discovery, connection and protocol failures; a process restart/reboot loses
  memory and necessarily creates a new identity. Keep the boot adoption service
  alive throughout waiting/approval; nothing persists its private key.
- Hub must deduplicate uses by (stick credential, raw node key), independent of
  connection/exporter; only a different key spends a use. Dedup does not waive
  expiry or revocation.
- Optional provisioning hostname: absent/null retains the current hostname;
  otherwise 1–63 lowercase ASCII alnum/hyphen, alnum endpoints, single label.
  UI lowercases a chosen vegetable name. After atomic adoption commit the node
  writes /etc/hostname and invokes hostnamectl set-hostname; a failure logs a
  fixed warning for supervisor retry from the committed receipt. It does not
  invalidate the owner approval.
- Console refuses existing fleet.json (including unsafe/unreadable entries).
  A post-commit mDNS shutdown failure emits a non-secret warning but still OK.
  Join verifier hex and proof/framing buffers use Zeroizing; ring HMAC's
  internal pad state has no explicit zeroisation API.

### Validation

CARGO_INCREMENTAL=0 exported for Rust/mise commands. Local host db-xps-02:
- cargo test -p veg-node --lib adopt: PASS, 12 tests, 0 failures.
  /tmp/vob-p8t1-r1-test.log
- mise run check: PASS, exit 0, 59.71 seconds.
  /tmp/vob-p8t1-r1-check.log
- mise run deny: see final amended-commit record below.
  /tmp/vob-p8t1-r1-deny.log
- git diff --check: PASS.

Added real TLS 1.3 loopback exporter/authentication/exchange coverage, heartbeat
liveness beyond one timeout interval, missing-heartbeat timeout followed by
reconnect with identical key, raw-byte delivery signatures (pretty JSON),
bad provisioning signature/binding, new-fleet media_owner None, nonempty fleet
MAC refusal, substituted-key console confidentiality, hostname validation,
fleet-media refusal, and real loopback listener framing cap/rejected-then-valid/
post-close refusal. Listener success still returns OK with simulated shutdown
failure. Initial fixture failures (binary-prefix UTF-8 decoding, test MAC
expectation) and deadline timing margins were corrected before passing checks.

The original live-only checks remain unrun: no real LAN/installed hardware,
hardware passkey, T2 interoperability or physical power-loss claim is made.
No remote jobs or cleanup remain. T2 must consume docs/adoption.md's updated
wire contract before integration. No new Opus review was started by this child.

### Final amended-commit record

Commit: c6446856ed3a89b9f0de3c8e4062978651c28113
Subject unchanged: #VOBP8T1: Add node-side pairing-secret adoption
Author: Lode Kennes <lode@lodekennes.com>
mise run check: PASS (exit 0).
mise run deny: PASS (exit 0; advisories/bans/licenses/sources all OK).
Normal amend pre-commit hook: PASS.
Worktree after amendment: clean.

## Round 2 remediation

Work performed only in /home/lode/.t3/worktrees/vegetableos/t3-2dfe15e1,
vob/p8/t1-adopt-node, starting c644685, on db-xps-02 (Linux).
Read /home/lode/.t3/vob-review-archive/VOBP8T1.round2.opus.txt.
No SSH, pushes, credentials, delegates or extra worktrees.

- L-a: fleet sends framed {"type":"ack"} after durable adoption commit and
  before hostname activation/close. Ack write failure now retries even after
  commit. A reconnect with the same Pending/key can verify a fresh hub signature,
  compare the stored owner and exact plaintext receipt, and ack without another
  Store::adopt call. Existing-owner checks at a fresh service start remain.
  docs/adoption.md requires latest-connection-only serving, re-signing stored
  exact bytes with each new exporter on every deduplicated reconnect, and ack
  as the hub's only success signal. A successful ack flush ends the node run;
  receipt cannot be guaranteed if that ack is lost downstream. The documented
  resend behavior applies to the next exchange retaining the same memory key;
  restart cannot recover that key or reopen committed adoption.
- L-b: console drops listener and Pending, attempts discovery shutdown, and
  writes OK before applying hostname. hostnamectl now runs through coreutils
  timeout with a five-second SIGKILL deadline. Loopback ordering test blocks
  the hostname callback until the client has read OK, and verifies shutdown
  and closed listener before the callback proceeds.
- L-c: hello contains only version/fleet_id/node_key. Sanitised model and
  disk_serial move into the join-proof frame after pinned hub authentication.
  Delivery envelope is standard padded base64 of exact UTF-8 JSON bytes;
  signatures still cover decoded raw bytes before parsing. Decoded fleet
  envelope cap is 192,000 bytes, outer cap remains 262,144 bytes. Maximum batch
  is 1,024: compact parameters occupy 137,217 bytes, leaving 54,783 for the
  envelope remainder. T2 must enforce both limits. A maximum-batch fixture and
  worst-case capped-envelope fixture verify base64 frames fit the outer cap.
- Updated Changes since 8f1dc72 with all new wire/ordering requirements.

Tests include real TLS loopback missed-deadline/lost-delivery reconnect,
re-signed resend, hardware-fact-free hello, post-auth facts, post-commit ack
observed alongside a durable receipt, and already-committed resend/ack without
another adoption transaction. Live hardware/LAN/passkeys, physical power loss,
and T2 interoperability remain unrun. No remote jobs or cleanup remain.

CARGO_INCREMENTAL=0 exported for Rust/mise commands. Initial full gate caught
clippy::struct_field_names on the expanded JoinProof struct; renamed the local
struct JoinRequest and restarted the full gate. Final results recorded below.

### Round 2 final validation and amended commit

mise run check: PASS (exit 0), /tmp/vob-p8t1-r2-check.log.
mise run deny: PASS (exit 0), /tmp/vob-p8t1-r2-deny.log.
git diff --check: PASS. Normal amendment hook: PASS.
Author: Lode Kennes <lode@lodekennes.com>.
Subject unchanged: #VOBP8T1: Add node-side pairing-secret adoption.
Commit: db3680f5853b2820b2542f6a606e136e3f7ace37

## Round 3 remediation (parent)
L-1: settle_committed() makes an adopted node succeed: at start (never reopening adoption) and after the retry loop expires with a committed-but-unacked adoption. It re-applies the receipt hostname idempotently and logs a fixed warning on failure. Test added in the TLS transport test; docs updated. mise run check passed locally.
````
