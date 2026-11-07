# #VOBP9T100 — Workspace creation council

Branch: `vob/p9/t100-workspace-creation`, based on `c59516b1`.
Implementer: GPT-6.1 Sol in T3 Code. Reviewers: three independent GPT-6.1 Sol
counselors at high reasoning effort, as explicitly requested by the owner.
Delivery PR uses this task branch. No deployment is claimed by this record.
The final Opus reviews and their reviewed code SHA are recorded below.

## Change

Workspace creation exposes custom and single-workspace sizing. CPU, memory and
workspace disk have proportional allocation bars, textual availability, remaining
capacity and visible bounds. Single-workspace mode uses all available capacity
after host reserves, shows fixed sizes and explains its exclusive-machine rule.
Machine context, naming rules, T3 tunnel risk, SSH alternative, passkey review and
stopped creation are visible.

The node computes presentation capacity using its existing reserve-adjusted,
all-project VM accounting and storage admission calculation. Both custom and
single-workspace admission now recheck CPU/RAM during preparation and application.
Stopped VM commitments count. Unavailable capacity gets sanitized recovery reasons;
failed refreshes mark cached figures stale and block submission until recovery.

## Council review

Rounds: 3. Overall scores below are reported by each counselor; the stopping
criterion is every individual aspect at least 8.5, not an overall average.

| Delegate | Round 1 | Round 2 | Round 3 |
| --- | --- | --- | --- |
| Sol counselor 1 | 6.4/10 | 8.4/10 | 8.7/10 |
| Sol counselor 2 | 6.4/10 | 8.4/10 | 8.7/10 |
| Sol counselor 3 | 6.1/10 | 8.3/10 | 8.67/10 |

### Final aspect scores

| Aspect | Counselor 1 | Counselor 2 | Counselor 3 |
| --- | --- | --- | --- |
| Capacity and limits | 8.8 | 8.9 | 8.8 |
| Single workspace and exclusivity | 9.0 | 9.0 | 8.9 |
| Resource semantics and reserves | 8.7 | 8.8 | 8.7 |
| Machine context | 8.8 | 8.8 | 8.8 |
| Visual hierarchy | 8.5 | 8.5 | 8.5 |
| Form usability | 8.6 | 8.6 | 8.6 |
| Validation and recovery | 8.5 | 8.6 | 8.6 |
| Safety, approval and T3 risk | 9.0 | 9.0 | 8.8 |
| Accessibility | 8.5 | 8.5 | 8.5 |
| Mobile usability | 8.5 | 8.5 | 8.5 |

All three final verdicts: all ten aspects meet 8.5; no remaining blocking issues
within scope. Nonblocking observations: generous spacing and long mobile scrolling;
a legend remains visible without charts during measurement failure; some recovery
copy mixes refreshing and reopening the form. These do not change the threshold.

Round 1 found hidden limits, weak single-workspace discovery, missing capacity
semantics, separated checkbox labels and missing mobile evidence. Round 2 found
contradictory selection styling, custom admission using hardware totals and
unexplained/stale availability failures. Round 3 verified the fixes against source
and screenshots, including switching modes in both directions.

## Validation

Host: `db-xps-02`; checkout: `/home/lode/.t3/projects/vegetableos`.

- Final `mise run check`: exit 0, 124.38 seconds, including 327 UI tests.
  Local log: `/tmp/vegetableos-t100-check-r3.log`.
- Focused UI regression: 47 start-work tests pass, including refresh failure and
  recovery retaining the workspace name, meter updates and whole-mode submission.
- Rust regressions pass for competing/stopped allocations and sanitized capacity
  errors. Existing whole-machine tests also pass.
- T3 shared preview at `http://localhost:4189/workspaces`, using the credential-free
  screenshot harness. Desktop 1440×1900 and mobile 390×844. Verified meter changes,
  selected-card styling both ways, keyboard radio navigation, no horizontal
  overflow, stale refresh warning/block/recovery, storage error then approval
  handoff, and reserved-machine blocking. No framework error overlay observed.
- No real provisioning, passkey execution, production deployment or full
  screen-reader validation. Reviewers inspected screenshots and source but did not
  independently execute the reported gate.

Screenshots are local T3 artifacts, not redistributed repository fixtures. Final
custom/single examples under `/home/lode/.t3/userdata/browser-artifacts/`:

- `browser-screenshot-localhost-mw5om877-6bba07f7.png` — custom.
- `browser-screenshot-localhost-mw5om8p9-3d524e76.png` — single workspace.
- `browser-screenshot-localhost-mw5om9pf-63ed01e7.png` — return to custom.
- `browser-screenshot-localhost-mw5omjef-020d2369.png` — stale refresh warning.
- `browser-screenshot-localhost-mw5omjy3-050c1d9c.png` — unavailable measurement.
- `browser-screenshot-localhost-mw5omzps-c15b67e9.png` — mobile resource layout.

## Opus delivery review

Reviewer: Claude Opus 5.5, high effort, via T3 Code `delegate_task` with
`providerInstanceId=claudeAgent`, `model=claude-opus-5-5`,
`options={effort:high}`, `role=review`, `mode=async`. No shell Claude command was
run: T3 orchestration requires the provider delegate tool. Named skills:
`code-review` (independent Standards and Spec axes) and `ponytail` (full).
Both reviewers were read-only and wrote no implementation.

Base: `c59516b1`. Initial reviewed code: `15a71f67`. Final reviewed code:
`ddf05b9d17ab64c57269e8dbc8a5c4909783f494`. The subsequent amendment only records
this review; the reviewed production and test code is unchanged.

### Initial findings

Spec axis: **CLEAN REVIEW**. Standards axis: **NOT CLEAN**, H1 blocking.
Status polled `whole_machine_size`, which took the exclusive pool operation lock
through `run(admit)`. This could cause an overlapping already-approved creation,
snapshot or runner admission to fail immediately with a busy-lock error.

Resolution: status now uses advisory `available_workspace_size` →
`storage_projection(None)` → bounded read-only `lvs` → shared report parser.
The advisory path never takes the pool operation lock. Authoritative workspace,
snapshot, runner and whole-machine preparation paths retain `storage_size` →
`run(admit)` and its existing lock, device checks and pool validation. Advisory
values cannot authorize an operation. The shared projection keeps the data and
metadata thresholds and publisher reserves.

A parser regression checks maximal sizing, malformed reports and the 85% data
and metadata boundaries while an operation lock is held. This is not a hardware
integration test and does not alone establish the wrapper's lock-free call path;
both Opus reviewers verified that path in source.

### Final recheck verdicts

- Standards: **“CLEAN REVIEW: Standards axis, #VOBP9T100.”** H1 resolved; no
  remaining blockers. Read the full diff plus the lock-fix delta at the exact
  final reviewed code SHA.
- Spec: **“Spec review for #VOBP9T100: CLEAN REVIEW”**. Owner requirements still
  satisfied; authoritative admission is not bypassed.

Accepted nonblocking notes: conservative custom CPU commitments prevent new
workspace overcommit; missing fixed VM limits fail closed; advisory `lvs` can
wait for LVM's own VG lock until the existing timeout; some copy/legend redundancy
remains. The parser regression name describes intent more broadly than it proves.
Start messages outside creation use polite status announcements. These notes do
not change the clean verdicts or the final council aspect scores.

Final validation after H1: `mise run check` exit 0, 121.37 seconds, including
327 UI tests. Log: `/tmp/vegetableos-t100-check-opus-fix.log`. The focused
`advisory_storage_projection_works_while_operation_lock_is_held` regression passed.
The initial pre-commit attempt found a precision-loss cast in that test; it was
fixed before the passing recheck, gate and final reviewed code commit.
