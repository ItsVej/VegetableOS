# Review record: #VOBP5T1 (fleet MCP with template-only task start)

- **Branch:** `vob/p5/t1-fleet-mcp` (round 1 commit `c7e1bfb`), parent `master`. Revised on `vob/p5/t1-fleet-mcp-r1` (`a2c178b`) and restacked as `6f68061`.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T1; ...)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: tool capability set, auth, template enforcement.
- **Implementation:** GPT-6.1 Sol on `db-xps-02`; the round 2 follow-up was made by the parent (Claude Opus).

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T1.round1.opus.txt) | NOT CLEAN (2 medium, 6 low), at `c7e1bfb` on `bf9258a` | the audit record did not say which workspace a call acted on; routing and containment claims (including panic bypassing the ordinary gate) had no tests; panic was blocked by audit failures and the rate budget; `revoke` succeeded for unknown names; bad bearer tokens could fill the ledger |
| Opus 2 | [`round2`](VOBP5T1.round2.opus.txt) | NOT CLEAN (1 low, 4 nits): "not quite a CLEAN REVIEW" | all eight round 1 findings fixed; a node response over 64 KiB was reported as rejected though the operation completed |
| Stack follow-up (T1 section) | [`VOBP5-stack-r2`](VOBP5-stack-r2.opus.txt) | **CLEAN REVIEW** (T1 section, `a2c178b` to `deb2d64`) | none; the injectable clock cannot be swapped outside tests and a minute-rollover test was added; round 2's L1 noted as already fixed and unchanged |

**Final verdict: CLEAN REVIEW** (`VOBP5-stack-r2`, T1 section, at `deb2d64`). That file's opening line says none of the three PRs
got a CLEAN REVIEW, but its T1 section is explicitly CLEAN REVIEW. Round 2's remaining Low was fixed by the parent (see
"Round 2 remediation") and is confirmed only by that stack review's note that it was already fixed. The chain rework
`VOB-integration-r2` (CLEAN) confirmed this task's subject unchanged; it did not review its content.

## Outstanding evidence

- Live deployment evidence, which the runbook and this record correctly do not claim: Access routing, workstation client setup, and ProBook Incus lifecycle, checkpoint and panic through the fleet MCP.

## Implementation and remediation log

Written by the implementer and the parent. It is implementation evidence, not review approval.

### Round 1 remediation

This is an implementation record responding to the independent review of
`c7e1bfb` on `bf9258a`, not a clean independent review verdict.

1. Tool admission and outcome audit details contain the validated node and
   applicable template/task identifiers. No raw argument text is recorded.
2. An injected node relay exercises real JSON-RPC `tools/call` requests through
   `rpc`: fixed arguments, response cap, node refusal, invalid tools, ordinary
   gate 429, panic through a checkpoint holding the ordinary gate, and audit
   failure after dispatch. Authentication tests cover Origin refusal. Node tests
   execute start_task for an unknown template and while panic is active.
3. The owner-plane test sends a signed service JWT without Authorization, so it
   exercises the owner JWT common_name rejection.
4. Authentication no longer requires a successful middleware audit before
   dispatch. Valid panic has an independent 600/minute client budget and gate;
   ordinary work retains 60/minute. Panic logs failed admission audits and still
   relays, then attempts its outcome audit. Tests exhaust the ordinary budget
   and break the audit database while a checkpoint holds the ordinary gate.
5. Revoke requires exactly one previously active token to change; unknown names
   and already revoked names fail. Both are tested.
6. Bad bearer-token audits are bounded per configured Access service identity
   and UTC minute in SQLite. Subsequent attempts increment a counter; the next
   observed window includes the previous suppressed count. Tests exercise a
   burst and summary rollover. No raw token enters the audit.
7. Individually oversized ledger rows become labelled markers retaining id and
   trust. Tests prove the next page advances to the following row.
8. Calls lacking an id are denied before any allowed admission audit.
   Post-dispatch audit failures retain the relay result and explicitly report
   auditFailed/operationCompleted. The runbook covers retry ambiguity and the
   valid-workspace scope of stop_task/checkpoint.

### Validation and remaining acceptance

Validation runs on db-xps-02 in the task checkout. Final command results are
reported in the handoff. Live Access routing and workstation client setup need
operator validation; Incus lifecycle/checkpoint/panic need the ProBook dev bench.
No hardware, browser, phone or remote-node transport evidence is claimed.

Final validation on db-xps-02:

- `mise run install`: passed with the frozen lockfile.
- `cargo test -p veg-hub -p veg-node --locked`: passed (24 hub unit tests,
  94 node unit tests, 4 node containment tests and 2 node fleet tests).
- `mise run check`: passed, including Rust/JS tests, formatting, lint,
  typechecking, builds, dependency policy, JS licences, links and script tests.
- `mise run deny`: passed; advisories, bans, licences and sources all clear.
- `git diff --check`: passed.

Earlier development runs exposed test-fixture permissions, payload grammar and
Clippy issues; these were corrected before the final passing runs. The full gate
also runs the oversized-row regression in veg-common. Existing ignored tests
remain ignored; no live acceptance work was performed.

### Round 2 remediation (parent)

- **L1 (round 2):** a completed but oversized node response now reports "operation was dispatched; do not
  automatically retry" instead of "Node rejected operation", matching the runbook; the relay test asserts the text.
  Nits N1-N4 (unknown-method audit label, the panic-limit boundary test, the suppression label name, budget use before
  the gate check) are accepted as is.

### Stack follow-up

MCP admission and denied-authentication minute windows now use an injected minute
clock. Tests pin the same minute for HTTP calls and direct budget checks, and
explicitly advance a window to check ordinary/panic resets and denial summaries.
The final stack handoff records 50 repeated runs of both former flakes under
parallel load and the full validation results. No independent re-review is claimed.

