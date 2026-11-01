# Review record: #VOBP5T4 (built-in resource monitoring and alerts)

- **Branch:** `vob/p5/t4-monitoring` (`65e40dc`), restacked on #VOBP5T1 as `vob/p5/t4-monitoring-r1` (`d932db4`) and `vob/p5/t4-monitoring-stacked` (`198dd87`); final restack `c67c73e`.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T4; ...)` line);
  skills: `code-review`, `tdd`, `ui-ux-pro-max`; focus: correctness of collection, retention, UI clarity. Round 2 says it applied the review skills by hand, without their sub-agents.
- **Implementation:** GPT-6.1 Sol on `db-xps-02`; no PR was opened.

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T4.round1.opus.txt) | NOT CLEAN (4 medium, 7 low) | a hostile guest could hide all VM metrics and raise false `stuck_vm` alerts, or make its node look offline; monitoring took over the node telemetry slot; the fleet MCP `metrics` tool was not delivered and the PR sat on the wrong parent |
| Opus 2 | [`round2`](VOBP5T4.round2.opus.txt) | NOT CLEAN (2 low): "not clean, but close" | M1-M4 and L1-L7 fixed; the new test fixture made the hub suite slow enough to expose flaky minute-window tests; stale review and docs text |
| Stack follow-up (T4 section) | [`VOBP5-stack-r2`](VOBP5-stack-r2.opus.txt) | NOT CLEAN: "the follow-up itself is clean, but the PR is not a CLEAN REVIEW until T5-L3 is fixed" | the fixture's write traps miss the `active` table that #VOBP5T5 adds, so the read-only proof for the `metrics` tool was incomplete (T5-L3) |

**Final verdict: CLEAN REVIEW** (confirmation [`VOBP5T4.confirm`](VOBP5T4.confirm.opus.txt), at `63b7841`): #VOBP5T4 is complete on its own; the `active` table and its write-trap fixture entry arrive together in #VOBP5T5.

## Outstanding evidence

- A T4 confirmation review (see above).
- Live ProBook Incus/LVM/mTLS evidence (`IT metrics`).
- Real browser and phone accessibility and layout checks for the monitoring page.
- Re-run the UI suite before merge (round 2 could not run it).

## Implementation and remediation log

Written by the implementer. It is implementation evidence, not review approval.

No PR was opened. This record documents remediation, not an independent approval.
The supplied round 1 review verdict was **not clean**; its invocation was not
provided to this implementation agent. Parent owns independent re-review.

### Round 1 remediation

- **M1:** replace comma splitting with a quoted OpenMetrics label scanner supporting
  escaped quotes, backslashes and newlines. Bad labels, identities and numbers skip
  their line; extra VM entries skip individually. Non-UTF-8 input drops only its
  line. Scrape-wide failure no longer creates missing-metrics flags. Hostile device
  fixture, long labels, invalid numbers and preserved neighbour tests cover this.
- **M2:** cap each guest value and saturate sums at `1e20`. Invalid workspace maps
  (including malformed JSON value types) drop independently on ingress with a counted
  diagnostic; shared sanitization also protects direct store ingestion. Host metrics
  stay strictly validated. Parser, shared schema and production-ingress regressions
  verify valid host/neighbour measurements survive.
- **M3:** use `POST /nodes/{id}/metrics`, with own-node authorization on the node
  listener. Keep `/telemetry` generic and preserve task/completion projections.
  Extend the authorization matrix and exercise both routes with the production store.
- **M4:** shipped fleet MCP `metrics` authenticates clients and validates the exact
  node before reading `Store::query` through `rollup::run`. Fleet clients have fleet
  read scope; workspace selectors and extra arguments are rejected.
- **L1:** broker spend failures omit spend while host collection proceeds. Nonblocking
  connect, a two-second overall response deadline and a 1 KiB response bound
  prevent a full socket backlog, a stalled broker or trickled bytes blocking a sample.
  A local socket-pair regression covers timeout and successful quota decoding.
- **L2:** persistent outage state emits one offline event and one recovery event per
  transition across restarts. Transition events bypass five-minute threshold dedup.
  Seven-day ageing clears nodes and associated liveness state before admission.
  Persistence, recovery, repeat-outage and cap-release regressions cover this.
- **L3:** host network totals include only physical sysfs `device` interfaces,
  excluding loopback, bridges, taps and veth links. Bench documentation states this
  policy; virtual uplinks are deliberately excluded too.
- **L4:** accessible extrema use actual values rounded to two fractional digits;
  percentage and PSI charts use 0–100. UI regression checks labels and SVG coordinates.
- **L5:** pool, memory PSI and quota meters carry alert thresholds (80, 10 and 90),
  low/optimum zero, and retain native meter semantics. Tests check threshold attributes.
- **L6:** hide measurement/node empty states and empty alert history on query errors.
  UI regression verifies unavailable measurements do not also announce no measurements.
- **L7:** SQLite open/register, ingest, maintenance and owner reads run on
  `spawn_blocking` under a dedicated database mutex, outside the async inbox mutex.

### Verification

All commands ran on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-881a29e6`:

- `mise run install` — PASS, frozen lockfile.
- `cargo test -p veg-hub -p veg-node -p veg-common --locked` — PASS:
  common 82 unit + 2 parity tests; hub 26 unit + 4 fleet tests;
  node 94 unit + 2 fleet tests; doc tests passed.
- `pnpm --filter ./apps/ui test` — PASS, 6 files / 28 tests.
- `mise run check` — PASS, exit 0, 47.13 seconds on the final run.
  Includes Rust/JS tests, formatting, lint, types, builds, dependency licences,
  advisory checks, generated API freshness, Markdown links and script tests.
- `mise run deny` — PASS: advisories, bans, licences and sources OK.
- `git diff --check` — PASS.

Earlier runs exposed route-test setup errors and new-test lint issues; all were
fixed before the passing full gate. Existing duplicate-dependency and Biome
notices remain non-failing. The amend runs the repository pre-commit gate too.

### Remaining evidence

Live Incus/LVM/mTLS image integration on the ProBook bench and real browser/phone
layout/accessibility remain unexecuted. No SSH, credentials, pushes, PRs or GitHub
writes were used. No remote work or cleanup is outstanding. Parent must obtain an independent clean review before merge.

### Restack and M4

Implementation branch: `vob/p5/t4-monitoring-stacked`, on `a2c178b`
(`#VOBP5T1`, clean), with `d932db4` cherry-picked. The only textual conflict
was `crates/veg-hub/Cargo.toml`: retain T1's bundled rusqlite 0.38 feature,
which supports both MCP state and monitoring. Auto-merges retain both routers,
startup paths, dependency locks and node commands. Finished the cherry-pick with
`git commit -C d932db4`; the exact task subject was preserved.

M4 is now implemented: authenticated fleet MCP `metrics` reads `Store::query`
for exactly the validated node through the existing blocking-pool helper. It
never invokes the node command relay; the obsolete node-side stub is removed.
Fleet client credentials grant fleet reads, without per-node ACLs; callers select
one exact node per request. Unknown nodes return empty results, and unavailable
monitoring fails closed. Guest-derived observations retain `trust: "untrusted"`.
The bounded store result keeps recent entries with an explicit `truncated` flag
when necessary to fit a 48 KiB JSON-escaped text budget inside the 64 KiB MCP cap.
MCP audit and rate state remain separate writes, as in T1.

Regression coverage uses a real SQLite store containing two nodes and a full
seven-day history, checks actual values, alerts, isolation and truncation, rejects
extra/write/SQL arguments, and installs a panic-on-relay sentinel. SQLite triggers
reject every INSERT/UPDATE/DELETE on all monitoring tables, and database bytes
must remain unchanged after calls. Existing authentication, revocation, admission,
panic and audit regressions remain in place. The runbook and MCP inventory now
describe monitoring reads; no owner OpenAPI route or schema changed in M4.

Validation runs locally on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-2e4c548d`. Results are recorded below
before the final amend. This section is implementation evidence, not independent
review approval. The parent still owns independent re-review. ProBook Incus/LVM/
mTLS integration and real browser/phone validation remain outstanding; no SSH,
pushes, PRs, credentials or GitHub writes were used.

Restack/M4 validation (all exit 0 on this host):

- `mise run install` — frozen-lockfile dependencies installed.
- `mise run check` — PASS, 115.77 s, full workspace gate including Rust/JS
  tests, build, types, lint, formatting, generated API freshness, dependency
  policy, Markdown links and scripts. Existing non-failing notices remain.
- `mise run deny` — PASS: advisories, bans, licences and sources OK.
- `cargo test -p veg-hub -p veg-node -p veg-common --locked` — PASS:
  common 84 unit + 2 parity; hub 31 unit + 4 fleet; node 97 unit + 2 fleet;
  doc tests passed. The M4 real-rollup/write-trap regression passed.
- `pnpm --filter ./apps/ui test` — PASS: 6 files, 28 tests.
- `git diff --check` — PASS.

Logs: `/tmp/vob-p5t4-stack-{install,check,deny,targeted,ui}.log`.

### Stack follow-up

The M4 fixture now inserts its seven-day, two-node dataset in one transaction
before installing write traps on all five monitoring tables. MCP integration
is shipped as described above. Accessible history values round to two fractional
digits. Final-stack commands and before/after timings are in the handoff; this
is an implementation note, not a fresh independent approval.

