# #VOBP4T3 implementation notes

## Round 1 remediation

This is an implementation record, not a clean independent review. Restacked
`1cd4750` directly onto approved `f474328`, keeping one task commit.

- H1: barrier and fallback marker, drop tables and revocation precede the shared
  workspace lock. Wait is bounded at 60 seconds; timeout force-stops all instances
  and reports incomplete containment. Revoke again after freezing. Lifecycle and
  CLI retain nonblocking lock acquisition. Marker errors fail closed, and all
  containment stages are attempted after individual failures.
- M1: passkey thaw recovers only proven capture journals without resuming a VM.
  The passkey is consumed before any unfreeze. Restore/uncertain mutation stays
  blocked; the capture recovery test checks marker removal and start eligibility.
- M2: every panic has a random epoch in the durable barrier. The node issues thaw
  with that epoch, requires a barrier and exact epoch before consuming, and changes
  the epoch again when a failed thaw reasserts containment. Old panic approvals
  cannot thaw a later panic, even inside their TTL.
- M3: tests exercise real control run/panic, workspace run/snapshot tick recovery,
  apply, lock ordering, early containment, timeout fallback, failed barrier write,
  thaw recovery-before-consume, consume-before-resume, failed unfreeze/fence
  removal, template apply, valid owner sessions and middleware route mapping.
  The owner-plane harness uses the hub API for template edits and panic/thaw,
  races a real snapshot tick against panic and removes the unused restore helper.
- L1: exact method plus router-matched path classification defaults to Unknown.
  Router mounting and OpenAPI both use ROUTES; tests check every entry and
  reject unknown paths/methods. HEAD does not inherit GET authority.
- L2: trimmed 64-character hex session file, constant-time equality, injectable
  path/owner for tests; format documented in owner-authorisation.md.
- L3: typed operation, assertion, pending, result, queue, projection, template and
  OpenAPI response schemas; errors are route-specific, including JSON extraction
  failures. Only preparation routes list queue saturation.
- L4: panic records its freeze ownership, including capture-owned frozen VMs;
  thaw leaves independent operator pauses untouched.
- Info: documented volatile nft tables, persistent barrier/revocations and disabled
  VM autostart. Egress/publish approvals relay to P4T2 adapters rather than
  duplicating verification or authorization.

## Validation and remaining evidence

Validation commands and final results are recorded in the task handoff. No Incus
bench, real browser/phone, SSH, push, PR or remote operation runs in this checkout.
The disposable owner-plane suite still needs the ProBook bench; passkey UX still
needs a physical browser/authenticator. Unit host effects are injected at external
boundaries; they establish control ordering, not real Incus/nft/systemd behavior.

Local validation on db-xps-02 passed: `mise run check` (full gate, log
`/tmp/vob-t3-r1-gate.log`), `mise run deny`,
`cargo test -p veg-hub -p veg-node --locked`,
`cargo test -p xtask --features itest-authenticator --bin restore-authenticator --locked`,
generated OpenAPI JSON comparison, `bash -n xtask/itest/owner-plane.sh`, and
`git diff --check`. Existing Biome broken-symlink and cargo-deny duplicate/unused
allowance warnings are non-failing. No bench integration or physical authenticator
validation ran. Full commands, limitations and the draft PR description are in
`/tmp/VOBP4T3-r1-handoff.md` on this host.

## Round 2 remediation

Implementation remediation on db-xps-02, based on `b4c111d` with parent `f474328`.
This records changes and evidence, not a new independent clean review.

- N1: thaw requires its original panic epoch immediately before fence removal
  and before each barrier-file removal. Any failure recontains and errors.
  Panic unconditionally rewrites both barriers and reinstalls drop tables after
  its lock wait on both paths, including instance-list failure. The interleaving
  test starts panic during thaw's unfreeze and covers acquisition and timeout;
  both barriers and the drop fence survive.
- N2: lifecycle starts/resumes and the shared Incus state start/unfreeze path
  check panic containment, including snapshot stop-capture-start and recovery
  resume. A lock-holder regression test refuses both start and unfreeze.
- L-a: either node barrier, durable broker panic revocation or nft panic tables
  refuses operations. Query errors fail closed. Broker panic revocation persists
  before token deletion, prevents new tokens, survives restart and is cleared
  only during passkey thaw; old tokens stay revoked. Both barrier-write failures
  report a CRITICAL error. Storage/reboot limitations are documented.
- L-b: separate egress and publish tests call `apply`, inject only the existing
  adapter boundary, and inspect the approval file, request/workspace mapping,
  exact publication binding, filename and publisher config path.
- L-c: the publisher rechecks both node barrier paths immediately before Git
  push, after remote-head checks. Path-query failures also refuse publication.
  A unit test covers both markers and path-query failure.
- Nit: removed the unreachable locked panic arm.

HTTP API and OpenAPI are unchanged. The broker's root-only control socket gains
`panic_status`, `panic_revoke` and `panic_clear`, and its state directory gains
`panic-revoked`. Node and broker must be deployed together. No new dependency,
guest credential, remote action, push or PR was introduced.

Validation and exact commands are recorded in the task handoff. Incus/nft/systemd
integration still needs `owner-plane` on the ProBook bench; physical browser/phone
passkey evidence remains outstanding. A push already in progress cannot be
recalled by panic. Complete persistent-storage failure cannot guarantee recovery
of panic state across reboot.

Round 2 local validation passed: `mise run check` (final full gate,
`/tmp/vob-t3-r2-gate.log`), `mise run deny`,
`cargo test -p veg-hub -p veg-node -p veg-publisher --locked` (126 tests passed,
one existing ignored integration test),
`cargo test -p xtask --features itest-authenticator --bin restore-authenticator --locked`
(one passed), generated/checked-in OpenAPI semantic JSON comparison, unchanged
OpenAPI comparison against `b4c111d`, `bash -n xtask/itest/owner-plane.sh`, and
`git diff --check`. Exact commands, corrected initial validation failures,
per-finding changes, API notes and draft PR description are in
`/tmp/VOBP4T3-r2-handoff.md` on this host. No bench or physical-authenticator
validation ran here.

## Round 3 remediation

Implementation remediation on db-xps-02, based on `8fea891` with parent `f474328`.
This is an implementation record, not an independent clean review.

- L-1: thaw requires a broker `panic_status` response before consuming approval,
  resuming VMs or removing containment. Failure explains that root must start
  `veg-broker.service`; both barrier files and the approval remain intact.
  The recovery guide documents the stop-broker fallback, manual restart,
  persistent revocations and approval expiry. A regression test refuses all
  consuming/containment effects when the broker is unavailable.
- L-2: stop, delete, snapshot-tick and root `restore --break-glass` check only
  barrier files. Create, start/resume and egress, publish, template and restore
  applies retain broker/nft checks. Snapshot recovery resumes still use the full
  guard. Tests cover both command groups, lifecycle entry points, apply kinds,
  each barrier file and unavailable broker/nft queries. The nft query uses exit
  status, accepting successful stderr warnings while refusing failed exits;
  command tests cover warnings and failures with and without stderr.
- Informational: the publisher README explicitly states that its immediate
  pre-push re-check reads barrier files only, and documents the limits when both
  barrier writes fail or a push is already in progress.

HTTP API and checked-in OpenAPI are unchanged. No dependency was added.
Validation commands and final results are recorded in the local task handoff.
The ProBook `owner-plane` Incus/nft/systemd suite, including observation of real
`nft -j list ruleset` stderr, and physical browser/phone passkey evidence remain
outstanding. No SSH, credential access, push, PR or remote operation ran here.

Round 3 local validation passed: `mise run check` (final full gate,
`/tmp/vob-t3-r3-gate-final.log`), `mise run deny`,
`cargo test -p veg-hub -p veg-node -p veg-publisher -p veg-broker --locked`
(173 passed, one existing ignored integration test), generated/checked-in
OpenAPI JSON equality, unchanged HTTP API/OpenAPI comparison against `8fea891`,
and `git diff --check`. The first gate's five test-only Clippy style errors were
fixed before the passing final run. Existing cargo-deny duplicate/unused
allowance warnings remain non-failing. Commands, limitations, per-finding changes
and the draft PR description are in `/tmp/VOBP4T3-r3-handoff.md` on this host.

## Round 4 remediation (parent)

- **L-3 (round 4), broker outage froze workspaces at each tick:** `snapshot::capture` now runs the full
  `panic::allow_operations()` check before a crash capture and skips it (VM left running, `SNAPSHOT-SKIPPED`) when
  the broker or nft state cannot be verified, so it never freezes a VM it could not resume. Test:
  `crash_capture_never_freezes_when_resume_would_be_refused` (both the broker and the nft query failing) reaches no
  Incus call. Documented in `docs/owner-authorisation.md`.
- **L-4 (round 5), `snapshot <p> --stop` under a broker outage:** `allow_command` now routes `snapshot <p> --stop`
  (which restarts the VM afterwards) to the full check, so it is refused up front instead of leaving the VM stopped;
  the narrowing/widening test covers it. The skip message now goes to stderr with the underlying error.

## Round 5 deterministic panic tests

The parallel-load reproduction failed on iteration 14 with `timeout=true: EOF
while parsing a value at line 1 column 0`: the timeout branch released thaw at
`stop-all`, before panic's final truncate-and-write of the barrier files. The
acquired branch could also unexpectedly time out after its early release.
Both failures refuse thaw; no fail-open product bug was found.

A thread-local, test-only lock-wait hook and channels now select both branches
explicitly while checking contention on the real workspace lock. The acquired
branch waits for thaw to release its lock; the timeout branch completes panic
before releasing thaw. Epoch mismatch, retained barriers/fencing and refusal of
operations remain asserted, and successful acquisition versus force-stop failure
are checked separately. The capture/resume test uses the same handshake instead
of deadline polling, and the two held-lock fallback tests inject immediate lock
failure. Production lock retries, timeout and containment behavior are unchanged.
Validation results and commands are recorded in the implementation handoff.

## Barrier hardening

`save()` now serializes same-directory writers, unlinks stale temporary entries
without following symlinks, creates a 0600 temporary file exclusively, syncs it,
renames it over the target and syncs the directory. Panic, fallback and templates
share this path. Tests cover concurrent readers/writers and stale files/symlinks;
owner recovery for an unreadable legacy barrier is documented.

All panic-test channel waits have 30-second failure guards. A third thaw race
starts at `panic_clear` and uses a test-only hook after the final epoch check to
prove thaw actually removes panic's first marker before panic reasserts it.
Deleting the final barrier/fence reassert loop made the third case fail at the
barrier-existence assertion (exit 101); restoring it passes. The case forces the
lock-timeout path after thaw removes the marker. Final gate results are recorded
in the task handoff.
The loaded repeat run also exposed a delayed-close lock release in the existing
capture handshake. Tests now explicitly unlock before signaling completion,
so the channel orders the kernel unlock as well as the owner thread's exit.
- Barrier-hardening review (Opus): CLEAN apart from one Low, fixed by the parent: the recovery doc named a
  non-existent `veg-node panic`; it now says `veg-node control panic`.
