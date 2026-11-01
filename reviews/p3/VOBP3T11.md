# Review record: #VOBP3T11 (fix the Phase 3 bench findings)

- **Branch:** `vob/p3/t11-bench-fixes`, stacked on #VOBP3T10 (`vob/p3/t10-pool-partition`).
- **Origin:** GPT-6.1 Sol ran the Phase 3 bench validation on the ProBook (`lk-db-probook-01`) against the stack at
  `b2d32c8` and made six small `bench:` commits (`546c9cb`, `bc45dca`, `8bb09e7`, `96563b1`, `e2e9992`, `5cf8866`);
  the parent (Claude Opus) squashed them into this one task commit on top of the final #VOBP3T10 (`d01eab4`).
- **Bench report:** [`VOBP3T11.bench.txt`](VOBP3T11.bench.txt) (image and ISO build, template build, and the four suites).

## Results on the ProBook

| Suite | Result | Notes |
| --- | --- | --- |
| Image and ISO build | PASS | after `546c9cb` (build context) and `bc45dca` (digest-only Skopeo source) |
| `IT egress` | PASS | third attempt, after the fixture fix `8bb09e7` and the guest networking fix `96563b1` |
| `IT workspace` | PASS | second attempt, after `e2e9992` (Phase 3 refusal wording) |
| `IT containment-1` | PASS | second attempt, after `5cf8866` (observers around the Phase 3 inet priority); 690 rows, 195 paired controls, red checks independently fail |
| `IT restore` | PASS | first attempt |

Bench run 1 used an ISO built from the bench fixes on `b2d32c8`, before #VOBP3T10's round 1 follow-up (thin-pool
zeroing check, installer timeouts). Opus round 1 then found that the image shipped the egress policy for template
2.6.0 while workspaces use 3.0.0 (the egress fixture wrote the missing file itself); the policy is renamed, a unit test
ties the file name to the workspace template, and the egress suite now checks the shipped file first. Bench run 2,
on an ISO built from the final tree, must pass `IT pool` (zeroing check) and `IT egress` (shipped policy); its results
are added below.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T11.round1.opus.txt) | NOT CLEAN (1 medium, 1 low) | the image shipped the egress policy for the wrong template version and the fixture hid it; the evidence overstated what was tested |
| Opus 2 | [`round2`](VOBP3T11.round2.opus.txt) | **CLEAN REVIEW** | both round 1 items fixed; only bench run 2 outstanding |

**Final verdict: CLEAN REVIEW** (Opus round 2, at `01a7d7b`).

## Bench run 2 (ProBook, Phase 3 + Phase 4 T1–T5 stack)

All seven core suites passed on an ISO built from the final tree: `IT pool` (thin-pool zeroing reported on), `IT egress`
(the shipped 3.0.0 policy check), `IT restore`, `IT owner-plane`, `IT guest-mcp`, `IT workspace` and `IT containment-1`.
The run made 22 small `bench:` commits, mostly test-harness robustness on a loaded nested VM; they touch later-phase
code as well and land with the Phase 5 bench remediation, not in this task.

## Bench run 3 (ProBook, integrated Phase 3–5 stack)

The installer suite passed S1–S19 on ISO `9da5777e…`, after three `bench:` fixes in later-phase code (T3 Code
provisioning in the image build, Fedora's `/var/roothome`, and a commented owner route in the tunnel template).
