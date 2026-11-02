# Review record: #VOBP8T2

- Branch: `vob/p8/t2-adopt-hub`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `c862c52af6e4455256fef1de4e03d5de660c84db`.
- Restacked reviewed SHA before review-record insertion: `b8656ab6460f8e4799911e88ea18c571fe5b4ff7` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

Physical multicast discovery and console/passkey adoption, installed receipt activation, guest fences and power-loss/restart drills. Combined console integration is covered later by T3 hermetic tests; physical acceptance remains pending.

Integration changes and their independent review: `reviews/p8/restack-p6-p8.md` (added by P8T3).

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP8T2.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP8T2 (hub and Canopy adoption) in ItsVej/VegetableOS. Load and apply repository guidance (CLAUDE.md, AGENTS.md; invariants 3 and 6; decisions 40 and 42) and the code-review, security-review and ui-ux-pro-max skills directly (no subagents). Inspect only git diff 0c30b22 c4dd784 (parent #VOBP8T1 at 0c30b22 is CLEAN), the plan entry #VOBP8T2 in plans/beta-phased-plan.md, docs/adoption.md, and the handoff /tmp/vob-p8t2-handoff.md (including 'Rebase and reconciliation' and 'Handed to T3' — node credential activation and first-boot hub endpoint configuration are deliberately deferred to #VOBP8T3, not findings). Focus: binding (one passkey over exactly the selected machines' digest, fingerprint+payload digest binding, each node verifies; Bearer/Access/fleet MCP can never approve); hub enforcement of join credential expiry, use cap, revocation and same-key re-join dedup atomically; protocol conformance with T1 (pairing-secret-bound keys, typed-code fallback with fingerprint check, heartbeats, latest-connection-only serving, re-sign and resend, ack semantics, base64 envelope and batch size limit, raw-bytes signatures, hostname label); payload minimality (node credential, owner SSH keys, owner COSE key, hostname; no CA private key); pairing secret never stored/logged; UI clarity and accessibility of the four machine states, batch review, vegetable name proposals with icons (display only; model-name collision handling for Pea/Pepper/Pumpkin), rotate-owner screen showing RP ID and origin; test adequacy including the hermetic adoption-spoofing itest. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-hub -p veg-node -p veg-common --all-features --locked --offline', 'pnpm --filter ./apps/ui test', 'cargo xtask itest adoption-spoofing --hermetic'. Report findings by severity with file:line. If none actionable remain apart from live runs, state 'CLEAN REVIEW apart from the live runs'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(cargo xtask itest adoption-spoofing --hermetic)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T2.round1.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# Independent review of #VOBP8T2 (`0c30b22..c4dd784`): not clean

I applied the code-review, security-review and ui-ux-pro-max checklists myself, without subagents. Everything ran on db-xps-02, in this worktree.

The core binding is sound:
- **One passkey over the exact set:** the operation's parameters map each selected fingerprint to its payload digest, with `node="batch"`. The hub checks the real assertion before registering any certificate (`adopt.rs:486-489`), and T1 checks it again on every node.
- **No other approver:** Bearer tokens and Access sessions cannot approve. The adoption routes sit behind both the Access check and the owner session (`main.rs:301-315`), and the fleet MCP has no adoption routes.
- **Join credentials:** expiry, use cap, revocation and same-key re-join dedup are enforced in one immediate SQLite transaction (`adopt.rs:122-184`).
- **T1 protocol:** the pairing secret is mixed into the encryption key, the typed-code fallback rejects a fingerprint mismatch, heartbeats run every 20 s, only the latest connection is served, and the hub re-signs on reconnect. The envelope is padded base64 and signatures cover the raw bytes. The 1,024-machine and 192,000-byte limits are checked before delivery, and hostnames become lowercase RFC 1123 labels.
- **Payload contents:** no CA private key goes out (`adopt.rs:398` picks only certificate and leaf fields). Pairing codes are never stored or logged, and they are zeroised on drop.
- **Rotate-owner:** the screen now binds and shows the new key's RP ID and origin.

Four Medium findings remain.

## Medium

**M1. Node TLS private keys are sent to the browser (and through the Cloudflare tunnel): `crates/veg-hub/src/adopt.rs:458`, plus `:398`**
- The `prepare` response returns every selected machine's full plaintext payload, including `node_credential.server_key` and `client_key`.
- The hub registers that same client certificate as a node identity (`adopt.rs:530-534`, `principal()` at `:207`). Anyone who sees that response can therefore act as that node on the node API.
- That response passes through Cloudflare's edge, browser memory and devtools, and any session-level compromise. This undercuts the payload-minimality goal.
- The browser check buys no security. The hub writes both the plaintext and the digest, so recomputing one from the other only proves the hub is self-consistent.
- The review copy also says "Encrypted host TLS credentials" (`apps/ui/src/routes/adopt/-adopt.tsx:298`), but the browser holds them unencrypted.
- **Fix:** send Canopy only a public view (node ID, certificates, SSH public keys, hostname) plus the hub-computed digest, and change the copy. The cleaner long-term fix is for the node to generate its own key so the payload carries only certificates. That would need T1/T3 coordination.

**M2. A machine can get stuck in Delivered with no way to retry: `adopt.rs:793`, `:374`, `:539`**
- `serve_waiting` marks a machine Delivered as soon as the envelope is written. `prepare` only accepts machines in Discovered or Awaiting approval.
- The stored delivery is never cleared or expired, and it carries the batch's 300-second operation.
- **Scenario:** the node is disconnected or slow when the owner approves, then reconnects after 300 seconds. The hub resends the expired envelope. The node rejects it (`fleet.rs:453`, verify checks expiry), reconnects, and gets the same envelope again, forever.
- The machine shows Delivered permanently, and no route lets the owner re-approve or clear it.
- **Fix:** keep the machine in Awaiting approval until a successful ack, or allow re-preparing Delivered machines whose operation has expired. Drop stored deliveries once their operation expires. Add a test for an expired resend.

**M3. "Revoke remaining uses" says it worked even when nothing was revoked, and the owner can't find the credential ID: `adopt.rs:588-600`, `-adopt.tsx:327-344`**
- The update's affected-row count is ignored, so a typo or unknown ID still returns `{"revoked":true}`. Canopy then shows "Remaining uses revoked."
- The ID is the installer's 64-hex verifier digest, and no route or screen ever shows it. In practice the owner can't use the control, and a mistake looks like success while the stick stays live. That is a security-relevant false confirmation.
- **Fix:** return 404 when no row is updated. List credentials (a short ID, expiry and uses left/cap) with a revoke button on each row. Add a route test for an unknown ID.

**M4. A spoofed console discovery can make a machine show Ready, with no recovery: `adopt.rs:892`, `:294`, `:566-577`**
- The console address comes from unauthenticated mDNS, and the first advert to arrive wins (`INSERT OR IGNORE`).
- **Scenario:** a LAN attacker re-advertises a real node's public key from its own IP. The owner's fingerprint comparison still matches.
- On approval, the hub sends the envelope to the attacker. The attacker can't decrypt it, because the key and MAC are bound to the pairing secret, but it can reply `OK\n`. The hub then marks the machine Ready and registers its certificate.
- The real machine is never adopted, and it can't be fixed: `discover` uses a plain `INSERT`, which fails on the existing fingerprint, and no route removes a machine.
- No secret leaks, but Ready is false under exactly the "spoofed discovery" threat the plan names.
- **Fix:**
  - Show "Delivered" until authenticated telemetry arrives from the issued certificate, or until T3 adds an ack the node must sign.
  - Let a typed-fallback `discover` replace an unadopted record's address.
  - Add a route to forget a Discovered or unadopted machine.
- The same limit on the unauthenticated fleet `ack` (`:794-798`) is a T1 wire limitation; note it for T3.

## Low

- **L1. Real errors are hidden (`-adopt.tsx:103-104`, `:345`).** Every failure, including digest/set mismatches, a cancelled passkey and a 409, becomes one generic message in a `role="status"` region. Show the specific refusal in a `role="alert"` region.
- **L2. The batch review is thin (`-adopt.tsx:293-301`).** It shows only the fingerprint and SSH keys. Add each machine's assigned name/hostname, model and disk serial to the reviewed set, before the passkey prompt.
- **L3. Duplicate names are allowed.** Neither the hub nor the UI rejects two machines with the same name or hostname (`adopt.rs:316-351`, `-adopt.tsx:175-182`). Suggestions skip used names, but typed names don't. Reject duplicates in `prepare`.
- **L4. The pairing code is hard to type (`-adopt.tsx:197-203`, `:236-241`).** It is a 64-hex masked field with no reveal toggle or character counter. Add a "show" toggle and a grouped-hex hint.
- **L5. A heartbeat write can be cut off mid-frame (`adopt.rs:806-809`).** The `select!` can drop a heartbeat write partway through when a delivery arrives. The reconnect and resend path heals it, but writing the heartbeat outside the cancellable branch would avoid the extra round trip.
- **L6. Test gaps:**
  - No test runs hub `deliver` against T1's real console service, for either the `OK\n` path or refusal.
  - No route-level test changes a payload or the machine set between `prepare` and `deliver`.
  - No test covers M2's expired resend.
  - The hermetic discovery test only checks a malformed fingerprint.

Not counted as findings: the heartbeat/ack wire semantics are T1's; node credential activation and first-boot hub endpoint configuration are handed to T3. The emoji icons appear only in name suggestions, the "machine Pea" copy and the Pea/Pepper/Pumpkin-last ordering meet the model-name collision requirement, and the garden vocabulary stays out of code and APIs (invariant 6). Delivered is a fifth state beyond decision 42's four, which is acceptable.

## Validation run
- `CARGO_INCREMENTAL=0 cargo test -p veg-hub -p veg-node -p veg-common --all-features --locked --offline`: **passed** (exit 0; 316 passed, 0 failed, 0 ignored). This includes all hub `adopt::tests`, among them the real TLS round trip with T1, reconnect/resend, and the 46-second heartbeat test.
- `pnpm --filter ./apps/ui test`: **passed** (11 files, 45 tests).
- `cargo xtask itest adoption-spoofing --hermetic`: **not run**. The permission prompt blocked the command. It selects tests the Rust run above already passed, but the command itself is unverified here.
- Live runs (physical mDNS, console, hardware passkey, guest-fence checks) remain pending on the ProBook.

**Not a clean review:** fix M1–M4 and re-review before merge.
````

### Round 2

[Raw Opus output](VOBP8T2.round2.opus.txt).

```bash
claude -p "Round 2 confirmation of PR #VOBP8T2 (hub and Canopy adoption) in ItsVej/VegetableOS. Apply code-review, security-review and ui-ux-pro-max directly (no subagents). Round 1 findings: /home/lode/.t3/vob-review-archive/VOBP8T2.round1.opus.txt (M1 private keys to browser; M2 stuck Delivered; M3 revoke false success and no credential listing; M4 spoofed console OK showing Ready; L1-L6). Amended commit fef4559: review git diff c4dd784 fef4559; notes under 'Round 1 remediation' in /tmp/vob-p8t2-handoff.md (including the explicit remaining gap: no hermetic hub-deliver test against T1's real console listener because T1's serve_listener and Pending secret are private — judge whether that is acceptable for this PR or whether a small test-only hook is needed). Node-generated TLS keys are a recorded follow-up, not a finding. Verify each fix and no regressions in round-1 properties (binding, approver restrictions, atomic credential enforcement, T1 conformance). You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-hub -p veg-node -p veg-common --all-features --locked --offline' and 'pnpm --filter ./apps/ui test'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T2.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# Round 2 review of #VOBP8T2 (`c4dd784..fef4559`): not clean

I applied the code-review, security-review and ui-ux-pro-max checklists myself, without subagents, in this worktree on db-xps-02. Round 2 leaves two Medium findings and two Low ones.

## Medium

**R2-M1. The new credential listing sends the stick's join key to the browser: `crates/veg-hub/src/adopt.rs:694`, with `crates/veg-hub/src/main.rs:170-172`**
- `main.rs` registers the installed credential as `credential(digest, digest, …)`, so the credential's `id` is the same value as its `verifier`.
- `join()` uses `unhex(verifier)` directly as the HMAC-SHA256 key for join proofs (`adopt.rs:138-141`). T1 builds its proof the same way (`veg-node/src/adopt/fleet.rs:78-82`).
- `GET /owner/adoption/credentials` returns the full `id` (and a 12-character prefix as `short_id`). That puts the join key in the browser, devtools and Cloudflare's edge, the same exposure path as round 1's M1. The handoff's claim "No verifier or secret" is therefore wrong.
- **Impact:** anyone holding that value can make valid join proofs to the bootstrap listener. They can use up the stick's remaining uses and add fake listings with any model and disk serial they choose. The passkey still blocks adoption, so nothing widens the envelope, but stick-use integrity and listing trust both fail.
- The tests miss this because they register the credential as `"stick"`, a value different from the verifier.
- **Fix:** make `id` a separate value, such as `digest("VegetableOS/join-credential-id/v1\0" ‖ verifier)` or a random row ID. Never return the verifier. Add a test that uses main's real registration shape and asserts the listing never contains the verifier.

**R2-M2. The M2 fix also resets machines that were actually delivered: `adopt.rs:244-249`, `:614-619`**
- `deliver()` now writes a `deliveries` row for every machine, console machines included.
- No path deletes that row after the console replies `OK\n` or the fleet ack arrives (`:652-655`, `:929`).
- About 300 seconds after approval, `expire_deliveries()` turns every Delivered machine back into "Awaiting approval", and the owner is invited to approve again.
- In beta, T3 does not supply the `seen` telemetry yet, so this happens to every adoption. A machine that committed its receipt then appears unadopted, and re-approving it only sends an envelope the node has already used.
- The real-T1 test codifies this behaviour: it sets the state to `Delivered` and then asserts "Awaiting approval" (`tests.rs:280-282`).
- **Fix:** only reset rows in `Delivering`. On console OK or ack, delete the delivery row (or mark it done). Change the test so `Delivering` expires and `Delivered` survives.

## Low

- **R2-L1. The UI offers to re-approve machines the hub will refuse (`apps/ui/src/routes/adopt/-adopt.tsx:204`).** Delivering and Delivered machines get the select box, name field and pairing-code field. `prepare` only accepts Discovered or Awaiting approval (`adopt.rs:439`), so the owner gets a 400 shown as "invalid or expired approval". Drop those two states from the list, or show "waiting for activation" instead.
- **R2-L2. One failed console delivery stops the rest of the batch (`adopt.rs:628-651`).** The first failure returns early. Every later console machine is already marked Delivering but never gets an attempt, and it can't be re-prepared until expiry (or until it is forgotten). Try every machine and report results per machine. Otherwise, at least say in the UI which machines were not attempted.

## Round 1 fixes verified
- **M1:** `prepare` returns an explicit public allowlist (`:523-529`), and no private keys appear in it. The browser no longer recomputes the digest, and the copy is corrected.
- **M2:** expired saved envelopes are cleared, the channel is reset, and re-approval works against real T1. This holds, apart from R2-M2.
- **M3:** an unknown ID returns 404 (`:679`), credentials are listed with a revoke button and a confirmation per row. This holds, apart from R2-M1.
- **M4:**
  - Console OK and fleet ack now give only Delivered.
  - Ready requires a registered client certificate plus `seen` (`:198`, `:221`).
  - Typed discovery replaces an unactivated record and clears `client`.
  - Forget refuses Ready and Offline.
  - The first-wins mDNS insert (`:1024`) can now be fixed by the owner.
- **L1–L5:** each fix is in place:
  - Specific `role="alert"` errors.
  - Name, hostname, model, serial and fingerprint shown per machine before the passkey.
  - Duplicate names rejected (409) at the hub, with matching checks in the UI.
  - A show/hide pairing-code field with a character counter.
  - The heartbeat written outside the cancellable branch.
- **No regressions** in the round-1 properties:
  - The passkey is checked before any certificate is registered, and the payload digests are now re-checked against the operation (`:561-568`).
  - Bearer tokens and Access sessions still cannot approve, and the fleet MCP still has no adoption routes.
  - Expiry, use cap and dedup stay in one immediate SQLite transaction.
  - `git diff 0c30b22 -- crates/veg-node` is empty, so T1 is unchanged.

## The remaining test gap (hub delivery against T1's real console listener)
I think it is acceptable for this PR, and no test-only hook is needed now.
- The hub's console envelope is decrypted with T1's real `encryption_key` (`tests.rs:521-568`), and the shared vector checks T1's MAC.
- T1's real `Pending::accept` refuses a wrong code in a test against the hub (`tests.rs:886-913`).
- A spoofed OK leaves the machine Delivered (`:867-883`), and T1's own listener tests cover the node's side of the framing.
- What's left is the happy path with the correct secret, which needs access to T1's private secret. Add that hook, behind a `test-support` feature, in T3, which changes node activation anyway. Note it in the T3 brief.

## Validation (local, db-xps-02)
- `CARGO_INCREMENTAL=0 cargo test -p veg-hub -p veg-node -p veg-common --all-features --locked --offline`: **passed**, exit 0, 323 passed, 0 failed, 0 ignored.
- `pnpm --filter ./apps/ui test`: **passed**, 11 files, 47 tests.
- Not run by me: `mise run check` and `cargo xtask itest adoption-spoofing --hermetic`. The live ProBook runs are still pending.

**Not a clean review.** Fix R2-M1 and R2-M2, then confirm again before merge.
````

### Round 3

[Raw Opus output](VOBP8T2.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP8T2 (hub and Canopy adoption) in ItsVej/VegetableOS. Apply code-review, security-review and ui-ux-pro-max directly (no subagents). Round 2 (/home/lode/.t3/vob-review-archive/VOBP8T2.round2.opus.txt) left R2-M1 (credential id equal to the join verifier exposed to the browser), R2-M2 (expire_deliveries reset Delivered machines), R2-L1 (non-selectable states offered), R2-L2 (one console failure stopped the batch). Amended commit 6601445: review git diff fef4559 6601445; notes under 'Round 2 remediation' in /tmp/vob-p8t2-handoff.md. Verify each fix and that no regressions occurred in prior properties. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-hub -p veg-node -p veg-common --all-features --locked --offline' and 'pnpm --filter ./apps/ui test'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T2.round3.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
The Rust test run is still going in the background. I'll finish the verdict once it's done.

# Round 3 confirmation of #VOBP8T2 (`fef4559..6601445`): not clean, one Low finding left

I applied the code-review, security-review and ui-ux-pro-max checklists myself, without subagents, on db-xps-02. All four round-2 findings are fixed and nothing from earlier rounds has regressed. The R2-L2 fix brings in one new Low finding, plus a note that is not a finding.

## Low

**R3-L1. A console delivery whose result is unknown is treated as a failure, so a machine that did adopt can get stuck: `crates/veg-hub/src/adopt.rs:701-715`**
- T1 saves the receipt and closes its listener before it sends `OK\n`, and it ignores whether that write worked (`crates/veg-node/src/adopt/service.rs:127-136`).
- So the hub can fail at `read_exact` or hit the 5-second timeout after the node has already committed.
- In that case the hub moves the machine to Awaiting approval and sets `client=NULL`. After that:
  - The node's later telemetry from its issued certificate can never match `principal()` or `seen()`, so the machine never becomes Ready.
  - Approving again can't work, because the node's listener is closed. Canopy still invites the owner to try again.
- Round 2 kept `client` set in this case, so this regression comes from the R2-L2 fix. It only happens if the reply is lost after the commit, which is rare.
- **Fix:** keep the immediate reset only for results that are certain: connect failure, a write failure before the full frame went out, or a non-OK reply. For a read error or timeout after the write, leave the machine Delivering with `client` still set, and return something like `{"status":"unknown"}`. Expiry already handles Delivering machines correctly, and it does not clear `client`.

## Note (not a finding)
- Console attempts run one after another, each with up to 5 seconds. Because a batch is now tried in full, many unreachable machines can make the request outlast the edge timeout, and the browser would never see the results. Console batches are small in practice. Consider running the attempts concurrently with a limit.
- Small copy issue: a Delivered row shows "Waiting for the machine to check in" twice, once from the state (`-adopt.tsx:207`) and once from the result (`:213`). The result text also stays after the machine becomes Ready.

## Round 2 fixes verified
- **R2-M1 (fixed):**
  - `credential_id` is a SHA-256 hash with its own label (`adopt.rs:30-38`), and `main.rs:171` uses it.
  - `credential()` refuses an `id` equal to the verifier (`:142`).
  - The startup migration rewrites `joins` and `credentials` in one transaction and keeps used and revoked counts (`:107-131`). A test covers this, including importing the same credential again.
  - The listing returns only the `id` and its prefix, never the verifier. The hash is one-way, so it can't be turned back into a join key.
  - Every owner route checked in tests is scanned for the verifier, both raw and hex-encoded.
- **R2-M2 (fixed):**
  - `expire_deliveries` resets only machines in Delivering (`:286-292`).
  - `state()` deletes the stored delivery when a machine moves to Delivered or Awaiting approval (`:328-332`). That covers both console OK and fleet ack (`:991`).
  - The real-T1 test now has Delivering expire and Delivered survive, even with an old expired delivery row still stored.
- **R2-L1 (fixed):** Delivering and Delivered show the waiting text and no controls (`-adopt.tsx:207,217`). The check that enables approval also rejects machines whose state changed during polling (`:178`). A UI test covers both states.
- **R2-L2 (fixed, apart from R3-L1):** every machine in the console batch is tried and gets its own result. A failed machine can be prepared again straight away, which a test checks. Invalid approvals and batches are still rejected before anything is registered or sent.

## Earlier properties: no regressions
- The passkey and the payload digests are still checked before any certificate is registered or any delivery is made (`:605-616`, `:655`).
- Bearer tokens and Access sessions still cannot approve. The fleet MCP still has no adoption routes.
- The expiry, use-cap and dedup checks are still in one immediate transaction (`:160-220`).
- The fleet path still sends the stored envelope again on reconnect, and only an ack makes a machine Delivered.
- `git diff 0c30b22 -- crates/veg-node` is empty, so T1 is unchanged.
- The missing hub-to-real-T1 console happy-path test stays as recorded, and is handed to T3.

## Validation (local, db-xps-02, this worktree)
- `CARGO_INCREMENTAL=0 cargo test -p veg-hub -p veg-node -p veg-common --all-features --locked --offline`: **passed**, exit 0, 325 passed, 0 failed, 0 ignored.
- `pnpm --filter ./apps/ui test`: **passed**, 11 files, 48 tests.
- Not run by me: `mise run check`, the hermetic itest, and the live ProBook runs.

**Not a clean review:** R3-L1 is a Low finding. Fix it, or accept it on record and hand it to T3. The only other open item is the live runs.
````

### Round 4

[Raw Opus output](VOBP8T2.round4.opus.txt).

```bash
claude -p "Round 4 confirmation of PR #VOBP8T2 in ItsVej/VegetableOS. Apply code-review, security-review and ui-ux-pro-max directly. Round 3 (/home/lode/.t3/vob-review-archive/VOBP8T2.round3.opus.txt) left R3-L1: a console delivery whose result is unknown after the frame was sent was treated as failure (client cleared). Review git diff 6601445 HEAD (crates/veg-hub/src/adopt.rs deliver loop, adopt/tests.rs, apps/ui/src/routes/adopt/-adopt.tsx). Check that only certain failures reset, unknown keeps Delivering + client + delivery row, the UI copy is accurate, and the test is meaningful. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-hub --all-features --locked --offline' and 'pnpm --filter ./apps/ui test'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T2.round4.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not a clean review.** The R3-L1 fix in the hub is correct and its test is meaningful. Two Low findings remain, both in the UI.

**R3-L1 hub fix: verified**
- **Only certain failures reset** (`crates/veg-hub/src/adopt.rs:707-717`). The machine goes back to Awaiting approval with `client=NULL` only in three cases:
  - the connection failed;
  - the hub timed out before the full frame was sent (`sent` is false);
  - the machine sent a reply other than `OK`. T1 replies `REJECTED\n` when it refuses (`crates/veg-node/src/adopt/service.rs:142`), and the hub reads its first three bytes as CONFLICT. T1's listener stays open in that case, so the reset is right.
- **The guard covers both cases.** `Ok(Err(_)) | Err(_) if sent` applies to the read error and the timeout alike. The CONFLICT arm comes first, so a real rejection after the frame was sent still resets.
- **Unknown keeps the machine where R3 asked.** The `continue` skips the reset, so the machine stays Delivering, and `client` and the delivery row are both kept.
  - Expiry (`:281-292`) later moves it to Awaiting approval without clearing `client`. `list()` (`:235`) marks it Ready on any telemetry from the issued certificate, so a machine that did adopt still recovers.
  - Prepare only accepts Discovered or Awaiting approval (`:487`), so approving again is blocked until expiry. That matches "wait for it to check in".
- **Being cautious is the safe side.** `flush()` on a `TcpStream` does nothing, so `sent` means "handed to the kernel", not "received". The only effect is that a few uncertain cases are reported as unknown, never the reverse.
- **No security change.** The client that is kept is the exact certificate issued for this machine, and its key is sealed to that machine's key. The passkey and digest checks still run before any registration, and the delivery row only ever holds the envelope the owner approved.
- **The test is meaningful** (`crates/veg-hub/src/adopt/tests.rs:1010-1083`). The third server reads the frame and closes without replying. Before the fix that machine would have ended in Awaiting approval with `client=NULL` and no delivery row. Now the test checks three things: the status is `unknown`, the state is Delivering, `client` is still set, and that machine's delivery row is the only one left. The rejected machine (row 0) still resets and can be prepared again.
- **The duplicate "Waiting for the machine to check in" line from R3 is fixed** (`apps/ui/src/routes/adopt/-adopt.tsx:207`), and result text now stays hidden once the machine is Ready.

**Findings**

1. **Low, `apps/ui/src/routes/adopt/-adopt.tsx:210-217`: the unknown message can go stale.**
   - `results` only changes when you deliver (`:396`). After the approval expires, the hub moves the machine to Awaiting approval, but the page keeps showing "Sent, but the machine's reply was lost. It may already be adopted; wait for it to check in." The Approve form (`:221`) appears right next to it, so the page tells the owner to wait and to approve again at the same time.
   - The copy also never says what to do if the machine doesn't check in.
   - **Fix:** show the unknown message only while the state is Delivering. Optionally add "If it doesn't, you can approve it again once this approval expires."
   - "Reply was lost" also covers a timeout where no reply ever came, which is acceptable.
2. **Low, `apps/ui/src/routes/adopt/-adopt.test.tsx`: no UI test for the new `unknown` result.** No test renders the unknown copy or checks that it hides the "Waiting for the machine to check in" line. Add one case next to the "delivered" assertion at `:227`.

**Validation (run locally in this worktree)**
- `CARGO_INCREMENTAL=0 cargo test -p veg-hub --all-features --locked --offline`: passed, 67 passed, 0 failed.
- `pnpm --filter ./apps/ui test`: passed, 11 files, 48 tests.
- Not run: `mise run check`, the hermetic itest, and the live ProBook runs.
````

### Round 5

[Raw Opus output](VOBP8T2.round5.opus.txt).

```bash
claude -p "Round 5 confirmation of PR #VOBP8T2 in ItsVej/VegetableOS. Apply code-review and ui-ux-pro-max directly. Round 4 (/home/lode/.t3/vob-review-archive/VOBP8T2.round4.opus.txt) left two UI Lows: stale unknown message after expiry, and no UI test for the unknown result. Review git diff d732768 c862c52 (apps/ui/src/routes/adopt/-adopt.tsx and -adopt.test.tsx). You may run 'pnpm --filter ./apps/ui test'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings with file:line." --model opus --allowedTools "Bash(pnpm --filter ./apps/ui test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T2.round5.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> CLEAN REVIEW apart from the live runs.

Findings, reviewer-verified fixes and checks (verbatim):

````text
CLEAN REVIEW apart from the live runs.

Both Lows from round 4 are fixed.

- **Stale "unknown" message: fixed.** The message now shows only while the machine is Delivering (`apps/ui/src/routes/adopt/-adopt.tsx:212`).
  - When the approval expires, the hub moves the machine to Awaiting approval. The message then disappears and the Approve form shows on its own, so the page no longer says "wait" and "approve again" at once.
  - The plain "Waiting for the machine to check in" line (`:207`) stays hidden because a result exists, so nothing replaces the message after expiry. The legend still shows the state, which is enough.
  - Failed results still show next to the Approve form, which is what we want.
  - The new text (`:219`) now tells the owner what to do if the machine never checks in. "No reply came back" covers a timeout as well as a lost reply. The message keeps `role="status"`, so screen readers announce it without interrupting.
- **No UI test for "unknown": fixed.** The test now has a third machine with an `unknown` result (`apps/ui/src/routes/adopt/-adopt.test.tsx:159-235`).
  - The mock hub sets that machine to Delivering on `/deliver`, as the real hub does, and the machine list now returns copies so the refetch picks up the change.
  - The test checks that the new text shows (`:233`). The text only appears when the machine is Delivering, so this also proves the refetch happened.
  - It also checks that the plain "Waiting for the machine to check in" line is absent (`:235`). That is an exact text match, so it doesn't accidentally match "Approval delivered. Waiting…".

One optional gap, not blocking: no test covers the message disappearing after expiry. If someone removed the `machine.state === "Delivering"` condition, the current test would still pass. A short extra step could catch that: switch the third machine to Awaiting approval, refetch, and check that the message is gone.

**Validation:** I ran `pnpm --filter ./apps/ui test` in this worktree and it passed: 11 files, 48 tests. I did not run `mise run check`, the hermetic itest, or the live ProBook runs.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# #VOBP8T2 implementation handoff

Commit: 9f6c0f17e78b2636f118f3e1e0a5d31554c099ec
Subject: #VOBP8T2: Add hub and Canopy adoption flow
Branch: vob/p8/t2-adopt-hub
Requested base: 8f1dc7206aad13fd513abb7b503f729b32edcb62
Worktree: /home/lode/.t3/worktrees/vegetableos/t3-299fc41f
Host: db-xps-02, Linux. All execution stayed local in this worktree.
No SSH, pushes, external credentials, subagents, extra worktrees or target copies.

## Changes

- crates/veg-hub/src/adopt.rs: private SQLite join credential registry and machine
  listing, atomic expiry/use-cap/revocation checks coupled to waiting insertion,
  owner-only discovery/manual-entry/preparation/delivery/revocation routes,
  LAN-interface-scoped mDNS candidate discovery, exact selected-machine batches,
  credential issuance from the existing fleet CA, stable per-machine provisioning
  across retries, bounded pending ceremonies and bootstrap connections.
- Separate TLS 1.3 bootstrap listener, signing the live exporter transcript with
  the installed hub identity before accepting a join proof; signed encrypted
  envelope on the same channel. Main loads the installer verifier and identity;
  owner API still has mandatory Access identity and owner sign-in session. Fleet
  MCP exposes none of the adoption mutation routes.
- Hub checks the actual batch passkey before registering an issued certificate;
  this defense-in-depth does not replace the node's independent verification.
  Bearer/Access-only attempts fail. No approval is inferred from a join proof.
- Shared hub encryption adapter under veg-common/src/authz/adoption.rs uses the
  exact 8f1dc72 typed Owner/Provisioning/Envelope layout, X25519/HKDF/ChaCha20,
  HMAC and canonical Operation. Owner COSE/RP/origin travel in Envelope.owner,
  not an incompatible third plaintext field. Node TLS credential has no CA
  private key. Provisioning and certificate enrollment remain on hosts.
- Shared public fixture crates/veg-common/fixtures/adoption-v1.json and a real
  cross-crate TLS test: unchanged T1 exchange decrypts/verifies the hub payload,
  checks the media owner pin and real Ed25519 WebAuthn assertion, and commits
  the exact receipt. Another vector test compares T1's MAC encoding directly.
- apps/ui/src/routes/adopt: four machine states, fingerprint comparison, secret
  entry, manual discovery fallback, exact-set and plaintext-digest validation
  before passkey use, batch review, unused vegetable names with icons (model
  names last), custom names and stick-credential revocation. Names are display
  labels; internal node IDs are node- plus 58 fingerprint hex characters.
- Joined-machine listing stores authenticated telemetry model and disk_serial;
  Unknown explicitly represents missing fields. Ready requires issued-certificate
  telemetry; Offline follows 120 seconds without it. Delivery alone is not Ready.
- Rotation operations bind the new RP ID and origin alongside the credential
  hash. The existing approval screen displays both explicitly and refuses a
  legacy rotation lacking either. Rust/UI tests cover those fields.
- cargo xtask itest adoption-spoofing --hermetic executes spoofed discovery/
  channel, interception, racing adoption, expiry, use-cap and revocation tests.
  The command without --hermetic refuses a false live-pass claim and points to
  docs/testing/adoption-spoofing.md.

## Validation

CARGO_INCREMENTAL=0 exported for Rust/mise commands. Final results follow below.
The initial gate passed (exit 0, 123.82 seconds) before subsequent review fixes.
Early targeted failures caught missing Tokio io-util, SQLite integer conversions,
UI handling of malformed machine listings, and lint findings; all were fixed.

- mise run install: PASS, exit 0; /tmp/vob-p8t2-install.log.
- Final mise run check: PASS, exit 0, 74.43 seconds;
  /tmp/vob-p8t2-checked.log. Rust workspace fmt/clippy/test/build, UI and JS
  typecheck/test/build, cargo-deny, JS licences, Markdown links and script tests
  all passed. UI: 11 test files, 44 tests passed. Existing Rust ignored tests
  remain ignored; no new ignored test was introduced.
- Separate mise run deny: PASS, exit 0; /tmp/vob-p8t2-deny.log;
  advisories, bans, licences and sources OK.
- cargo xtask itest adoption-spoofing --hermetic: PASS, exit 0;
  /tmp/vob-p8t2-itest-final.log. Hub: 3 spoofing tests passed; unchanged T1
  node library: 6 adoption tests passed; concurrent adopter test: 1 passed.
- Final full gate also ran all six new hub tests, including exact T1 MAC
  vector, authenticated model/serial/Ready/Offline, and Access-without-approval.
- git diff --cached --check: PASS before commit.
- Normal commit pre-commit gate: PASS (fmt/lint), 16.21 seconds;
  /tmp/vob-p8t2-commit.log. Existing Biome warnings/infos remain nonfatal.
- Worktree after commit: clean. No changes under crates/veg-node relative to
  the requested base (verified with git diff --stat 8f1dc72 -- crates/veg-node).

## Integration questions and limitations

This commit deliberately follows the exact requested base, 8f1dc72. During this
work the separate T1 worktree was amended to c6446856ed3a89b9f0de3c8e4062978651c28113.
The updated /tmp/vob-p8t1-handoff.md reports wire changes (secret-bound console
keys, discovery identity fetching, model/serial and hostname, heartbeat/reconnect,
and raw-byte signatures). This T2 commit is NOT claimed interoperable with that
new protocol. The parent must reconcile and rebase onto the reviewed T1, then
rerun the real TLS vector and gate. No T1 files were edited here.

Unresolved 8f1dc72 node-side integration defects/limitations, file:line:

- crates/veg-node/src/adopt/fleet.rs:319 sends only version/fleet_id/node_key,
  so T2 cannot obtain model/disk serial from that bootstrap contract. The hub
  accepts them from authenticated post-activation telemetry, but T1 must actually
  report them for a complete hardware listing. No discovery claim is promoted.
- crates/veg-node/src/adopt/mod.rs:59 prints fingerprint/code but no public key;
  crates/veg-node/src/adopt/service.rs:87 accepts only envelope frames. Complete
  manual discovery when multicast fails needs a public identity retrieval path
  or public key on the console. Current manual entry requires a known public key.
- crates/veg-node/src/adopt/fleet.rs:335 blocks on one delivery; its run path at
  line 426 sets a 300-second socket read timeout, so extended owner waiting and
  reconnect/dedup need the amended T1 protocol. Hub waiting lasts at most 900s.
- crates/veg-node/src/adopt/fleet.rs:339 commits locally but sends no result.
  Hub therefore reports delivered/waiting and requires authenticated telemetry
  before Ready. A commit acknowledgement/activation lifecycle is still needed.
- crates/veg-node/src/adopt/mod.rs:31 accepts only the two-field provisioning
  format, with a non-null credential object; it intentionally does not validate
  or activate TLS credentials. Idempotent host supervisor activation must check
  certificate/key matching, fleet issuer, validity, and issued node identity.
- crates/veg-node/src/fleet.rs:69 advertises port 443. The optional hub adoption
  configuration must bind that physical-LAN port; image/service sandbox/firewall
  integration and bootstrap bind permissions need a live check. No image units
  or network fences were changed.

Enabling the endpoint currently requires local root mode-0600 adoption.json
as documented in docs/adoption.md; absent configuration leaves it disabled.
A full first-boot automatic configuration path and host receipt activation are
not delivered by T1 and remain integration work. The owner record in that local
configuration must be the registered public owner, and updated after rotation.
Public endpoint documentation is in docs/adoption.md; generated owner OpenAPI
currently covers the pre-existing API routes, not the additional adoption router.

## Live-only

No claim of physical LAN mDNS, installed-host routing, console display,
hardware passkey ceremonies, guest packets against adoption ports, actual host
activation/hostname application, network race injection, or power-loss testing.
The live adoption-spoofing run is pending on the ProBook. Hermetic success does
not substitute for it. No live jobs or remote cleanup remain.
No PR, push, or independent Opus review was requested/performed by this child.

## Rebase and reconciliation

Work performed only in /home/lode/.t3/worktrees/vegetableos/t3-299fc41f on
vob/p8/t2-adopt-hub, host db-xps-02 (Linux). Rebased with
`git rebase --onto db3680f 8f1dc72`; retained both T1's amended protocol and the
reconciled T2 endpoint documentation when resolving docs/adoption.md.
This section supersedes the earlier 8f1dc72 interoperability limitations.
No SSH, pushes, credentials, delegates or extra worktrees. CARGO_INCREMENTAL=0
was exported for all Rust/mise validation. No T1 node code was changed.

- Console encryption concatenates decoded pairing secret with X25519 shared
  secret in HKDF IKM. Typed fallback fetches framed get_key at the LAN address,
  rejects fingerprint mismatch, and retains the owner's pairing code only in
  transient form state/delivery. Manual public-key entry has been removed.
- Fleet hardware facts come from the post-authentication join-proof frame.
  Telemetry now supplies liveness only, without replacing model/disk serial.
- Durable SQLite joins deduplicate (credential, node fingerprint); a same-key
  reconnect at the use cap consumes no use, while expiry/revocation still apply.
  New keys consume another use atomically. Replacing a per-key watch sender
  cancels the superseded exchange, including delivery/ack IO.
- Heartbeats run every 20 seconds while waiting. Exact envelope JSON bytes are
  persisted before delivery, encoded as padded base64, and signed with the new
  TLS exporter's exact length-prefixed transcript on every reconnect. A write
  marks Delivered; only the node's ack marks Ready. Stale telemetry marks Offline.
- Both batch count (1024) and encoded envelope budget (192000 bytes, 262144-byte
  frame) are checked before delivery. Preparation reserves 8192 bytes for the
  assertion and returns envelope_sizes, checked by Canopy before passkey use.
  The complete batch is sealed/size-checked before certificate registration or
  delivery. Console's absolute envelope cap remains 262144 bytes.
- Hostname is optional in shared Provisioning. Selected vegetable/custom labels
  become lowercase RFC 1123 labels; the display name stays separate. Prepared
  hostname is independently compared with the selected name before signing.
- Regenerated adoption-v1.json (wire version remains 1) with db3680f protocol
  metadata, limits, hostname and an actual synthetic console encrypted envelope,
  exact plaintext, MAC and real Ed25519 WebAuthn assertion. The fixture test uses
  T1's encryption/MAC/membership helpers and the shared passkey verifier.
- Updated docs/adoption.md, docs/testing/adoption-spoofing.md and the hermetic
  xtask selection to run all hub adoption tests. Actual T1 TLS exchanges cover
  hub delivery -> node durable receipt -> ack, lost delivery -> reconnect ->
  exporter re-sign/resend -> ack, and waiting 46 seconds with heartbeats against
  T1's real 45-second timeout. Additional tests cover fingerprint mismatch,
  same-key/new-key uses, expiry/revocation, hostname, and UI/hub batch limits.

### Handed to T3

- Node credential activation: idempotent supervisor must validate key/certificate
  matching, issuer, validity and exact issued node identity, install the committed
  receipt, retry hostname application, and start authenticated telemetry.
- First-boot hub endpoint configuration: provision the local owner/endpoint
  configuration and service startup/bind/firewall integration. Adoption remains
  disabled without the documented local configuration.

No new T1 defect was observed in this reconciliation. Physical LAN multicast,
console/hardware passkeys, live network injection, power loss, installed-host
activation and guest network-fence checks remain live-only and unclaimed.
No remote jobs or cleanup remain. No PR/publication or independent review was
performed by this implementation child.

### Reconciliation validation

Initial targeted tests passed (11 hub tests, including the 46-second heartbeat
and actual-node reconnect). The first full gate caught four Rust lint findings;
these were corrected before the final gate. Fixture regeneration also passed.
Final exact gate and amended-commit results follow below.

The first reconciled full gate passed (exit 0, 114.12 seconds), including 45 UI
tests. A subsequent hermetic run revealed its veg-common race-test invocation
selected zero tests without the authz feature. The xtask now explicitly enables
that feature for veg-common; the final rerun must execute concurrent_adopters.
The discovery-authority negative test was also made immediately malformed so
the hermetic suite never attempts a connection to a physical LAN machine.

### Final reconciliation result

Commit: 6e9f6be97acd305e7df6d66f3f4e12fd54c0336d
Parent: db3680f5853b2820b2542f6a606e136e3f7ace37
Subject unchanged: #VOBP8T2: Add hub and Canopy adoption flow
Author: Lode Kennes <lode@lodekennes.com>

All execution local on db-xps-02 in the assigned worktree:
- Final `mise run check`: PASS, exit 0, 149.90 seconds;
  /tmp/vob-p8t2-reconcile-checked.log. Rust workspace fmt/clippy/tests/build,
  JS typecheck/tests/build, cargo-deny, JS licences, Markdown links and script
  checks passed. UI: 11 test files, 45 tests passed. Existing ignored tests
  remain ignored; no adoption tests were ignored.
- Separate `mise run deny`: PASS, exit 0;
  /tmp/vob-p8t2-reconcile-deny.log. Advisories, bans, licences and sources OK.
- `cargo xtask itest adoption-spoofing --hermetic`: PASS, exit 0;
  /tmp/vob-p8t2-reconcile-itest.log. Hub: 12 tests passed. Node library: 13
  adoption tests passed; node binary adoption CLI test: 1 passed. Shared authz:
  concurrent_adopters_have_exactly_one_durable_winner actually ran and passed.
- Fixture regeneration: PASS; /tmp/vob-p8t2-fixture.log.
- Final `git diff --cached --check`: PASS. Normal amendment pre-commit hook
  (fmt/lint): PASS, /tmp/vob-p8t2-reconcile-commit.log. Existing nonfatal Biome
  warnings/infos and cargo-deny duplicate-dependency notices remain unchanged.
- Single task commit on db3680f; author and exact subject verified. Worktree
  clean. No changes under crates/veg-node relative to db3680f.

## Round 1 remediation

Work remained local on db-xps-02 (Linux), exclusively in
/home/lode/.t3/worktrees/vegetableos/t3-299fc41f on vob/p8/t2-adopt-hub,
starting at c4dd784 on 0c30b22. No SSH, pushes, credentials, delegates or extra
worktrees. No T1 node code or shared wire protocol changed. All Rust/mise
validation used exported CARGO_INCREMENTAL=0.

- M1: prepare now returns an explicit public allowlist, never serialized
  provisioning plaintext. Private leaf keys remain hub-side. Canopy checks the
  selected fingerprint set and public identity, reviews name/hostname, model,
  disk serial, fingerprint and owner SSH public keys, and signs the hub operation.
  Removed browser digest recomputation. Owner-route response helper scans for
  private-key/PKCS8 markers and private-key field names on every tested response.
  docs/adoption.md records node-generated TLS keys/certificates-only payloads as
  a follow-up, not delivered work.
- M2: durable envelopes expire before reconnect resend and preparation, and
  during waiting/revalidation. Expiry clears saved envelopes and channel values,
  restores Awaiting approval, and permits owner re-approval. The new real-T1 TLS
  regression covers an expired saved delivery, re-approval, reconnect, delivery,
  durable receipt and ack. Fleet writes remain Delivering until ack.
- M3: unknown revoke ID returns 404. The owner can list credentials with short
  ID, expiry, remaining/cap and revoked state, then confirm revocation per row.
  Tests verify remaining uses, 404 and truthful UI failure alerts.
- M4: console OK and fleet ack yield Delivered, never Ready. Only authenticated
  issued-certificate telemetry (seen) yields Ready; 120-second staleness yields
  Offline. Typed discovery replaces an unactivated matching-fingerprint record,
  invalidating old preparations/delivery; forget removes unactivated records,
  pending batches, stored delivery and channel. Ready/Offline refuse forget.
- L1-L5: specific error alerts; per-machine batch details before passkey; hub/UI
  normalized name uniqueness within selection and against existing machines;
  reusable show/hide pairing field, grouped-hex hint and non-space character
  count; heartbeat writes complete outside the cancellable select branch.
- L6: route-level payload/set tampering, expiry/reapproval, hermetic unsafe
  addresses and fetched key mismatch, discovery address replacement, spoofed
  console OK, and real T1 Pending verifier refusal regressions added. xtask's
  full adopt::tests filter includes every new hub regression, unchanged T1
  service tests, and the shared concurrent-adopter test with authz enabled.

### API changes T3 must follow

- POST /owner/adoption/prepare removes `payloads`; adds `machines`, a map keyed
  by fingerprint containing ONLY fingerprint, name, hostname, model, disk_serial,
  node_id, ca/server/client certificate octets, and owner_ssh_keys. operation,
  digest and envelope_sizes remain. operation.parameters maps fingerprints to
  full hub-private plaintext payload digests. No browser plaintext rehashing.
- GET /owner/adoption/credentials returns [{id,short_id,expires,cap,remaining,
  revoked}]. No verifier or secret. POST /owner/adoption/revoke retains
  {credential_id} input; unknown ID is now 404.
- POST /owner/adoption/forget takes {fingerprint}; unknown is 404, activated
  Ready/Offline is 409. POST discover allows replacing an unactivated address
  after public-key fingerprint validation.
- Delivery write state is Delivering; console OK/fleet ack state is Delivered.
  Ready comes only from `Hub::seen` called by authenticated issued-certificate
  telemetry; it ignores records without a registered client certificate.
  T3 must retain that certificate binding. T1's fleet ack remains unauthenticated
  (wire limitation), and cannot prove activation. No ack wire change here.
- Expired durable delivery is removed and unactivated state returns to Awaiting
  approval. Existing stable credential payloads are reused on owner re-approval.

### Remaining validation boundary

The specifically requested combined hub `deliver` -> T1 real console listener
OK/refusal test is NOT complete. T1's `serve_listener` and Pending pairing secret
are private, so a direct hermetic hub test cannot access that harness without
changing T1 code, which this task forbids. Coverage instead consists of hub
transport with spoofed OK (must stay Delivered), hub transport refusal backed by
T1's real Pending verifier, existing unchanged T1 service listener acceptance/
refusal tests, the shared console crypto fixture, and actual hub/T1 fleet TLS
round trips. This is recorded in docs/testing/adoption-spoofing.md and is not
claimed equivalent to the requested combined console integration test.
Physical multicast/console/passkey, installed activation, guest fences and power
loss remain live-only and unclaimed. No remote jobs or cleanup remain.

### Round 1 final validation and amendment

Amended commit: fef455986fb6f4751214e74b4cbe3dd6713a215c
Parent: 0c30b22953f87ad14fbd03918b793eb90bfc7f04
Subject: #VOBP8T2: Add hub and Canopy adoption flow
Author: Lode Kennes <lode@lodekennes.com>

- Final mise run check: PASS, exit 0, 103.38 seconds;
  /tmp/vob-p8t2-r1-final-check.log. Full workspace fmt/lint/typecheck/tests/build,
  deny, licences, Markdown links and script tests passed. UI: 11 files, 47 tests.
- Separate mise run deny: PASS, exit 0; /tmp/vob-p8t2-r1-deny.log.
- cargo xtask itest adoption-spoofing --hermetic: PASS, exit 0;
  /tmp/vob-p8t2-r1-itest.log. Hub: 19 tests; node library adoption: 13;
  node binary adoption fence: 1; shared concurrent-adopters: 1.
- git diff --cached --check: PASS. Amendment's normal pre-commit fmt/lint gate:
  PASS, /tmp/vob-p8t2-r1-commit.log.
- Preliminary gates caught a must-use Json, collapsible else-if, semantic HTML
  lint and malformed mocked credential rows. Fixed all before the final pass.
  Existing nonfatal Biome warnings and dependency duplicate notices remain.
- Final worktree clean. git diff 0c30b22 -- crates/veg-node is empty. Single
  task commit retains exact subject and requested author email. No push or PR.

The combined real-console-listener integration gap above remains explicit;
passing gates do not mean that requested L6 subcase was completed.

## Round 2 remediation

Work performed locally on db-xps-02 (Linux) in
/home/lode/.t3/worktrees/vegetableos/t3-299fc41f, vob/p8/t2-adopt-hub,
starting at fef4559. CARGO_INCREMENTAL=0 exported for Rust/mise checks.
No SSH, pushes, external credentials, delegates or extra worktrees.
No T1 node code changed.

- R2-M1: main registers an independent public row ID using SHA-256 of
  "VegetableOS/join-credential-id/v1\0" followed by verifier UTF-8 hex bytes.
  Startup atomically migrates legacy id=verifier credentials and join accounting,
  preserving expiry, cap, consumed uses and revocation. Registration refuses
  id=verifier. Tests exercise main's registration shape and scan all tested owner
  adoption responses for the verifier, hex-encoded verifier and any prefix longer
  than eight characters (checking the nine-character prefix). A migration test
  checks joins, consumed uses, revocation and repeat import.
- R2-M2: only Delivering machines reset on expiry. Console OK and fleet ack
  delete stored deliveries. The real-T1 TLS test verifies expired Delivering
  resets/reapproval, successful ack removes the row, and a legacy Delivered row
  remains Delivered even when its envelope expires.
- R2-L1: Delivering/Delivered show "Waiting for the machine to check in", with
  no selection, naming, comparison or pairing controls. Selection readiness also
  rejects states changed by polling. UI regression covers both states.
- R2-L2: console delivery attempts every batch member, returns safe per-machine
  results, and immediately restores failed machines to Awaiting approval while
  clearing their delivery and registered client certificate. The mixed console
  batch test fails the first machine, delivers the second and re-prepares the
  first immediately. UI integration verifies both results are visible.

### Further API changes for T3

- POST /owner/adoption/deliver now returns {"results":{fingerprint:result}},
  replacing the aggregate delivered/message response. A console result is
  {"status":"delivered"} or {"status":"failed","reason":"safe reason"}.
  Fleet results are {"status":"waiting"} until their separate ack.
  Invalid approval/batch still rejects before any transport effects; transport
  failures are per-machine results in an HTTP 200 response.
- Credential listing/revocation IDs are domain-separated hashes, never verifier
  values. Legacy IDs migrate on hub open; clients must refetch listing IDs.
- Only Delivering expires to Awaiting approval. Delivered persists until
  authenticated issued-certificate telemetry changes it to Ready/Offline.
- T3 still needs the real console happy-path integration hook behind a
  test-support feature: T1 Pending secret/listener are private. T1 unchanged;
  this round adds no hook and makes no claim that this gap is closed.

### Validation

The first targeted run caught a bad test fixture (payload digest mismatch in
the added legacy expiry check); corrected to use the actual stored payload.
The UI test initially mocked both hostnames as carrot; corrected to match the
two selected names. These were test setup errors, fixed before final gates.
Separate mise run deny: PASS (exit 0), /tmp/vob-p8t2-r2-deny.log.
Final gate, hermetic suite and amendment results follow below.

### Round 2 final validation and amendment

Amended commit: 6601445e78493fe5c60e93767f09c65f9c0feae5
Subject unchanged: #VOBP8T2: Add hub and Canopy adoption flow
Author: Lode Kennes <lode@lodekennes.com>

All checks ran locally in the assigned worktree on db-xps-02:
- mise run check: PASS, exit 0, 110.41 seconds;
  /tmp/vob-p8t2-r2-checked.log. Full workspace formatting, lint, typecheck,
  tests, build, deny, JS licences, Markdown links and script tests.
  UI: 11 files, 48 tests passed.
- Separate mise run deny: PASS, exit 0; /tmp/vob-p8t2-r2-deny.log.
- cargo xtask itest adoption-spoofing --hermetic: PASS, exit 0;
  /tmp/vob-p8t2-r2-itest.log. Hub 21, node library 13, node CLI 1, and shared
  concurrent-adopters 1 passed. No adoption tests ignored.
- git diff --cached --check: PASS. Normal amendment pre-commit hook passed;
  /tmp/vob-p8t2-r2-commit.log.
- Final subject/author verified, worktree clean, and
  git diff 0c30b22 -- crates/veg-node empty. No push or PR.
- Existing nonfatal dependency duplicate notices and Biome diagnostics remain.
  Physical/live adoption validation and the real console happy-path test-support
  hook remain outside this remediation. No active jobs or cleanup remain.

## Round 3 remediation (parent)
R3-L1: a console delivery whose full frame was sent but whose reply was lost or timed out is "unknown": the machine stays Delivering with its issued client and delivery row, settled by telemetry or expiry. Only connect/pre-send failures and explicit non-OK replies reset immediately. Test extended with a third machine that drops its reply; UI shows the unknown outcome, no duplicate waiting text, and hides results once Ready. mise run check and the hermetic itest passed locally.

## Round 4 remediation (parent)
UI: the unknown-outcome message shows only while the machine is Delivering, and says it can be approved again once the approval expires. UI test covers the unknown result and the absent duplicate waiting line. mise run check passed locally.
````
