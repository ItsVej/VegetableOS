# #VOBP4T2 implementation notes

## Round 2 remediation

Implemented in branch `vob/p4/t2-webauthn-r2`, amending `fcc265e` on `d845df4`.
This section records implementation evidence, not a new review verdict.

- **L-a:** Two node-issued pending operations are created; the software authenticator signs B and
  presents it as A. The test requires core's `MismatchedChallenge` error, then successfully consumes
  both correct approvals, covering P-256 and Ed25519 and rollback after rejection.
- **L-b:** Unpinned `register-start` refuses without explicit `--first-node`, pointing additional
  nodes to `pin-owner`. A test covers refusal and explicit bootstrap. Documentation and the restore
  integration fixture use the flag.
- **L-c:** The image builds `veg-hub` and `veg-node` in separate Cargo invocations so node authz
  features cannot unify into the hub build.
- **L-d:** Restore and break-glass share `store(node)`, which checks the directory, database and audit
  file with `safe_path`. Enrolled callers read the node identity; local-root recovery retains its
  unenrolled path without weakening the shared store checks.
- **Nits:** Verification reads `consumed` before pending lookup. A regression test recreates a consumed
  pending row and requires explicit replay rejection. Issuance prunes expired pending rows in the
  same immediate transaction as inserting the new row; tests cover expiry equality and live rows.

Validation is run locally on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-e393e755`; results are recorded below after completion.
The ProBook Incus restore run remains with the parent. The founder recorded the break-glass decision as decision 49 (2026-10-31).
The parent added decision 49 to the beta conclusion in this commit.

Additional validation:

- Challenge-binding mutation: temporarily used the presented client challenge as the adapter's
  challenge, then ran `cargo test -p veg-common --features authz
  signed_pending_b_cannot_approve_pending_a`. The test failed because the wrong approval was accepted
  (`unwrap_err()` received `Ok(())`). Restored the adapter before final validation.
- `cargo tree -p veg-hub -e features --locked`: no authz, WebAuthn, rusqlite or OpenSSL dependencies.
- `cargo test -p veg-common --features authz`: passed, 52 tests.
- `cargo test -p veg-node`: passed, 4 + 43 + 2 tests; empty binary/doc-test suites also passed.
- `mise run deny`: passed (advisories, bans, licences and sources).

The initial validation caught two new test-fixture errors (an unsupported `u64` SQL count and a
non-private temporary directory); both were corrected before the passing runs above.
- `mise run check`: passed, including formatting, Clippy/Biome, TS typecheck, Rust/JS tests and
  builds, dependency checks, Markdown links and script tests. Existing duplicate-dependency warnings
  and three informational Biome suggestions were non-failing.

No image build or Incus integration tests were run in this checkout. Logs for this run are
`/tmp/vob-p4t2-fix2-{check,deny,common,node,mutation,hub-features}.log` on this host.

## Phase 3 wiring

Implementation evidence on `db-xps-02`, checkout
`/home/lode/.t3/worktrees/vegetableos/t3-9d2e9942`, branch
`vob/p4/t2-webauthn-wire`, amending the task commit based on `a8ef566`.
This records implementation, not an independent review verdict; the plan checkbox stays unticked.

- Egress reconstructs the broker's Untrusted preimage from the per-node ledger and recomputes
  its digest. A node-issued pending operation binds workspace, host, port, expiry, task and
  request. Node-local `approve egress` consumes the owner assertion before a Trusted Consumed
  record and an atomic, fsynced workspace policy write. The proxy selects the workspace from
  host source mappings and checks grants' expiry on each CONNECT. Local root removes grants.
- Publish requires a live Trusted pending publisher digest and fresh binding ID. Node-local
  `approve publish` binds the publisher digest and explicit action fields; enrolled node identity,
  root config/key, production destination and per-node ledger are checked. The host library seam
  runs node verification after the durable replay check, before network effects. Workflow safety
  inspection and remote-head CAS remain enforced; the receiver has no approval capability.
- Break-glass appends a Trusted Decision with closed `BreakGlassRestore` rule before the existing
  fsynced JSONL file and journal sinks, and before restore. Any ledger failure prevents restore.
  Forward-only ledger migration v5 introduces the closed rule without a new payload kind.
- Tests cover egress preimage rejection, workspace scoping and expiry, both action kinds' signed
  digest/expiry/replay/unpinned/fabricated-ID rejection, publisher pending/authorization/replay,
  approved workflow/tag/deletion publication, and a SQLite-trigger-injected audit write failure
  preventing the restore continuation. Existing WebAuthn tests cover all canonical fields and
  guest-shaped untrusted records cannot claim Verified/Consumed authority.

Validation logs use `/tmp/vob-p4t2-wire-{check,deny,tests,clippy,guard}.log` on this host.
No SSH, image build, Incus VM, real passkey/browser, GitHub write, push or PR was performed.
The parent still needs independent review, ProBook Incus egress/publish/restore integration and
real browser/phone WebAuthn verification. Existing tunnels expire at their normal one-hour cap;
grant expiry refuses new CONNECTs. A failed approved action burns IDs and needs fresh approval;
restore cannot undo external writes.

Final validation (all on this host and checkout):

- `mise run check`: PASS, exit 0, 97.68 seconds; full gate including Rust/JS tests,
  build, Clippy/Biome, formatting, typecheck, licences, Markdown links and script tests.
  Final log: `/tmp/vob-p4t2-wire-check-final.log`.
- `mise run deny`: PASS, exit 0; advisories, bans, licences and sources. Existing
  duplicate-dependency warnings remain non-failing.
- `cargo test -p veg-node -p veg-publisher -p veg-common --features veg-common/authz`:
  PASS; common 77, node 4 + 54 + 2 + 2, publisher 34 tests at that run, with the
  existing root-only publisher test ignored. The final full gate also passes the
  subsequently added untrusted/expired-pending publisher test (35 publisher tests).
- `python3 -m unittest discover -s deploy/smokescreen -p 'test_*.py'`: PASS, 11 tests.
- `git diff --check`: PASS.

Initial local attempts caught and corrected an in-flight test dependency graph,
unsafe `/tmp` ledger fixture ancestry, and Clippy import placement. The final
commands above pass after those corrections. The full gate retains the existing
manual PTY fixture skips and root-only production publisher skip; no live image/VM
or hardware authenticator claims are made.

## Review rounds

- Opus command form: `claude -p "<OPUS template>" --model opus`; skills per the plan's `OPUS(#VOBP4T2; ...)` line: `code-review`, `security-review`, `tdd`; focus: WebAuthn verification completeness, digest canonicalisation, replay protection.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T2.round1.opus.txt) | NOT CLEAN (2 high, 3 medium, 5 low) | the restore integration suite broke on the new restore usage; registering a second node could overwrite the first node's passkey; the node did not issue or bound operation IDs and expiry; break-glass had no decision or audit trail |
| Opus 2 | [`round2`](VOBP4T2.round2.opus.txt) | NOT CLEAN (2 medium, 4 low) | break-glass founder decision still not recorded; no bench proof that the restore suite passes; no test for the challenge binding on its own |
| Opus 3 | [`round3`](VOBP4T2.round3.opus.txt) | **CLEAN REVIEW** (on condition that `cargo xtask itest restore` passes on the ProBook before merge) | none blocking; decision 49 recorded; two nits (break-glass ledger move not tracked in the plan, a reflowed doc paragraph) |
| Opus 4 | [`round4`](VOBP4T2.round4.opus.txt) | **CLEAN REVIEW** (on condition that the ProBook egress, publish and restore runs and the phone WebAuthn checks pass before merge) | none blocking; reviews the Phase 3 wiring of egress, publish and break-glass; six nits (an unneeded owner signature on a replayed publish ID, inconsistent Consumed records, grant files outliving workspaces, wrong host named in the record) |
| Restack | [`VOBP4-restack-p3t6`](VOBP4-restack-p3t6.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | chain-level review of the restack onto #VOBP3T6; none of its findings name this task |
| Rework | [`VOB-integration-r2`](VOB-integration-r2.opus.txt) | CLEAN REVIEW | chain-level check of the rework; this task's subject unchanged, no finding against it |

**Final verdict: CLEAN REVIEW** (Opus round 4, at `f474328`), conditional on the bench and phone evidence below. The later restack onto #VOBP3T6 was reviewed only at chain level (`VOBP4-restack-p3t6`, then `VOB-integration-r2`, CLEAN); neither raised a finding against this task.

## Outstanding evidence

- `cargo xtask itest restore` on the ProBook dev bench printing every `RESTORE-*` PASS line and `RESTORE-SUITE-COMPLETE` (round 3 condition; this suite guards the #VOBP2T10 restore barriers).
- ProBook Incus egress, publish and restore integration runs for the Phase 3 wiring (round 4 condition).
- Real-browser and physical phone WebAuthn checks (round 4 condition).
- Round 4 nit 6: `reviews/p4/VOBP4T2.md` line 50 names `db-xps-02` as the evidence host; the reviewer could not confirm the host and asked for the line to be checked.
- Follow-up from round 3: move the break-glass audit event into the per-node ledger and add that to the plan entry.

## Bench evidence: which tree ran what

- **Bench run 2** (ProBook head `77ece8e`) ran Phase 3 without #VOBP3T6, plus Phase 4 T1–T5 and 23 `bench:` commits:
  `IT pool`, `IT egress`, `IT restore`, `IT owner-plane`, `IT guest-mcp`, `IT workspace` and `IT containment-1` passed.
  The product fixes that run needed are now in #VOBP4T10; the remaining harness-only commits land in #VOBP5T6.
- **Bench run 3** (ProBook head `9cc5e13`, the integrated Phase 3–5 tree) passed the installer suite S1–S19 and
  `IT pool`, then ran out of disk before the other suites.
- **Still owed:** these suites on this exact Phase 4 tree (with #VOBP4T10, without the #VOBP5T6 harness commits). They
  wait for the ProBook disk cleanup; the phase gate record tracks them.
