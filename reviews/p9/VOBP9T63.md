# VOBP9T63 — one-step T3 Code workspace setup

- PR: not opened; this implementation task forbids external writes.
- Branch: `vob/p9/t63-t3-setup`.
- Reviewed commit: `883d26b53cf30150517a6f980ee44ea0f4977961`. The final amendment adds only this review record and its plan reference.
- Host: `db-xps-02` (Linux).
- Worktree: `/home/lode/.t3/worktrees/vegetableos/t3-ab8aa156`.
- Final verdict: **CLEAN REVIEW**, Opus round 5, 2026-11-05.

## Review invocation

The runtime requires cross-provider work through T3 delegation. No `claude` CLI command was run.
Each round used a new `delegate_task`, shared checkout, read-only review role, `mode: wait`,
`target: { providerInstanceId: claudeAgent, model: claude-opus-5-5, options: { effort: high } }`.
The reviewer read `AGENTS.md`, the common Phase 9 workspace brief, and the `code-review` skill,
and checked both standards and spec, including Rust, TypeScript and security practices.
Prompts required review of `git show HEAD`, findings by severity or `CLEAN REVIEW`, no source edits,
no external writes, and raw reports in the archive. Round 5 rechecked the final documentation-only
change after round 4 found no remaining code correctness or security issue.

## Findings and resolutions

1. Round 1 (`95462fe`): removed secret-copy guidance and automatic current-directory `hub.toml`
   reads; added explicit metadata input, cache probing before downloads, host copying, accurate
   command names, private new SSH-directory permissions, workspace fingerprint guidance and
   upstream-compatible installation locking.
2. Round 2 (`f3ecde9`): preserved write-mode operation through an existing LAN-only hub route
   without Cloudflare metadata; kept Connect account risks visible before approval; named stale-lock
   recovery; rechecked readiness after locking; hashed and transferred the same file handle;
   rejected irrelevant uninstall metadata flags.
3. Round 3 (`2329a36`): recorded the task's explicit pinned-runtime delivery direction as a narrowly
   scoped clarification of decision 52, declared the bundled Cursor and Anthropic SDKs, and fixed
   the integration test to exercise plain `--write` with no secret hub block.
4. Round 4 (`1aa51be`): marked the historical Phase 4 no-pin/guest-download instructions as
   superseded by T63. Optional nonblocking nits remain in the round-4 archive.
5. Round 5 (`883d26b`): verified the historical plan cross-reference and policy consistency.
   **"CLEAN REVIEW"**; no critical, high, medium or low findings, and no security invariant conflict.

Raw reports: `/home/lode/.t3/vob-review-archive/VOBP9T63.opus.txt`, then
`VOBP9T63.round2.opus.txt` through `VOBP9T63.round5.opus.txt` in the same directory.

## Validation

On db-xps-02, in this worktree, with `CARGO_INCREMENTAL=0`:

- `mise run install`: passed once, frozen lockfile.
- `mise run check`: passed on the final code; archived at
  `/home/lode/.t3/vob-review-archive/VOBP9T63.check.log` (183.61 seconds).
  UI: 298 tests; configurator: 45; install-config: 92. Rust workspace tests, builds,
  fmt, lint, typecheck, dependency checks, Markdown links and 104 script tests passed.
- Review-fix checks: `cargo test -p veg-cli --locked --test workspace_setup`,
  `cargo test -p veg-cli --locked workspace`,
  `cargo clippy -p veg-cli --all-targets --locked -- -D warnings`, UI tests,
  `mise run fmt:check`, Markdown links and `git diff --check`: passed.
- The final documentation-only cross-reference and review-record amendments receive link,
  format and diff checks. The reviewed runtime/UI code is unchanged.

CLI integration checks use a temporary HOME, config, working directory and fake tools.
The founder's real SSH config was never modified. The runtime script is exercised with a
small local fixture archive; Opus additionally verified exact remote-command quoting under fish.

## Operational bounds

Use T3 Code desktop **0.1.6** with the pinned workspace runtime. No live Incus/Access/desktop
connection or image build was performed; those remain bench/owner validation. No migrations,
remote jobs, pushes or PRs. Existing workspaces receive the runtime on owner-triggered `--write`.
No guest egress, T3 Connect policy or passkey rule changed. The narrowly scoped runtime licence
clarification follows the task's explicit delivery instruction; dependency/redistribution gates
and the prohibition on Claude model routes remain unchanged.
