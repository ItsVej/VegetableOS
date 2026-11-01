# Review record: #VOBP4T7 (kill test 1 evaluation)

- **Branch:** `vob/p4/t7-killtest1`, stacked on #VOBP4T6.
- **Author:** Claude Opus (the parent), with the founder's sign-off. **Reviewer:** Claude Opus (`claude -p "<OPUS
  template>" --model opus`), skill `code-review`; focus: evidence sufficiency.

## Remediation after round 2

The extra-round arguments now add only rounds whose raw outputs were not committed (including #VOBP3T10 and
#VOBP3T11), so the review-round share is 76 of 192 (39.6%) instead of 74 of 202. The method says which reviews are
counted, the script uses `--no-renames`, validates its arguments and guards against division by zero. The founder's
re-confirmation was given knowing the proxy was over one third; the corrected figure is reported to the founder.

## Review rounds

- Opus command form: `claude -p "<OPUS template>" --model opus`; skill per the plan's `OPUS(#VOBP4T7; ...)` line: `code-review`; focus: evidence sufficiency. The raw outputs say both axes were done inline, not through the skill's sub-agents.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T7.round1.opus.txt) | NOT CLEAN (1 high, 2 medium, 2 low) | an unreported effort proxy (review rounds) was over one third; the phase table could not be reproduced; #VOBP1T7 was classified inconsistently |
| Opus 2 | [`round2`](VOBP4T7.round2.opus.txt) | NOT CLEAN (1 medium, 3 low) | Phase 4 review rounds were counted twice, understating the share; #VOBP3T10 rounds missing; method overstated its scope; the task record was missing |
| Opus 3 | [`round3`](VOBP4T7.round3.opus.txt) | NOT CLEAN (1 low, 2 nits) | eight of the 15 extra rounds are not shown in any task review record, though the method says they are; founder not shown to have seen the corrected 39.6%; the script accepts some bad arguments |
| Restack | [`VOBP4-restack-p3t6`](VOBP4-restack-p3t6.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | chain-level review of the restack onto #VOBP3T6; none of its findings name this task |
| Rework | [`VOB-integration-r2`](VOB-integration-r2.opus.txt) | CLEAN REVIEW | chain-level check of the rework; this task's subject unchanged, no finding against it |

**Final verdict: CLEAN REVIEW** (confirmation round 8). Round 3's Low is fixed: every round is now committed in its
task's record, so the tally runs on the merged history with no extra arguments.

## Remediation after round 3 and the Phase 4 confirmation review

The confirmation review ([`VOBP4-confirm`](VOBP4-confirm.opus.txt), round 4 for this task) found the reproducible
command cited commits that would not reach `master`. Fixes:

- `scripts/kill-test-1.py` accepts a task ID (`VOBP4T6`) and finds that task's commit by subject, so the command
  survives squash merges; it also rejects malformed and unknown extra-round arguments (round 3 N2).
- `kill-test-1.md` re-tallies on the rebuilt chain with no extras: 24.4% of lines, 31.4% of task commits, 38.0% of
  review rounds (merged history, 51 task commits including the #VOBP3T12 gate record) (first tally on `95e9c7b`: 25.0%, 32.7%, 39.6%; tag `kill-test-1-tally` keeps it reachable). The
  conclusion is unchanged; the review-round share is still over one third.
- A dated line records that the founder was sent the corrected and re-tallied figures on 2026-11-01 (round 3 N1).

## Final confirmation rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Round 5 | [`VOBP4-confirm.round5`](VOBP4-confirm.round5.opus.txt) | NOT CLEAN (2 low) | stale by-phase prose; the `kill-test-1-tally` tag did not exist yet |
| Round 6 | [`VOBP4T7.round6`](VOBP4T7.round6.opus.txt) | **CLEAN REVIEW** | prose, tag, script matching and record fixed |
| Round 7 | [`VOBP4-confirm.round7`](VOBP4-confirm.round7.opus.txt) | NOT CLEAN (1 low) | after the merged-history re-tally, the lines denominator did not match the script |
| Round 8 | [`VOBP4-confirm.round8`](VOBP4-confirm.round8.opus.txt) | **CLEAN REVIEW** | figures, prose and table match `scripts/kill-test-1.py VOBP4T6` |

**Final verdict: CLEAN REVIEW** (round 8).
