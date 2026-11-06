# #VOBP9T76 — larger workspace system disk

- Branch: `vob/p9/t76-workspace-root-size`, directly on amended T75 `873c2643`.
- Host: `db-xps-02`, Linux; worktree `/home/lode/.t3/worktrees/vegetableos/t3-6dffd808`.
- Final founder target: **15 GiB**, replacing the original 32 GiB request.
- No push, PR, external write, SSH, image build or remote job.

## Design and migration

New instances, root-refresh sources and new saved workspace profiles use 15 GiB.
Legacy 12 GiB profiles enforce a 15 GiB minimum; larger approved profiles retain
their sizes. Config version remains `ubuntu-26.04-3.5.0`.

On each existing workspace's node, run `sudo veg-node workspace stop PROJECT`,
then `sudo veg-node workspace upgrade PROJECT`. Stop accepts upgradeable config
and retains task-token cleanup. Start/verify explain the required upgrade when
root growth is the sole difference. Upgrade requires stopped state, validates all
saved snapshots, and changes only version metadata and root size. Shrink and all
other device/isolation differences refuse. Old snapshot restore, including a
12 GiB snapshot already labelled 3.5.0, requires the explicit upgrade record and
regrows the restored root while stopped within the durable restore barrier.

Incus root-device size updates grow the LVM-thin block device without reserving
unused capacity. The retained Ubuntu cloud-init growpart/resizefs modules run at
boot and should grow the last partition and ext4 filesystem. Parent bench/live
validation remains required: create, upgrade and restore an old 12 GiB snapshot,
boot, then verify both `lsblk` and `df -h /`. A larger virtual disk alone does not
prove filesystem growth. Approved roots larger than 15 GiB also need refresh
bench evidence if used; the refresh source is always 15 GiB.

Pool admission remains the requested `/workspace` capacity plus 256 MiB config
headroom and projected thin metadata, with live data/metadata gates. It does not
charge the full virtual root. This is not a lifetime capacity reservation.
Cache defaults stay unchanged: XDG is not universal across harnesses and Cargo
home also includes credentials and executables. No cache/data migration.

## Validation

All commands ran locally above with `CARGO_INCREMENTAL=0`.

- `mise run install`: passed once with frozen lockfile.
- Initial node tests and full gate: passed.
- Rebase onto `873c2643`: clean; rebased full gate passed.
- Review fixes: node tests passed; one full-gate attempt caught a missing test
  semicolon under Clippy, corrected before the next passing full gate.
- Final 15 GiB implementation (`77b461c6`): `mise run check` **passed**, 216.59 s,
  including desired/profile size, grow-only upgrade payload, running/shrink/drift
  refusal, pool admission, snapshot authorization validation and same-version
  restore GET/PATCH tests. No SUN_LEN failure or short-path worktree needed.
- Subsequent changes are documentation/review records only; formatting and
  Markdown links rechecked. No image, real Incus or guest-filesystem test ran.

Logs: `/home/lode/.t3/vob-review-archive/VOBP9T76.install.log`,
`VOBP9T76.node.log`, `VOBP9T76.rebased-check.log`, `VOBP9T76.round2-node.log`,
`VOBP9T76.15g-check.log`, `VOBP9T76.docs-check.log` in that same archive directory.

## Opus review

Runtime orchestration requires T3 `delegate_task` for cross-provider reviews,
so no standalone `claude -p ... --model opus` CLI was invoked. Each review used
read-only Opus 5.5 with high effort, the common workspace brief, AGENTS.md,
`code-review` skill and relevant Rust/security practice, reviewing `git show HEAD`.

- Round 1: changes requested (one medium, two low). Confirmed Incus grow,
  snapshot rollback/PATCH and cloud-init semantics against primary source.
  Fixed upgrade hints, safe stop, periodic upgrade reporting, stale docs and
  same-version restore coverage.
- Round 2: cancelled when founder changed 32 GiB to 15 GiB; superseded.
- Round 3: code/tests/plan correct, no correctness/security/isolation regression.
  Formal raw verdict was **CHANGES REQUESTED**, one low documentation mismatch.
  Reviewer explicitly wrote: “Once docs/workspaces.md:73-82 is reconciled with
  the root-growth restore behaviour, I would accept this as CLEAN without
  another code pass.” That sole correction is now applied: the paragraph covers
  same-version smaller roots, explicit authorization and stopped regrowth after
  rollback. This is conditional CLEAN acceptance with the condition fulfilled,
  not a claim that a fourth raw unconditional CLEAN verdict was obtained.

Raw reports are preserved in `/home/lode/.t3/vob-review-archive/`:
`VOBP9T76.opus.txt` and `VOBP9T76.round3.opus.txt`.
No invariant conflicts or founder questions remain. The parent owns bench/live
validation and the one-time manual upgrade of existing workspaces.
