# Review record: #VOBP2T3 (language runtimes in the workspace template)

- **Branch:** `vob/p2/t3-runtimes`, stacked on #VOBP2T2 (PR #18). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T3; …)` line);
  skills: `code-review`, `security-review`, `tdd`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench.

## What it does

Adds the T3 languages and runtimes tier of `plans/agent-toolkit.md` to the Ubuntu 26.04 template (version 2.1.x): uv,
mise, Volta with Node 24, pnpm 12.15.0 (matching this repo), Bun, Ruff, rustup with Cargo, Clippy, rustfmt and
rust-analyzer, the .NET SDK, and sccache (installed, opt-in, not wired in). Every input is pinned by URL and SHA-256 or
comes from the signed package snapshot, and toolchains are pre-installed at build time, so their default version checks and the tested offline operations need no
first-boot download. This does not disable project-triggered installs: rustup may fetch a toolchain selected by
`rust-toolchain.toml`, and Volta may fetch versions pinned in `package.json`. Those requests still require allowed egress.
Rustup self-update, uv Python downloads, mise auto-install, update notifiers and telemetry are off.
Volta owns `node` and `npm`, standalone pnpm comes first through `/usr/local/bin`, and mise runs only when called. The
same environment reaches non-shell processes through `/etc/environment` and `environment.d`. pnpm and uv clone files
instead of copying them.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T3.round1.opus.txt) | NOT CLEAN (3 should-fix) | pnpm two majors behind this repo and other pins stale; pnpm-only keys in `~/.npmrc` made every npm command warn, unseen by the test; telemetry opt-out and PATH only in shell init |
| Opus 2 | [`round2`](VOBP2T3.round2.opus.txt) | **CLEAN REVIEW** | five minor findings |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker for all privileged and QEMU work, at `2f75d9f`.
`cargo-deny` ran `--offline` against the cached advisory database; it passes here with a fresh one.

- `mise run check` and `mise run deny` pass.
- `cargo xtask template` twice with identical `tools.json`; `cargo xtask itest template` passes with 60 tools offline,
  exact `npm` and `pnpm` output with empty stderr, 12 clean-login PATH checks, the environment present in a process
  started without a shell, and the node still exposing no vsock listener.
- **Size:** the template image is 2.262 GiB on a 12 GiB virtual disk (1.06 GiB before this task). #VOBP2T6 must give
  workspaces a root of at least 12 GiB.
- Versions were chosen from release metadata cached on the bench, without extra API calls; pnpm deliberately matches
  this repo.

## Final verdict

**CLEAN REVIEW** (Opus round 2).

## Follow-ups

- Volta upstream has declared itself unmaintained; mise could own Node in workspaces later (founder decision).
- #VOBP2T6: root disk of at least 12 GiB.
