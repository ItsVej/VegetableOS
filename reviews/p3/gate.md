# Phase 3 gate record (#VOBP3T12)

- **Stack:** `vob-p3-broker` on `master` (`2e5e1e1`, the approved Phase 2 tip). #VOBP3T7, T8, T9, T1, T2, T3, T4, T5,
  T10, T11 and T6 are stacked PRs #28–#38, one commit each, linear, top `c9ea6d8`. This record is #VOBP3T12 on
  `vob/p3/t12-gate`, stacked on `vob/p3/t6-codex-live` (#38).
- **Gate reviewer:** a fresh, read-only Claude Opus session (`claude -p … --model opus`, skills `code-review`,
  `security-review`, `tdd` applied directly) that wrote no code in this phase. GPT-6.1 Sol implemented every task
  (on `db-xps-02` and the ProBook dev bench); Claude Opus, in other sessions, co-authored the commits, ran every per-PR
  review and made the small fixes each task record names.
- **Verdict:** **APPROVED WITH CHANGES** (run 1, [`gate-run1.opus.txt`](gate-run1.opus.txt)). Nothing blocking, nothing
  High, no invariant broken. Every required change is a record, plan or documentation change and is made in this commit
  (below). **Approval covers merging Phase 3 code that ships disabled. It does not authorise going live** (see
  "Go-live conditions").

## Per-PR Opus record

Command form for every row: `claude -p "<OPUS template>" --model opus`, with the skills named in the task record.

| Task | PR | Head | Skills | Final Opus verdict | Head differs from the reviewed revision by |
| --- | --- | --- | --- | --- | --- |
| #VOBP3T7 | #28 | `0573802` | `code-review`, `security-review` | round 2 **CLEAN REVIEW** (`b86ebd3`) | review records only |
| #VOBP3T8 | #29 | `08648f0` | `code-review`, `security-review`, `tdd` | round 3 **CLEAN REVIEW** (`3697059`) | review records only |
| #VOBP3T9 | #30 | `b6cd7b5` | `code-review`, `security-review` | round 4 **CLEAN REVIEW** (`c8842a8`) | the `overview.sh` FIFO cleanup its record names |
| #VOBP3T1 | #31 | `8d9bb05` | `code-review`, `tdd` | round 4 **CLEAN REVIEW** | see "Record corrections" (rebase onto T7–T9 only) |
| #VOBP3T2 | #32 | `b5a2a66` | `code-review`, `security-review`, `tdd` | round 5 **CLEAN REVIEW** (`50ecc3d`) | review records only |
| #VOBP3T3 | #33 | `b2f94d3` | `code-review`, `security-review` | round 7 **CLEAN REVIEW** (`febc99d`) | review records only |
| #VOBP3T4 | #34 | `b95b6ca` | `code-review`, `security-review` | round 4 and restack **CLEAN REVIEW** (`747c136`) | review records only |
| #VOBP3T5 | #35 | `fe15292` | `code-review`, `security-review`, `tdd` | round 4 and restack **CLEAN REVIEW** (`5ffc756`) | review records only |
| #VOBP3T10 | #36 | `ed41b4c` | `code-review`, `security-review`, `tdd` | round 2 **CLEAN REVIEW** (`d01eab4`) | review records only |
| #VOBP3T11 | #37 | `4ad396b` | `code-review`, `security-review` | round 2 **CLEAN REVIEW** (`01a7d7b`) | review records only |
| #VOBP3T6 | #38 | `c9ea6d8` | `code-review`, `security-review`, `tdd` | round 4 **CLEAN REVIEW** (`baa5b08`) | see "Record corrections" (`mcp login` refusal; `devvm.rs`) |

The gate confirmed every row against git and the `origin/vob/p3/*` refs.

## Record corrections (L1, L2)

#VOBP3T1 and #VOBP3T6 are already pushed, so their records are corrected here instead of rewriting those commits.

- **#VOBP3T1:** Opus round 4 reviewed the round 4 test-helper fix as an uncommitted change on top of `ee77d9e`, so no
  SHA was ever recorded for the reviewed revision. The PR head `8d9bb05` differs from `ee77d9e` only by the rebase onto
  #VOBP3T7–T9 and those two test-helper files; the gate checked this.
- **#VOBP3T6:** its record header ("No PR or push"; "no new independent review is claimed") predates the parent's
  reviews and is superseded. Reviewer: Claude Opus, `claude -p "<OPUS template>" --model opus`, skills `code-review`,
  `security-review`, `tdd`.

  | Round | Raw output | Verdict | Main findings |
  | --- | --- | --- | --- |
  | Opus 1 | [`round1`](VOBP3T6.round1.opus.txt) | NOT CLEAN | launcher bypasses; drill gaps |
  | Opus 2 | [`round2`](VOBP3T6.round2.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | the drill crashed before testing anything (R2-H1); listeners kept their ports; `codex -a never login` passed the refusal |
  | Opus 3 | [`round3`](VOBP3T6.round3.opus.txt) | NOT CLEAN | two unknown value-taking options could shift the subcommand past the login check |
  | Opus 4 | [`round4`](VOBP3T6.round4.opus.txt) | **CLEAN REVIEW** | informational: `codex mcp login` would store a third-party token in the guest |

  After round 4 the head gained two changes: the launcher also refuses `mcp login`/`mcp logout` (an added refusal, with
  tests, recorded in the task record), and `xtask/src/devvm.rs:488` also builds `veg-broker` for the `egress` suite.
  The second came from the Phase 4 restack review (its Low finding: `cargo xtask itest egress` on a clean `target/`
  needs the broker binary); it changes only which test binaries are built.

## Bench evidence for this tip (M4)

`c9ea6d8` has the same code tree as `95b49ff` (`git diff 95b49ff c9ea6d8 -- . ':!reviews'` is empty); only review
records differ.

- **Bench run 1** (`VOBP3T11.bench.txt`) ran on `5cf8866`, before the #VOBP3T10 follow-up and #VOBP3T6: image and ISO
  build, `IT egress`, `IT workspace`, `IT containment-1`, `IT restore` PASS.
- **Bench run 2** (ProBook head `77ece8e`) ran Phase 3 without #VOBP3T6 (its tree contains `01a7d7b`, T11's head),
  plus Phase 4 T1–T5 and 23 `bench:` harness commits: `IT pool`, `IT egress`, `IT restore`, `IT owner-plane`,
  `IT guest-mcp`, `IT workspace`, `IT containment-1` PASS.
- **Bench run 3** (ProBook head `9cc5e13`) ran on `2abbf87` plus three `bench:` commits. `95b49ff` is an ancestor of
  `2abbf87`; the 34 commits between them are Phase 4 T1–T9, Phase 5 T1/T4/T5 and the 22 harness commits. ISO
  `9da5777e…`: installer S1–S19 (23 scenarios) and `IT pool` PASS. The template suite then exhausted the bench disk, so
  `IT template` (3.2.0), containment-2, t3-access and the other suites did not run in run 3.

The `bench:` commits land in #VOBP5T6 (run 3 dropped one of run 2's 23, `bc1370d`, superseded by the atomic barrier
fix). Three of them broaden a check: `647e5a6` and `ea8eeb4` let the pool drill (#VOBP3T10) accept an earlier refusal
message, each still requiring a refusal and one adding a check that the VG survives; `bc1370d` broadened a `panic.rs`
assertion and was dropped. #VOBP5T6's review confirms none weakens a security assertion.

## Findings and resolutions

| ID | Severity | Finding | Resolution |
| --- | --- | --- | --- |
| M1 | Medium | `veg-node ledger export` reads only the node ledger; broker and publisher ledgers are invisible to it | scheduled: #VOBP5T9 (export every authoritative ledger, nightly timer) |
| M2 | Medium | Phase 3 follow-ups and Phase 2 carry-overs had no task | scheduled: #VOBP5T7 (volume size, template upgrade), #VOBP5T8 (token re-issue after restore, passkey-gated `clear_pause`), #VOBP5T9 (export and timer), #VOBP5T11 (containment-2 and live Codex). The bench harness fixes these tasks need for their bench evidence come first, as #VOBP5T6 |
| M3 | Medium | containment-2 has never run; template 3.1.0 never built in `IT template` | accepted for disabled code; #VOBP5T11's evidence now includes `IT template` on the Codex template and a stubbed-syscall test of the drill script; any fix the drill finds gets an Opus review and new transfer hashes |
| M4 | Medium | no bench run recorded on this exact tip | recorded above (tree equality, run heads, extra commits) |
| L1 | Low | T6 record inconsistent; `devvm.rs:488` unrecorded | corrected above |
| L2 | Low | T1 record lacks the reviewed revision | corrected above |
| L3 | Low | runbook did not forbid the Incus-config route for the task token | `docs/runbooks/codex-live.md` step 6 now forbids it |
| L4 | Low | `request_egress` is a library function with no guest endpoint | noted: the tenant MCP (#VOBP4T5) exposes it |
| L5 | Low | the per-template allowlist is enforced in the `IP_FREEBIND` guard, not in smokescreen | noted: smokescreen applies its default private-range rules; the guard holds the allowlist |
| L6 | Low | stale T2 plan text (metered adapter); decision 49 absent | T2 plan text updated to decision 47; decision 49 is recorded with #VOBP4T2 |
| L7 | Info | a LAN host could address `10.231.0.1` (weak host model) | units deny non-bridge peers; #VOBP5T11's evidence now requires one LAN probe in the containment-2 port sweep |

## Completion criteria

| Criterion | Grade | Remaining |
| --- | --- | --- |
| Broker is the only path to models; spent plus reserved never exceeds the ceiling | PARTIAL | cap proven in tests; "only path" needs containment-2 (#VOBP5T11) |
| CLIProxyAPI enabled, or its fallback recorded | MET | decision 47; live login at go-live |
| Egress allows only the broker and the proxy | MET on the dev VM; PARTIAL on hardware | containment-2 on `veg-xps-01` (#VOBP5T11) |
| Publishing bound to the exact operation; workflow guards hold | MET in code; PARTIAL live | first real publish at go-live (#VOBP5T11) |
| Containment drill 2 passes before Codex goes live | PARTIAL (gated) | #VOBP5T11 |
| Every PR clean under Opus; gate approval | MET | this record |

Phase 2 carry-overs: the inet `input`/`forward`/`output` tests are PARTIAL (containment-2 runs the full matrix); token
re-issue after restore is #VOBP5T8; the template-upgrade path and the volume size option are #VOBP5T7.

## Go-live conditions

Approving this tip as the Phase 4 base does not authorise live Codex. Go-live (#VOBP5T11) needs, in order:

1. containment-2 PASS on the ProBook dev VM;
2. containment-2 PASS on the reinstalled `veg-xps-01`;
3. `reviews/p3/codex-live.md` filled in, with a sanitized export from #VOBP5T9;
4. an Opus review of any fix the drill required.

## This record's review

Claude Opus (`claude -p "<OPUS template>" --model opus`), skill `code-review`, per the plan's `OPUS(#VOBP3T12; …)` line.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T12.round1.opus.txt) | NOT CLEAN (1 medium, 5 low, 3 nits) | the bench-fix task sat after the tasks that need it; bench run 2 had 23 `bench:` commits, not 22; "none weakens an assertion" overstated; L7 and two M3 follow-ups had no owner; provenance sentence inaccurate; runbook overstated a revived token |
| Opus 2 | [`round2`](VOBP3T12.round2.opus.txt) | NOT CLEAN (3 low, 2 nits) | two task references stale after the renumbering; #VOBP5T6's changed-file list incomplete; two over-long lines |
| Opus 3 | [`round3`](VOBP3T12.round3.opus.txt) | NOT CLEAN (1 nit) | one over-long bench line; everything else fixed and confirmed against git |
| Opus 4 | [`round4`](VOBP3T12.round4.opus.txt) | **CLEAN REVIEW** | the reflow changes no content; table rows accurate |

**Final verdict for this record: CLEAN REVIEW** (Opus round 4).
