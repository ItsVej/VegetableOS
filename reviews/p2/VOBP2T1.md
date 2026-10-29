# Review record: #VOBP2T1 (LVM-thin pool and VM admission)

- **Branch:** `vob/p2/t1-pool`, the bottom PR of stack `vob-p2-workspaces`, targeting `master` at the approved Phase 1
  tip `b813d12`. The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T1; …)` line);
  skills: `code-review`, `tdd`, `security-review`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench. From Phase 2, Sol implements and Opus
  reviews, per PR and at the gate (founder choice, 2026-10-29).

## What it does

A private Incus REST client over the fixed local unix socket, and root-only `veg-node pool ensure --device …` and
`veg-node pool admit`. Creation takes only an explicitly named, blank, unmounted partition and lets Incus own the VG and
thin pool (1 GiB metadata plus a verified spare). A second `ensure` validates identity, config, the single PV and the
thin metadata and changes nothing. Admission uses the larger of thin data and metadata usage: alert from 80%, refuse
from 85%, and fail closed on missing or invalid metrics. Details: [`docs/storage-pool.md`](../../docs/storage-pool.md).

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T1.round1.opus.txt) | NOT CLEAN (1 blocking, 2 should-fix) | the blank/unmounted check ran on every `ensure` and `admit`, so both would refuse once any VM volume was mounted; the local-server refusal was untested; `curl` was not an image requirement |
| Opus 2 | [`round2`](VOBP2T1.round2.opus.txt) | **CLEAN REVIEW** | two cosmetic nits |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`) at `cf3617a`, Docker for all privileged and QEMU work.
`cargo-deny` ran `--offline` against the cached advisory database; it passes here with a fresh one.

- `mise run check` and `mise run deny` pass (207 Rust tests).
- `cargo xtask image` and `cargo xtask iso` pass, including the new image checks: `curl` present, the Incus socket at
  `SocketMode=0660`, `SocketGroup=incus-admin`, and `incus-admin` with no members. Incus stays preset-disabled.
- `cargo xtask itest pool` passes in a disposable dev VM with an extra disk: pool created, a second `ensure` changes
  nothing (`vg_seqno`, LV UUIDs and allocations compared), then real thin-volume writes give an alert at 81% and a
  refusal at 86%, all while a filesystem stays mounted inside the pool. The B1 unit regression was shown failing on the
  old code first.
- `cargo xtask itest installer` S1–S12 passed at the first commit (`4535f63`); the fix round changed only the pool code,
  image checks and docs.

## Final verdict

**CLEAN REVIEW** (Opus round 2).

## Follow-ups

- The thin pool can be overcommitted and running VMs can fill it to 100%; admission headroom is the only data reserve.
  #VOBP2T6/T8 or the gate decide on monitoring or a VG reserve.
- An explicit dev-VM profile flag instead of keying pool mode off a directory name (round-1 nit N5, deferred).
