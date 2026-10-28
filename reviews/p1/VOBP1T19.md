# Review record: #VOBP1T19 (fleet install media)

- **Branch:** `vob/p1/t19-fleet-media`, stacked on #VOBP1T18 (PR #12). The commit was kept local and amended until
  clean. It also records council decisions 39–42 and their plan and `AGENTS.md` text.
- **Reviewers:**
  - Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`, `tdd`.
  - Claude Fable for UX and copy (`claude -p "<UX brief>" --model fable`), skill `ui-ux-pro-max`: the wizard gained a
    fleet mode, and the founder asked for a polished wizard (#VOBP1T16).
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench through round 4; the parent made the
  `veg-cli`-only changes after Opus 5 / Fable 5.

## Parent decisions

- **Scope of S12b and S12d.** The network join protocol is #VOBP8T1. S12b tests the hub's tunnel preflight against a
  fake mDNS responder for the same fleet ID. S12d tests the node-side primitive that authenticates a hub by a signature
  over a fresh, single-use challenge against the pinned identity key, plus a QEMU check of the key files.
- **Claim marker identity (Opus 1).** The marker records the machine's DMI product UUID, unless it is a known
  placeholder, and the target disk serial. A retry refuses if either matches. Decision 39 says exactly this.
- **Join credential defaults (Fable 1).** Two fleet questions: machines including the hub, and days the stick may join
  machines. The use cap defaults to the number of nodes (machines − 1, minimum 1), because the hub uses none. Expiry
  stays at 7 days and is shown as an absolute UTC date.
- **Tunnel.** Unchanged from #VOBP1T17: credentials installed, tunnel disabled until the owner's Access
  acknowledgement.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP1T19.round1.opus.txt) | NOT CLEAN (4 should-fix) | target not checked before the claim; marker held the disk serial only; scrub could not clean a half-written stick; root mDNS service with little hardening |
| Fable 1 | [`ux1`](VOBP1T19.ux1.fable.txt) | 6/10 | questions before the explanation; Step 5 defaulted to a refused answer; no write-one-stick step; late, path-only device gate |
| Opus 2 | [`round2`](VOBP1T19.round2.opus.txt) | CLEAN REVIEW (nits) | duplicate-UUID advice; read-back buffer not zeroized; scrub of ISO files without `O_DIRECT` |
| Fable 2 | [`ux2`](VOBP1T19.ux2.fable.txt) | 8/10 | two Stick rows in device mode; "fleet image" in single-machine device mode; silent low use cap |
| Opus 3 | [`round3`](VOBP1T19.round3.opus.txt) | NOT CLEAN (2 should-fix) | duplicate-UUID message was a dead end after a failed hub install; printed `--device` command missed `--iso` |
| Fable 3 | [`ux3`](VOBP1T19.ux3.fable.txt) | 8.5/10 | the same command; scrub copy; spacing |
| Opus 4 | [`round4`](VOBP1T19.round4.opus.txt) | NOT CLEAN (1 should-fix) | **the S12 discovery-service check could pass while the service was dead** (see below) |
| Fable 4 | [`ux4`](VOBP1T19.ux4.fable.txt) | 9/10 | doubled blank line in plain mode; duplicate-UUID copy |
| Opus 5 | [`round5`](VOBP1T19.round5.opus.txt) | **CLEAN REVIEW** | the discovery check now proves the service runs; `Type=exec` is right |
| Fable 5 | [`ux5`](VOBP1T19.ux5.fable.txt) | 9/10 | the printed command could be wrapped between a flag and its path |
| Opus 6 | [`round6`](VOBP1T19.round6.opus.txt) | **CLEAN REVIEW** | the command now prints as one line outside the frame |
| Fable 6 | [`ux6`](VOBP1T19.ux6.fable.txt) | 9/10 | blank line and hint copy; the same command for single-machine runs |
| Opus 7 | [`round7`](VOBP1T19.round7.opus.txt) | **CLEAN REVIEW** | a v1 config is valid with `--config … --device`; only the command goes to stdout |
| Fable 7 | [`ux7`](VOBP1T19.ux7.fable.txt) | **10/10**, no must-fix or should-fix | one docs sentence (applied) |

## The false pass caught in round 4

Round 2 moved the discovery service to a sandboxed `DynamicUser`. An older root-only guard in its public `advertise-hub`
command then stopped it from starting, yet the round-2 and round-3 evidence reported it running. The S12 check sampled
`is-active` (true between crash restarts of a `Type=simple` unit) and its UID test passed on an empty `/proc` read. The
build-time `units.sh` check caught the guard itself in round 4. The fixed check requires `SubState=running`, a live
PID that is unchanged after longer than `RestartSec`, `NRestarts=0` and a non-empty non-zero UID. A red control with
`ExecStart=/usr/bin/false` failed it (`NRestarts=5`). Removing the guard is safe: `advertise-hub` reads only the
root-owned 0644 public file and a few `/proc` and `/sys` entries and writes nothing; every private command stays
root-only, which `units.sh` checks as UID 65534.

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker for all privileged and QEMU work. Image
builds used cached release inputs matching the committed pins, and `cargo-deny` ran `--offline` against the existing
advisory database, because the implementer was barred from contacting GitHub.

- At `8001261`: `mise run check` and `mise run deny` pass; `cargo xtask image` and `cargo xtask iso` pass;
  `cargo xtask itest installer` **S1–S12 PASS**, including S12b, S12c, S12d and S12e (read-only stick refuses the
  hub role), plus loop-device proofs for `--device`, an interrupted write (real SIGINT, config area zeroed and checked
  with `O_DIRECT`) and a scrub with only the primary GPT. S12 shows the stick before the claim (fleet profile, hub
  block and join credential present) and after it (hub block absent in all 16 MiB, claim marker and public key
  present, fleet profile and join credential kept).
- Later commits change only `crates/veg-cli` and `docs/`. `veg-cli` is not in the OS image (it ships `veg-install`
  and `veg-node`), so the QEMU evidence at `8001261` covers the image. `mise run check` passes at the PR head, and the
  wizard sessions were re-recorded at `0464192` in a real 80×40 PTY: decorated (long input path), plain, quit,
  single-file and single-quit. The printed commands shell-split into the exact expected arguments. Device and scrub
  sessions are from `8001261`, and that code is unchanged since. Plain-text copies:
  [`VOBP1T19-wizard/`](VOBP1T19-wizard/).

## Final verdict

**CLEAN REVIEW** (Opus rounds 5–7); UX **10/10** for the fleet path (Fable round 7).

## Follow-ups

- The duplicate-UUID refusal's long line wraps mid-word on the kernel console; pre-wrap it at 80 columns (needs an
  image rebuild).
- Pre-existing: pasting a long SSH key redraws the wizard frame badly at 80 columns; a single long filename widens the
  Review frame; plain-mode confirm answers are indented one column more than select answers.
- Discovery limits recorded for Phase 2: a VPN default route hides other hubs, the uplink is chosen at start, and a
  bridge uplink refuses the tunnel.
- Tests: when the wizard prints the saved-answers command is covered only by recordings; the red control covers an
  immediate crash, not a brief start followed by a crash (sound by reading the code).
