# #VOBP4T5 review record

Branch: `vob/p4/t5-guest-mcp-r1`. Reviewed source: `3f586d39a94779864e88992179b71b67f9f14d87`, parent `a8ef566`. No PR created.

Round 1 verdict: **CHANGES REQUESTED**. The review was supplied by the parent in `/tmp/vob-p4t5-fix1.md`; its exact invocation and loaded skills were not supplied. No new independent review is claimed here.

## Round 1 remediation

- **H1:** `crates/veg-node/src/metrics.rs:79` — Socket activation, root peer credentials, bounded strict verbs; enrolled identity has no silent fallback. Broker binds only the socket and bench test uses the real unit.
- **H2:** `crates/veg-node/src/snapshot.rs:297` — Tenant class has a separate 600-second default interval (positive configurable seconds) and eight-pair cap. Class pruning cannot select scheduled crash or clean snapshots; recovery includes tenant freeze markers.
- **M1:** `crates/veg-broker/src/tenant.rs:43` — One untrusted request row with SHA-256 digest, bounded hex body and truncation flag, rate-limited to 30/workspace/minute. Dedicated payload kind does not count as a denial; schema migration registers it.
- **M2:** `crates/veg-broker/src/tenant.rs:70` — Publish validates parameters but records only the untrusted request. Egress reuses validation without the helper that writes Approval rows. No tenant tool writes Approval. Publisher README and owner-authorisation docs require joining against host-owned binding and staging.
- **L1:** `crates/veg-broker/src/proxy.rs:762` — Authenticate immediately before and after node I/O, without holding the broker mutex during the call. Tests revoke during a fake call and prevent dispatch after revocation.
- **L2:** `crates/veg-node/src/snapshot.rs:775` — Checkpoint returns exactly snapshot and timestamp, never journal/stdout text; projection and freeze recovery tested.
- **L3:** `crates/veg-broker/src/tenant.rs:86` — Status derives active/state from broker binding guards, including paused and restore barriers. Expired/revoked tokens are refused; paused tokens can read inactive status but cannot request side effects. This base has no independent broker frozen flag: panic must revoke handles (P4T3), so no frozen/revoked request is falsely reported active.
- **L4:** `crates/veg-broker/src/tenant.rs:201` — Regression tests cover 8192/8193-byte boundaries, rate rejection and rollover, arguments, owner/egress requests, no approvals, node dispatch/rechecks, invalid worktree names and oversized MCP lines, checkpoint rate/retention/projection/recovery and strict socket verbs.
- **L5:** `templates/ubuntu-26.04/agents-md.py:44` — Explicit token variable passing for Codex/OpenCode/generic clients supporting substitution, with generator assertions. Task start still does not deliver VEG_TASK_TOKEN: plan follow-up requires delivery, refresh after restore, revocation and full-client bench verification before live use.

Supporting changes: `crates/veg-common/src/ledger/{types,schema}.rs`, `image/checks/units.sh`, the node socket/service units, `veg-broker.service`, `templates/ubuntu-26.04/test-input.py` and `xtask/itest/guest-mcp.sh`.

## Validation and remaining evidence

All validation runs locally on db-xps-02 in `/home/lode/.t3/worktrees/vegetableos/t3-48801f52`. Final validation: `mise run check` passed, exit 0, 54.22 seconds (`/tmp/vob-t5-fix-check-final3.log`); `mise run deny` passed (advisories, bans, licences and sources; `/tmp/vob-t5-fix-deny-verified.log`); `cargo test -p veg-guest -p veg-broker -p veg-node` passed all suites, zero failures (`/tmp/vob-t5-fix-targeted-verified2.log`); `python3 templates/ubuntu-26.04/test-agents-md.py` passed; `bash -n xtask/itest/guest-mcp.sh` passed. `cargo clippy --workspace --all-targets --locked -- -D warnings` also passed separately. Existing duplicate-version warnings and the Biome issue-file symlink warning remain nonfatal. Early attempts caught syntax, schema registration, assertion scope, unit-expectation, hard-coded schema-version and Clippy style issues; these were corrected.

`cargo xtask itest guest-mcp` remains deferred to the ProBook dev bench (not run here; no SSH allowed). Rebuild the template/test inputs, then verify real sandboxed metrics/checkpoint/identity and retained owner history. Full Codex/OpenCode runtime token discovery is still a separate bench check. No browser/phone or live passkey validation was performed. No credentials, remote jobs, pushes or PRs. A fresh independent review is still required before merge.

## Round 1 review (verbatim)

# #VOBP4T5 review: not clean

**Verdict: CHANGES REQUESTED.** There are two High findings, both in the broker-to-node tenant path. The tenant-scoping logic itself holds up.

**What I ran:** `cargo test -p veg-guest -p veg-broker -p veg-node` passed (all suites ok, 0 failed). `python3 templates/ubuntu-26.04/test-agents-md.py` passed. I didn't run the `guest-mcp` itest; it's still deferred to the bench.

## What checks out
- **Tenant scoping:** workspace and task come only from the token (`tenant.rs:18`). A request naming another workspace or task is refused (`tenant.rs:58-64`). Each tool has a fixed argument allowlist and unknown tools are rejected. The node is called with the token-derived workspace, never a guest-supplied one (`tenant.rs:84-85`).
- **Untrusted input:** guest bytes are stored only as hex with `Trust::Untrusted`. `ask_owner` text is never displayed as trusted. `request_egress` uses the existing validator with port 443 fixed.
- **No execution inside the guest:** the broker calls a fixed host binary with a cleared environment and never uses `incus exec`. `worktree` runs inside the guest through its own helper.
- **No new guest-facing port:** the node side is a root-only command-line entry (`metrics.rs:26`). Metrics return only five numeric counters, and the projection is tested.
- **`request_publish` cannot publish:** it only appends a binding row and a pending approval. Nothing approves or pushes.
- **No fleet capabilities:** there are exactly eight tools, with no approve, restore, policy, budget-raise or thaw tools.
- **AGENTS.md/CLAUDE.md:** no authorisation material. The only token reference is the variable *name* in the Codex `env_vars` setting, and the test asserts the generated text doesn't contain it.

## High

**H1. The broker's systemd sandbox breaks the node path and silently changes the node identity in production.** (`crates/veg-broker/src/tenant.rs:150-166`, `:171`; `image/rootfs/usr/lib/systemd/system/veg-broker.service`)
- **Wrong node identity:** `veg-broker.service` sets `TemporaryFileSystem=/var/lib/vegetableos:ro` and doesn't bind `tls/local.json`. Inside the unit that file is always missing, so `node_identity()` takes the dev-node fallback and returns `"local"` on every enrolled node.
  - Every tenant ledger row is then recorded under the wrong node.
  - The `request_publish` operation digest is computed over `"local"`, while the publisher's `Binding::digest` uses `c.node`. The two can never match.
  - The fallback should only apply when the node is genuinely unenrolled, not whenever the file can't be seen.
- **Checkpoint can't work:** `/usr/bin/veg-node tenant …` runs as a child of a process with `CapabilityBoundingSet=`, `NoNewPrivileges`, `PrivateDevices`, `ProtectSystem=strict` and a read-only `/var/lib/vegetableos/snapshots`. Checkpoint needs LVM, device access and journal writes there, so it cannot succeed.
- **The itest won't catch either problem:** `xtask/itest/guest-mcp.sh:53` starts the broker as plain root outside its unit.
- **The fix shouldn't loosen the sandbox:** making this work by widening the broker unit would give the guest-facing process root node powers, which runs against invariant 4's intent. Instead, use a root-local node socket with fixed `metrics`/`checkpoint WORKSPACE` verbs, bound into the broker unit. Then run the itest through the real unit.

**H2. A guest can use `checkpoint` to evict the owner's restore history.** (`crates/veg-node/src/snapshot.rs:669-671` → `capture` at `:435`, `prune(project, CAP - 1, &[])`; `CAP = 64`)
- The broker's only limit is the shared 30 requests/minute (`tenant.rs:29`). At that rate a guest can push out every older crash snapshot, and every clean snapshot except the newest, in about two minutes.
- Attack: a compromised agent damages `/workspace`, then spams `checkpoint`. Only damaged restore points remain, inside what should be 24-hour and 7-day retention windows.
- Each call also freezes the VM and uses thin-pool space.
- Fix: give guest-requested checkpoints their own budget (for example, one per N minutes) and their own retention class. They should prune only other tenant checkpoints, never scheduled or clean snapshots. Add a test that a burst of tenant checkpoints leaves scheduled snapshots intact.

## Medium

**M1. Ledger amplification, recorded as denials.** (`tenant.rs:35-51`)
- Each request writes ⌈len/60⌉ rows, up to 137 for an 8 KiB body. At 30 requests/minute that's about 4,100 signed rows per minute per workspace, roughly 5.9 million a day.
- Every call, including a harmless `status`, is recorded as `Decision{Deny, ApprovalRequired}` with the same `request: "tenant-N"` ids. This bypasses the existing `Denials` suppression (`lib.rs:782`) and pollutes the deny counts that rollups and the UI will read.
- Fix: write one row per request (digest plus bounded hex), with a distinct rule code or payload kind.

**M2. Tenant-minted publish approvals are unbound pending rows.** (`tenant.rs:119-147`)
- The guest chooses `repo` and `branch` freely, and the broker never checks them against the workspace's host-owned publisher binding.
- The resulting `Approval{Pending}` row is `Untrusted` and sits in the broker ledger. The publisher's own `Trusted` pending row is in a different ledger.
- Nothing consumes approvals yet. But if the P4T2–T4 owner queue ever lists approvals regardless of trust, a guest could put any repo in front of the owner for a passkey.
- Fix now: either don't write an `Approval` row from the tenant path (record a request the owner plane joins against the publisher's trusted binding), or add a test asserting that consumers ignore `Untrusted` approvals.

## Low
- **L1.** The token is re-checked only *after* the node I/O (`proxy.rs:211-221`). If the token is revoked mid-call, the checkpoint has already happened and only the response is withheld. Check the token before the call too, so the window is small.
- **L2.** `checkpoint` sends the node's raw stdout to the guest (`tenant.rs:181`). Return a fixed projection, such as the snapshot name, instead.
- **L3.** `status` always returns `"active": true` (`tenant.rs:82`), even when the task is paused or frozen.
- **L4.** Test gaps (tdd skill): there are no unit tests for the 8 KiB limit, the rate limit and its window rollover, unexpected-argument refusal, `ask_owner` or `request_egress` through the tenant path, the proxy's `node_action` dispatch and token re-check, the MCP `worktree` name validation, or the MCP oversized-line exit.
- **L5 (informational).** Nothing delivers `VEG_TASK_TOKEN` into the guest yet, so in production all seven broker-backed tools return "task token unavailable". The OpenCode and generic `.mcp.json` registrations rely on inheriting the environment, while Codex's names the variable explicitly. This needs follow-up wherever task start provisions the token.

I didn't write a record under `reviews/p4/`; you asked only for findings.

Validation rerun note: the first explicit final targeted rerun failed in the
existing `subscription_down_pauses_and_metered_never_uses_configured_upstream`
test after its 60-second token expired (401 instead of expected 503). This test
uses a released ephemeral loopback port as its unavailable upstream; port reuse
is a possible cause, not proven. The same test passed in the full gate and the
immediate complete targeted rerun passed without source changes. Failed log:
`/tmp/vob-t5-fix-targeted-verified.log`; passing log:
`/tmp/vob-t5-fix-targeted-verified2.log`.

## Round 2 remediation

Source: `94bc152b8a59e633a5e7f17901966671b52e7b69`, parent `a8ef566`.
Branch: `vob/p4/t5-guest-mcp-r2`. The supplied round 2 independent review
requested changes; this section records implementation, not a new clean review.

- **N1:** The broker resolves and caches node identity once at startup, before
  constructing its shared mutex. Tenant handling performs the 30/minute check
  before reading the cached identity and has no identity I/O. Action I/O still
  happens outside the broker mutex, after tenant acceptance and token rechecks.
  Tests count identity resolution across repeated initialization and verify
  rate-limited status, metrics and checkpoint requests never invoke a fake node
  callback and write no tenant rows; accepted metrics I/O can acquire the mutex. The misleading proxy comment is corrected.
- **N2:** The node tenant unit retains `ProtectSystem=strict` and grants writes
  to `/run/lock/lvm` and optional `-/run/lvm`. `AF_NETLINK` permits LVM's udev
  device-state queries; `AF_UNIX` remains for Incus, with no IP socket family
  added. Image checks assert these settings. The bench fixture checks actual
  unit confinement, a successful guest checkpoint response, exactly one ready
  tenant journal record, both snapshot halves via workspace verify, and unchanged
  owner snapshot history. The real-unit itest still needs the ProBook bench.
- **N3:** Each request retains at most 1024 source bytes (2048 hex characters),
  a digest of the complete input and an accurate truncation flag. The ledger
  validator enforces that bound. Truncated requests are evidence only: the broker
  refuses processing and cannot return an actionable pending request. Existing
  owner-plane documentation still requires consumers to reject truncated rows.
  Tests cover 1024/1025 and 8192/8193 bytes, full-input digests, truncation,
  refused pending responses and ledger validation.
- **N4:** The tick separately prunes tenant snapshots at 24-hour expiry and
  maintains their eight-pair cap. Its tenant selector cannot select scheduled
  crash or clean snapshots; the existing owner selector remains unchanged.
  Tests cover exact expiry, future timestamps/clock rollback, count pressure,
  and preservation of owner and recent tenant snapshots.
- **N5:** Left the pre-existing broker upstream-port test unchanged, as directed.

Validation was run only on `db-xps-02`, in
`/home/lode/.t3/worktrees/vegetableos/t3-38ef5ac4`. Final validation:

- `mise run install`: passed, frozen lockfile, no dependency changes.
- `cargo fmt --all` and `git diff --check`: passed.
- `mise run check`: passed, exit 0, 278.76 seconds;
  `/tmp/vob-t5-r2-check.log`. Includes workspace Rust/JS tests, lint, formatting,
  typecheck, builds, licences, Markdown links and script checks.
- `mise run deny`: passed, exit 0; `/tmp/vob-t5-r2-deny.log`.
- `cargo test -p veg-guest -p veg-broker -p veg-node`: passed, exit 0,
  119 tests, zero failures; final run `/tmp/vob-t5-r2-targeted-final.log`.
- `bash -n xtask/itest/guest-mcp.sh image/checks/units.sh`: passed.
- `python3 templates/ubuntu-26.04/test-agents-md.py`: passed (one test).

Duplicate dependency warnings and the pre-existing Biome issue symlink warning
remain nonfatal. The pre-existing N5 test passed without changes. No SSH, credentials, pushes, PRs or remote jobs.
`cargo xtask itest guest-mcp` is deferred to the parent on the ProBook dev bench;
no real browser/phone checks were performed. Token provisioning/full-agent
runtime discovery remains the previously documented follow-up.

## Restack

Restacked reviewed source `2908039` (clean under the parent-supplied Opus round 3
verdict on `a8ef566`) onto Phase 4 stack tip `e8fb987`. Work was performed only
on `db-xps-02` in `/home/lode/.t3/worktrees/vegetableos/t3-e07ae315`, branch
`vob/p4/t5-guest-mcp-final`. This is an implementation record, not a new independent
review of the restack.

Conflict resolutions:

- `crates/veg-common/src/ledger/schema.rs`: preserved migrations v1–v5 byte for
  byte, including P4T2's v5 rule-code marker; appended `tenant_request` as v6.
- `crates/veg-common/src/ledger/tests.rs`: retained both sets of tests and used
  the migration-list length instead of a stale hard-coded v5 assertion. The
  upgrade-from-every-prior-version test covers v0–v6.
- `docs/owner-authorisation.md`: retained the full hub sessions/panic recovery
  section and the tenant observation section. Added explicit full panic-check
  semantics for tenant checkpoints. Tenant requests never authorize anything.
- `templates/ubuntu-26.04/test-input.py`: unioned owner-plane and guest-mcp modes,
  preserving software authenticator, CLI, release-node, snapshots timer/service,
  broker/hub, tenant units and guest-MCP Python inputs. Owner-plane also receives
  the current tenant units for broker startup on the cached bench image.
- `xtask/src/devvm.rs`: retained every suite, script, completion marker, input
  flag and build dependency from both sides. Both guest-mcp and owner-plane build
  the broker; owner-plane retains hub and restore-authenticator builds. The
  combined preparation sequence has a documented scoped Clippy line allowance.
- `xtask/src/itest.rs`: retained both dispatches and the union of usage entries,
  plus the tenant generator test. Neither input commit contains a t3-access suite;
  no existing suite was removed.

Integration checks and changes:

- The fixed, root-peer-checked node tenant socket and its sandbox settings are
  unchanged from the reviewed source. Broker identity is still cached before
  mutex construction; the 30/workspace/minute rejection still precedes action
  I/O. Tenant and proxy code are unchanged from `2908039`.
- Tenant paths still write only bounded untrusted `TenantRequest` observations,
  never `Approval` rows. The hub queue transports node-issued canonical operations
  and does not consume these ledger observations; a pending tenant response does
  not populate or bypass that queue. Host-owned resolution remains required.
- Added the full P4T3 panic check in the shared tenant capture function, before
  pruning, budget work or Incus I/O, under the existing workspace lock. Active
  marker, fallback, broker revocation, nft fence, or failed broker/nft query
  refuses a tenant checkpoint. Existing resume guards remain in force. A scoped
  Clippy allowance keeps the capture ordering together.
- Added `tenant_checkpoint_refuses_every_panic_barrier_before_capture`, covering
  both files and independent broker/nft states and query failures through the
  workspace entry and shared capture path, with no snapshot records created.
  Owner-plane's real-node bench script also asserts tenant checkpoint refusal
  after hub panic.
- Guest-mcp and owner-plane fixtures now start the broker on loopback before
  lifecycle admission requires its panic status. Guest-mcp rebinds to the guest
  bridge after creation; owner-plane needs only loopback. Owner-plane starts
  the current fixed tenant socket before broker identity initialization.

Validation on this host:

- `mise run install`: passed with the frozen lockfile.
- `cargo test -p veg-guest -p veg-broker -p veg-node -p veg-common --features veg-common/authz`:
  passed, 221 tests, zero failures; `/tmp/vob-t5-restack-targeted.log`.
- `mise run deny`: passed, advisories/bans/licenses/sources all OK;
  `/tmp/vob-t5-restack-deny.log`.
- `python3 templates/ubuntu-26.04/test-agents-md.py`: passed, one test.
- `bash -n xtask/itest/owner-plane.sh xtask/itest/guest-mcp.sh`: passed.
- Python AST parsing of `templates/ubuntu-26.04/test-input.py`: passed.
- `cargo fmt --all` and `git diff --check`: passed.

The first full gate was started before conflict resolutions were staged; its
index-based Markdown link check stopped it. The next attempt caught the combined
functions' Clippy line limits; both are resolved. Final full-gate results are
recorded below.

Real-unit `cargo xtask itest guest-mcp` and `cargo xtask itest owner-plane` remain
for the ProBook bench. No Incus integration run, browser/phone passkey flow,
SSH, credentials, pushes, PRs or remote jobs were performed. Full-agent task-token
provisioning/discovery remains the documented follow-up. Draft PR description:
`/tmp/vob-t5-restack-pr.md`.

Final full gate: **passed**, exit 0, 130.01 seconds:

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 mise run check
```

Log: `/tmp/vob-t5-restack-check-lowdisk-final.log`. All configured formatting,
Clippy, Rust/JS tests, typecheck, builds, Rust/JS licence, link and script gates
passed. Existing duplicate-dependency and Biome issue-file symlink warnings are
nonfatal.

The default-profile attempt (`/tmp/vob-t5-restack-check-pass.log`) exhausted the
shared home filesystem during compilation and caused a test SIGBUS. Only this
checkout's generated target directory was cleaned (`cargo clean --target-dir
/home/lode/.t3/worktrees/vegetableos/t3-e07ae315/target`, 7.8 GiB removed). Debug
symbols and incremental compilation were disabled only through command-local
variables; no repository build settings changed. The first reduced-disk run was
interrupted by an instruction update; the final run above completed successfully.
No other checkout's artifacts or processes were touched. At completion the home
filesystem had about 2.5 GiB free; generated local build output remains reusable.

## Restack review remediation (parent)

- **Medium 1, the tenant panic test did not prove the guard:** `tenant_checkpoint_refuses_every_panic_barrier_before_capture`
  now asserts the guard's exact refusal (`node panic containment active; passkey thaw required` for broker or nft
  containment, the query error when either is unavailable) from both `capture` and `ws::run`, plus a positive control
  where every state is clear and the call gets past the guard.
- **Low 2:** `xtask/itest/owner-plane.sh` now requires the guard's own `passkey thaw required` refusal text (not a Rust panic or any non-zero exit; verified at the
  next bench run).
- **Nit 3:** restored the blank line before "Tenant requests are observations".

## Review rounds

- Opus command form: `claude -p "<OPUS template>" --model opus`; skills per the plan's `OPUS(#VOBP4T5; ...)` line: `code-review`, `security-review` (the raw outputs also apply the tdd criteria); focus: tenant scoping, absence of fleet capabilities.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T5.round1.opus.txt) | NOT CLEAN (2 high, 2 medium, 5 low) | the broker's systemd sandbox broke the node path and silently changed the node identity; a guest could use `checkpoint` to evict the owner's restore history; ledger amplification; unbound publish approval rows |
| Opus 2 | [`round2`](VOBP4T5.round2.opus.txt) | NOT CLEAN (2 medium, 3 low) | node identity lookup ran on every tenant request before the rate limit; checkpoint ran under a sandbox nobody had tried (LVM under `ProtectSystem=strict`) |
| Opus 3 | [`round3`](VOBP4T5.round3.opus.txt) | **CLEAN REVIEW** (at `2908039`) | none blocking; only the guest-mcp bench itest left; a few record and unit notes |
| Restack | [`restack`](VOBP4T5.restack.opus.txt) | NOT CLEAN (1 medium, 1 low, 1 nit) | restack was faithful, but the new panic test still passed with the guard removed; bench assertion accepted any failure |
| Restack 2 | [`restack2`](VOBP4T5.restack2.opus.txt) | NOT CLEAN (1 nit) | medium and low fixed; the bench grep for `panic` was still loose enough to match a Rust crash message |
| Restack onto #VOBP3T6 | [`VOBP4-restack-p3t6`](VOBP4-restack-p3t6.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | medium: the 3.2.0 template bump sat in #VOBP4T9 but belongs in this task (first change to what ships in the template); the high is in #VOBP4T9 |
| Rework | [`VOB-integration-r2`](VOB-integration-r2.opus.txt) | CLEAN REVIEW | the whole 3.2.0 bump now lives in this task's commit `6c13695`; the policy test at that commit was read, not run |

**Final verdict: CLEAN REVIEW** (Opus round 3, at `2908039`), with later work that is not covered by a CLEAN review of this task alone:

- The restack reviews (`restack`, `restack2`) were not CLEAN. The Medium and Low were fixed and checked in `restack2`; its remaining nit (bench grep) was fixed by the parent (the line now requires `passkey thaw required`) and not re-reviewed.
- The move of the 3.2.0 template bump into this task happened in the integration rework and was covered only by `VOB-integration-r2` (CLEAN), which could not run the policy test at `6c13695` and read it instead.

## Outstanding evidence

- `cargo xtask itest guest-mcp` on the ProBook dev bench through the real packaged units: sandboxed metrics and checkpoint, `lvs` under `ProtectSystem=strict` (does `/run/lock/lvm` exist, does LVM need `AF_NETLINK`), and a successful guest checkpoint with exactly one ready `tenant-*` record (round 2 N2, round 3).
- `cargo xtask itest owner-plane` on the bench for the tenant checkpoint refusal. As written it can only show the barrier-file refusal; to prove the broker and nft path, remove only the marker files and keep the broker revocation and nft fence (`restack2`).
- Fresh 3.2.0 template build and bench runs of guest-mcp and the other kept suites after the rework; `test_codex.py --binary` now applies a config with `mcp_servers`, so the no-fallback ptrace result needs a new run (`VOBP4-restack-p3t6`).
- Follow-up: delivering `VEG_TASK_TOKEN` into the guest at task start is tracked in the plan, not done here (round 1 L5).

**Confirmed:** the Phase 4 confirmation review ([`VOBP4-confirm`](VOBP4-confirm.opus.txt)) reviewed every change after the last clean round at this head and returned **VOBP4T5: CLEAN REVIEW**.

## Lock-lifetime fix after the Phase 3 merge

The full gate on the Phase 4 stack rebased onto the merged Phase 3 hit an intermittent failure in
`panic::tests::tenant_checkpoint_refuses_every_panic_barrier_before_capture` ("workspace operation already running").
GPT-6.1 Sol traced it to a production bug: `workspace::operation_lock` returned a bare `File`, relying on close to
release the advisory lock, and a subprocess spawned by another thread inherits that open file description between
fork and exec. Dropping the parent `File` in that window left the lock held, so an immediately following operation
was refused. On a node this would surface as a spurious "operation already running". The lock is now a guard that
unlocks explicitly on drop; the test's assertions are unchanged. A deterministic test models the child's shared
description with `File::try_clone()`. Stress repro: 10/10 failures before, 0/10 after; the full `veg-node` suite
passed 30 consecutive runs and `mise run check` passed. Details: the parent's handoff `/tmp/vob-p4-flake-handoff.md`
(summarised here). The Phase 4 confirmation round below covers this change.

Round 7 ([`VOBP4-confirm.round7`](VOBP4-confirm.round7.opus.txt)) reviewed the lock-lifetime fix: **VOBP4T5: CLEAN REVIEW**.

**Final verdict: CLEAN REVIEW** (round 7, at `99241d9`).

## Bench evidence: which tree ran what

- **Bench run 2** (ProBook head `77ece8e`) ran Phase 3 without #VOBP3T6, plus Phase 4 T1–T5 and 23 `bench:` commits:
  `IT pool`, `IT egress`, `IT restore`, `IT owner-plane`, `IT guest-mcp`, `IT workspace` and `IT containment-1` passed.
  The product fixes that run needed are now in #VOBP4T10; the remaining harness-only commits land in #VOBP5T6.
- **Bench run 3** (ProBook head `9cc5e13`, the integrated Phase 3–5 tree) passed the installer suite S1–S19 and
  `IT pool`, then ran out of disk before the other suites.
- **Still owed:** these suites on this exact Phase 4 tree (with #VOBP4T10, without the #VOBP5T6 harness commits). They
  wait for the ProBook disk cleanup; the phase gate record tracks them.
