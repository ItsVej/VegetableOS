# Phase 1 gate record (#VOBP1T22)

- **Stack:** `vob-p1-foundation`. #VOBP1T1–T6 on `master` (`e7f3fab`..`e73306d`); #VOBP1T7–T21 as stacked PRs #1–#15,
  one commit each, linear on `master`. This record is #VOBP1T22, PR #16 on `vob/p1/t22-gate`, stacked on
  `vob/p1/t21-gate-fixes` (PR #15).
- **Council:** Grok (`grok -m grok-4.7`) and Claude Fable (`claude --model fable`), read-only, neither of which
  authored the phase. GPT-6.1 Sol implemented #VOBP1T7–T21 and Claude Opus co-authored the commits and ran the per-PR
  reviews (founder choice, 2026-10-29, after the first run used Sol, which is not independent here).
- **Verdict:** **APPROVED.** Grok: APPROVE. Fable: APPROVE WITH CHANGES, all text, applied in this commit. Phase 2 may
  start on the dev VM. Items pending founder hardware, account or CI are listed below and block only that work.

## This record's review

Claude Opus (`claude -p "<OPUS template>" --model opus`), skill `code-review`, per the plan's `OPUS(#VOBP1T22; …)` line:
the record is complete and accurate against git and the per-task records.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP1T22.round1.opus.txt) | NOT CLEAN (3 should-fix, text) | wrong commit for the T21 flaky-test runs; wrong branch and missing own PR number and review line; T7's Opus confirmation not cited |
| Opus 2 | [`round2`](VOBP1T22.round2.opus.txt) | **CLEAN REVIEW** | every round-1 item fixed accurately |

**Final verdict for this record: CLEAN REVIEW** (Opus round 2).

## Runs

| Run | Reviewers | Verdicts | Raw output |
| --- | --- | --- | --- |
| 1 (2026-10-29) | Sol, Grok | Sol REJECT; Grok APPROVE WITH CHANGES | [`gate-run1.sol.txt`](gate-run1.sol.txt), [`gate-run1.grok.txt`](gate-run1.grok.txt) |
| 2 (2026-10-29) | Grok, Fable | Grok APPROVE; Fable APPROVE WITH CHANGES | [`gate-run2.grok.txt`](gate-run2.grok.txt), [`gate-run2.fable.txt`](gate-run2.fable.txt) |

Both runs used the same brief: confirm every task's final Opus `CLEAN REVIEW` against its PR head, review the whole phase
for correctness, invariants, regressions, scope and tests, and grade the week-1 milestone and Phase 1 completion
criteria. Run 2 also checked every run-1 finding in the code.

## Findings and resolutions

| Finding | Source | Resolution |
| --- | --- | --- |
| Reused stick keeps an older, larger image's config (tunnel credential) past a new image's end | Run 1 Sol, blocking (#VOBP1T19) | #VOBP1T21 (PR #15): validated previous extents are zeroed and `O_DIRECT`-verified before any write; `veg iso scrub --full`; docs. Run 2 confirmed in code. |
| Interrupted fleet handoff leaves `fleet.pending` / `hub-identity.pending` | Run 1 Sol, should-fix | #VOBP1T21: first-boot cleanup covers every fleet staging file. Confirmed. |
| v1 wipe read-back could come from the page cache | Run 1 Grok, should-fix (#VOBP1T17) | #VOBP1T21: shared `O_DIRECT` read-back, fails closed on block devices. Confirmed. |
| #VOBP1T1–T5 and T7 records end in "Resolved", without their own final clean verdict | Run 1 Sol, should-fix | Opus cumulative sign-off on the remediated state, [`early-signoff.opus.txt`](early-signoff.opus.txt): CLEAN for T1–T5; T7 clean once the `v*` tag ruleset was planned, which #VOBP1T21 added to #VOBP7T3. Opus confirmed that condition met in [T21 round 2](VOBP1T21.round2.opus.txt) (line 37), covered by T21's round-3 CLEAN REVIEW. |
| `dd`- or imager-written sticks and pre-#VOBP1T21 sticks are not searched for older configs, and the owner steps did not say so | Run 2 Fable, should-fix | This commit: `docs/personalised-install.md` (write step and reuse section) and `docs/runbooks/hub-bootstrap.md` (generic `dd` step) require `veg iso scrub --full` for a used stick. |
| Plan's process note still named Sol and Grok as gate reviewers | Run 2 Fable, should-fix | This commit: `plans/beta-phased-plan.md` process note. |
| Week-1 milestone and decision 27 say QEMU is installed on the ProBook through the fleet registry; the bench runs QEMU in Docker with no host packages | Run 2 Fable, should-fix; Grok, criteria | Recorded here as a deviation (below). Amending decision 27 is the founder's call. |
| Reviewed-revision mapping, record nits (T11, T19, T20, T21), the Opus command form | Runs 1 and 2, nits | Recorded below; the T21 record wording is fixed in this commit. |

## Review coverage

Every PR head's code equals the revision its final Opus `CLEAN REVIEW` covered, or differs only as noted. Both run-2
reviewers verified this by diffing each pair. Raw Opus outputs are next to each task record.

| Task | PR | Head | Final Opus CLEAN REVIEW | Reviewed revision | Head differs by |
| --- | --- | --- | --- | --- | --- |
| T1–T5 | `master` | `e7f3fab`..`d9338e9` | [early sign-off](early-signoff.opus.txt) | state at `e73306d` | remediated in T3–T6 |
| T6 | `master` | `e73306d` | [`VOBP1T6.md`](VOBP1T6.md) | `c3e69cc` | reviews |
| T7 | #1 | `655e1ad` | early sign-off (clean once the `v*` ruleset was planned), confirmed by [T21 round 2](VOBP1T21.round2.opus.txt) line 37 and T21 round 3 | state at `646b138` | remediated in T8 |
| T8 | #2 | `646b138` | [`VOBP1T8.md`](VOBP1T8.md), round 4 | `caa2f8e` | reviews |
| T9 | #3 | `c2be80a` | [`VOBP1T9.md`](VOBP1T9.md), round 5 | `d05d013` | reviews |
| T10 | #4 | `a767e7c` | [`VOBP1T10.md`](VOBP1T10.md), round 12 | `f524a78` | reviews |
| T11 | #5 | `6e62f25` | [`VOBP1T11.md`](VOBP1T11.md), round 4 | `c40d8e4` | reviews |
| T12 | #6 | `f16ccff` | [`VOBP1T12.md`](VOBP1T12.md), round 2 | tree `4403021d` | reviews, plan |
| T13 | #7 | `a5cdd1f` | [`VOBP1T13.md`](VOBP1T13.md), round 3 | tree `4689ce60` | reviews, plan |
| T14 | #8 | `780adc0` | [`VOBP1T14.md`](VOBP1T14.md), round 4 | `3aefa5d` | reviews |
| T15 | #9 (draft) | `d8bebe4` | [`VOBP1T15.md`](VOBP1T15.md), software half | tree `f13fa06e` | reviews, plan |
| T16 | #10 | `a789a92` | [`VOBP1T16.md`](VOBP1T16.md), round 4 | `6b86705` | reviews |
| T17 | #11 | `4804129` | [`VOBP1T17.md`](VOBP1T17.md), rounds 4–5 | `983bd1f` | reviews |
| T18 | #12 | `a046840` | [`VOBP1T18.md`](VOBP1T18.md), round 3 | `9043f4e` | reviews |
| T19 | #13 | `772f56b` | [`VOBP1T19.md`](VOBP1T19.md), rounds 5–7 | `0464192` | reviews, one docs sentence |
| T20 | #14 | `0e3b412` | [`VOBP1T20.md`](VOBP1T20.md), round 9 | `2f17c5d` | reviews |
| T21 | #15 | `f50ff56` | [`VOBP1T21.md`](VOBP1T21.md), round 3 (remediation), round 5 (final) | `ec0ac25`, then test code | reviews, docs, plan, test code |

Record notes from the reviewers, accepted here rather than rewriting historical records: the T11 record calls bench tree
`e3023335` identical to the reviewed commit, but it also carries a README sentence and plan text (the head matches
`c40d8e4`); T19's head adds one docs sentence after round 7; the T20 record cites bench evidence at `4b1e5ce` and never
names `2f17c5d`, which round 9 reviewed and which matches the head.

**Opus command form.** Records write `claude -p "<OPUS template>" --model opus` with the skills named in each record;
the exact prompt per task is the plan's `OPUS(...)` line plus the task context, and each round's raw output is committed.
`reviews/README.md` asks for the exact command; this form is accepted for Phase 1.

## Checks rerun for the gate

- **ProBook dev bench** (`lk-db-probook-01`) at `ec0ac25`, the last image-affecting commit: `cargo xtask image`,
  `cargo xtask iso`, `cargo xtask itest installer` **S1–S12 PASS** including S12b/c/d/e and `NRestarts=0`, plus the
  stick-reuse proofs ([`VOBP1T21.md`](VOBP1T21.md)).
- **`lk-db-xps-02`, at this record's code tree (text-only over `f50ff56`):** `mise run check` and `mise run deny` pass (fresh advisory database), and the
  full `veg-cli` suite passes three consecutive runs (77 tests), including the previously flaky Cloudflare mock test.

## Completion criteria

| Criterion | Status |
| --- | --- |
| The generic ISO builds in CI | **Pending, founder decision:** no CI run or image dispatch this phase. Built locally from #VOBP1T9 on. |
| The dev VM boots on the ProBook | **Met** ([`VOBP1T14.md`](VOBP1T14.md)). |
| systemd-boot on composefs, or kill test 11 recorded | **Met in QEMU** ([`VOBP1T11.md`](VOBP1T11.md)); kill test 11 did not fire. Firmware confirmation on `veg-xps-01` is pending hardware. |
| S7 passes; slim-boot targets measured and met | **Met** at the last measurement: ISO 1.892 GiB at T12, 1.93 GiB at T14, both under 2 GiB. Remeasure after the T15–T21 additions (follow-up). |
| SSH overview and operator kit | **Met** ([`VOBP1T13.md`](VOBP1T13.md)). |
| v1 headless install by rule with config wipe; v2 keeps the fleet profile | **Met in QEMU** (S9–S12; reuse closed by #VOBP1T21). |
| One stick installs hub then nodes; `veg cloudflare setup` produces the hub block | **Software met** (S12, mock sessions). The real-account dry run is **pending founder** (checklist in `docs/runbooks/hub-bootstrap.md`). |
| `veg-xps-01` boots headless from its SSD, reachable over `cloudflared access ssh` | **Pending founder hardware** (PR #9 stays draft). |
| `bootc rollback` drill recorded on `veg-xps-01` | **Pending founder hardware** (`rollback-drill.md`). Met in QEMU (S7). |
| Every PR clean under Opus; council gate approved | **Met** (coverage table; this record). |
| Week 1 (§5): guest domain registered | **Pending founder.** |

## Deviation recorded

**QEMU in Docker, not through the fleet registry.** Section 5 and decision 27 say QEMU, OVMF and swtpm are installed on
the ProBook through the fleet registry. Phase 1 instead runs every privileged and QEMU step inside Docker and installs no
host packages (plan prerequisite P0; `docs/dev-bench.md`). The bench works and the dev VM runs, so the milestone's intent
is met; whether to amend decision 27 or install through the registry later is the founder's call.

## Pending and follow-ups

- **Founder:** the SSD steps for `veg-xps-01` (headless boot, Access SSH, rollback drill); the `veg cloudflare setup`
  dry run, which also lists the account's OAuth scopes; the guest-domain registration; the first CI run and image
  dispatch when minutes allow.
- **Merging:** squash-merge #1–#15 bottom to top to correct the `ldoe@` author email on #VOBP1T7–T15; #VOBP1T1–T6 on
  `master` keep it. Force-push stays forbidden. PR #9 waits for the hardware steps.
- **Later gates:** Sol still implements by default, so the Phase 2–10 gate lines that name Sol and Grok need a
  non-authoring pairing chosen per phase.
- **Engineering follow-ups:** a log line when hub discovery waits for a route; remeasure ISO size and boot time at the
  stack top; watch for a repeat of the T18 S9 firmware stall (none recorded since); the T16 wizard's pasted-key redraw;
  the duplicate-UUID console message wrap.
