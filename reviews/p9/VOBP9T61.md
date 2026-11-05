# #VOBP9T61: Remove task templates and budgets

- Branch: `vob/p9/t61-no-templates`; base `13da8c9a1c9b35b1857a04b9ce48cbb1cc29324d`.
- PR: none; this implementation task forbids pushes and PR creation.
- Review model: Claude Opus 5.5, high effort, independent read-only review.
- Invocation: T3 `delegate_task` with `target.providerInstanceId = claudeAgent`, `target.model = claude-opus-5-5`, `target.options.effort = high`. The runtime requires this provider routing instead of a shell `claude -p ... --model opus` invocation.
- Guidance: repository CLAUDE.md/AGENTS.md, common workspace brief, `code-review` skill and relevant Rust, TypeScript and security review practices; review `git show HEAD`; no delegated subreviews or code changes.

## Round 1

Reviewed commit: `5985ec330abfcc6b120eb8b66e19f579f9be7299`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T61.opus.txt`.
Verdict: **not clean** (2 Medium, 5 Low; no invariant break).

Resolutions:

- M1: fleet listing queries Incus without the lifecycle lock; only name and state are projected, capped at 50. Obsolete mapping removal tolerates concurrent removal.
- M2: owner-plane bench checks refuse removed template operations; guest MCP expects `usage`; containment checks actual/unknown usage instead of reservations; multinode instructions use workspace tool names.
- L1: usage aggregation saturates; a regression test records three extreme usage values and reopens the broker successfully.
- L2: each prompt is a single bounded untrusted `work_prompt` ledger record after successful lifecycle start. Node tests check exact reconstruction, bounds and trust. Delivery remains deferred to T62.
- L3: restore coverage again checks runner-token exclusion, persistent update pauses, multiple tasks and longest expiry.
- L4: broker spend-monitoring control, node socket polling and active spend alert generation are removed. Historical metric/event decoding remains documented and readable.
- L5: listing exposes only names/state; operations docs explain old guest MCP refresh and refused `budget`; the prompt schema explicitly states its UTF-8 byte limit.

Validation on `db-xps-02`: `CARGO_INCREMENTAL=0 mise run check` passed before round 1; corrections rerun workspace Clippy, targeted Rust tests, generated OpenAPI/client checks, shell syntax and Python compilation. The full gate passed again for round 2.

## Compatibility and limits

Old ledger reservation/budget types remain solely for historical reads. Legacy ceiling config is ignored. Requests retain authentication, panic, restore, concurrency and update-pause enforcement. Budget-based runner caps and old overrun pauses are removed under decision 64; revoked tokens stay revoked. Existing guest images need refresh to advertise `usage`. Bench integration execution and image builds are left to the parent on the dev bench; no SSH or image build was performed here.

## Round 2

Reviewed commit: `d9916c372505c0bdc46acb5b5f2a166951dbd667`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T61.round2.opus.txt`.
Verdict: **not clean, but only Low findings**; no High/Medium issues or invariant conflicts.

- Corrected the remaining “template-defined start_work” and workspace-access budget wording.
- Remote prompts now use bounded stdin through a root-only entry point, with the same closed control grammar; hub and node reject empty prompts and unsafe controls before dispatch. Normal tabs and multiline text remain supported.
- Added bench happy-path checks for workspace listing, starts with/without a prompt, stdin dispatch, the exact untrusted prompt ledger row and tenant `usage` scope. Removed legacy ceiling fields from four bench configurations. These bench checks are syntax-checked here; execution remains with the parent on the bench.
- Added a lock-held listing regression, restored uplink-filter checks and covered prompt byte/control validation and stdin selection.

Round 3 reviews the amended implementation; final validation and verdict are appended when available.

## Round 3

Reviewed commit: `cfcd1cbc7c4b628929dcf77e968291ef1b0b913f`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T61.round3.opus.txt`.
Verdict: **not clean: 1 Medium, 0 High, 0 Low and 2 Nits**; no invariant conflicts.
The full local gate passed for this revision.

- Fixed both bench start pipelines to select the final JSON line after lifecycle diagnostics before passing it to jq. Synthetic diagnostic-plus-JSON parsing and shell/Python syntax checks pass. Real owner-plane execution remains explicitly unclaimed and required on the parent's dev bench.
- Removed stale template/budget wording from the operator and Rakazo recipe documentation.
- Moved template-store cleanup to fleet-agent startup (with first-start fallback), so listing performs no writes.

Round 4 records the final independent verdict after these corrections.

## Round 4: final verdict

Reviewed implementation: `0aa8a40d0970315e895c91fad0370b2d53f145c0`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T61.round4.opus.txt`.

> CLEAN REVIEW.

Opus reported no High, Medium or Low findings and no invariant conflicts. All previous findings were verified resolved. The final evidence-only amendment changes this record and the plan's review status; implementation remains identical to the reviewed commit.

Validation on `db-xps-02`, worktree `/home/lode/.t3/worktrees/vegetableos/t3-a59a2ba7`:

- `CARGO_INCREMENTAL=0 mise run check`: **PASS**, 126.59 seconds, log `/tmp/t61-gate-round4.log` (format, lint, typecheck, Rust/JS tests, builds, dependency/licence checks, links and script tests).
- Independent round-4 shell syntax and diagnostic-plus-final-JSON parsing checks: **PASS**.
- Real bench integration execution and image builds: **not run**; explicitly assigned to the parent by the common brief. The updated owner-plane, containment and guest-MCP checks still need execution on the dev bench before live bench evidence is claimed.

No invariant conflicts or founder decisions are outstanding. Prompts are accepted only as untrusted ledger data; agent delivery remains T62. A root-state disk error during legacy-template cleanup can prevent fleet-agent startup until repaired; the reviewer noted this as optional, non-blocking operational hardening.
