# Review record: #VOBP1T4 (bootstrap remediation, round 2)

- **Delivery:** directly on `master`, commit `cb7e615`
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`
- **Raw output:** [`VOBP1T4.opus.txt`](VOBP1T4.opus.txt)

## Verdict: NOT CLEAN

**M1:** the new link gate was red at the tip. `VOBP1T3.md` linked to this file before it existed, and the gate
was not re-run on the final staged tree before committing. (A tracked-only checker would have caught it.
Corrected after the round-4 review.)

## Resolution of round-2 findings (on #VOBP1T3)

| Finding                                | Resolution                                                                               |
| -------------------------------------- | ---------------------------------------------------------------------------------------- |
| M1: CI concurrency cancels real runs   | Resolved in T4: concurrency is job-level                                                 |
| M2: resolution record and evidence     | Resolved in T4: `VOBP1T3.md` has the table, dispatch run 40496036712 and the deny result |
| L1: shadcn/ui in #VOBP4T4              | Resolved in T4                                                                           |
| L2: SPDX precedence and failing closed | Resolved in T4; Opus confirmed the parser is correct                                     |
| L3: allow-list narrowed and documented | Resolved in T4                                                                           |

## Resolution of this review's findings (in #VOBP1T5)

| Finding                                                           | Resolution                                                                                                                                                                                        |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| M1: gate red at the tip because of a dead link                    | This record now exists. The link checker reads tracked **and** untracked files, so the local gate matches the committed tree. `mise run check` was rerun with everything staged                   |
| L1: licence CLI silently skipped on paths with spaces or symlinks | The logic moved to `scripts/lib/licenses.mjs`. The CLI always runs and has no `import.meta.url` guard                                                                                             |
| L2: link-form coverage                                            | Link titles, angle-bracket targets and reference definitions are now checked. Fenced code is skipped. The remaining limits (paths containing `)`, HTML links) are documented in the script header |
| Nit: LAN address in the plan                                      | Deferred to the #VOBP10T3 pre-open scrub                                                                                                                                                          |
| Nit: raw Opus output untracked                                    | Raw outputs are committed with each record                                                                                                                                                        |

Final verdict for T4: **resolved.** The remediation chain ended with `CLEAN REVIEW` on #VOBP1T6 ([`VOBP1T6.md`](VOBP1T6.md)).
