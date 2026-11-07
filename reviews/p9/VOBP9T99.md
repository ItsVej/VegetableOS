# #VOBP9T99 — Served Claude catalog review record

Original branch `t3/claude-models-newest-first`, base `master` at `c59516b1`.
Delivery branch `vob/p9/t99-claude-model-catalog`, base `4445c1ef`.
Opus round 1 reviewed `3dedbf35` (implementer: GPT-6.1 Sol); this commit amends it.
No PR opened during this fix-up.

## Problem

The approved Claude route still pinned one Sonnet model despite decision 57.
The initial catalog implementation sorted date before tier and assigned one
model to every Claude Code role. Adapter outages also looked like invalid guest requests.

## Change

Intersect validated Claude IDs with the live, authenticated loopback catalog.
Sort generation, minor, tier (opus > fable > sonnet > haiku), date and exact ID,
all descending, in the broker and account inventory. Claude Code chooses the
first model for its main role, newest served model per tier, nearest served tier
when absent (stronger on ties), and newest Sonnet for subagents or the main model
if Sonnet is absent. Preserve the previous fixed offline fallback.

Catalog failures return 503 `models paused: subscription unavailable` with
`PolicyDenied`. Explicitly refuse non-success catalog responses. Both launchers
handle HTTP protocol failures; Claude validates the capability before discovery.
Restore the account inventory's 256-entry bound. Delivery adds an explicit `catalog_providers: ["claude"]` grant to the
passkey-bound route payload and its approval summary. Old configurations default
to no catalog grant and keep exact IDs. Template 3.6.1 carries Pi discovery;
old template egress policies remain shipped. A catalog outage keeps independently
approved GPT models visible.

## Verification

On `db-xps-02`, in `/home/lode/.t3/worktrees/vegetableos/t3-5bc5e407`:

- `CARGO_INCREMENTAL=0 cargo test -p veg-broker --locked`: passed.
- `node --test scripts/claude-catalog.test.mjs scripts/workspace-claude.test.mjs`:
  passed, including mixed dated/undated catalogs, role defaults and HTTP fallbacks.
- Full gate: `CARGO_INCREMENTAL=0 mise run check`: `GATE_EXIT=0`. The initial
  attempt stopped on Clippy `single_match_else`; changed that branch to `if let`
  and reran the complete gate successfully.
- Live account sign-in and T3 tool/stream acceptance remain parent checks.

## Opus review

Round 1 command shape, as for the prior review record:
`claude -p "<independent reviewer prompt for 3dedbf35, code-review + security-review checklists>" --model opus`.
The supplied raw output does not include the exact prompt/invocation; this is
not a claim that the placeholder command was run during this fix-up.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T99.round1.opus.txt`.

Verdict: **"not a clean review"** (one Medium and five Low findings).

1. **Medium, ordering and defaults:** tier now precedes date in Rust and Python;
   launcher defaults are per tier and subagents prefer Sonnet. Mixed dated and
   undated tests cover both reported counterexamples and absent-tier fallback.
2. **Low, catalog outage:** return the subscription-unavailable 503 and
   `PolicyDenied`; a broker test checks status, message and ledger rule and
   excludes `InvalidRequest`.
3. **Low, HTTP protocol failures:** both discovery functions catch
   `http.client.HTTPException`; tests exercise `IncompleteRead` and `BadStatusLine`.
4. **Low, token validation order:** discovery validates before constructing or
   sending the request; invalid-token tests assert no network call.
5. **Low, catalog-entry cap:** restore `[:256]` and verify a 257-entry inventory
   retains only the first 256.
6. **Low, test gaps:** Rust tests reject a valid JSON body over 64 KiB and a
   stalled response at the two-second deadline; the 302 response has valid
   catalog JSON and is refused without contacting the redirect target. A real
   broker listing test checks exact order and excludes Claude for a runner.

The original approval-meaning note was superseded during delivery: a fresh
node-verified passkey grants catalog access; old exact approvals are unchanged. No second Opus review was requested or run by this implementation
sub-agent; independent confirmation and a final `CLEAN REVIEW` remain with the parent.


## Delivery verification

The delivery delta has focused coverage for legacy configuration deserialization,
exact-model preservation, an explicit catalog grant, rejected provider grants,
CI restrictions, passkey payload drift, approval wording and GPT listing during
a Claude catalog outage. Narrow broker, node, UI and script checks passed on
`db-xps-02` in `/home/lode/.t3/projects/vegetableos`.

Full gate `mise run check` passed on `db-xps-02` (exit 0, 133.24 s;
`/tmp/vegetableos-t99-delivery-check.log`, 329 UI tests). The first attempt
correctly refused an untracked Containerfile source; after staging the new
egress policy, the complete gate passed. Fresh two-axis Opus review of the
complete delivery diff found the version references described below.
The historical reviews above do not cover the delivery delta. Live model calls
and template import remain deployment checks, not claims of local test coverage.


### Delivery Spec axis

Opus 5.5 via T3 Code `delegate_task`, high effort, read-only; skills
`code-review` (Spec axis) and `ponytail` (full). Reviewed delivery head
`2ce8e65a021e27ba5d030b2aa752e7deef786770`, base `4445c1ef`.
Verdict: **"not clean"**, one mechanical version blocker:
`xtask/itest/recipe-codex.sh` still expected 3.6.0. Updated its assertion and
comment to 3.6.1, and updated the four current-version documentation references
identified by the reviewer. Historical 3.6.0 release notes and retained policies
stay intact. `bash -n xtask/itest/recipe-codex.sh` passes. The complete `mise run check`
rerun passed (exit 0, 157.97 s, 329 UI tests), recorded at
`/tmp/vegetableos-t99-delivery-check-r2.log`. The hardware bench drill itself has not run.

The reviewer found catalog sorting, launcher defaults, explicit catalog passkey
grant, legacy exact-model preservation, approval display, GPT outage handling,
CI restrictions and credential isolation correct. Tier-before-date ordering is
explicitly documented and was noted without objection. Live owner account and
passkey execution, a live T3 tool turn, and template import remain deployment
checks. This is not a claim of a clean Spec recheck.


### Delivery Standards axis

Opus 5.5 via T3 Code `delegate_task`, high effort, read-only; skills
`code-review` (Standards axis and smell baseline) and `ponytail` (full).
Reviewed the same delivery head and base as the Spec axis.
Verdict: **"NOT A CLEAN REVIEW"**. The two blockers were the stale recipe-codex
version assertion (also found by Spec) and current-version operator docs.
The parent fixed both directly, including adding 3.6.0 to the documented
refresh-source list. The plan now states a fresh catalog passkey grant, the
actual ordering, and this review record. Optional launcher deduplication and
removal of Pi's global model list were declined to keep the delivery small.
The reviewer independently traced the passkey, legacy grants, CI restrictions,
credential isolation, catalog bounds/failures, ordering and template packaging
and found those correct. No implementation blocker remained apart from the
version synchronization. Final Opus verification is recorded below.


### Final delivery review

Opus 5.5 via T3 Code `delegate_task`, `claudeAgent`, high effort, read-only;
skills `code-review` criteria and `ponytail` full. Reviewed `8e0a9ffd` against
`4445c1ef`, emphasizing `2ce8e65a..8e0a9ffd` and the prior findings.
The reviewer confirmed B1, B2, N1 and N4 resolved, and found no remaining
code or documentation issues. The only final objection was the inherited
commit body, which still described the old exact-route interpretation and
an unperformed template bump. The parent replaced that message with the
actual explicit catalog grant and 3.6.1 behavior; no runtime tree change.

Final conditional verdict, quoted: **"Once the commit message is amended,
this is a CLEAN REVIEW with no further code changes needed."**
That condition is fulfilled by the final delivery commit. Both Standards and
Spec are clear; this paragraph records the final verdict without claiming
another code review was run. The current record is the only post-review file
change. Template assembly and live owner/passkey acceptance remain separate.
