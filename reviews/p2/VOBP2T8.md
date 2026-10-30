# Review record: #VOBP2T8 (clean and crash snapshots with restore)

- **Branch:** `vob/p2/t8-snapshots`, stacked on #VOBP2T7 (PR #23). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T8; …)` line);
  skills: `code-review`, `tdd`; focus: retention, pre-restore snapshot, honest scope wording in CLI output.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench.
- **Decisions for this task (parent):**
  - As in #VOBP2T6, the node-local entry is `veg-node workspace snapshot|snapshots|restore …` as root; owner-side
    `veg restore` is a thin delegator, and restore stays CLI-only until passkey gating in Phase 4.
  - Image changes are verified by building the real `image/Containerfile`. The round-1 offline overlay was removed as
    out-of-scope build tooling; that build used only the downloads the Containerfile already makes.

## What it does

A snapshot is a named pair covering the VM's root disk and its `/workspace` custom volume, with its kind and creation
time recorded. **Clean** pairs are taken with the VM stopped and kept 7 days. **Crash** pairs are taken every 30 minutes
by `vegetableos-snapshots.timer` (a root-only `veg-node workspace snapshot-tick`): the VM is frozen across both disk
snapshots and resumed, so the pair is crash-consistent across both disks; they are kept 24 hours. Retention is bounded
by age and a hard count cap, never prunes the newest clean pair or a restore target, and a crash pair is skipped with
`SNAPSHOT-SKIP` when #VOBP2T1 pool admission would refuse.

`restore` stops the VM, takes a pre-restore clean pair and aborts if that fails, writes a durable barrier, rolls back
both disks and re-checks the instance, then clears the barrier. Any failure after the barrier keeps the VM stopped and
blocks start, capture and pruning until an operator acts. An interrupted crash capture that provably changed nothing is
resumed and cleared on the next tick; otherwise `SNAPSHOT-FROZEN` alerts and keeps blocking. The CLI states the scope
plainly: restore rolls back this workspace's local disks and its own Incus configuration and devices, and nothing outside
the VM (pushes, messages, spend). A marker leaves the seam for Phase 3 to issue new broker credentials after a restore.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T8.round1.opus.txt) | NOT CLEAN (1 high, 2 medium, 3 low) | `--pull=never` in `rechunk.sh` would break the tag-triggered release image build on a fresh runner; the real Containerfile was never built (offline overlay) and the evidence said it was; the restore barrier had no tests; interrupted captures could wedge a workspace frozen; scope wording omitted instance config |
| Opus 2 | [`round2`](VOBP2T8.round2.opus.txt) | **CLEAN REVIEW** | one optional low, two nits |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker and the disposable dev VM, at `08f5165`.
`cargo-deny` ran `--offline` against the cached advisory database there; `mise run check` and `mise run deny` also pass
on the workstation with a fresh one.

- The real `cargo xtask image` passes: the Containerfile's node stage builds `veg-node`, and its final step enables the
  timer; image, rechunk and `bootc container lint` checks pass. The ISO was rebuilt from that image (with a task-local
  copy of the ISO script whose package install was replaced by presence checks; the committed script is unchanged).
- `cargo xtask itest restore` passes on that ISO, staging the bench-built debug `veg-node` and debug `veg`, plus
  `target/release/veg-node` from the bench (not extracted from the image). The main assertions used debug `veg-node`;
  the release binary was exercised only for the test-clock rejection: files written to
  the root disk and `/workspace`, deleted with `find -delete`, and restored with matching hashes on both disks; the
  pre-restore pair restores the deleted state; a fault-injected pre-snapshot failure aborts with the disks untouched; a
  failed volume rollback leaves the barrier in place and both recovery pairs intact; the timer takes crash pairs of a
  running VM; expiry and the count cap prune on schedule with a debug-only test clock the release binary ignores.

## Final verdict

**CLEAN REVIEW** (Opus round 2).

## Follow-ups

- Optional (round 2): resume a VM left frozen when the journal has no pending record and no restore barrier; today it
  alerts and stays frozen (fails safe).
- Phase 3: issue new broker credentials after a restore (the marker is in place); broker bindings must not live in
  instance config, which restore rolls back.
- Phase 4: passkey-gated restore from the UI and `veg restore` through the hub.
