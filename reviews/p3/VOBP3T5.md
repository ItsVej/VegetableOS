# Review record: #VOBP3T5 (bound host publisher with workflow guards)

- **Branch:** `vob/p3/t5-publisher`, stacked on #VOBP3T4 (`vob/p3/t4-egress`). Reviewed on an earlier ledger revision, then restacked and re-reviewed.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T5; …)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: binding, replay, workflow escalation, App token confinement.
- **Implementation:** GPT-6.1 Sol (high reasoning) on `db-xps-02`, including the restack and the ledger busy-timeout fix.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T5.round1.opus.txt) | NOT CLEAN (2 medium, 8 low) | lock contention ended the listener and one guest could block every workspace; the whole guest diff was read into memory |
| Opus 2 | [`round2`](VOBP3T5.round2.opus.txt) | NOT CLEAN (1 high, 1 medium, 5 low) | pushed `refs/replace/*` made the guard inspect different content from what was pushed; root ran git against the service-owned repository |
| Opus 3 | [`round3`](VOBP3T5.round3.opus.txt) | NOT CLEAN (1 medium, 4 low) | the receiver's ledger path failed under `DynamicUser`; unbounded lock and import waits; push outcome on timeout |
| Opus 4 | [`round4`](VOBP3T5.round4.opus.txt) | **CLEAN REVIEW** | optional nits |
| Restack | [`restack`](VOBP3T5.restack.opus.txt) | **CLEAN REVIEW** | the v4 migration follows the final v3 prefix; the 60 s busy timeout is a bounded wait and correct; three optional nits |

## Final verdict

**CLEAN REVIEW** (Opus round 4 and the restack review, at `5ffc756`).

## Follow-ups

- A dev-VM run of the real `veg-publisher@` unit (DynamicUser ledger path) and a real GitHub App push in #VOBP3T6.
- Optional restack nits: start the test stub after the ledger opens; wrap a long docs line; reword a comment about five seconds.

## Implementation and remediation log

Branch: `vob/p3/t5-publisher-r1`; parent: `ee77d9e` (ledger schema 3).
This amends the single publisher task commit, including the fixes requested in
`/tmp/vob-p3t5-fix1.md`. Work ran only on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-c37862cd`. No SSH, real credentials,
pushes, PRs or deployment were used. Test keys and tokens are synthetic.

| Finding | Change and location |
| --- | --- |
| M1 | `crates/veg-publisher/src/lib.rs:152,620,715`: blocking per-repo receive locks, ledger locks only for consumption/appends, default 600-second total receive deadline, accept-error backoff and continued service. Template unit restarts on failure. Real serve-loop test holds repository and ledger locks and exercises nonblocking accept errors; slow-drip test hits the deadline. |
| M2 | `crates/veg-publisher/src/lib.rs:108,501`: capped streaming stdout for every Git child (1 MiB), discarded stderr, child killed/reaped on overflow; name-only pickaxe replaces expanded diff. Overflow stays pending. Large compressible publication and oversized workflow blob tests pass. |
| L3 | `crates/veg-publisher/src/lib.rs:487,558`: guard `.github` itself and reject symlinks/gitlinks anywhere below it in both inspected trees. Rename, root/nested symlink and gitlink tests cover changed and unchanged default trees. |
| L4 | `crates/veg-publisher/src/lib.rs:530`: inspect workflow policy on both default and new head; tests cover an existing remote branch with unsafe default and unsafe inherited branch workflows. |
| L5 | `crates/veg-publisher/src/lib.rs:336`: case-insensitive checkout repo name for any owner, requiring explicit credential persistence off; tests cover allowed and refused variants. |
| L6 | `crates/veg-publisher/src/lib.rs:390`, `crates/veg-common/src/ledger/types.rs:108`: trusted binding consumes request ID and records new head before external effects. Exactly one final decision, no consumption-denial or duplicate pending/replay decision. Optional fields retain legacy record readability. Failed remote CAS/reopen/replay test checks decision count and binding fields. |
| L7 | `crates/veg-publisher/src/lib.rs:58`: digest includes node, task, workspace, repo, branch and both heads. README explicitly identifies the commit ID as content binding. |
| L8 | `image/systemd/veg-publisher@.service:1`: instance-specific state/socket, dedicated unprivileged static user, syscall filter, own-state write paths, restart policy. Sysusers declaration and image assertions updated. Serve caps rows at one per connection and 60 per minute per workspace. |
| L9 | `crates/veg-common/src/ledger/schema.rs:72`: new migration v4 adds indexed node/actor/trust/request lookup. Earlier migrations untouched. Query-plan and all prior-version upgrade tests pass. |
| L10 | `crates/veg-publisher/src/lib.rs:584`: best-effort token DELETE after successful or failed publication; diagnostics generic. Stub asserts bearer authorization and records revocations; tests check success and failed CAS revocation. |
| Test gaps | `crates/veg-publisher/tests/publish.rs:1`: 19 tests, including the above, PR issue-write versus content-write, manual/tag privileged triggers, pending token request counts, private-file rejection and exact production HTTPS destination checks. |
| Integration | `.github/workflows/ci.yml:25`: check job explicitly declares contents read; triggers and behavior retained. |
| Five nits | Removed unreachable tag/repeated branch checks and redundant fetches; workspace participates in digest; moved main's stray import; stub uses its existing base64 import. |

All workflow policy checks now precede token minting. The supervisor must refresh
the host staging default ref and import an existing expected head first; after
minting, remote heads must still equal the inspected heads. This avoids token
calls for pending operations. Provision one service-owned receive ledger per
workspace, a separate root-owned publication ledger, and the shared receive lock
before enabling an instance. See [publisher provisioning](../../crates/veg-publisher/README.md).

Validation in this checkout:

- `mise run install`: passed, frozen lockfile.
- `cargo test -p veg-publisher -p veg-common --locked`: passed during development;
  the final full gate includes all subsequent additions.
- `mise run check`: passed; 275 Rust tests passed, 2 manual PTY tests ignored,
  1 UI test and 6 script tests passed. Includes formatting, Clippy, typecheck,
  build, license/advisory checks and Markdown links.
- `mise run deny`: passed separately; advisories, bans, licenses and sources OK.
- `git diff --check`: passed.

A development rerun failed Clippy's function-length limit and cancelled concurrent
tests; extracting the configuration check fixed it, and the full rerun passed.
Existing informational Biome findings and cargo-deny warnings do not fail gates.
Full image/VM, deployed systemd behavior and real GitHub validation were not run.
The service remains disabled. P4 passkey consumption and organization ruleset
verification remain outside this task.

This is an implementation note, not an independent review or CLEAN REVIEW claim.

## Independent review round 2 fixes

Applied the complete `/tmp/vob-p3t5-fix2.md` brief to `4f6678c`, retaining
one task commit on parent `ee77d9e`. This round ran only on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-cca8a4ff`, branch
`vob/p3/t5-publisher-r2`. No SSH, real credentials, pushes or PRs.

| Finding | Fix and regression evidence |
| --- | --- |
| H1 | `crates/veg-publisher/src/lib.rs:89,827`: replace objects disabled, system/global config disabled, empty per-child HOME. Receives hide all refs except the owning task ref, with an independent root-owned update hook at `image/rootfs/usr/libexec/veg-publisher-hooks/update:1`. `crates/veg-publisher/tests/publish.rs:808,1022` rejects replace/default/other-task pushes, tests the hook directly and verifies an injected replacement cannot hide a workflow diff. |
| M1 | `crates/veg-publisher/src/lib.rs:205,290,332`: root Git never opens staging. No-follow object-only snapshot excludes config, refs and alternates; root Git fetches only the bound commit closure into a separately provisioned fixed-config root repository and verifies the commit ID. Object copying is capped at 1 GiB. Lock opens an existing regular single-link file relative to a no-follow directory handle, checks owner/private mode and uses O_NOFOLLOW/O_NONBLOCK; no publish-time creation. Main validates publication ownership/config/ancestors. `crates/veg-publisher/tests/publish.rs:850,895,953` covers hostile URL rewrite/proxy/helper/askpass/followTags/alternates, an injected annotated tag, missing/symlink/FIFO locks and root publication with UID 65534 staging. |
| L1 | `crates/veg-publisher/src/lib.rs:684`: inspect trusted default before pending diff checks, map every default inspection error to PolicyDenied. Existing default symlink/gitlink tests now expect refusal; `crates/veg-publisher/tests/publish.rs:985` asserts a default blob-cap breach creates no Approval and mints no token. |
| L2 | `crates/veg-publisher/src/lib.rs:472`: reject local `uses: ./...` outright, including composite-action wrappers. `crates/veg-publisher/tests/publish.rs:915` checks both .github and other local paths. |
| L3 | `crates/veg-publisher/src/lib.rs:89,153`: 1 MiB big-file threshold, 1 MiB captured-output cap, 30-second deadline and kill/reap of the whole process group. Unit regression checks a silent sleeping descendant, output flood and fixed Git settings. |
| L4 | `image/systemd/veg-publisher@.service:9`: per-instance DynamicUser identity/private StateDirectory and ProtectProc=invisible; removed the shared sysusers identity. Image assertions updated; `crates/veg-publisher/tests/publish.rs:1060` checks unit isolation settings. |
| L5 | `crates/veg-common/src/ledger/types.rs:161`: explicitly validate optional PublishBinding.request with the Decision identifier grammar; `crates/veg-publisher/tests/publish.rs:928` checks valid, empty, whitespace, slash and overlength IDs. No migration changed. |
| Nits | `crates/veg-publisher/src/lib.rs:663` removes unused ledger parameter. `crates/veg-publisher/tests/publish.rs:653` uses a blocking listener, as production does. |

Provisioning documentation now describes the separate publication repository,
exact fixed config, trusted default refresh, dynamic identity/lock ownership,
root-owned hook, object snapshot, time/size limits and local-action refusal.

Validation results are recorded below after the final gate. This remains an
implementation/fix record, not an independent CLEAN REVIEW claim. Real GitHub,
image/VM and deployed systemd cross-instance isolation require an appliance and
were not exercised. Local privileged ownership testing uses only disposable
state under `/run`, synthetic keys/tokens and loopback HTTP; no service was enabled.

Final round-2 validation on this host/checkout:

- `mise run install`: passed with frozen lockfile.
- `cargo test -p veg-publisher --locked`: passed during development; final full
  gate includes the subsequent isolation contract test and lock-handle hardening.
- `cargo clippy -p veg-publisher --all-targets --locked -- -D warnings`: passed.
- `mise run check`: passed (285 Rust tests including 28 publisher integration
  tests and one publisher unit test, two manual PTY tests ignored; one UI test
  and six script tests). Formatting, Clippy, typecheck, build, dependency policy
  and Markdown links passed. Log: `/tmp/vob-p3t5-r2-check-final.log`.
- `mise run deny`: passed separately, advisories/bans/licenses/sources OK.
  Log: `/tmp/vob-p3t5-r2-deny.log`.
- `sudo -n target/debug/deps/publish-2cdfad88d43799ab --exact
  production_split_service_staging_root_publication --nocapture`: passed after
  the final build, one test, 27 filtered out. This explicitly exercises actual
  root-owned publication versus UID 65534-owned staging with hostile config.
  Log: `/tmp/vob-p3t5-r2-root-split-final.log`.
- `git diff --check`: passed.

Development runs exposed old refusal-message expectations, a fixture's stale
trusted default and Clippy style issues; all were fixed before the final gate.
Existing informational Biome/cargo-deny warnings remain non-failing.

## Independent review round 3 fixes

Applied `/tmp/vob-p3t5-fix3.md` to `7c39c98` on parent `ee77d9e`, branch
`vob/p3/t5-publisher-r3`. Work ran only on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-e47c54af`; no SSH, real credentials,
pushes, PRs or deployment. No ledger schema changes.

| Finding | Change and regression evidence |
| --- | --- |
| M1 | Receiver provisioning now names the namespace-visible real ledger path `/var/lib/private/vegetableos-publisher-<workspace>/ledger/events.sqlite`. The shared ledger still refuses all symlinked ancestors. A temporary systemd-style private-directory/symlink layout opens through the real path and refuses both the public symlink and an unrelated symlink. |
| L1 | The shared receive-lock helper uses `try_lock` with a 60-second acquisition deadline. Import has a 60-second overall deadline, checked during enumeration and every bounded copy chunk, and passed to its Git children. Held-lock, expired-copy and cap tests fail closed. |
| L2 | Network pushes have a separate ten-minute deadline. Every push error is reconciled with an authenticated target `ls-remote` before token revocation: exact new head means `published`; otherwise `PolicyDenied`/`outcome_unknown`, with an explicit error. Synthetic HTTP stub tests apply the push then lose the response, with successful and failed reconciliation; both verify the real remote head and token revocation. README covers non-crash ambiguity and fresh observations before retries. |
| L3 | Git uses transfer/fetch fsck and disables automatic GC/maintenance. Imports charge at least 4 KiB per object file against 1 GiB and cap files at 65,536. Tests assert command settings, reject malformed imported commit objects, and exercise empty-file, byte and file-count budgets. |
| L4 | Dispatch-only and dispatch mixed with default-branch push triggers require review-level permissions. Unknown triggers still fail closed. Tests reject dispatch content writes and accept read/comment permissions, tag-only privileged pushes and the repository's current CI workflow. |
| Nits | Root-split test explicitly ignores with `requires root`; redundant request-ID validation removed (binding validation remains); snapshots use a private sibling of the publication repo, clean stale snapshots at import start under the receive lock, and remove current temporary contents on return; receiver IDs are restricted to 1–17 lowercase letters/digits/interior hyphens so `veg-publisher-<workspace>` fits the portable 31-byte systemd user-name limit, with boundary/character tests. |

The empty private snapshot parent may remain between runs. Provision a unique
publication repository per receiver. This is an implementation record, not an
independent CLEAN REVIEW. The temporary layout test does not exercise a live
systemd namespace: image/dev-VM and real GitHub checks remain unrun under this
brief's local-checkout-only boundary.

Final round-3 validation on this host and checkout:

- `mise run install`: passed with the frozen lockfile.
- `cargo test -p veg-publisher`: passed, 2 unit and 32 integration tests;
  1 root-only integration test explicitly ignored. Final log:
  `/tmp/vob-p3t5-r3-publisher-final.log`.
- `cargo test -p veg-common`: passed, 38 tests. Final log:
  `/tmp/vob-p3t5-r3-common-final.log`.
- `mise run check`: passed, 290 Rust tests, 3 explicitly ignored tests,
  1 UI test, 6 script tests, formatting, Clippy, typecheck, build, links,
  JS licences and dependency policy. Log: `/tmp/vob-p3t5-r3-check-final.log`.
- `mise run deny`: passed separately; advisories, bans, licences and sources OK.
  Log: `/tmp/vob-p3t5-r3-deny.log`.
- `sudo -n target/debug/deps/publish-f2fb2115ef4bfdd7 --ignored --exact
  production_split_service_staging_root_publication --nocapture`: passed,
  1 test, using only disposable state and synthetic credentials. Final log:
  `/tmp/vob-p3t5-r3-root-split-final.log`.
- `git diff --check`: passed.

The first common test run hit `database is locked` in the existing concurrent
writer test; the unchanged test passed on rerun and in the final full gate.
Development checks caught an unavailable tempfile constructor and Clippy style
findings; these were corrected before the successful final runs. Existing
informational Biome/cargo-deny warnings remain non-failing.

## Restack

Restacked `49bcebf` onto the final egress commit on CLIProxyAPI `b74f3cb`.
Merged publisher dependencies with the newer broker lockfile; retained actor
replay and egress appends alongside publisher request lookup and both sets of
ledger tests. Combined publisher image build/install and git-core/openssl with
the broker, console and hardware support. Schema v4 remains the fourth forward
migration, after the complete v3 prefix from `8d9bb05`; broker/egress add no DDL.

Raised the production SQLite busy_timeout from five to 60 seconds. SQLite's
native bounded sleep/backoff now lets BEGIN IMMEDIATE wait through loaded-disk
FULL-synchronous writer bursts; errors still propagate after the bound. This
also protects other writes on the connection. Transactions and fsync durability
are unchanged; no append replay or duplicate-event risk is introduced. The
200-commit two-writer test remains unchanged. The pragma test pins 60,000 ms and
a regression test holds a real write lock for six seconds (beyond the old
limit), then checks append succeeds exactly once after release.
