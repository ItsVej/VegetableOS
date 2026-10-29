# Review record: #VOBP1T8 (image hardening, stacked on PR #1)

- **Branch:** `vob/p1/t8-image-hardening`. The commit is kept local and amended until the review is clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`
- **Round 1 raw output:** [`VOBP1T8.round1.opus.txt`](VOBP1T8.round1.opus.txt)

## Round 1 verdict: NOT CLEAN, resolved by amendment

| Finding | Resolution |
| --- | --- |
| M-A: task ID clashed with the plan; review records missing | Plan entry added and Phase 1 renumbered (ISO is T9, devvm T10, hub host T11, gate T12). The T7 and T8 records are committed |
| M-B: Cloudflare repo trusted for every package in the transaction | `includepkgs=cloudflared` |
| L-A: deny-list instead of the full expected set | The enabled set is diffed against the committed `image/checks/enabled-units.txt`: 52 units, harvested from the real image, C-locale sorted. On a mismatch the script prints the full actual set |
| L-B: empty `state()` passed; vacuous cloudflared check | Masked must be exactly `masked`. Incus units are checked against an allow-list of states (`disabled`, `masked`, `not-found`, `indirect`; `incus.service` is `indirect` via its disabled socket). The cloudflared check is dropped (no unit file) and covered by the full-set diff |
| L-C: README publish wording | Now says dispatch publishes only from `master` or `v*` tags |
| Nit: `repo_gpgcheck` reasoning | Documented in the README |

## Round 2 verdict: NOT CLEAN (documentation only), resolved by amendment

Raw output: [`VOBP1T8.round2.opus.txt`](VOBP1T8.round2.opus.txt)

| Finding | Resolution |
| --- | --- |
| L1: README said "Only sshd is enabled" | Now says it enables `sshd` on top of the reviewed base defaults, enforced at build time |
| L2: stale `#VOBP1T11` in `VOBP1T6.md` | Updated to `#VOBP1T12` (gate after renumbering) |
| L3: commit message described round 1 | Amended to the final diff; the PR body carries the Mermaid diagram |
| Info: first-boot presets could re-enable Incus | `40-vegetableos.preset` disables the Incus units |

## Round 3 verdict: NOT CLEAN (one documentation line), resolved by amendment

Raw output: [`VOBP1T8.round3.opus.txt`](VOBP1T8.round3.opus.txt). L1: the README now lists `indirect` among the allowed Incus states. Nit: the preset uses `disable incus*`.

**Evidence (ProBook, commit `5fe7c2e`):** `cargo xtask image` exit 0. The unit check passed and lint reported 14 checks passed. `mise run check` passed.

## Round 4 verdict: CLEAN REVIEW

Raw output: [`VOBP1T8.round4.opus.txt`](VOBP1T8.round4.opus.txt). No findings beyond two nits about this record,
both addressed here.

**Final evidence (ProBook, commit `caa2f8e`, the reviewed tree):** `cargo xtask image` exit 0. The unit check
passed against the 52-unit list, and `bootc container lint --fatal-warnings` reported 14 checks passed.
`mise run check` passed locally.

## Final verdict

**CLEAN REVIEW** (round 4).
