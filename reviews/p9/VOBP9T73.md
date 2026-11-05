# #VOBP9T73 — Move workspaces to OpenCode 2

- Branch: `vob/p9/t73-opencode-v2`; base: `6e729210`.
- PR: not filed; implementation handoff only, no push.
- Reviewed implementation: `040f7d7c56cb03f825e5877ac6c03ad1196e5474`.
  The final amend adds this review record only.
- Review model: Claude Opus 5.5, effort high, two rounds.
- Requested CLI form: `claude -p "<review prompt>" --model opus`.
  Execution used T3 `delegate_task` with `providerInstanceId: claudeAgent`,
  `model: claude-opus-5-5`, `options: {effort: high}`, `role: review`,
  `isolation: shared`, `mode: wait`, as required by the active T3 orchestration
  instructions for another provider. No CLI review command was run.
- Both prompts required reading AGENTS.md, the delivery brief and
  `/home/lode/.agents/skills/code-review/SKILL.md`, applying the Standards and
  Spec axes and relevant Rust, TypeScript and security practices, reviewing
  `git show HEAD`, reporting findings by severity or `CLEAN REVIEW`, and making
  no code changes. Round 2 also supplied every prior finding and its fix.

## Round 1

Reviewed `0943cd7b85e20141f2d944028b4ab5857987372c`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T73.opus.txt`.
Verdict: changes requested (two medium, three low, three nits).

- M1: restored the still-supported `OPENCODE_DISABLE_AUTOUPDATE=true`, asserted
  it in tests, corrected the documentation.
- M2: updated the guest MCP bench check to `mcp.servers` and the recipe bench
  check to template 3.5.0. Syntax checked; live bench execution remains external.
- L1: updated workspace/update docs and runner README for 3.5.0.
- L2: clarified that client policy is a default, while deterministic guest
  egress and the broker enforce access.
- L3: blocked ACP `--login` and `--login=...`, with tests.
- N1: retained both new and legacy local server password variables.
- N2: renamed the template refresh test to match 3.5.0.
- N3: normalized mixed legacy/native MCP maps, preserved global timeout and
  custom servers, and tested managed-entry removal and idempotence.

## Round 2

Reviewed `040f7d7c56cb03f825e5877ac6c03ad1196e5474`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T73.round2.opus.txt`.

> Verdict: CLEAN REVIEW.

Opus confirmed all round 1 findings fixed and no Critical, High, Medium or Low
findings. It reran the two config/archive tests and two MCP delivery tests.
One optional nit remains: hand-written legacy remote OAuth entries with
camelCase OAuth keys are not renamed when moved under `mcp.servers`; such an
entry may need re-authentication. Normal template refresh resets home config,
and owner-managed entries do not use these keys. This does not affect the
mandatory tenant MCP or the credential/egress boundary.

## Validation

On `db-xps-02`, in the task worktree:

- `CARGO_INCREMENTAL=0 mise run install`: passed.
- `python3 templates/ubuntu-26.04/test-opencode.py`: passed (two tests).
- `python3 templates/ubuntu-26.04/test-agents-md.py`: passed.
- `python3 templates/ubuntu-26.04/test_cache.py`: passed (23 tests).
- `node --test scripts/guest-mcp-delivery.test.mjs`: passed (two tests).
- `CARGO_INCREMENTAL=0 cargo xtask template --manifest-only`: passed;
  generated inventory and notices only, no image build.
- Verified official 2.2.5 archive bytes against the exact release digest;
  upstream MIT licence matches the retained notice byte-for-byte.
- Verified binary with the wrapper environment and an isolated temporary home:
  authenticated `/api/info`, `/api/config`, `/api/provider`, `/api/model` passed.
  Used only a fake capability and mock MCP command; no broker/model request.
- `bash -n xtask/itest/recipe-codex.sh` and
  `python3 -m py_compile xtask/itest/guest-mcp.py`: passed.
- Full gate after fixes: `CARGO_INCREMENTAL=0 mise run check`, exit 0,
  `/tmp/vob-t73-gate4.log`, 155.20 seconds. All 112 script tests passed.
  Earlier failures (new untracked policy, runner base pin, two stale version
  fixtures) were corrected before this pass.
- Markdown link check after final docs correction: passed.

T3 Code 0.1.6 compatibility is confirmed from its dedicated v2 driver and
upstream CLI/API sources. Parent acceptance still requires the signed template
build, both bench checks, a live T3/broker/tenant MCP turn, owner MCP add/remove,
a long command and compaction with the installed instruction/tool inventory.
No image, SSH, push, PR or external service mutation was performed. No invariant
conflict or founder decision is outstanding.
