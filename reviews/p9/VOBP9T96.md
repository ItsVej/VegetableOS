# #VOBP9T96 — Codex wrapper and T3 title generation review record

Commit by GPT-6.1 Sol (`e8f9bbba`), fixed and amended by the parent; base `master` at `39985cdb`.

## Problem

In workspace `snoepje` (2026-11-06) T3 Code 0.1.7's thread-title generation failed:
`Codex CLI command failed: Workspace Codex uses the host task token and fixed broker provider`.
The guest Codex wrapper refused every `--config`, but T3 runs
`codex exec --config features.plugins=false --config features.apps=false [--config mcp_servers={…={enabled=false}}] … --config model_reasoning_effort="…" [--config service_tier="…"] … -`.

## Change

- `recipes/codex/codex-launch.py`: accept exactly those `--config` values (anchored patterns,
  `mcp_servers` entries only `"<name>"={enabled=false}`, TOML-checked); still refuse provider,
  base URL, auth, profiles, `--enable/--disable`, login/logout. A lone `-` is a positional; only
  `--` ends scanning.
- Tests in `recipes/codex/test_codex.py` and `scripts/containment2.test.mjs` (T3's exact argv,
  adversarial negatives). Recipe manifest pins refreshed. Template 3.5.1 and its egress policy,
  runner and docs.

Delivery: rebuild/import the template; existing workspaces need `veg-node workspace upgrade`
plus a signed root refresh or verified recipe install.

## Verification

- `CARGO_INCREMENTAL=0 mise run check` after all fixes: `GATE_EXIT=0` (`VOBP9T96.gate.log`).
- `python3 recipes/stage.py` stages the Codex recipe with every pin verified.
- Live title generation is verified after the template deploy.

## Opus reviews

Command each round: `claude -p "<independent reviewer prompt, code-review + security-review checklists>" --model opus`.
Raw outputs: `/home/lode/.t3/vob-review-archive/VOBP9T96.round{1,2,3,4}.opus.txt`.

1. Round 1 — Medium: a lone `-` ended validation, but clap parses options after it, so
   `codex exec - -c model_provider=x` passed (a regression). Fixed by the parent with tests for
   `-` followed by `-c model_provider`, `model_providers.*`, `--profile`, `--oss`, `--enable`,
   `--local-provider`. Low: `service_tier` allows `flex`; kept (T3 sends `default`/`priority`).
2. Round 2 — argv validation clean; Medium: stale `test_codex.py` pin in the recipe manifest
   (also failed `recipe::tests::catalog_schema_and_all_local_pins` in the gate). Fixed.
3. Round 3 — High: the parent's amend swept the staged upstream Codex tarball into the commit
   (decision 52; GitHub's size limit). Removed before any push.
4. Round 4 — **CLEAN REVIEW**.
