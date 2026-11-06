# #VOBP9T95 — Installed agent providers in T3 settings review record

Commit by GPT-6.1 Sol (`8aafeece`), amended by the parent; base `master` at `80af90d3`.

## Problem

In workspace `snoepje` (2026-11-06) the founder's T3 app listed only Codex and Claude, although
OpenCode is installed. T3 enables only provider instances present in
`~/.t3/userdata/settings.json` `providerInstances`; Codex and Claude are its built-in defaults.
Adding `{"opencode":{"driver":"opencode","enabled":true}}` by hand made T3 report OpenCode
ready and authenticated within seconds, without a restart.

## Change

- `templates/ubuntu-26.04/t3-provider-settings.py`, run as ubuntu on every workspace start from
  `crates/veg-node/src/t3_runtime.rs`: merge an enabled instance for each installed
  VegetableOS-provisioned CLI (table, today `opencode`), preserving all other keys. Owner
  `enabled: false`, or an owner entry with another `driver` under the same ID, wins. Symlinks,
  foreign files, oversized/invalid JSON are refused and left untouched; best-effort, never
  fences a start.
- Image `.dockerignore`/`Containerfile` include the script (`include_str!`), runbook section, plan.

## Verification

- Implementer: focused Rust tests, 104 script tests, `CARGO_INCREMENTAL=0 mise run check`:
  `GATE_EXIT=0`.
- Parent, after the review fixes: `node --test scripts/t3-provider-settings.test.mjs` passes,
  then `CARGO_INCREMENTAL=0 mise run check` again: `GATE_EXIT=0` (log `VOBP9T95.gate.log`).
- Live: the same entry, written by hand on `snoepje`, was picked up by T3 0.1.7 without restart.

## Opus review

Command: `claude -p "<independent reviewer prompt for 8aafeece, code-review + security-review checklists>" --model opus`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T95.round1.opus.txt`.

Verdict: **CLEAN REVIEW**. Optional notes, both fixed by the parent with tests:

1. An owner entry reusing the `opencode` ID for another driver was reset every start. Now
   skipped.
2. Special mode bits (setuid/setgid/sticky) were copied to the new file. Now masked to `0o777`.

To confirm live after deploy: T3 accepts a settings file that holds only `providerInstances`
(all its keys are optional in the 0.1.7 schema), and switching a provider off in T3 writes
`enabled: false` rather than deleting the entry.
