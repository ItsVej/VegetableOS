# Review record: #VOBP8T3

- Branch: `vob/p8/t3-multinode`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `eefbe08f2ab9d11535c1051596b706d517ba0259`.
- Restacked reviewed SHA before review-record insertion: `5fbaec0be3f02cf294f7eb0f450a73d2605e1d0c` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

Live multinode deployment/adoption and telemetry, cross-node commands/approvals and panic, ledger aggregation, installed activation, systemd/socket/fence ordering, guest/LAN isolation and power-loss/restart drills. Hermetic multinode/adoption-spoofing passes do not establish hardware acceptance.

Integration changes and their independent review: [Phase 6–8 restack](../p8/restack-p6-p8.md).

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP8T3.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP8T3 (multi-node operation) in ItsVej/VegetableOS. Load and apply repository guidance (CLAUDE.md, AGENTS.md; invariants 1-4, 6) and the code-review, security-review and tdd skills directly (no subagents). Inspect only git diff c862c52 4665d57 (parents #VOBP8T1 0c30b22 and #VOBP8T2 c862c52 are CLEAN), the plan entry #VOBP8T3 in plans/beta-phased-plan.md, docs/adoption.md, docs/testing/multinode.md, the 'Handed to T3' and API-change sections of /tmp/vob-p8t2-handoff.md, and /tmp/vob-p8t3-handoff.md. Focus: cross-node authz (a node credential acts only as itself; a stolen node credential cannot call owner routes, act on or read another node, or approve; node identity binding from certificate SANs); approvals remain node-verified and are only forwarded; fleet MCP node routing (unknown/offline refusal, no replay, bounded queue, unknown outcomes); aggregation of telemetry, tasks and ledger exports (integrity, attribution, no cross-node leakage); node credential activation (key/cert match, issuer chain, validity, exact identity, atomic 0600 install, idempotent systemd units, hostname retry, Ready only from telemetry); first-boot hub adoption endpoint (LAN-only bind, nft ingress fence so guests never reach it, disabled without fleet media); the test-support feature hook not leaking into production builds; Canopy overview (display-only names, invariant 6, accessibility); test adequacy of IT multinode --hermetic. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --all-features --locked --offline', 'pnpm --filter ./apps/ui test', 'cargo xtask itest multinode --hermetic'. Report findings by severity with file:line. If none actionable remain apart from live runs, state 'CLEAN REVIEW apart from the live runs'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(cargo xtask itest multinode --hermetic)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T3.round1.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
The workspace test run is still in progress; I'll report once it completes.

# Independent review of #VOBP8T3 (`c862c52..4665d57`): not a clean review

The cross-node authorization holds up. A node's identity comes from its exact pinned client certificate, which is stricter than matching SANs. A node can only reach the routes for its own ID. The node listener has no owner routes. Approvals pass through the hub unchanged and the node verifies them. One finding is high severity: a fleet-wide panic can be held up for 15 minutes by one node. There are also four medium findings, so this is not a clean review.

## Validation (run on `db-xps-02`, in this worktree)
- `CARGO_INCREMENTAL=0 cargo test --workspace --all-features --locked --offline`: **passed**, exit 0. Every suite was ok, with 3 tests ignored that were already ignored.
- `cargo xtask itest multinode --hermetic`: **passed** (3 hub tests and 1 activation test). It ran without `CARGO_INCREMENTAL=0` because the prefixed command was refused permission.
- `pnpm --filter ./apps/ui test`: **passed** (12 files, 49 tests).

## High
1. **A fleet panic can be blocked for 15 minutes per node: `crates/veg-hub/src/api/mod.rs:371-372`, `crates/veg-hub/src/aggregate.rs:48`, `crates/veg-node/src/telemetry.rs:138-158`.**
   - `panic_fleet` awaits each node in turn, in `BTreeSet` order.
   - A remote panic only runs when that node next polls. The node agent's control loop runs one command at a time and does not poll while a command is running (up to 880 s).
   - Example: a node lost power 60 s ago. It still counts as "seen", so it is not offline. The panic waits the full 15-minute dispatch timeout before moving on to the next node, which may be the hub's own node.
   - It is the same when a node is busy with a long `start_task` or checkpoint: its panic queues behind that command.
   - The fleet MCP has the same problem. Its `panic_gate` is held for the whole relay.
   - Before this change, the local path ran panic straight away through `systemd-run`.
   - Fix:
     - Send to all nodes concurrently, with a short timeout just for panic.
     - Have the node agent take panic ahead of the queue, or run commands while it keeps polling.
     - Add a test with one node that is stale but still counts as online.

## Medium
2. **One bootstrap error stops the whole hub at boot: `vegetableos-hub.service:4` (`Requires=vegetableos-adoption-config.service`), `crates/veg-hub/src/bootstrap.rs`.**
   - With fleet media present and an owner registered, any `veg-hub bootstrap` error means `vegetableos-hub` never starts. That takes out Canopy, the owner API and node ingress. Errors include:
     - a bridge, bond or VLAN uplink with no `/sys/class/net/X/device`;
     - two default routes;
     - no global IPv4 address;
     - a missing or invalid `/var/roothome/.ssh/authorized_keys`.
   - Simply switching to `Wants=` would be unsafe. A stale `adoption.json` would then bring up the port 443 listener without the nft fence, because the fence is not kept across reboots.
   - Fix:
     - Make bootstrap delete `adoption.json` on any failure.
     - Have `start_adoption` check that the `veg_adoption` table is present before binding 443, and skip the listener if it is not.
     - Then use `Wants=`, so the failure only disables adoption.
3. **Raw node stderr now reaches the fleet MCP client with no size limit: `crates/veg-hub/src/fleet_mcp/mod.rs:338-339`.**
   - The P5T1 generic error message was replaced with the transport message itself. On the local node path (`api/mod.rs:243-249`), that message is the raw stderr of `systemd-run` and `veg-node control`, plus internal I/O error strings.
   - It reaches the agent without the 64 KiB limit that successful responses get.
   - Fix: map only the known safe messages ("unknown node", "node is offline", "outcome unknown; do not automatically retry", "node refused operation") and use a generic message for everything else.
4. **Every node request runs a 4-second mDNS browse: `crates/veg-node/src/telemetry.rs:54` → `fleet.rs:273`.**
   - Every `send` (control poll, telemetry, metrics, ledger) starts an mDNS daemon and browses for the full 4 s.
   - So control polls happen every 6 s or more rather than every 2 s, and every command takes longer.
   - Any extra `role=hub` advertisement on the LAN stops all reporting, so the node shows Offline.
   - Fix: cache the address that last authenticated over TLS, and rediscover only when a connection fails.
5. **Monitoring is sampled twice on remote nodes: `crates/veg-node/src/telemetry.rs:121`.**
   - The fleet agent calls `monitoring::run()` every 30 s, and the existing sandboxed `vegetableos-monitoring.timer` still runs every 60 s on any host with `local.json`.
   - Rollups and alerts get twice as many samples, and one copy runs outside the monitoring sandbox.
   - Fix: drop the call from the agent. The timer already covers it.

## Low
6. A node agent that is busy or stuck makes a failed operation look like a refusal: `telemetry.rs:145-155`. If `timeout` kills the command at 880 s, the hub reports 409 "node refused operation". The local path already behaved this way. Reporting it as "outcome unknown" would match the documented no-replay rule better.
7. Commands are picked in random order: `aggregate.rs:72`. Each poll takes the first match in a `BTreeMap` keyed by random hex IDs, not in arrival order. Two commands to the same node from different clients can run in the wrong order.
8. Activation does not check that the issued `node_id` belongs to this node: `activation.rs:24`. It checks that the SANs match `tls.node_id`, but not that `tls.node_id` equals `node-{own adoption fingerprint[..58]}`. That is the "exact issued identity" asked for in the T2 handoff. Payload digests are owner-approved, so this is defence in depth.
9. The ledger upload retries until every day exists: `telemetry.rs:161`. One missing export file makes the whole upload fail, so it retries every 60 s. Days already uploaded are sent again on each attempt.
10. Remote receipts issued before this change carry a `veg-hub.local` server certificate, so another node could impersonate the hub with one. The handoff already lists this for reissuance. Nothing is deployed yet, but the hub could refuse such clients.
11. Canopy's own row shows the internal ID as its display name: `api/mod.rs:587`. The hub's own row uses `name: id`, so its heading and the small text show the same raw ID. Invariant 6 and accessibility are otherwise fine: the names are display-only, the icon is `aria-hidden`, and status and alert roles are present.

## Test gaps
None of these paths has a hermetic test:
- The owner API approve and prepare flow forwarding to a remote node, including the node's verifier refusing.
- Fleet panic across a stale node.
- A second poll before the reply returning nothing (no replay).
- `bootstrap::run`, including its nft rule text and doing nothing without fleet media.
- The node agent's `serve` and `upload_exports`.

## Checked and found fine
- **Certificates:** remote server certificates use the node's own SAN, and the hub's private key never leaves it. Activation checks:
  - each key matches its certificate;
  - the issuer chain and validity period;
  - the certificate purpose;
  - exactly one SAN.
- **Credential install:** atomic 0600 write with a root-owned path check.
- **Ready state:** set only by telemetry from a node with an issued certificate, and Offline after 120 s, which also holds after a hub restart.
- **Ledgers:** stored per node from the authenticated identity and labelled untrusted.
- **Approvals:** a node cannot return an operation that names another node and get it approved (`op.node` is checked against the queue).
- **Command channel:**
  - unknown nodes get 404 and offline nodes 503;
  - the global queue holds at most 128;
  - a reply from another node is ignored.
- **Adoption endpoint:** binds to the LAN address only, and nothing listens without fleet media.
- **`test-support` feature:** with resolver 3 and the separate `-p` builds in the Containerfile, it stays out of production binaries.

Only items 1–5 need fixing before merge. Findings 6–11 and the test gaps are smaller follow-ups.

That was an old watcher timing out. The workspace test run had already finished and passed (exit 0) before it expired, so the review report above still stands.

The second background watcher was stopped when it hit its time limit. It could never finish on its own: its `pgrep -f` search matched the watcher's own command line. That doesn't change anything. The workspace test run had already completed and passed (exit 0), so the review report above still stands.
````

### Round 2

[Raw Opus output](VOBP8T3.round2.opus.txt).

```bash
claude -p "Round 2 confirmation of PR #VOBP8T3 (multi-node operation) in ItsVej/VegetableOS. Apply code-review, security-review and tdd directly (no subagents). Round 1 findings: /home/lode/.t3/vob-review-archive/VOBP8T3.round1.opus.txt (H1 fleet panic delayed by stale/busy nodes; M2 bootstrap failure stops hub; M3 raw stderr to fleet MCP; M4 per-request mDNS browse; M5 double monitoring; L6-L11; test gaps). Amended commit 3a57a20: review git diff 4665d57 3a57a20; notes under 'Round 1 remediation' in /tmp/vob-p8t3-handoff.md. Verify each fix (especially panic concurrency and pre-emption on the node agent, that the worker/poll split introduces no races or duplicate execution, the nft-table guard before binding 443, the safe-message mapping) and no regressions to cross-node authz. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --all-features --locked --offline', 'pnpm --filter ./apps/ui test', 'cargo xtask itest multinode --hermetic'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(cargo xtask itest multinode --hermetic)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T3.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not a clean review.** Round 2 found one high-severity regression and one low-severity finding. Every other round 1 item checks out.

## High

**1. The hub's own panic is now killed after 8 seconds: `crates/veg-hub/src/api/mod.rs:217-221`.**
- On the hub's own node, a panic now runs as a systemd unit with an 8-second runtime limit (`RuntimeMaxSec=8`, previously 900).
- `panic_node` needs much longer than that in the case that matters. It waits up to 60 s for the workspace lock (`crates/veg-node/src/panic.rs:405-418`). Only then does it freeze each VM, or fall back to force-stopping them all.
- Example: a checkpoint holds the lock and the owner presses panic. The barriers, fence and revoke steps run, then systemd kills the unit while it waits for the lock. The hub node's VMs are neither frozen nor stopped, and the force-stop fallback never runs.
- Remote nodes are not affected: their panic runs with the 880 s timeout (`telemetry.rs` `execute`), and only the hub stops waiting. Before round 1 the hub's own node had the same full budget.
- The 9 s response limit in `panic_nodes` (`api/mod.rs:388-399`) already keeps the fleet response quick. Dropping that future does not stop `systemd-run`, so the unit keeps running.
- **Fix:** put the panic unit back on a runtime limit of at least 60 s plus freeze time (or 900). Add a test that checks the panic unit's runtime limit is not shorter than the lock wait.

## Low

**2. The legacy-receipt guard does not catch legacy receipts, and the docs say it does: `crates/veg-hub/src/adopt.rs:260-266`, `docs/testing/multinode.md` (the "Legacy receipt reissuance" section).**
- The new check rejects a *client* certificate that contains `veg-hub.local`. Client leaves never contain that name, legacy ones included: `issue_named_leaves` always gives them the `<node_id>.nodes.vegetableos.invalid` SAN (`veg-common/src/tls.rs:86-90`).
- So the check only rejects the hub's own server leaf, and the client verifier's EKU check would probably refuse that anyway. A previously registered legacy node still connects.
- The real risk from round 1's L10 is a legacy node using its `veg-hub.local` *server* leaf to impersonate the hub to other nodes. The hub cannot see that. Discovery now also accepts several `role=hub` advertisements and uses any one that passes TLS, where before it failed closed (`adopt/fleet.rs:206-214`). That widens the same gap a little.
- Nothing is deployed, so this stays low. Either correct the doc sentence and rely on reissuance, or have nodes pin the hub's server leaf or key from the receipt.

## Round 1 fixes verified
- **H1, panic concurrency and pre-emption:**
  - The hub sends panic to all nodes at once (JoinSet, 9 s limit), and the dispatch wait for panic is 8 s.
  - Each poll on the hub hands out panic first, then the rest in FIFO order by `u64` sequence.
  - On the node, panic runs on its own thread, so a busy worker cannot hold it up. Ordinary commands go to one serial worker, as before.
  - The fleet MCP releases the panic gate before relaying.
- **No duplicate runs from the worker/poll split:**
  - `exchange` clears the command's args when it hands it out, so a command is handed out once.
  - A reply is cleared only after a successful send; a resend is harmless because the id is already gone.
  - A reply from another node is still ignored.
  - If a response is lost, the operation is reported as outcome unknown; it is never replayed.
  - Command results queue on an mpsc channel, one per poll.
  - The control endpoint answers immediately rather than long-polling, so the new 3 s read timeout is fine.
- **M2:**
  - Any bootstrap failure deletes `adoption.json`.
  - The 443 listener needs fleet media, plus a check through a fixed `systemd-run nft list table` that the `veg_adoption` table exists. The table is not kept across reboots, so it must come from this boot.
  - The hub unit now uses `Wants=`. The `0.0.0.0:9443` node listener was already unfenced on hubs without fleet media, so this is no worse than that existing case.
- **M3:** `safe_error` passes only the four known messages and replaces everything else. A test covers injected stderr.
- **M4:** the hub address is cached only after a successful TLS handshake, and discovery runs again when a connection fails.
- **M5:** the agent no longer calls `monitoring::run()`.
- **Lows:**
  - L6 (timeouts reported as outcome unknown), L7 (FIFO), L8 (activation and both adoption paths bind the issued `node_id` to the node's own adoption key) and L9 (ledger upload skips missing days and remembers acknowledged ones) are fixed.
  - L11: the hub's own row now falls back to the display name "This machine (hub)" (shown in the UI only, invariant 6).
- **Cross-node authorization:** no regressions. The exact-certificate principal, routes scoped to a node's own ID, and the `op.node` check are unchanged. The new prepare/approve forwarding test passes approvals through unchanged and shows the node's verifier refusing them.

## Validation (local, this worktree, read-only)
- `CARGO_INCREMENTAL=0 cargo test --workspace --all-features --locked --offline`: **passed**, every suite ok, with 3 tests ignored that were already ignored.
- `pnpm --filter ./apps/ui test`: **passed** (12 files, 49 tests).
- `cargo xtask itest multinode --hermetic`: **passed** (8 hub tests and 2 activation tests). It ran without `CARGO_INCREMENTAL=0` because the prefixed form was refused permission.

Nothing else was run. I made no file changes and no review record. Finding 1 needs fixing before merge. Finding 2 can be a fix to the doc wording.
````

### Round 3

[Raw Opus output](VOBP8T3.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP8T3 in ItsVej/VegetableOS. Apply code-review and security-review directly. Round 2 (/home/lode/.t3/vob-review-archive/VOBP8T3.round2.opus.txt) found H1 (hub-local panic unit killed after 8 s) and L2 (legacy-receipt doc claim). Review git diff 3a57a20 HEAD (crates/veg-hub/src/api/mod.rs, docs/testing/multinode.md). Check the local panic keeps its full budget while the fleet response stays bounded, and that the doc is accurate. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-hub --all-features --locked --offline'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP8T3.round3.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Verdict line (quoted):

> **CLEAN REVIEW apart from the live runs.**

Findings, reviewer-verified fixes and checks (verbatim):

````text
**CLEAN REVIEW apart from the live runs.**

Round 3 covered `git diff 3a57a20 HEAD`, which changes `crates/veg-hub/src/api/mod.rs` and `docs/testing/multinode.md`.

**H1 is fixed: the hub's own panic keeps its full budget.**
- Every local node command now runs with `RuntimeMaxSec=900`, panic included (`crates/veg-hub/src/api/mod.rs:45`, `:221`). That covers `panic_node`'s 60 s wait for the workspace lock plus the freeze or force-stop fallback (`crates/veg-node/src/panic.rs:405-418`).
- The fleet response is still bounded. `panic_nodes` wraps each node in a 9 s `tokio::time::timeout` (`api/mod.rs:388-398`).
- When that timeout fires, only the `spawn_blocking` future is dropped. The blocking thread keeps waiting on `systemd-run --wait`, and the unit runs in PID 1 either way. So the panic finishes, and the results tempdir is only cleaned up after the unit exits.
- The new test is a compile-time check, `NODE_COMMAND_RUNTIME_SECS >= 180` (`api/mod.rs:813`). It doesn't read the lock-wait constant from `panic.rs`, so the two could drift apart. That's only a nit, and it covers what round 2 asked for.
- `panic_node`, which panics one node, has no outer timeout for the hub's own node, so a stuck panic could keep its request open for up to 900 s. That was also true before round 1, so it isn't a regression.

**L2 is fixed: the legacy-receipt doc is now accurate.**
- `docs/testing/multinode.md:38-43` now says the hub can't spot legacy receipts from the client certificate and relies on reissuance. That matches the code: client leaves get the `<node_id>.nodes.vegetableos.invalid` SAN with `ClientAuth`, and only the server leaf carries `veg-hub.local` (`crates/veg-common/src/tls.rs:81-91`).
- The byte-match check in `crates/veg-hub/src/adopt.rs:260-266` is still there. It does no harm, and the doc no longer claims it catches legacy receipts.
- I couldn't check the sentence "No beta node was issued one" against the code. It agrees with round 2's statement that nothing is deployed.

**Security:** neither change widens anything. The node executable and arguments are still fixed, there's no new input from requests, and the cross-node authorisation paths are unchanged.

**Validation:** I ran `CARGO_INCREMENTAL=0 cargo test -p veg-hub --all-features --locked --offline` locally in this worktree. 80 passed and 0 failed. I made no file changes. The live multinode runs have not been done.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# #VOBP8T3 implementation handoff

SHA: 24be4c30476ca01591712796700a926fb18a386b
Parent: d732768d4cff4347f691454ed456a07e8899943c
Subject: #VOBP8T3: Aggregate fleet across nodes
Author: Lode Kennes <lode@lodekennes.com>
Host: db-xps-02, Linux. Work stayed exclusively in
/home/lode/.t3/worktrees/vegetableos/t3-249a0aee, branch vob/p8/t3-multinode.
No SSH, pushes, external credentials, delegates, additional worktrees or target copies.

Changes:
- Continued the previous session's uncommitted work; hub aggregates node telemetry,
  tasks, completions, monitoring and seven days of node-attributed nightly ledger
  exports. Bounded node-specific command polling routes owner/MCP operations;
  unknown/offline nodes refuse, with 120-second staleness and no automatic replay.
  Approvals are forwarded to the node's existing deterministic verifier.
- Canopy lists every machine with state, display name and icon; internal node IDs
  remain separate. Owner API schema/client regenerated for node/ledger listings.
- Root-only receipt activation validates both certificate/key pairs, fleet chain,
  validity and exact node SANs, atomically installs TLS 0600, and retries hostname.
  Boot/path units activate existing and newly committed receipts. Authenticated
  node agent reports independently of command execution; Ready requires telemetry.
  Console-adopted nodes can discover candidates without fleet media; TLS verifies
  the hub. Remote server leaves use their own identity, preventing hub impersonation.
- Installer/media-backed hub configuration selects the physical LAN address and
  installs nft ingress fencing before bootstrap. No fleet media means no listener.
- Cross-node authorization tests include production ingress, real TLS stolen-node
  credentials, owner/other-node/approval refusal, commands, aggregation and ledgers.
  A test-support-only node hook runs the real console listener; the hub's correct
  pairing-secret delivery checks its durable receipt and Delivered state.
- Committed once (9122f05 before rebase), then ran the requested rebase onto T2.
  Kept T2's public prepare view, separate credential IDs, per-machine delivery
  results and Delivering/Delivered/unknown semantics. Single final task commit.

Validation (CARGO_INCREMENTAL=0 exported for all Rust/mise runs):
- Before rebase: mise run check PASS, exit 0, 101.22 s;
  /tmp/vob-p8t3-pre-rebase-check-final2.log.
- Before rebase: mise run deny PASS; /tmp/vob-p8t3-pre-rebase-deny.log.
- Before rebase: cargo xtask itest multinode --hermetic PASS;
  /tmp/vob-p8t3-pre-rebase-itest.log (3 hub tests, 1 activation test).
- After rebase: mise run check PASS, exit 0, 133.53 s;
  /tmp/vob-p8t3-post-rebase-check.log. Full fmt/lint/typecheck/tests/build,
  cargo-deny, JS licences, Markdown links and script tests passed.
- After rebase: mise run deny PASS, exit 0;
  /tmp/vob-p8t3-post-rebase-deny.log.
- After rebase: cargo xtask itest multinode --hermetic PASS, exit 0;
  /tmp/vob-p8t3-post-rebase-itest.log (3 hub tests, 1 activation test).
- Staged Markdown-link check and diff whitespace checks passed. Final worktree clean.
  Initial gates caught lint issues and stale Ready/offline test fixtures; corrected.
  Existing ignored tests and nonfatal dependency/Biome notices remain.

Open questions / live-only:
- Installed two-node operation, actual systemd boot ordering and hostname retries,
  physical mDNS/DHCP, firewall packet probes from guests, hardware passkeys,
  nightly installed export timers and power-loss testing remain live-only.
  See docs/testing/multinode.md. Hermetic IT does not claim physical fleet proof.
- Remote receipts issued before T3 with hub-name server leaves require reissuance.
  Remote renewal/CA rotation still needs an owner-managed reissuance workflow.
- Command queue is bounded and non-durable; loss after dispatch has unknown outcome.
- No independent Opus review performed by this implementation child. No PR created.
- No active jobs or remote cleanup remain.

## Round 1 remediation

- Fixed concurrent fleet panic (8 s remote timeout, 9 s response bound), immediate local execution, independent node polling/command worker, panic priority, and MCP panic-gate release before relays.
- Added FIFO sequence IDs, no-replay coverage, timeout unknown-outcome reporting, strict MCP error redaction (including injected stderr), TLS-authenticated discovery cache/fallback, and acknowledgement-aware sparse ledger upload. Removed duplicate monitoring.
- Bootstrap removes stale adoption configuration on failure; adoption requires fleet media and the live nft table. The capability-limited hub checks nft through a fixed, read-only, short-lived systemd unit. Adoption-config is now Wanted rather than Required.
- Bound activation to the adoption fingerprint, refused legacy hub-name node leaves, documented reissuance, and supplied the hub display-name fallback. Added hermetic owner prepare/approve forwarding and node-verifier refusal tests, plus agent/export/bootstrap tests.
- On db-xps-02, in /home/lode/.t3/worktrees/vegetableos/t3-249a0aee, with CARGO_INCREMENTAL=0: mise run check PASS (139.01 s), mise run deny PASS, cargo xtask itest multinode --hermetic PASS (8 hub + 2 activation tests).
- Logs: /tmp/vob-r1-check-final-sandbox.log, /tmp/vob-r1-deny-final.log, /tmp/vob-r1-itest-complete.log. Full gate includes the node telemetry/worker/export tests.
- No SSH, push, credential access, additional worktrees, or delegated reviews. Installed hardware/systemd/firewall behavior remains live-only; no remote jobs or cleanup.
3a57a2085a7552577d9372ac29301018e6130592

## Round 2 remediation (parent)
H1: the local panic unit gets the full 900 s budget again (single NODE_COMMAND_RUNTIME_SECS); the fleet response stays bounded by panic_nodes' 9 s wait while the unit keeps running. Compile-time test asserts the budget exceeds the 60 s lock wait plus margin. L2: docs/testing/multinode.md corrected; the hub cannot detect legacy receipts and relies on reissuance. mise run check and itest multinode --hermetic passed locally.
````
