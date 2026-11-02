# Phase 5 ProBook bench

Run locally on the ProBook dev bench, one disposable VM suite at a time. Keep
at least 25 GiB free; use file-backed scratch disks and never a physical disk.
Export `CARGO_INCREMENTAL=0` before every Cargo or mise command. Use the pinned,
cached ISO and template inputs for the offline suites.

Phase 5 suite list:

1. `cargo xtask iso`, then `cargo xtask itest installer --iso target/iso/vegetableos-live.iso`
2. `cargo xtask itest template`
3. `cargo xtask itest containment-2`
4. `cargo xtask itest t3-access`
5. `cargo xtask itest egress`
6. `cargo xtask itest guest-mcp`
7. `cargo xtask itest owner-plane`
8. `cargo xtask itest restore`
9. `cargo xtask itest workspace`
10. `cargo xtask itest containment-1`
11. `cargo xtask itest pool`
12. `cargo xtask itest recipe-codex`
13. `cargo xtask itest worktree`
14. `cargo xtask itest recipe-rakazo --dry-run`

The changeset suite belongs to Phase 6 and does not exist on the Phase 5 base.
It is excluded from this list; do not add a stub.

For RUN5, fix and pass each run-4 failure, then rerun these six suites in order:
`template`, `containment-2`, `t3-access`, `owner-plane`, `restore`, `containment-1`.
Run `mise run check` and `mise run deny`, fold the bench work into #VOBP5T14,
and rerun `mise run check` on that commit. Record both passes and failed
attempts, log paths, exact assertion corrections and the measured upstream
link-local drop layer. The independent scratch configuration must still prove
that the veg fence drops on its own.
