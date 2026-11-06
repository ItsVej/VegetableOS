# #VOBP9T93 — T3 Connect failure explanations review record

Branch: `vob/p9/t93-t3-connect-errors`; base: `master` at `fcb9b58e` (merge of #93).

## Problem

Founder, 2026-11-06: "Please show a better error message on failure of connecting." The
T3 sign-in card showed the node's terse reason (for example "T3 up exited with code 1") as
plain status text.

## Change

`apps/ui/src/components/t3-login.tsx` maps the node's fixed reasons to a `role="alert"` panel
with a plain headline, the next step, and the original reason under "Details"; the polite status
line is hidden while the alert shows. Covered reasons: account machine limit, relay-client download,
10-minute deadline, unrecognised sign-in link or code, T3 Connect off, stopped workspace, restore
pending, rate limit, Frost (both panic reasons), lost contact (`… unavailable`, with or without a
sanitised suffix), runtime download in progress, other runtime failures, setup changed, `t3 login`
and `t3 up` exits. Unknown reasons stay generic. UI only: node reasons are unchanged and are fixed
strings, so no raw guest text is displayed. Screenshots: `docs/screenshots/t3-connect-errors/`
(390px and 1280px light, 390px dark).

## Verification

- `pnpm exec vitest run src/components/t3-login.test.tsx`: 30 passed (mapping table for every
  branch, alert rendering, hidden status line).
- `CARGO_INCREMENTAL=0 mise run check` in `/home/lode/.t3/w93`: passed for each round
  (logs `VOBP9T93.gate*.log` in the review archive).

## Opus review

Command: `claude -p "<independent reviewer prompt: code-review skill, frontend/accessibility/UX-copy, node reason strings>" --model opus`.
Raw outputs: `/home/lode/.t3/vob-review-archive/VOBP9T93.round{1,2,3}.opus.txt`.

- Round 1, not clean: stopped-workspace advice, rate-limit and Frost branches, owner-blaming
  timeout copy, suffix-anchored "unavailable", ambiguous "this machine", missing test rows,
  dark capture. All fixed.
- Round 2, not clean: map `workspace must be Running`; runtime failures are node-side, so advise
  checking the fleet computer is online; match both Frost reasons (`node panic…`); dark-mode
  headline contrast (now `--text`). All fixed.
- Round 3 (commit `f4483231`): **CLEAN REVIEW**. All round-2 findings verified resolved. Optional
  nits not taken: "is online" could say "can reach the internet", and the Frost copy could point at
  Settings → Machines. The stale plan list it noted is fixed here (docs only).
- Gate rerun after round 3: `GATE_EXIT=0` (`VOBP9T93.gate3.log`).
