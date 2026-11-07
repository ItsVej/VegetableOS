# #VOBP9T108 — Subscription forwarding

- Branch: `vob/p9/t108-subscription-proxy`.
- Base: `87dcf00e5df5dab46713561d145ace5154b2224e`.
- PR: [#109](https://github.com/ItsVej/VegetableOS/pull/109).
- Reviewed SHA: `067eb7faf16e757320b73fcfa2a2c63e9223601f`.
- Author: Sol. Independent Opus Spec review: CLEAN REVIEW; Standards docs
  blocker and tenant should-fix resolved as described below.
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

Spec: Opus 5.5, high effort, T3 `delegate_task`, read-only exact base/head with
`code-review` Spec axis and `ponytail` full: **CLEAN REVIEW**. The brief supplied
the founder's exact new policy and native-family clarification, T108/decision 73,
exact SHAs, source paths and supplied gate/native evidence. The reviewer traced
request forwarding, defaults/old config, all native families and authentication.
No blockers. Nits: Chat Completions usage can be unknown when a client does not
request usage (bodies are deliberately not rewritten); Pi retains its 64 KiB
inventory-read cap (unrelated template follow-up); live Muse default/picker remains
a deployment check. Broader wildcard provider exclusions were removed deliberately
under decision 73; only Antigravity/Meta foreign-family aliases stay excluded.
The older adapter source-analysis notes below the current-policy banner describe
superseded policy, including the old openai-compatibility exclusion.

Standards: Opus 5.5, high effort, same read-only T3 invocation and skills, returned
"Not clean: one blocker, which is a docs-only fix." Its security trace found no
authentication, credential, loopback, redirect, revocation or path-isolation defect.
The blocker requested explicit documentation that provider-hosted tools and URL
inputs are delegated too. Decision 73 now states that this founder instruction
accepts provider-side fetches outside the workspace packet allowlist; guest packet
routing and host/admin boundaries stay isolated. No additional founder statement
was invented: this documents the scope of the explicit instruction to forward
provider features to CLIProxyAPI.

The should-fix tenant finding is addressed: `/tenant` keeps its 1 MiB body cap
before reading and its existing finite read deadline, while model bodies remain
unlimited. Two socket regressions failed before this restoration and passed after.
The unused model-byte constant is renamed to `TENANT_REQUEST_BYTES`. The Gemini
regression name now says it preserves the body, and the stray launcher blank line
is removed. Dead legacy helper cleanup and the comparator refactor are declined
as unrelated polish; native inference behavior needs no extra abstraction.

Final gate after the review fixes: **PASS**, exit 0, 161.94 seconds, 327 UI
tests (`/tmp/vegetableos-t108-final-check2.log`). Release build after the tenant
restoration: PASS, 1m09s. Direct pinned v8.0.48 source confirms that a nonpositive
`MaxRequestBodyBytes` skips the request-body limiter (`server_middleware.go:317`).

Final disposition: **CLEAN REVIEW** — the independent Opus Spec review is clean,
and the sole Standards blocker was the explicit provider-fetch documentation,
now resolved. The requested tenant guard is restored with red/green socket tests.
The original Standards verdict is retained above; no new Opus verdict is invented
for these small requested fixes. T3 invocation was `delegate_task`, provider
`claudeAgent`, model `claude-opus-5-5`, `options: {effort: "high"}`, role `review`,
with one read-only Standards task and one Spec task against
`git diff 87dcf00e5df5dab46713561d145ace5154b2224e...067eb7faf16e757320b73fcfa2a2c63e9223601f`.
Both loaded `code-review` (their axis) and `ponytail` full, with no child agents.

Deployment is pending. Live provider entitlement, an actual Claude response, final service
rollout and rollback evidence will be recorded separately from synthetic tests.
The signed beta.5 ISO and release manifest have not changed.

Skills installation was verified independently of this code change: all 19
skills at `LodeKennes/skills@d3a86a0299aec0ed2258701b6881f7ce7c03c5e7`
were installed as ubuntu in ws-xps-01 using skills 1.7.6. Canonical SKILL.md hashes
match the pinned repository, native Codex `skills/list` discovers all 19, and
Claude links resolve to the canonical copies. The CLI/repository were fetched on
the owner host and executed from local paths in the guest; no guest egress was
widened. `--all` initially selected every supported agent; its extra links and
identified task-created empty directories were removed, then installation was
repeated with `--skill '*' --agent codex claude-code gemini-cli antigravity-cli grok opencode`.
Guest staging was removed after verification; source/notice metadata remains
beside the installed skills. Logs are retained in the local T109 operations cache.

A direct `npm view skills`
through the real guest allowlisting proxy is refused with HTTP 403 when package
downloads are disabled. Do not silently widen guest egress to bypass that setting.
