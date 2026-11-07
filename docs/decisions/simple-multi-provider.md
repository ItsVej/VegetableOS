# Simple multi-provider delivery (T70)

**Policy update:** [founder decision 73](../../research/council/beta-conclusion.md)
supersedes the per-model grants, catalog preflight and broker request limits
recorded below. All subscription models are available automatically; provider
payloads pass unchanged to CLIProxyAPI. Native harnesses retain their own provider
families. Credentials, workspace authentication, revocation and network isolation
remain enforced. Historical task evidence below is retained for provenance.


T70 builds on T62 and decision 57; it does not implement the queued route-policy
and cross-node relay redesign in T19–T47. There are no budgets.

The hub's pinned CLIProxyAPI owns all real credentials. Its audited built-in
Codex, Claude, Antigravity, Kimi regional, xAI and Meta login flags are selected
from a closed enum. Device codes and callback URLs live only in the initiating
owner session and worker memory, with the existing four-minute deadline and
shared console/account lock. No code or URL is logged or retried by telemetry.
Claude/Antigravity use the fixed 54545 callback override and worker stdin, not
an HTTP fetch of owner-provided URLs. The node verifies callback origin, path,
state, duplicate fields and initiating session. A privileged fixed systemd
pre-start helper atomically installs a non-loopback input drop for 54545 because
upstream binds wildcard. No callback port is published. Cancellation kills and
reaps the worker; upstream owns PKCE and token exchange.

Gemini/Qwen have no native login in the no-plugin pin. Devin's no-browser flow
accepts raw session tokens; it is unavailable pending a separately reviewed
code-only flow. The other providers can sign in but their model routes remain
unavailable until explicitly implemented and approved. The UI reports unknown
health/quota as “not reported”; management is still disabled, so no passive
management quota observations are available. Account sign-out currently removes
all providers under the login lock and pauses the adapter, matching the button.
It cannot undo accepted requests.

The existing model-route approval adds `claude-sonnet-4-5-20250929` beside
`gpt-6.1-sol`; upgrading a live GPT-only route requires its normal passkey.
The broker only forwards Messages to its fixed loopback adapter with a host-held
key and fixed `anthropic-version: 2023-06-01`. Guest authorization is replaced;
no arbitrary guest headers are forwarded. Experimental beta headers are not forwarded; media and server
tools are rejected. Existing byte/concurrency/deadline/revocation controls apply.
Usage includes input, output and parent cache counters; streamed output is
cumulative. Incomplete usage remains unknown. Count-tokens is not implemented;
Claude must use its local fallback. Other-node relaying remains T22: no second
adapter or guest provider credential is an acceptable workaround.

Claude Code 2.1.311's native Linux x64 artifact is pinned to the vendor's
[versioned manifest](https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.311/manifest.json)
(size 293776752, SHA-256
`86dc1fcc69498159eaf15f446613e847010f9036bfbbdffd4c49350be8489ada`, also
in `deploy/workspace-clis/install.py`). For #VOBP9T97, the official
[stable pointer](https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/stable)
returned 2.1.311 on 2026-11-06; a separate scratch download matched both manifest
fields (SHA-256 and byte count), without executing the binary. The node
fetches and verifies it in a private local cache before transferring it through
Incus to a no-symlink guest installer. No archive extraction or vendor installer
runs on the host. No proprietary binary enters the template or release. Failed
installation is recorded as unavailable without stopping other agents. Repeat
starts verify the guest binary and launcher before downloading or copying.
The reviewed pin ships through the existing passkey-approved signed update;
start and refresh install that pin before MCP and fleet instruction provisioning.
The launcher overrides vendor auth/model environment, disables updating and
nonessential traffic, and preserves T3 CLI arguments for SSH mode. Claude uses
the existing `mcpServers` installer, workspace skills and CLAUDE.md/AGENTS.md links.
[Vendor gateway documentation](https://code.claude.com/docs/en/llm-gateway)
describes server-held provider credentials and developer gateway capabilities.

The #VOBP9T97 launcher review uses the vendor's
[environment reference](https://code.claude.com/docs/en/env-vars) and the
[pinned changelog](https://github.com/anthropics/claude-code/blob/v2.1.311/CHANGELOG.md):

- `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` still disables automatic updates,
  telemetry, error reporting, feedback, release notes and feature-flag fetching.
  `DISABLE_AUTOUPDATER=1` remains supported; add `DISABLE_UPDATES=1` to block
  manual update/install too, and
  `CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1` for the documented
  marketplace exception. These are application controls; node isolation and
  broker policy remain the security boundary.
- `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`,
  `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1`,
  `CLAUDE_CODE_MAX_OUTPUT_TOKENS=8192` and `MAX_THINKING_TOKENS=0` remain supported.
  Zero thinking works for the approved Sonnet 4.5 model; newer models may require
  thinking. `NO_PROXY` still keeps the broker and loopback direct.
- The launcher strips inherited `ANTHROPIC_`, `CLAUDE_`, `OPENAI_`, `GOOGLE_`,
  `AWS_` and `AZURE_` variables before setting the fixed broker base URL and
  workspace bearer capability. The auth/base URL variables are still documented
  gateway controls; no vendor credential is supplied.
- `ANTHROPIC_MODEL`, the Sonnet/Opus/Haiku defaults and `CLAUDE_CODE_SUBAGENT_MODEL`
  remain supported. Add the Fable alias default introduced since the old pin.
  Since 2.1.251, explicit subagent models take precedence over the subagent
  default; `CLAUDE_CODE_SUBAGENT_MODEL_FORCE=1` preserves the old launcher behavior.
  Main-session `--model` still overrides `ANTHROPIC_MODEL`, so T3's picker is
  passed through unchanged.
- #VOBP9T99 extends that approved Claude route to every served Claude ID.
  See the policy below; the old fixed ID remains the discovery fallback.

Parent bench evidence is required: live Claude login on the installed image,
a signed update and start/refresh, T3 SSH Claude provider turn invoking veg-mcp,
a stream with usage, account removal during a turn, and callback port isolation
from LAN and guest. Unit fixtures do not claim this acceptance evidence.

Legacy stored `first_party` token bindings and CI runner bindings remain restricted
to the default Codex model. The first-party issuance verb was removed with the Assistant.
Legacy named Assistant/Rakazo bindings also retain their existing restriction. Model controls
are host bindings, never claims based on the guest executable name.

## Served Claude catalog (#VOBP9T99)

Claude catalog access is an explicit `catalog_providers: ["claude"]` host-policy
grant, included in the node-verified model-route passkey approval. Existing
configurations without this field keep their exact model lists; neither an
account sign-in nor a software update widens their access. Canopy offers an
update and explains that the grant includes future Claude catalog additions.
The founder's request, "All claude models sorted by latest version", defines
the catalog behavior; enabling it still requires the owner's passkey.
No owner-session API writes broker route policy.

For each Claude request and guest model listing the broker reads the configured
loopback adapter's authenticated `GET /v1/models`, with no proxies or redirects,
a two-second deadline and a 64 KiB body bound. Only IDs in that live catalog
intersected with the approved route are accepted. Failure or an empty catalog
denies Claude, including the old fallback ID. The shape is ASCII
`claude-[a-z0-9]+(?:[.-][a-z0-9]+)*`, at most 128 bytes; slashes, underscores,
colons, uppercase and Unicode look-alikes are refused. No vendor names or
arbitrary strings are added to the guest policy. The pin already excludes other
OAuth providers with wildcards and leaves Claude/Codex enabled; no adapter
configuration change is needed. This is adapter service availability, not a
guarantee of subscription entitlement or successful generation.

Claude IDs sort by numeric generation, minor, tier (opus > fable > sonnet > haiku > unknown),
then date suffix, all descending; missing values are zero. Both `4-7` and `4.7` parse numerically. Date components
are numbers >= 10000. Remaining ties use descending ASCII ID. Unversioned
aliases follow versioned IDs. Other models
retain their existing order before the Claude group. The root account inventory
uses the same rule, so the hub API and Canopy preserve this order.

Claude Code uses the first offered Claude ID for its main model, the newest
served ID of each tier for its Opus/Fable/Sonnet/Haiku defaults, and newest Sonnet
for subagents (falling back to the main model). Missing tiers use the nearest
served tier in opus/fable/sonnet/haiku order, preferring the stronger tier on a
tie; unknown tiers fall back to the main model. Discovery failure or no Claude
retains the previous fixed Sonnet ID for offline defaults. Explicit CLI arguments
still pass through. Pi discovers the same Claude
catalog at launch, keeps Codex as its default, and retains its static fallback
only on discovery failure. OpenCode stays on its existing Codex-only Responses
configuration: adding Anthropic Messages would require a separate provider
contract, not merely another model name in the OpenAI provider.

Admission and usage are model-independent: no pricing/limit table is keyed by
Claude ID. Existing byte, output, concurrency, revocation and usage rules apply
to new IDs, including cache counters and streamed usage. CI, legacy first-party
and named Assistant/Rakazo bindings remain restricted to the default Codex model.
There is no automatic metered fallback or cross-node adapter relay.


## Antigravity gateway (#VOBP9T103)

The native Antigravity ACP runtime uses its custom-gateway authentication with
only the workspace broker capability. T3's eager personal-auth method is adapted
locally to gateway authentication; the native response is preserved. Google
OAuth and real model credentials stay on the hub. The exact
`gemini-3.8-flash-high` grant requires a new model-route passkey and live catalog
availability. Legacy grants remain unchanged. Direct Google API/Vertex paths,
media, hosted tools and server-side state stay refused; there is no metered
fallback. See the [runtime contract](../../deploy/workspace-clis/README.md#antigravity-vobp9t103)
for pins, the narrow Genai wire and validation limits.
