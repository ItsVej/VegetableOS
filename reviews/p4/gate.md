# Phase 4 gate record (#VOBP4T11)

- **Stack:** `vob-p4-owner-plane` on `master` (`2fbd394`, the merged Phase 3). #VOBP4T1–T10 are stacked PRs #40–#49,
  one commit each, linear. This record is #VOBP4T11 on `vob/p4/t11-gate`, stacked on `vob/p4/t10-bench-fixes` (#49).
- **Gate reviewer:** a fresh, read-only Claude Opus session (`claude -p … --model opus`, skills `code-review`,
  `security-review`, `tdd` applied directly) that wrote no code in this phase. GPT-6.1 Sol implemented every task;
  Claude Opus, in other sessions, co-authored the commits, ran every per-PR review and made the small fixes each record
  names.
- **Verdict:** **APPROVED WITH CHANGES** (run 1, [`gate-run1.opus.txt`](gate-run1.opus.txt)). Nothing blocking. Two
  High findings: H1 is fixed by #VOBP4T10 in this stack; H2 is recorded as a residual risk with a scheduled task. The
  other required changes are records, plan and documentation, made in this commit. **Approval covers merging code that
  ships disabled or owner-gated. It does not cover live owner-plane use before the bench suites run on this tree, nor
  live Codex (#VOBP5T11).**

## Per-PR Opus record

Command form for every row: `claude -p "<OPUS template>" --model opus`, with the skills in each task record.

| Task | PR | Head | Skills | Final Opus verdict | Head differs from that revision by |
| --- | --- | --- | --- | --- | --- |
| #VOBP4T1 | #40 | `a5e8a5a` | `code-review`, `security-review`, `tdd` | round 3 **CLEAN REVIEW** (`d845df4`) | restack only; chain-level reviews `VOBP4-restack-p3t6` (no finding against T1) and `VOB-integration-r2` (CLEAN) |
| #VOBP4T2 | #41 | `fbe5e14` | `code-review`, `security-review`, `tdd` | round 4 **CLEAN REVIEW** (`f474328`), conditional on bench and phone evidence | restack; bench-evidence note in the record |
| #VOBP4T3 | #42 | `19fa648` | `code-review`, `security-review`, `tdd` | round 6, then `VOBP4-confirm` **CLEAN REVIEW** of the later deltas (`5334830`) | bench-evidence note in the record |
| #VOBP4T4 | #43 | `28378e9` | `code-review`, `security-review`, `ui-ux-pro-max`, `design:accessibility-review` | round 3 **CLEAN REVIEW** | restack only |
| #VOBP4T5 | #44 | `e24cebe` | `code-review`, `security-review` | confirmation round 7 **CLEAN REVIEW** of the lock-lifetime fix (`99241d9`) | bench-evidence note and final-verdict line in the record |
| #VOBP4T6 | #45 | `7d83cdd` | `code-review`, `security-review` | round 2 **CLEAN REVIEW** (`73ef41d`) | restack only |
| #VOBP4T7 | #46 | `c24b8c3` | `code-review` | confirmation round 8 **CLEAN REVIEW** | review records only |
| #VOBP4T8 | #47 | `864f6ee` | `code-review`, `security-review`, `ui-ux-pro-max`, `design:accessibility-review` | round 4 **CLEAN REVIEW** | restack only |
| #VOBP4T9 | #48 | `e6f94c8` | `code-review`, `security-review` | #VOBP4T10 round 2 **CLEAN REVIEW** (covers the final capture control) | none |
| #VOBP4T10 | #49 | `9962324` | `code-review`, `security-review` | round 2 **CLEAN REVIEW** | none |

The Head column was checked against `git log origin/master..HEAD~1` and the `origin/vob/p4/*` refs.

## Findings and resolutions

| ID | Severity | Finding | Resolution |
| --- | --- | --- | --- |
| H1 | High | the hub's node-control path (`systemd-run --pipe`) fails under SELinux, so panic, thaw, templates and approvals fail from Canopy on the real image; the fix sat in the parked bench commits | fixed: #VOBP4T10 (`58f05ad` and the other Phase 4 product fixes), Opus CLEAN |
| H2 | High | `veg-hub` runs as root with `/var/lib/vegetableos` writable: on its own node a compromised hub could rewrite the owner pin or start any unit, contradicting beta-conclusion row 19 | recorded as a residual risk in `docs/owner-authorisation.md`; fixed by #VOBP6T6 (unprivileged hub, read-only pin copy, root socket-activated `veg-node control` with a fixed grammar) |
| M1 | Medium | `VEG_TASK_TOKEN` delivery into the guest had no task | #VOBP5T8 now also delivers task tokens at task start, before go-live (#VOBP5T11) |
| M2 | Medium | the configurator's signed-release download had no task | #VOBP7T5 (signed releases, offline Ed25519 key, in-browser verification) |
| M3 | Medium | bench-evidence statements disagreed across records | T2, T3 and T5 records now say which tree each run tested and what is owed |
| L1 | Low | the T9 capture's positive control counted any traffic from `10.231.0.1` | narrowed to TCP SYNs to guest port 22 (#VOBP4T9; confirmed in #VOBP4T10 round 2) |
| L2 | Low | `rotate-owner` shows only a hash of the new key | scheduled in #VOBP8T2 (hub and UI side of adoption): owner rotation shows the new key's RP ID and origin |
| L3 | Low | thaw recovers state before consuming the passkey | accepted: start stays blocked by the panic marker until `consume`; scheduled in #VOBP6T6, which reworks node control: a test asserts nothing resumes before `consume` |
| L4 | Low | the founder's last explicit kill-test sign-off was at 36.6%; the corrected 39.6% and the merged-history 38.0% were sent, not re-confirmed | accepted; the conclusion is unchanged and the record says "sent" |

## Completion criteria

| Criterion | Grade | Remaining |
| --- | --- | --- |
| Passkey owner plane end to end; node verifies pin, rpIdHash, origin, digest, single use, expiry | PARTIAL | node verification MET with negative tests; image run on this tree and a real phone passkey through Access after the `veg-xps-01` reinstall |
| UI shows the node's canonical action | MET (code) | phone recording with the row above |
| Panic and thaw work | PARTIAL | the SELinux defect is fixed (#VOBP4T10); `IT owner-plane` on this tree after the ProBook disk cleanup |
| Templates are passkey-gated | MET | — |
| In-guest MCP and AGENTS.md are live | PARTIAL | token delivery in #VOBP5T8; `IT guest-mcp` on this tree |
| Kill test 1 evaluated | MET | — |
| Every PR clean under Opus; gate approved | MET | this record |

## Owed before live owner-plane use

1. `IT owner-plane`, `IT guest-mcp`, `IT restore`, `IT egress`, `IT t3-access` on this exact tree (ProBook, after
   the disk cleanup the founder is asked to approve).
2. The founder's phone checks after the `veg-xps-01` reinstall: Access, passkey sign-in and approval, Web Push.

## This record's review

Claude Opus (`claude -p "<OPUS template>" --model opus`), skill `code-review`.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T11.round1.opus.txt) | NOT CLEAN (1 high, 3 medium, 3 low) | Head SHAs shifted by one row; no skills column; L2 and L3 owners not in the plan; #VOBP5T8 extended only in its title; residual-risk wording; reviewed SHAs dropped for T3 and T5 |
| Opus 2 | [`round2`](VOBP4T11.round2.opus.txt) | NOT CLEAN (1 medium, 2 low, 1 nit) | #VOBP8T2 changed only in its title and its structure broke; #VOBP5T8's Changed list named a missing file and omitted the digest vectors |
| Opus 3 | [`round3`](VOBP4T11.round3.opus.txt) | **CLEAN REVIEW** | every round 2 item fixed; nothing new |

**Final verdict for this record: CLEAN REVIEW** (Opus round 3).
