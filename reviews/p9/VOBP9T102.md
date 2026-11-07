# #VOBP9T102 — Grok harness integration

Branch `vob/p9/t102-grok`, base `6a6458ba`. Founder priority is Grok, then Agy,
then Muse; this task delivers Grok only. Parent implementation: GPT-6.1 Sol.

## Change

Fetch the official pinned Grok Build 1.0.77 runtime on the node, verify the archive,
decode in the guest as ubuntu, and verify the executable before atomic delivery.
Share the existing Claude installer mechanics without changing Claude's artifact
pin. Keep per-client availability. Install before T3 provider registration and
preserve owner opt-outs. Add the new delivery record to the snapshot journal's
existing metadata exclusions.

Grok uses a private profile, a workspace capability, broker-only Responses and
native `grok-4.7`. A fresh model-route passkey binds that exact ID; old policies
stay exact. The broker intersects Grok with the live subscription catalog, keeps
CI Codex-only, and refuses Grok on other protocols. The adapter permits xAI,
while all other excluded providers stay excluded. No guest credential, OAuth,
cross-vendor substitution, new egress or automatic metered fallback is added.

## Verification

On `db-xps-02`, `/home/lode/.t3/projects/vegetableos`:

- Focused broker tests passed, including explicit model approval, live inventory,
  wrong protocol and CI listing restrictions.
- Focused start-work tests passed (29); repeat-start provisioning regression
  passed after adding the Grok delivery metadata exclusion.
- Claude/Grok installer, profile and T3 registration checks passed. The installer
  test runs bounded fixture archive decoding and checks digest refusal preserves
  the existing executable. No vendor executable runs in that unit test.
- `python3 deploy/workspace-clis/probe-grok.py --binary <verified local pin>`
  passed using the actual native Grok 1.0.77: ACP initialize, T3's cached-token
  authentication path with a synthetic broker capability, native model discovery,
  session creation, streamed file-read tool/result/follow-up and cancellation.
  Output: `/tmp/vegetableos-t102-acp.log`. It uses a local synthetic Responses
  endpoint and isolated home; no live model account or entitlement is claimed.
- Full local gate `mise run check`: passed, exit 0, 131.96 s, 329 UI tests;
  `/tmp/vegetableos-t102-check.log`.
- Independent Opus Standards and Spec review: both **CLEAN REVIEW**, details
  below.

## Deployment limits

The earlier sign-in fix is deployed on hub52. Template 3.6.1 from T99 built on
`db-probook-01` and is being transferred. No new template software is needed for
Grok's runtime-only installation. Live xAI sign-in, owner passkey approval,
T3 readiness and a real native Grok tool turn through the broker remain owner
and deployment acceptance checks. Do not claim them from the local mock probe.


## Independent Opus review

Both axes reviewed exact head `134934e6a39841aa517f60d28d8b5c70a74f7cd9`, base
`6a6458baae19779e5c76596855d3a0a9aae14858`, through T3 Code `delegate_task`
with `providerInstanceId: claudeAgent`, `model: claude-opus-5-5`,
`options: {effort: high}`, read-only and without child agents. Skills:
`code-review` (assigned axis, Standards including the smell baseline) and
`ponytail` full. No CLI command is claimed for these tool-native invocations.

- Standards: **"CLEAN REVIEW"**, no blocking issues. Independently checked the
  unchanged Claude pin, bounded guest decoding, fresh exact model/passkey grant,
  catalog/protocol/CI restrictions, startup order and credential isolation.
- Spec: **"CLEAN REVIEW"**, no blockers. Independently checked the same delivery
  behavior and ran the pinned Grok `models` status probe, decoded the real
  archive with the exact Node output limit, and verified its executable hash.
  Confirmed T3 treats the wrapper's auth as unknown rather than unauthenticated.
- Both identified the missing Canopy Grok delivery row as a nonblocking gap.
  The parent added the optional field and row beside Claude, with a rendering
  regression covering unavailable Grok and ready Claude.
- Added a template Node-pin assertion to catch the documented hardcoded-path
  coupling, and extended the shared outage regression to cover Grok's 503.
- Extended the real CLI probe with a stdio MCP fixture: wait for native MCP
  readiness, discover its tool, execute it, return its result, and cancel the
  next turn. Passed; `/tmp/vegetableos-t102-acp-mcp.log`.
- Declined the optional status-wrapper refactor and extra decoder buffering:
  these do not change host isolation, and guest Node/binaries are untrusted
  guest code. No claim that launch argument filtering is a security boundary.

The parent made these small follow-ups directly; no second review of the delta
is claimed. The first full gate passed. Final gate rerun after the follow-ups
passed: `mise run check`, exit 0, 121.72 s, 329 UI tests;
`/tmp/vegetableos-t102-check-final.log`. No real xAI entitlement, passkey or T3 fleet turn is claimed; the
adapter's account-specific native Responses service remains live acceptance.
