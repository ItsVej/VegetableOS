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
