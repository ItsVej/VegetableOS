# #VOBP9T108 — Subscription forwarding

- Branch: `vob/p9/t108-subscription-proxy`.
- Base: `87dcf00e5df5dab46713561d145ace5154b2224e`.
- PR and reviewed SHA: pending.
- Author: Sol. Required independent Opus Standards and Spec reviews: pending.
- Applicable skills: diagnosing-bugs, ponytail full, code-review, file-pr.

## Founder instruction

“All models should be approved automatically. Get rid of request limits.
Just let CLIProxyAPI deal with that stuff.” The subsequent clarification keeps
native provider families: Claude → Claude subscription, Codex → OpenAI,
Grok → xAI, Antigravity → Gemini, Muse → Meta.

Recorded as decision 73. This explicitly supersedes model allowlists, catalog
family grants, request limits and CI model restrictions. Initial connection
setup keeps its passkey boundary. Workspace and network permissions do not change.

## Diagnosis and implementation

The installed Claude 2.1.311 sent `/v1/messages?beta=true`, adaptive thinking
and `output_config: {effort: "medium"}` for the reported Haiku 5.5 Medium turn.
A synthetic native CLI probe in ws-xps-01 saved only field names, byte count
and those nonsecret option values. The broker's root-field allowlist omitted
`output_config`. The HTTP regression failed before the initial fix and passed
after it (`/tmp/vegetableos-t108-red.log`, `-green.log`).

The expanded founder request removes the allowlist entirely. Inference forwards
original request bytes without model/catalog admission, token/byte/output caps,
per-workspace or global authenticated concurrency caps, or generation deadlines.
CLIProxyAPI's configured 1 MiB body cap is unset too. No compatibility mode or
new model-policy switch is introduced. Legacy JSON fields decode but are ignored;
new connection configuration drops them. Existing routes require no repeat grant.

Capability authentication, scope, expiry, restore barriers, pause/revocation,
host-only credential injection, fixed loopback origin, no proxies/redirects,
secret redaction and read-only usage settlement stay. Only unauthenticated HTTP
header readers retain bounded framing/header timeout and resource protection.
Root administration and arbitrary upstream URLs remain inaccessible to guests.

Claude and Grok keep family-filtered discovery. Antigravity now discovers every
served Gemini ID; Muse's catalog lists served Meta IDs instead of one exact
model, and accepts native Meta model selection. Native provider alias exclusions
keep Antigravity/Meta from substituting foreign subscription families. No API-key
provider or metered fallback is configured. Claude/Grok launcher output/thinking
limits are removed. The Gemini base/high URL alias remains a protocol-compatibility
shim, not an approval check. Provider payload schemas are no longer duplicated.

## Validation

- Native Codex 0.166.0 app-server `model/list`, inside the actual workspace as
  ubuntu with a temporary HOME and fixture capability: OpenAI-only native list,
  including gpt-6.1-sol. No foreign family appears. Codex retains its native
  bundled catalog; it does not dynamically discover every future adapter ID.
  An experimental API-key discovery configuration did not fetch the adapter
  catalog and was discarded. No Codex launcher or recipe change ships.
- Broker HTTP regressions cover unchanged provider options, a future unknown
  model, a body exceeding 2 MiB, output above legacy caps, no inference catalog
  preflight, and generation beyond an old one-second configured deadline.
- Existing credential-isolation, revocation, accounting, restore and loopback
  tests remain. Obsolete allowlist/schema/limit-refusal tests were removed or
  rewritten for the founder's policy; their authentication assertions remain.
- Native Claude field probe, synthetic HTTP red/green, five launcher script
  checks and all 48 approval UI tests passed during implementation.
- Full `mise run check`: PASS, exit 0, 125.88 seconds, on db-xps-02
  (`/tmp/vegetableos-t108-full-check5.log`). Earlier runs caught formatting/lint
  issues and old expectations, corrected before delivery.

## Independent reviews and deployment

Pending. Live provider entitlement, an actual Claude response, final service
rollout and rollback evidence will be recorded separately from synthetic tests.
The signed beta.5 ISO and release manifest have not changed.

Skills-repository acceptance is a separate follow-up. A direct `npm view skills`
through the real guest allowlisting proxy is refused with HTTP 403 when package
downloads are disabled. Do not silently widen guest egress to bypass that setting.
