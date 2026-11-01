# Review record: #VOBP3T2 (model broker with reservation spend cap)

- **Branch:** `vob/p3/t2-broker`, stacked on #VOBP3T1 (`vob/p3/t1-ledger`, PR #31). Kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T2; …)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: reservation atomicity, crash recovery, token handling, credential confinement.
- **Implementation:** GPT-6.1 Sol (high reasoning) on `db-xps-02`, rounds 1-4 fixes by Sol.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T2.round1.opus.txt) | NOT CLEAN (1 high, 5 medium, 6 low) | revoking a task did not stop a running stream; Responses streams ending `incomplete`/`failed` were charged worst case; overruns clipped to the reservation; unauthenticated requests wrote trusted ledger records; slow clients could exhaust the workers; the unit could reach the hub key; Codex's normal request shape would be refused |
| Opus 2 | [`round2`](VOBP3T2.round2.opus.txt) | NOT CLEAN (3 medium, 5 low) | the pre-authentication header pool was shared node-wide; a 1024-token default output limit would cut Codex turns; denylist file confinement could fail open |
| Opus 3 | [`round3`](VOBP3T2.round3.opus.txt) | NOT CLEAN (4 low, 3 nits) | an unspecified bridge address listened on the LAN; a missing `workspace_dir` silently ignored restore markers; the header pool did not scale with the fleet |
| Opus 4 | [`round4`](VOBP3T2.round4.opus.txt) | NOT CLEAN (1 medium, 1 low, 2 nits) | `TasksMax=128` below the broker's own thread demand; IPv4-mapped addresses bypassed the bridge check |
| Opus 5 | [`round5`](VOBP3T2.round5.opus.txt) | **CLEAN REVIEW** | two optional nits (panic recovery is test-build only because release aborts; the listener binds the configured, not the canonical, address) |

## Final verdict

**CLEAN REVIEW** (Opus round 5, at `50ecc3d`).

## Follow-ups

- Optional round 5 nits: say in docs that release builds abort on a handler panic and systemd restarts the broker; bind the canonicalised listen address.
- Live Codex through the broker, the image build and containment-2 run in #VOBP3T6.

## Implementation and remediation log

Amends the original model-broker task commit on ledger parent
`8d9bb056120842841f1c142c9a735114d84a3fe8`. Ledger schema and migrations
remain unchanged. This records implementation evidence, not an independent
clean-review attestation. The parent owns the next independent review.

## Changes for the independent review

Paths below are repository-relative; line numbers identify the implementation.

| Finding | Change and implementation |
| --- | --- |
| High 1: in-flight revocation | `crates/veg-broker/src/proxy.rs:430` checks the binding on every event/read; `proxy.rs:567` checks every second and shuts down the request's dedicated upstream agent, including silent sockets. Token and workspace invalidation both apply. Interrupted streams commit worst case. |
| Medium 2: terminal events | `crates/veg-broker/src/proxy.rs:493` treats completed, incomplete and failed Responses events as terminal, forwards them, settles reported usage and ends chunking cleanly. |
| Medium 3: overruns | `crates/veg-broker/src/lib.rs:535` records actual usage without clipping, emits `UsageOverrun` and revokes task bindings. Replay derives the pause from reservation history, closing the crash window before token persistence. |
| Medium 4: unauthenticated writes | `crates/veg-broker/src/proxy.rs:122` authenticates before reading bodies or making ledger decisions. Invalid tokens return generic 401, with only an identity-free rate-limited log. Identity comes from the token; guest task/workspace headers are ignored. The main worker error path no longer writes fabricated ledger identities. |
| Medium 5: slow clients/timeouts | `crates/veg-broker/src/frontend.rs:40` bounds headers to 16 KiB and header/body reads to one ten-second deadline; bodies cap at 1 MiB. `src/main.rs:78` isolates bounded header readers from sixteen request workers. `src/lib.rs:410` limits concurrent requests per workspace (default 4), with HTTP 429 on excess. `src/proxy.rs:328` sets connect 10 s, idle-read 120 s, configurable total 1800 s. Downstream writes time out after 2 s. |
| Medium 6: unit reach | `image/rootfs/usr/lib/systemd/system/veg-broker.service:18` creates private broker-only state, restricts writes to it, mounts workspace markers read-only and hides the hub key/fleet state with optional-path prefixes. `crates/veg-broker/src/lib.rs:90` permits loopback or explicitly configured RFC 1918 IPv4 listeners. Operations docs reserve bridge listener/IPAddressAllow wiring for P3T4. Image assertions match the narrowed unit. |
| Codex compatibility | `crates/veg-broker/src/proxy.rs:66` and `proxy.rs:190` accept ordinary text/function/custom-tool and reasoning history, store:false, the encrypted-reasoning include, cache keys, text controls, service tier and client metadata. Missing output limits use a capped host default. Store:true and unknown includes remain refused. A realistic fixture is in `tests/fixtures/codex-responses.json`. |
| Low 7: stale temporary files | `crates/veg-broker/src/lib.rs:202` removes stale .new files under the process lock before exclusive creation; it does not follow stale symlinks. |
| Low 8: clock-independent replay | `crates/veg-common/src/ledger/mod.rs:197` adds a read-only actor query; `crates/veg-broker/src/lib.rs:270` replays every broker record, without timestamp filtering. |
| Low 9: dot-only IDs | `crates/veg-broker/src/lib.rs:155` rejects dot-only identifiers, including . and ... |
| Low 10: token retention/revocation | `crates/veg-broker/src/lib.rs:370` prunes expired tokens on writes. `lib.rs:396` and `lib.rs:400` revoke by hash or workspace/task. The root control socket exposes both. |
| Low 11: repeated scans | `crates/veg-broker/src/lib.rs:479` uses maintained task/day totals; startup rebuilds them and settlement updates them. Admission does not scan historical reservations. |
| Low 12: startup validation | `crates/veg-broker/src/lib.rs:228` validates the upstream origin and optional credential source before opening state or admitting requests, through `src/proxy.rs:543`. |
| Test gaps | `crates/veg-broker/tests/broker.rs:240` covers all terminal events and the Codex fixture; :291 covers unauthenticated flooding/identity/concurrency; :323 covers ongoing and silent stream revocation plus disconnects; :417 covers HTTP usage overruns. `tests/policy.rs:84` starts sixteen threads at a barrier, checks all quota dimensions and reconciles ledger totals; the no-op thread-id filter is removed. `src/main.rs:150` tests the control socket; :180 tests the worker pool against sixteen slow headers and a body deadline. Additional policy regressions cover overruns/restarts, stale files, expiry, IDs, listen policy and invalid upstream settings. `crates/veg-common/src/ledger/tests.rs:739` checks future-timestamp replay. |

## Codex source checked

Public `openai/codex` commit
`67f0994b532b8740f14b5b738af7b7b2a915b1d6`:

- `codex-rs/codex-api/src/common.rs`, especially `ResponsesApiRequest`.
- `codex-rs/codex-api/src/requests/responses.rs`.
- `codex-rs/protocol/src/models.rs`, especially `ResponseItem`.

No subscription credentials or live account were used.

## Validation

Executed locally on `db-xps-02`, Linux, in
`/home/lode/.t3/worktrees/vegetableos/t3-3ce502cf`:

- `mise run install`: passed; frozen lockfile, 175 packages reused, no downloads.
- `mise run check`: passed, including formatting, workspace Clippy, typecheck,
  Rust/JS tests, builds, dependency checks, Markdown links and script tests.
  Broker tests: 22 passed (2 binary/control/worker, 9 HTTP, 11 policy/helper).
  Two existing workspace tests remain ignored by their own annotations.
- `mise run deny`: passed; advisories, bans, licences and sources all OK.
- `sh -n image/checks/units.sh` and `git diff --check`: passed.

Existing non-failing warnings: Biome sees the image's broken absolute issue
symlink outside its target filesystem; cargo-deny reports duplicate dependency
versions. No unrelated warning cleanup or dependency changes were made.

No SSH, remote work, real credentials, pushes or PRs. No image build, systemd
sandbox boot, VM/nftables reachability or live Codex/subscription test was run;
those remain later integration evidence. No requested code fix was left open.

## Independent review round 2 fixes

Implemented locally on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-e36ecc76`, from `c50e2f7` on
`vob/p3/t2-broker-r2`. This is implementation evidence for the parent reviewer,
not a new independent clean-review attestation. No subagents were started.
The supplied brief references decision 47, but this base's conclusion ends at
46; no missing founder decision was invented or amended.

| Finding | Fix (repository file and line) |
| --- | --- |
| M1 | `crates/veg-broker/src/main.rs:82` sizes workers and the active-request cap from configured workspace capacity times workspace concurrency, bounded to 64; all saturation paths respond 503. `main.rs:159` limits header readers to 4 per peer by default and 32 node-wide, retaining slots through rejection writes. `main.rs:238` tests 36 slow-header connections from one peer while a distinct peer gets 200, peer-limit 503 replies and the global header bound; `main.rs:283` tests streaming-pool 503 replies. |
| M2 | `crates/veg-broker/src/proxy.rs:231` injects `max_output_tokens` from the host ceiling for Responses; chat retains its capped default. `tests/broker.rs:241` checks omitted-limit Codex requests with a deliberately lower chat default. `docs/operations/broker.md` sets both values in the example, explains incomplete reasoning turns and records the required CLIProxyAPI limit-handling check. |
| M3 | `image/rootfs/usr/lib/systemd/system/veg-broker.service:20` overlays fleet state/config with read-only temporary filesystems and binds only snapshots, broker.json and the optional broker upstream key read-only. StateDirectory supplies the writable broker state bind. No CLIProxyAPI auth directory is exposed. `image/checks/units.sh:122` asserts the allowlist. |
| L1 | `crates/veg-broker/src/proxy.rs:69` skips opaque tool parameter schemas (including their properties) and root client_metadata. Input history cannot evade the media filter merely by naming a key parameters. Unit regressions cover type/prompt/image/background properties and nullable type arrays. |
| L2 | `crates/veg-broker/src/lib.rs:297` reconstructs explicit pause-set/clear decisions and conservatively recovers an overrun if a crash preceded its decision record. `lib.rs:449` refuses issue while paused; `lib.rs:504` also blocks existing bindings. Replay no longer deletes paused bindings. `lib.rs:409` clears via a durable root-only control operation; Phase 4 must passkey-gate it. `tests/policy.rs:365` injects token-write failure after settlement and checks restart refusal without silent token deletion. The existing overrun test now verifies clear, fresh issue and a later restart. |
| L3 | `crates/veg-broker/src/lib.rs:103` accepts only loopback or the exact configured guest_bridge_address (10.231.0.1 default); policy tests reject other private/LAN listeners. No shared bridge constant exists on this base. |
| L4 | `crates/veg-broker/src/lib.rs:683` limits authenticated denial records to four per task per minute using monotonic time and counts all attempts in memory. Budget denials use the same path. `lib.rs:732` checks 100 denials produce four records and that the next window resumes logging. |
| L5 | `crates/veg-broker/src/lib.rs:598` settles/releases on a failed post-reservation decision write, then reports a storage failure; `proxy.rs:308` maps storage/admission failures to 503. `lib.rs:732` injects that exact failure, checks released ledger state and zero totals, then successfully reserves the full budget again. |
| Codex source | Re-fetched public main on 2026-10-31: still 67f0994b532b8740f14b5b738af7b7b2a915b1d6. Read ResponsesApiRequest, ResponseItem and codex-rs/tools/src/tool_spec.rs ToolSpec. `proxy.rs:98` adds local_shell, compaction variants, agent messages, configuration controls, client tool-search and web_search_call history/action types. ghost_snapshot is absent at this revision but accepted for legacy history. Docs list refused hosted web_search/media/image generation and access_programs and the matching template configuration. |

### Routing and control integration changes for #VOBP3T3

No route/upstream method signatures, credential injection API, ledger schema,
route enum, `proxy::handle` or shared-broker type changed. Config adds serde-defaulted
`guest_bridge_address`, `header_readers_per_peer` and `max_workspaces`; Rust Config
struct literals must supply them (Config::test already does). Responses without
an output limit now reserve and forward the host max_output_tokens ceiling.
CLIProxyAPI must preserve/enforce it or live routing must remain disabled.
Authenticated storage failures and node saturation now return 503.

The unit's only optional credential bind is
`/etc/vegetableos/broker-upstream.key`; configure credential_file to that file,
or change the file-specific bind to the P3T3 key location. Never bind CLIProxyAPI's
auth directory. A relay must preserve distinct guest peer addresses or it merges
header quotas. New root control command: `{"command":"clear_pause","task":"..."}`.
Pause set/clear records use existing Decision.detail, without a schema change.

### ureq source evidence

Installed source under
`/home/lode/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/ureq-3.5.0/src/`:
`agent.rs:194` explicitly documents interrupting response body reads;
`agent.rs:239` invokes pool shutdown. `pool.rs:96` upgrades registered live
transport handles (including checked-out connections) and shuts them down.
`unversioned/transport/tcp.rs:52` registers the handle;
`:74` calls TcpStream::shutdown with Shutdown::Both, and `:236` stores the socket
in an Arc shared with that handle. This explains why a silent mid-body read wakes
immediately; the named silent-upstream revocation regression also passes locally.

Public source references:
[Responses request](https://github.com/openai/codex/blob/67f0994b532b8740f14b5b738af7b7b2a915b1d6/codex-rs/codex-api/src/common.rs),
[history items](https://github.com/openai/codex/blob/67f0994b532b8740f14b5b738af7b7b2a915b1d6/codex-rs/protocol/src/models.rs),
[tool specs](https://github.com/openai/codex/blob/67f0994b532b8740f14b5b738af7b7b2a915b1d6/codex-rs/tools/src/tool_spec.rs),
[workspace configuration schema](https://github.com/openai/codex/blob/67f0994b532b8740f14b5b738af7b7b2a915b1d6/codex-rs/core/config.schema.json).

### Round 2 validation results

All commands ran locally in the round 2 checkout on `db-xps-02`:

- `mise run install`: passed, frozen lockfile; 175 packages reused, none downloaded.
- `cargo test -p veg-broker`: passed, 27 tests (2 library, 4 binary/control/ingress,
  9 HTTP, 12 policy), including
  `in_flight_revocation_silent_upstream_and_client_disconnect_commit_worst_case`.
- `mise run check`: passed on the final code (41.49 seconds), including Clippy,
  formatting, workspace tests/builds, JS checks, links, script tests and deny.
  The first run found three redundant-closure Clippy errors; these were fixed.
- `mise run deny`: passed independently; advisories, bans, licences and sources OK.
- `sh -n image/checks/units.sh` and `git diff --check`: passed.

Logs: `/tmp/vob-r2-test-final.log`, `/tmp/vob-r2-check-final2.log`,
`/tmp/vob-r2-deny.log`. Existing duplicate-dependency and image symlink warnings
remain non-failing. Existing ignored workspace tests retain their annotations.
No SSH, secrets, pushes, PRs, live subscription requests, image boot or VM/network
validation was performed. Unit assertions were updated and syntax-checked; the
actual systemd mount namespace remains image integration evidence.

## Independent review round 3 fixes

Implemented from `bd17cdb` on `vob/p3/t2-broker-r3`, locally on `db-xps-02`
in `/home/lode/.t3/worktrees/vegetableos/t3-42b80029`. The supplied round 3
review found four Low findings and three nits; this section records fixes,
not a new independent clean-review attestation. No subagents were started.

| Finding | Change and regression evidence |
| --- | --- |
| L1 | Startup rejects unspecified, multicast, loopback and IPv4 broadcast guest bridge addresses, even if they match the listener. Policy tests cover `0.0.0.0`, `::`, both loopback families, both multicast families and broadcast. |
| L2 | `open_owned` requires an existing real root/owner-owned workspace directory and real root/owner-owned ancestors, without group/other write access. Production `open` also requires `/var/lib/vegetableos/snapshots`, matching the systemd bind. Tests reject missing directories, files, symlinks, writable directories and production path mismatches. |
| L3 | Header capacity is `max_workspaces * header_readers_per_peer` (default 64), validated at startup as nonzero and at most 256. Streaming capacity is the exact product of workspace count and concurrency; zero, overflow and products above 64 are refused. Header tests exercise 64 readers across distinct peers; policy tests cover excessive/overflowing config and accepted boundaries. `issue` counts distinct workspaces with live bindings and refuses a new workspace at capacity. Tests cover additional same-workspace tokens, restart, partial/full revocation and expiry freeing capacity. |
| L4 | No routing change. The operations note still gates live P3T3 routing on CLIProxyAPI preserving/enforcing the injected `max_output_tokens` ceiling. |
| Release trust | Released reservation and decision records are host-decided and Trusted, including failed-admission releases. The injected failed-decision test checks the release tag and zero totals. |
| Recovered overrun | Replay appends a missing Trusted `UsageOverrun` / `overrun_pause_set` decision before admission when it infers a pause from settlement. Explicit pause/clear decisions resolve the pending recovery entry in ledger order. The token-persistence failure test checks exactly one recovered decision across repeated restarts, and that a subsequent clear remains effective. |
| Suppressed denials | On the next denial after the minute window ends, emit one Trusted `suppressed_denials_<count>` summary for the preceding window. It consumes one of the new window's four record slots. Tests check exact counts across two windows, including the summary's reduced allowance. An idle final window remains in memory; a shutdown can lose that pending summary. |
| Phase 4 control | Operations docs explicitly retain node-verified passkey gating for root-only `clear_pause` as Phase 4 work. |

### Round 3 interface changes

Config field names, upstream/route signatures, credential API, control command
shapes and ledger schema are unchanged. The new additive `Config::header_capacity`
helper supplies the ingress bound. `streaming_capacity` no longer silently caps
invalid configs; startup rejects them. `open` now enforces the bound snapshot
path; `open_owned` requires an existing safe directory. `Config::test` points
workspace_dir at the supplied existing fixture directory instead of a nonexistent
workspaces child. `issue` can now return `workspace capacity reached` (the root
control socket continues to return its existing generic error). New summary
values use the existing Decision.detail field. No dependency changes were needed.

### Round 3 validation results

All commands ran on `db-xps-02` in this checkout:

- `mise run install`: passed; frozen lockfile, 175 packages reused, none downloaded.
- `cargo test -p veg-broker`: passed, 29 tests (3 library, 4 binary/control/ingress,
  9 HTTP, 13 policy), including silent upstream revocation and client disconnects.
- `mise run check`: passed on final code (69.72 seconds), including formatting,
  Clippy, typecheck, workspace Rust/JS tests, builds, dependency checks, links and
  script tests. Initial gate runs caught test import-placement/qualification
  Clippy errors, fixed before the final run. Three ISO tests showed failures in
  the first interrupted run; all passed in the final gate. The isolated
  `cargo test -p veg-cli iso::tests::personalisation_is_deterministic_private_and_partition_only -- --exact`
  also passed. No ISO code changes were made.
- `mise run deny`: passed independently; advisories, bans, licences and sources OK.
- `sh -n image/checks/units.sh`, `node scripts/check-md-links.mjs` and
  `git diff --check`: passed.

Logs: `/tmp/vob-r3-test-final.log`, `/tmp/vob-r3-check-final2.log`,
`/tmp/vob-r3-deny.log`, `/tmp/vob-r3-iso-check.log`. Existing duplicate-dependency
and image symlink warnings remain non-failing. Existing ignored workspace tests
retain their annotations. The initial summary regression caught the ledger's
restricted detail syntax; summaries now use underscores, without a schema change.
No SSH, credentials, pushes, PRs, image boot, VM/network or live upstream account
validation was performed. P3T3 output-limit enforcement and Phase 4 passkey gating
remain documented integration work.

## Independent review round 4 fixes

Implemented from `1ab0596` on `vob/p3/t2-broker-r4`, locally on
`db-xps-02` in `/home/lode/.t3/worktrees/vegetableos/t3-198cba9f`.
This section records implementation evidence for the parent reviewer, not a
new independent clean-review attestation. No subagents were started.

| Finding | Change and regression evidence |
| --- | --- |
| M1: thread demand and failure | Set only `TasksMax` in the service to 512: main + control + 64 workers + 64 watchdogs + 256 header readers = 386, leaving 126 tasks of headroom. `image/checks/units.sh` asserts 512 and records the calculation. Both per-request sites use fallible `Builder::spawn`. A failed watchdog returns 503 before any outbound send and releases the reservation; a failed header spawn returns 503 and releases the peer/header slot without creating a reservation. Drop guards release active and header slots on unwind; workers catch handler panics and continue. Test-only thread-local failure hooks exercise both actual HTTP 503 paths, no upstream connection, zero reservation totals, restored request/workspace/header capacity, and active-slot cleanup after a panicking handler. |
| L1: mapped addresses | Canonicalise bridge and listen addresses before startup policy checks, and canonicalise both operands in `valid_listen`. Policy regression rejects mapped unspecified, loopback, broadcast and multicast bridges, alongside their native equivalents. |
| N1: summary rule | Count suppressed denials by their original rule. Emit one summary per suppressed rule rather than borrowing the next denial's rule. Summaries share the four-record task/window limit; excess summaries carry forward. Regression covers suppressed BudgetExceeded and PolicyDenied followed by InvalidRequest, while the existing two-window test retains its exact 96/97 counts. Pending idle-window summaries remain in memory and can be lost at shutdown, as before. |
| N2: overrun/pause trust | Live `UsageOverrun / overrun_pause_set` decisions are Trusted, matching recovery. Upstream-reported usage reservation records retain their existing Untrusted tag. Tests assert Trusted live pause-set and pause-clear records; the recovery test continues to assert exactly one Trusted recovered pause-set across repeated restarts. |

No ledger schema, dependency, routing interface or credential API changes.
The service diff is limited to `TasksMax`; the parallel P3T3 agent owns its
`PrivatePIDs` change. No SSH, credentials, pushes or PRs were used.

### Round 4 validation results

All commands ran on `db-xps-02` in this checkout:

- `mise run install`: passed with the frozen lockfile.
- `cargo test -p veg-broker`: passed, 33 tests (5 library, 6 binary,
  9 HTTP, 13 policy); final log `/tmp/vob-r4-test-final.log`.
- `mise run check`: passed (124.64 seconds), including formatting, Clippy,
  workspace Rust/JS tests and builds, dependency checks, links and script tests;
  log `/tmp/vob-r4-check.log`.
- `mise run deny`: passed independently; advisories, bans, licences and sources OK;
  log `/tmp/vob-r4-deny.log`.
- `sh -n image/checks/units.sh` and `git diff --check`: passed.

Existing duplicate-dependency and image symlink warnings remain non-failing;
Biome also reports informational template-literal suggestions in existing code.
Existing ignored workspace tests retain their annotations. No image/systemd
boot, real cgroup thread-exhaustion, VM/network or live account validation was
performed. Spawn failures were injected through test-only hooks. P3T3 output
ceiling enforcement and Phase 4 passkey gating remain integration work.
