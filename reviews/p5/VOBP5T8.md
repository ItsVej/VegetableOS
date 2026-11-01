# Review record: #VOBP5T8 (task tokens: first delivery, re-issue after restore, passkey-gated unpause)

- **Branch:** `vob/p5/t8-token-reissue`, started from `da709d4`, stacked on #VOBP5T7 (the restacked chain does not contain it yet: insert it between #VOBP5T7 and #VOBP5T9). Reviewed at `d946824` (round 1), `cc61d07` (round 2), `5c0d26a` (round 3) and `2caa038` (round 4, the branch tip). No PR was opened.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T8; ...)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: credential lifecycle, invariants 2 and 3.
- **Implementation:** GPT-6.1 Sol on `db-xps-02` (`/home/lode/.t3/worktrees/vegetableos/t3-83e48072`). After round 2 the task grew to include first token delivery on workspace start (the handoff's "Round 3" section), which round 3 reviewed.

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T8.round1.opus.txt) | NOT CLEAN (1 high, 2 medium, 4 low) | the guest-facing broker could write the owner passkey store; restoring a workspace with a paused task failed after rollback and a retry dropped that task; no node tests for the unpause preparation and apply; no Canopy control to unpause; clear-pause was not tied to a specific pause; node and broker timeouts disagreed; plaintext tokens stayed on disk |
| Opus 2 | [`round2`](VOBP5T8.round2.opus.txt) | NOT CLEAN (2 low, 1 nit) | all round 1 findings fixed; the paused-task poll took the node-wide workspace lock; the runbook said the passkey is required even for local root, which the broker does not enforce |
| Opus 3 | [`round3`](VOBP5T8.round3.opus.txt) | NOT CLEAN (1 medium, 4 low) | a failed start deleted the restored token map, so the documented recovery could not work; a dead restored token was delivered and the start reported success; start on a running workspace rotated and cut off the live token; delete failed when the broker was down even for an absent workspace; test gaps |
| Opus 4 | [`round4`](VOBP5T8.round4.opus.txt) | NOT CLEAN (1 low) | all five round 3 findings fixed; the repeat-start early return skipped network and T3 access setup, and could print "token unchanged" for a token that was dead after thaw or expiry |

Later rounds:

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 5 | [`round5`](VOBP5T8.round5.opus.txt) | NOT CLEAN (1 low, docs) | broker.md and codex-live.md still described the old repeat-start behaviour |
| Opus 6 | [`round6`](VOBP5T8.round6.opus.txt) | **CLEAN REVIEW** | docs fixed (parent) |
| Insertion 1 | [`insert`](VOBP5T8.insert.opus.txt) | NOT CLEAN (1 medium, 2 nits) | re-applying onto #VOBP5T7 dropped T7's pre-boot reservation guard; runbook reason; no Codex `env_vars` test |
| Insertion 2 | [`insert.round2`](VOBP5T8.insert.round2.opus.txt) | NOT CLEAN (1 low) | the restored guard also ran for running VMs, skipping revoke-and-stop |
| Insertion 3 | [`insert.round3`](VOBP5T8.insert.round3.opus.txt) | **CLEAN REVIEW** | guard runs only for a stopped VM |

**Final verdict: CLEAN REVIEW** (round 6 for the task, insertion round 3 for its place in the stack). The insertion moved the Codex launcher and config changes into `recipes/codex/` (from #VOBP5T2) with new digest pins.

## Outstanding evidence

- The Incus restore and guest-MCP drills on the ProBook bench (real broker control socket, old token 401 and new token 200, 0600 delivery file, real overrun pause cleared once by a passkey operation). Not run.
- A real browser or phone passkey ceremony through Access for the unpause approval. Not run.
- Round 4 notes: no test covers the running-workspace early return or the absent-workspace delete path (the bench drill covers them), and a fresh token issued for a dead binding stays in the broker if delivery then fails (harmless, expires within 24 hours).

## Implementation and remediation log

Written by the implementer. It is implementation evidence, not review approval.

### What was built

- Restore keeps its durable barrier, revokes old workspace bindings through the broker's root-only socket, issues replacements that keep scope and remaining lifetime, saves the map (mode 0600) for the host provisioner and leaves the VM stopped. Any failure keeps the barriers and reports blocked.
- `veg-node workspace take-broker-tokens` deletes and fsyncs the delivery file before returning its contents.
- `clear_pause` needs an exact `clear-pause` operation and a fresh passkey assertion, consumed by the node before a root-only relay to the broker. The operation names the pause's reservation ID, so a stale approval is rejected. Canopy lists paused tasks and prepares the approval.
- Round 3 scope: workspace start issues a 24-hour handle through the broker control socket and pushes it over Incus stdin into `/run/veg-task-token` (mode 0600, uid 1000). No token in argv, Incus config, cloud-init, environment or logs.

### Remediation

- Round 1 (amended to `cc61d07`): removed the broker's access to the authorisation store (image units back to the base); paused-task replacements; node tests; Canopy unpause control; pause-bound operation; 120 s node wait for mutations; token file removal on take.
- Round 2 (amended to `96ed3e3`): `paused-tasks` answers before the workspace lock and read-only broker requests have 5 s deadlines; the runbook scopes the passkey requirement to hub, bearer, Access and fleet MCP paths and trusts host root on the broker socket; the ledger records whether a clear came from the node relay or direct root.
- Round 3 remediation (amended to `2caa038`): a failed start keeps the restored map and live bindings; a dead restored binding falls back to a fresh token under the original task ID; a running workspace start returns "already running; token unchanged"; delete skips the broker for an absent workspace; lifecycle regression tests added.

### Validation (all on `db-xps-02`)

- Round 3 remediation: `mise run check` passed (68.96 s), `mise run deny` passed, targeted token, workspace and broker control-socket tests passed.
- Opus round 4 reran `cargo test -p veg-node -p veg-broker -p veg-hub -p veg-guest -p veg-common --locked --offline` (all suites passed). It did not run the Incus drill or the passkey ceremony.
