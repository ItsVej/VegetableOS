# Phase 2 gate record (#VOBP2T11)

- **Stack:** `vob-p2-workspaces` on `master` (`b813d12`, the approved Phase 1 tip). #VOBP2T1–T10 are stacked PRs
  #17–#26, one commit each, linear. This record is #VOBP2T11, PR #27 on `vob/p2/t11-gate`, stacked on
  `vob/p2/t10-gate-fixes` (PR #26).
- **Gate reviewer:** a fresh, read-only Claude Opus session (`claude -p … --model opus`) that wrote no code in this
  phase (founder choice, 2026-10-29: "Sol implements, Opus reviews"). GPT-6.1 Sol implemented every task on the ProBook
  dev bench. Claude Opus, in other sessions, co-authored the commits, ran every per-PR review and made small fixes in
  #VOBP2T5, #VOBP2T7 and #VOBP2T10 (each recorded in that task's record).
- **Verdict:** **APPROVED.** Run 1: APPROVE WITH CHANGES, with two blocking containment gaps, fixed in #VOBP2T10
  (PR #26). Run 2: APPROVE WITH CHANGES, no blocking or code findings; its changes are the record and plan work in this
  commit. Phase 3 may start on the dev VM. Containment drill 1 is **PARTIAL**: the `veg-xps-01` run waits for hardware
  (below).

## This record's review

Claude Opus (`claude -p "<OPUS template>" --model opus`), skill `code-review`, per the plan's `OPUS(#VOBP2T11; …)` line:
the record is complete and accurate against git and the per-task records.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T11.round1.opus.txt) | NOT CLEAN (2 medium, 3 low) | T6 and T9 reviewed-SHA basis not supported by repo evidence; T1 skills disagreed with its record; T2 "differs by" wrong; one later gate still named Sol and Grok; no per-row command and verdict |
| Opus 2 | [`round2`](VOBP2T11.round2.opus.txt) | **CLEAN REVIEW** | every round-1 item fixed accurately |

**Final verdict for this record: CLEAN REVIEW** (Opus round 2).

## Runs

| Run | Reviewer | Revision | Verdict | Raw output |
| --- | --- | --- | --- | --- |
| 1 (2026-10-30) | Opus, fresh read-only session | `1ef7d89` (T1–T9) | APPROVE WITH CHANGES (2 blocking) | [`gate-run1.opus.txt`](gate-run1.opus.txt) |
| 2 (2026-10-30) | Opus, fresh read-only session | `1c70858` (T1–T10) | APPROVE WITH CHANGES (record and plan only) | [`gate-run2.opus.txt`](gate-run2.opus.txt) |

Both runs confirmed each task's final Opus `CLEAN REVIEW` against its PR head, reviewed the whole phase for
correctness, invariants, regressions, scope and tests, and graded the completion criteria and the week-2 milestone. Run 2
also checked every run-1 finding in the code.

## Review coverage

Every task ends in an Opus `CLEAN REVIEW`. Each head differs from the revision that review covered only as noted. All
per-PR reviews used the plan's OPUS template; the raw outputs sit next to each task record.

| PR | Task | Skills | Opus command | Final clean round | Verdict | Reviewed revision | Head | Head differs by |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| #17 | [T1](VOBP2T1.md) pool and admission | `code-review`, `security-review`, `tdd` | OPUS template | 2 | CLEAN REVIEW | `cf3617a` (inferred: the record's final evidence commit; head minus it is review files only) | `0a650a3` | review record |
| #18 | [T2](VOBP2T2.md) Ubuntu 26.04 template | `code-review`, `security-review`, `tdd` | OPUS template | 4 | CLEAN REVIEW | `4c60870` (inferred: Sol's final commit; head minus it is review files only; head `tools.json` hash matches round 4) | `46f63ad` | review record |
| #19 | [T3](VOBP2T3.md) runtimes | `code-review`, `security-review`, `tdd` | OPUS template | 2 | CLEAN REVIEW | `2f75d9f` | `ab2d0ca` | review record |
| #20 | [T4](VOBP2T4.md) containers, infra, security | `code-review`, `security-review` | OPUS template | 2 | CLEAN REVIEW | `f8f4741` | `9eea3a9` | review record |
| #21 | [T5](VOBP2T5.md) browser, documents, media, local AI | `code-review`, `security-review` | OPUS template | 4 | CLEAN REVIEW | `613c5e1` | `f823797` | review record |
| #22 | [T6](VOBP2T6.md) workspace lifecycle | `code-review`, `security-review` | OPUS template | 2 | CLEAN REVIEW | `6341b3a` (inferred in the repo: the record's evidence commit, and head minus it is review files only; the round-2 prompt named it, but prompts are not kept) | `b4750e5` | review record |
| #23 | [T7](VOBP2T7.md) instant worktrees | `code-review`, `tdd` | OPUS template | 6 | CLEAN REVIEW | `71387c9` | `4f4bcca` | review record |
| #24 | [T8](VOBP2T8.md) snapshots and restore | `code-review`, `tdd` | OPUS template | 2 | CLEAN REVIEW | `08f5165` | `c4ed2ba` | review record |
| #25 | [T9](VOBP2T9.md) containment drill 1 | `code-review`, `security-review`, `tdd` | OPUS template | 2 | CLEAN REVIEW | `5bd6766` (inferred in the repo: the record's evidence commit, and head minus it is review files only; the round-2 prompt named it, but prompts are not kept) | `1ef7d89` | review record |
| #26 | [T10](VOBP2T10.md) gate fixes | `code-review`, `security-review`, `tdd` | OPUS template | 4 | CLEAN REVIEW | `db15bc5` (VM suites at `9a8f170`) | `1c70858` | review record |

"OPUS template" is the plan's `claude -p "<OPUS template>" --model opus` command with the task's focus line. #VOBP2T1
used `security-review` in addition to the plan's `code-review`, `tdd`; #VOBP2T2 and #VOBP2T3 added `tdd`.

**Where VM evidence predates the clean revision:** T5 (the parent's launcher-filter fixes after `ed1e424`) and T7 (the
parent's package-discovery fix after `bdcde54`) were unit-tested only in their tasks. #VOBP2T10 then built the template
twice and passed the template and worktree VM suites on code whose file hashes match the head; they were not replayed at
`1c70858` itself. T10's containment, workspace and restore suites ran at `9a8f170`; the head adds only text, a comment
and one comment indentation.

## Findings and resolutions

| Finding | Source | Resolution |
| --- | --- | --- |
| Frames to reserved link-local MACs reached the node's own addresses past the fence | Run 1, blocking | #VOBP2T10: bridge `input`, inet `input` and `arp` drops on the `ws-*` taps; 30 of 42 cases escaped before, 0 after; 12 ARP cases blocked |
| Guest-to-host vsock untested; Incus guest API on | Run 1, blocking | #VOBP2T10 and **decision 44** (founder, 2026-10-30): Incus's own per-VM channel is the single exception to invariant 4, with `security.guestapi=false` pinned; scope proven (one `incusd` endpoint; 401/404 without a certificate; guarded reads refused with the VM's own; the node's hostname is disclosed) |
| T8 record overstated which binaries the restore suite ran | Run 1, should-fix | #VOBP2T10: the harness builds and verifies the binaries it stages; the record is corrected |
| vsock precondition did not fail closed; frozen-VM recovery; restore on a full pool; guest SSH generator; `veg-guest` provenance; T3 first-use wording; T5/T7 VM coverage | Run 1, should-fix | #VOBP2T10 (S2–S8); run 2 confirmed each in the code |
| Plan deviations not recorded; record PR numbers and reviewed SHAs; drill not marked PARTIAL | Runs 1 and 2 | This commit: the coverage table above; `containment-1.md` marked PARTIAL; plan amendments below |

## Completion criteria and week-2 milestone (run 2)

| Criterion | Grade |
| --- | --- |
| A project VM from the template, with no model access | MET WITH DEVIATION: `veg-node workspace create` as root (decision 32) |
| Toolkit tiers in `tools.json`, smoke-tested | MET: template 2.6.0, built twice, smoke passes, provenance verified |
| `IT worktree` on the btrfs workspace volume | MET |
| Clean and crash snapshots with expiry | MET |
| Restore passkey-ready, CLI-only until Phase 4 | MET WITH DEVIATION: `veg-node workspace restore`; target and admission checked before stop |
| Restore hashes match | MET |
| Containment drill 1: the guest reaches nothing | MET WITH DEVIATION (**PARTIAL**): dev VM only; decision 44 exception; `veg-xps-01` pending; inet FORWARD and output not isolated in the VM |
| Every PR clean under Opus; gate approval | MET with this record |

**Week-2 milestone: MET WITH DEVIATION.** Incus with LVM-thin and the template, a VM with no model access, no live agent
runs, clean snapshot and restore, and containment drill 1 on the dev VM. The hardware drill is pending.

## Deviations from the plan

- The node-local entry point is `veg-node workspace …` as root; the `veg` CLI is not shipped on nodes (decision 32), and
  `veg workspace`/`veg restore` only hand off to `veg-node` until the hub API (Phase 4). Plan #VOBP2T6 now says so.
- Branch names differ from the original PR order (`t5-browser-docs-media`, `t6-workspace-lifecycle`,
  `t7-instant-worktrees`, `t9-containment-1`, `t10-gate-fixes`, `t11-gate`); the plan now uses them.
- The drill lives in `xtask/itest/{containment-1.sh,containment.py,containment-channels.py}`, like the sibling suites,
  not `xtask/src/itest/containment1.rs`; the plan now says so.
- The remediation task #VOBP2T10 was inserted and the gate renumbered to #VOBP2T11.

## Plan changes in this commit

- **Gate reviewers:** from Phase 2 every gate is a fresh, read-only Opus session (process note and every later gate).
- **Phase 2:** PR order and parent branch names, the #VOBP2T6 entry point, the #VOBP2T9 files and pending hardware run,
  the #VOBP2T11 diagram.
- **Phase 3:** the items carried from this gate (below).
- **#VOBP5T3 Rakazo:** the founder's acceptance criteria (a team of agents that delegate, setup only from the dashboard,
  phone pairing by QR) and the deliberate `daemon.json` override for published ports.

## Pending and carried items

**Pending founder hardware:** containment drill 1 on `veg-xps-01`. No hardware runner exists yet; it must run from
prebuilt, hash-pinned artifacts with no checkout or build on the appliance, and prove the list in
[`containment-1.md`](containment-1.md): a real NIC and LAN peer, routed escape through inet FORWARD, the node's real
addresses, the output rules, the link-local, ARP and vsock cases, and the tap-master red test.

**Pending founder decision:** the template ships Google Chrome for Testing (Google's Chrome terms, with proprietary
components). Before any template distribution and the Phase 10 licence check, keep it or switch to
`chrome-headless-shell` or a Chromium build (run 2, F2).

**Carried to Phase 3** (also in the plan): test the fence's inet `input`, `forward` and `output` rules directly once
the broker and proxy exceptions exist; new broker credentials after a restore; a template-upgrade and
snapshot-compatibility path before the first template upgrade on a node; a workspace volume size option.

**Later:** #VOBP4T3's panic freeze must take the workspace lock; repeat the vsock scope proof after any Incus or template
upgrade and keep the `ws-*` tap prefix reserved; optional hardening from run 1 (Chromium launch-prefix switches,
`core.storage_buckets_address`, removing the drill's test routes before a hardware run).
