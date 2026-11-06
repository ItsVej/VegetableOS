# #VOBP9T97 — Workspace Claude Code upgrade review record

Commit `a8c3f3fc` (implementer: GPT-6.1 Sol), base `master` at `80af90d3`.

## Problem

T3 Code 0.1.7 in workspace `snoepje` warned: "Claude Code v2.1.31 is too old for Claude Opus 4.7.
Upgrade to v2.1.111 or newer to access it."

## Change

Pin Claude Code 2.1.311 linux-x64 from Anthropic's stable channel in
`deploy/workspace-clis/claude-install.py` (size 293776752, SHA-256
`86dc1fcc69498159eaf15f446613e847010f9036bfbbdffd4c49350be8489ada`), keep the launcher's broker-only
environment and add the new release's update/marketplace switches, and update tests and
`docs/decisions/simple-multi-provider.md`. The launcher model default stays
`claude-sonnet-4-5-20250929`, the broker's only approved Claude model.

## Verification

- Gate: `CARGO_INCREMENTAL=0 mise run check` on `db-xps-02`: `GATE_EXIT=0` (implementer).
- Manifest re-checked by the parent: `.platforms["linux-x64"]` of
  `claude-code-releases/2.1.311/manifest.json` lists the same checksum and size.
- Live (2026-11-07, hub `veg-hub-01`): the committed `claude-install.py` + `claude-launch.py`,
  run exactly as `workspace_clis.rs` runs them, installed into `snoepje` (`INSTALL_EXIT=0`);
  `claude --version` → `2.1.311 (Claude Code)`; `claude login` → refused.
- A model turn could not complete: the hub's CLIProxyAPI has only a Codex account signed in, so
  every `/v1/messages` request (also a minimal hand-written one) gets `400` from the adapter and
  `502 request rejected` from the broker. GPT through `/v1/responses` returns `200`. This is
  pre-existing and independent of the CLI version.

## Opus review

Command: `claude -p "<independent reviewer prompt for a8c3f3fc, code-review + security-review checklists>" --model opus`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T97.round1.opus.txt`.

Verdict: **CLEAN REVIEW**. Low notes, not blocking, all older than this commit or follow-ups:
the larger binary makes the 300 s install limit tighter on slow links; the guest installer
buffers the binary in memory; old cached binaries are never pruned; only `login`/`auth` are
refused (e.g. `setup-token` reaches the binary but has no vendor egress); tests don't assert
the refusal. The pin was confirmed by the parent, as the reviewer requested.
