# Review record: #VOBP2T7 (instant btrfs worktrees)

- **Branch:** `vob/p2/t7-instant-worktrees`, stacked on #VOBP2T6 (PR #22). The commit was kept local and amended until
  clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T7; …)` line);
  skills: `code-review`, `tdd`; focus: git correctness, snapshot semantics, benchmark honesty.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench; the round-4 and round-5 fixes by the parent
  (Claude Opus).
- **Decision for this task (parent): a stale build is never acceptable.** Where Cargo could keep a unit Fresh that
  reads the source worktree, `new` invalidates it; over-invalidating only costs a rebuild. No exception was accepted.

## What it does

`veg-guest`, a new guest-only crate installed in template 2.5.0 as a static binary, adds `worktree new <name> [--from
<worktree>]`, `list` and `rm`, with versioned `--json` output as the seam for #VOBP4T5's `veg-mcp`. It holds no
credentials, opens no listener, and the host `veg` CLI, `veg-node` and the broker gain no in-guest execution channel.

`new` captures HEAD and the index (with their timestamps) before taking a btrfs snapshot of the source worktree, so the
repository, `node_modules`, `.venv` and Cargo targets come along. It then registers the snapshot as a linked worktree
on its own branch. Paths that embed the old worktree are relocated (pnpm shims and state, venv scripts and editable
installs, repo Cargo config). Cargo units that could go stale are invalidated: every unit whose fingerprint references
the source path, and every unit of every in-tree package, in every Cargo target found inside the tree. Sources with an
operation in progress or unmerged entries are refused; `rm` refuses a dirty worktree without `--force`. Cargo targets
outside the tree are unsupported and documented.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T7.round1.opus.txt) | NOT CLEAN (3 medium, 4 low) | HEAD and index read after the snapshot; "builds incrementally" shown only as Fresh, with a possible false Fresh for files outside the package root; no scale evidence; pnpm shims and nested packages not relocated; crash leftovers broke `list`; in-progress Git state copied halfway |
| Opus 2 | [`round2`](VOBP2T7.round2.opus.txt) | NOT CLEAN (1 medium, 3 low) | stale builds when the Cargo target is not `<tree>/target`; the copied index lost its timestamp (same-second edits hidden); setuptools editable installs not relocated; scale point measured only traversal |
| Opus 3 | [`round3`](VOBP2T7.round3.opus.txt) | NOT CLEAN (3 low) | the same-second index test could not fail; the snapshot benchmark row skipped rebuild work; `CARGO_MANIFEST_DIR` and build-script outputs stayed Fresh |
| Opus 4 | [`round4`](VOBP2T7.round4.opus.txt) | NOT CLEAN (2 low, nits) | an unparsable `Cargo.toml` anywhere made `new` fail; the fixture measured no Rust dependency reuse |
| Opus 5 | [`round5`](VOBP2T7.round5.opus.txt) | NOT CLEAN (1 low, nits) | skipping an unparsable manifest could leave its old units Fresh |
| Opus 6 | [`round6`](VOBP2T7.round6.opus.txt) | **CLEAN REVIEW** | two cosmetic nits |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker and the disposable dev VM, at `bdcde54`.
`cargo-deny` ran `--offline` against the cached advisory database there; `mise run check` and `mise run deny` also pass
on the workstation with a fresh one, including at the final commit.

- Template 2.5.0 built twice with identical `tools.json` and helper binary.
- `cargo xtask itest worktree` passes offline in a workspace VM created by `veg-node workspace create`: the new worktree
  of a warmed multi-language fixture is a clean linked worktree on its own branch; edits rebuild exactly the expected
  crates and print the new output while `main` stays Fresh; raw-snapshot controls show the false-Fresh cases (outside-root
  include, nested and configured targets, `CARGO_MANIFEST_DIR`, build-script output) that the managed snapshot fixes;
  pnpm, venv and editable installs resolve from the new path; same-second edits are visible on btrfs; refusals and
  fault-injected rollback work.
- **Scale point:** 0.776 s for `new` with 100,000 dependency files, 3,000 shims, 400 fingerprint units and 512 MiB of
  target data. One synthetic point, not a latency bound.
- **Benchmark (`hyperfine`, every row ends with the same built tree):** btrfs `worktree new` + build 1815.8 ms; ext4
  `git clone` + install + build 2721.2 ms; ext4 `git worktree add` + install + build 2710.6 ms. The fixture has no
  registry crates, so reuse of compiled Rust dependencies is not measured; warm caches, nested KVM and a small fixture
  apply.
- **Round-4 and round-5 fixes (parent):** an unparsable `Cargo.toml` no longer fails `new`; its `[package]` name is
  scanned best-effort and its units are still invalidated. Each unit test fails against the previous code and passes
  with the fix. The VM suite was not rerun for these changes, which only touch package discovery in `relocate`.

## Final verdict

**CLEAN REVIEW** (Opus round 6).

## Follow-ups

- Round-6 cosmetic nits: a test comment in `crates/veg-guest/src/lib.rs` still says an unparsable manifest "is
  skipped" (it is now scanned); one long line in `docs/workspaces.md`.

- #VOBP4T5: `veg-mcp` serves `worktree` by calling `veg-guest … --json`.
- The workspace volume is 4 GiB; real projects with large `target/` and `node_modules` will need a larger default or
  a size option.
