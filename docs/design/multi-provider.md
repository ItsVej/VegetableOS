# Multi-provider subscription models across the fleet

Design status: founder-authorized scope, 2026-11-03; T18 is documentation; T62 provides the existing Codex/OpenCode integration.
Design baseline: `3f6663df` (T62), CLIProxyAPI **v8.0.48**, no-plugin archive already pinned in
[deployment](../../deploy/cliproxyapi/README.md). Decision 57 in the
[beta conclusion](../../research/council/beta-conclusion.md) is authoritative.
Tasks are [Phase 9 T18 onward](../../plans/beta-phased-plan.md).

## Current delivery direction (2026-11-05)

This ports the 2026-11-03 design from `735b5a6`; it is a target architecture,
not a claim that all mechanisms are implemented. Decisions 64–67 take precedence.
There are no templates for task intake, budgets, ceilings, reservations or spend approvals.
Usage is recorded per workspace read-only. Resource byte, token, concurrency and
request admission bounds remain deterministic safety controls.

Owner-session account sign-in/sign-out needs no passkey, matching T62. The login
worker remains bound to that session with CSRF, state, expiry and cancellation
checks. Model-route enablement still requires node-verified passkey approval.
Workspace setup and instructions follow decision 65. Existing Apache-licensed
Codex/OpenCode template packaging remains; proprietary Claude Code is fetched
host-side by reviewed digest and installed at workspace start/refresh, never
redistributed. T70 is the only implementation in this round. The remaining
original tasks are queued and superseded in part by #VOBP9T70.

Anthropic admission accepts bounded text/tool Messages only, rejects remote
media and server tools, and records input, output and cache usage once per request, attributed to the
workspace. SSE uses message_start input/cache counts and cumulative message_delta
output. Missing or ambiguous usage is marked unknown, never invented.

## Decision and boundaries

Run exactly one CLIProxyAPI instance, on the residential hub. All subscription
sign-ins, refresh tokens, OAuth stores and adapter access keys stay there. Every
workspace uses its own node broker; other nodes use the authenticated fleet
channel to reach the hub. Hub loss pauses generation everywhere. No second
adapter, direct provider fallback, metered key fallback, VPN or Tailscale route.

The [reference guide](https://gist.github.com/t3dotgg/59a521d2ee8d70aaf90e280c175072af)
inspires central sign-in and egress, not its network or management deployment. Founder
clarification (Lode, 2026-11-03): vendor-specific CLIs default to their own vendor's
subscription. Multi-model CLIs, including Antigravity and Devin, may use **any model
from any signed-in subscription**, including Claude and OpenAI. This deliberately
relaxes the guide's rule 2 for multi-model CLIs. Cross-vendor use requires an explicit
per-CLI route setting, exact model/pool allowlists and passkey approval; Canopy labels
it “Cross-vendor subscriptions”. There is no unrestricted all-provider task token.

A narrowly scoped **first-party OpenCode on Codex** route preserves Rakazo, the OpenCode
operator/Assistant and CI reviews on their existing ChatGPT/Codex route only. Bind that
route to the named consumer workspaces, existing approved Codex pool/models and
limits; it is not a generic cross-provider OpenCode profile. These consumers receive no
new providers without a separate decision. T3 SSH mode may launch a CLI with its broker
profile; T3 account/cloud credentials still cannot enter guests (decision 51). No model
becomes an authorization actor.

## What v8.0.48 actually supports

Evidence is the pinned [flag dispatch](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/cmd/server/main.go),
[executor registration](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/cliproxy/service_executors.go),
[model registration](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/cliproxy/service_models.go)
and [API routes](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/api/server_routes.go).
Provider support is not proof of a working credential-free guest CLI integration.

| Adapter channel | Sign-in in the no-plugin pin | Guest client and route eligibility |
| --- | --- | --- |
| `codex` | `--codex-device-login`, also browser `--codex-login` | Codex; existing first integration |
| `claude` (OAuth name `anthropic`) | `--claude-login` | Claude Code, Anthropic subscription models only |
| `antigravity` | `--antigravity-login` | Antigravity CLI (`agy`), any signed-in subscription through an explicitly approved cross-vendor route |
| `kimi` and `kimi-ai` / `kimi.ai` / `kimi.com` aliases | `--kimi-login`, `--kimi-ai-login` | Kimi Code CLI; keep regional account pools separate |
| `xai` | `--xai-login` | Official Grok CLI, xAI models only |
| `devin` | `--devin-login` | Devin CLI; any signed-in subscription through an explicitly approved cross-vendor route |
| `meta` | `--meta-login` | Muse Code (`muse`), Meta models only |
| `gemini`, `gemini-interactions` | Native API executors, **no built-in Gemini CLI OAuth login flag/authenticator** | Install Gemini CLI; subscription route blocked until a reviewed OAuth integration exists |
| `vertex` | Service-account import `--vertex-import` | API/cloud credential channel, not a subscription login; inactive in this subscription design |
| `aistudio` | WebSocket-backed executor | Browser/backend integration, not an installable vendor CLI or built-in device login; inactive |
| Generic OpenAI-compatible and configured API-key channels | Configuration, not subscription OAuth | No finite list of vendor CLIs; inactive here, no automatic metered fallback |
| Qwen Code / iFlow | No native OAuth flags or executors in this no-plugin pin | Install requested Qwen Code, but show subscription support unavailable; do not pretend old `--qwen-login`/`--login` examples work |

Thus the install inventory is **Codex, Claude Code, Gemini CLI, Qwen Code,
Antigravity CLI, Kimi Code CLI, Grok CLI, Devin CLI and Muse Code**. iFlow is not
native in this pin. Third-party clients listed in the upstream README are not
additional vendor subscription CLIs. Plugins are a separate executable trust
surface: never discover/install them dynamically. If Gemini/Qwen need plugins,
a later task must record exact source, licence, API compatibility and digest,
change the no-plugin packaging deliberately, and run containment again. All
providers are permitted by policy; unimplemented or incompatible integrations
remain visibly unavailable rather than weakening the credential invariant.

## Current code and migration

[Broker Config](../../crates/veg-broker/src/lib.rs) currently has one loopback
upstream, one credential file, flat OpenAI model names, durable task/day
reservations and revocable task tokens. [Proxy handling](../../crates/veg-broker/src/proxy.rs)
accepts only Chat Completions, Responses and locally synthesized models, with
bounded text/tool payloads and conservative subscription reservations.
[Route validation](../../crates/veg-broker/src/route.rs) is explicitly OpenAI-only.
[Start work](../../crates/veg-node/src/start_work.rs) binds a passkey operation to
exact config and previous state; [model login](../../crates/veg-node/src/model_login.rs)
is a session-bound, in-memory Codex subprocess. Reuse these controls.

The existing [adapter preflight](../../deploy/cliproxyapi/check.sh) rejects every
non-Codex store and compares config with an immutable template; [login
preparation](../../deploy/cliproxyapi/login.sh) stops the whole adapter. Replace that
contract explicitly with a versioned generated config checked against the exact approved
route manifest, known provider store schemas and root ownership. Never simply delete the
Codex type check. Preserve 0700 parents, 0600 files, no symlinks, no plugins, no logs,
read-only runtime and embedded model catalogs. Spokes retain their existing adapters
until #VOBP9T22 proves the replacement relay works for that node. Only then drain tasks,
switch atomically, stop/disable the old adapter and retire local keys. Never copy OAuth
stores between machines; require new sign-in on the hub. Preserve Codex caps and
first-party consumers; unresolved migrations stay on the existing route or explicitly
paused, never retired prematurely. This temporary migration state is not a second
steady-state adapter.

## Architecture and authenticated transport

```mermaid
flowchart LR
  C[Vendor CLI in workspace] -->|short-lived scoped task token| B[Node broker admission and ledger]
  B --> L[Host-only model relay socket]
  L -->|fleet TLS 1.3 with node certificate| H[veg-hub certificate and node ID check]
  H -->|Unix socket| I[Separate hub model-ingress relay]
  I -->|hub-only access key| P[Single CLIProxyAPI on loopback 8317]
  P --> V[Vendor subscriptions via residential egress]
  U[Canopy through Access and passkey session] --> A[Hub owner API]
  A --> R[Closed node root control verbs]
  R -->|management secret on loopback only| P
```

[Aggregate](../../crates/veg-hub/src/aggregate.rs) is a bounded command queue:
node-bound JSON replies, 128 pending operations, no replay after delivery. It is
**not** an SSE transport. [Telemetry](../../crates/veg-node/src/telemetry.rs) uses
TLS 1.3, enrolled client identity, pinned fleet CA, `veg-hub.local`, discovery of
hub addresses and a short timeout; [node ingress](../../crates/veg-hub/src/nodeapi.rs)
binds certificate identity to path node ID. Reuse that identity/listener, not the
buffered telemetry function or control queue for generation.

Add a bounded streaming `POST /nodes/{node_id}/models/infer` on that existing
mTLS node listener. A node root relay owns fleet private keys and exposes only a
Unix socket to its broker, with peer-credential checks. Do not mount fleet TLS
secrets or the adapter OAuth store into the broker. The hub broker uses the same
local relay/validation path. No new LAN adapter listener: only enrolled hosts
can access the existing fleet ingress; guests cannot access its network or socket.

The relay accepts a typed protocol enum, approved route ID/revision, workspace,
request ID, cancellation ID and bounded body; never a URL, arbitrary method,
headers or management path. veg-hub checks certificate identity and node ID,
then hands the bounded stream over a peer-credential-checked Unix socket to a
separate hub model-ingress relay. Only this relay reads the adapter key;
veg-hub cannot read its files, process memory or environment. The relay checks
active enrollment, independent per-node route grants, profile/model/header
policy and byte sizes. It maps fixed loopback endpoints, strips guest auth and
injects the host key. It applies request/concurrency admission and records
observed usage per request attributed to its workspace, deduplicating request IDs.
There are no spend allocations or reservations.

Use independent stream capacity from control/metrics, bounded queues and backpressure,
input/event/output limits, connect/idle/total deadlines and propagated cancellation.
Closing/cancelling a node stream cancels the hub relay request context and closes its
CLIProxyAPI response/body; CLIProxyAPI must cancel the upstream HTTP call with that
context. Pinned-source review and an abort fixture must prove this chain. Ambiguous
cancellation records unknown usage; never assume cancellation undoes upstream spend. Task stop, expiry, restore, policy revision or panic
closes streams within the existing five-second revocation target. TLS failure, revoked
enrollment or hub outage fails closed. Never retry a possibly accepted generation after
disconnect; record unknown usage. Commands and panic remain responsive during stalled
generation. Upgrade/migrate with active tasks drained.

## Route policy and rule 2

Replace flat models with approved route records keyed by `(provider, cli_profile,
protocol, exact_model_id)`, including account-pool identity, per-model context and
output bounds, limits, installed CLI digest and policy revision. Each pinned CLI route
includes exact allowed header names and values, including `anthropic-version` and
`anthropic-beta`. Reject unknown values, duplicate/conflicting headers and unapproved
beta combinations. Any value changing request bounds or reach (such as `context-1m` or
server-side tools) requires per-route passkey approval and a reviewed bounded
implementation; approval alone cannot enable unsupported tools. No wildcard,
substring-based vendor matching, arbitrary alias, client-selectable upstream, model
fallback, preview fallback or unapproved cross-provider account selection. Multi-model
CLIs have an explicit cross-vendor setting binding exact subscription pools and models;
vendor CLIs default to their own vendor. Canonical model IDs map to provider-qualified
adapter aliases/prefixes and disjoint credential pools. Test collisions where two pools
advertise the same name. Adapter exclusions are defense in depth, not a credential
boundary.

Issue independent workspace child tokens for CLI profiles;
never mint an unrestricted all-provider token. Bind workspace, task, node,
provider, CLI profile, models, protocol, route revision, expiry and restore
generation in the host binding. The guest supplies only the opaque short-lived
local capability. User-Agent or a body field cannot select a different profile.
`/models` returns only that binding's list, never the adapter's global catalog.
Credential refresh may retain scope; adding an account, model or provider does
not expand it silently. Disabling routes revokes tokens immediately.

Passkey operations bind exact canonical proposed and prior policy digests,
provider/pool, installation manifest digest, models, bounds, limits and target node IDs.
Each affected node verifies pinned key, origin, rpIdHash, expiry and single use before
applying its portion. The hub node independently verifies the same assertion for **every
node’s portion**, stores the per-node grants and verifies central pool changes; it never
trusts grants reported by a spoke. Batch approval is allowed, partial application is
visible and inactive until matching revisions are installed. Access, a session, MCP and
hub advice never authorize expansion. Automatic account refresh is maintenance inside an
approved scope, not a new authorization.

**Executable identity limit:** all processes in a compromised workspace can read its
token and mimic a CLI's wire protocol. Profile tokens prevent cross-route use, but
cannot cryptographically prove that Claude Code made a request. Do not claim User-Agent
checking solves this. The founder accepts route-scoped per-task tokens with this
limitation (2026-11-03). Document it in Canopy; do not block use or add binary
attestation. The enforceable policy is approved launch configuration plus route-scoped
capabilities.

## Protocol admission and accounting

Expose only the following endpoints, beneath a fixed profile prefix such as
`/providers/claude`; normalize once and reject traversal, duplicate models,
unknown fields, redirects and unsupported query/header controls.

| Protocol | Broker endpoints | Accounting contract |
| --- | --- | --- |
| OpenAI | Existing `POST /v1/responses`, `POST /v1/chat/completions`; filtered `GET /v1/models` | Retain checked input/output/total consistency; final Responses usage and Chat stream usage; no duplicate settlement |
| Anthropic | `POST /v1/messages`, `POST /v1/messages/count_tokens`; filtered model list/detail if pinned CLI requires it | JSON `usage`; SSE `message_start` input/cache values plus cumulative `message_delta` output, not sum of deltas |
| Gemini | `POST /v1beta/models/{approved}:generateContent`, `:streamGenerateContent?alt=sse`, `:countTokens`; filtered model list/detail | `usageMetadata`: prompt, candidates, thoughts and total; cache is a subset where documented; reconcile per-version semantics before recording observed usage |
| Other native CLIs | Only their verified Responses, Chat, Messages or Gemini profile above | Protocol adapter fixture plus CLI-version acceptance required; no generic passthrough |

Anthropic input excludes cache creation/read tokens: add those parent totals once,
without double-counting cache subfields. SSE combines message_start input/cache
with cumulative message_delta output, not the sum of deltas. Hidden reasoning
belongs in output. Gemini thought/cache semantics require pinned fixtures.
Missing, malformed, interrupted or overflowing usage is recorded as unknown,
never guessed. Record usage once per request attributed to the workspace.

Request input is bounded by admitted body bytes, with fixed reviewed allowances
for adapter/provider injection. Output/reasoning bounds, event limits, deadlines
and concurrency are deterministic resource admission, independent of spend.
Reject unsupported transformations. Count calls are estimates, never admission
authorization, and retain byte/rate/concurrency limits. Inspect each pinned
executor for cap stripping, expansion and hidden extra upstream calls.

Disable adapter retries, account failover that can regenerate, model/project
fallbacks and automatic CLI retries until every upstream attempt is recorded.
Ledger records protocol, route revision, observed counts and opaque account
labels where available, never prompts, responses, auth headers or OAuth data.
No budgets, ceilings, reservations or budget approvals remain (decision 64).

No media, remote files, hosted search, server-side tools, background jobs,
Interactions state, WebSockets/Realtime, compaction endpoint, image/audio/video,
provider file stores or arbitrary RPC is enabled simply because upstream exposes
it. Reject unsupported calls with a clear compatibility error. Add a protocol
only with bounded validation, usage fixtures and containment evidence.

## Guest installation and task configuration

[Template build](../../templates/ubuntu-26.04/build.sh), [download
lock](../../templates/ubuntu-26.04/downloads.json), [tool
inventory](../../templates/ubuntu-26.04/tools.json) and [runtime
assembly](../../templates/ubuntu-26.04/runtimes.py) currently assemble redistributed
tools offline. Keep the existing Apache-licensed Codex/OpenCode template packaging. Codex
0.166.0 is Apache-2.0, and retains its current template packaging; its
[recipe](../../recipes/codex/manifest.json) already pins an upstream archive, launcher
and notices. [Recipe schema](../../recipes/schema.json) and [workspace
lifecycle](../workspaces.md) supply the reuse points.

Fetch proprietary CLIs for each workspace, initially Claude Code.
**Proprietary vendor binaries never enter redistributed templates.** The template contains launchers and manifest metadata. Other CLIs show
“unavailable — not enabled” without blocking workspace readiness. Enabled clients
lacking safe login or endpoint override ship installed but show “unavailable” with the
blocker, once their artifact/licence is verified; never place credentials in a VM. A
missing safe artifact remains visibly absent.

The node fetches upstream artifacts into its local-only content-addressed cache and
**verifies the digest before extraction**. Extract as an unprivileged, sandboxed user
with no network, bounded CPU/time, file count, expanded bytes and path length; reject
traversal, absolute paths, escaping links and special files. Validate architecture,
licence/provenance lock and resulting tree before copying through the host lifecycle.
Never execute vendor installer scripts on the host, use floating npm installs or allow
lifecycle network fetches. Lock all optional platform packages/transitive dependencies
or Python wheels, not just the top package. Preserve applicable notices in the installed
VM.

Never publish that cache, hydrated VM, snapshot or restricted binaries as a VegetableOS
release/template/CI artifact. Existing workspaces get an explicit, passkey-approved
installation operation (the reviewed digest arrives through the passkey-approved signed update;
workspace start/refresh only reinstalls that approved digest); install before starting tasks, with a recoverable journal and
atomic version directory/symlink switch. Fetch failure for an enabled CLI leaves its
required install incomplete and visible; disabled CLI outages never block readiness.
Never claim an absent CLI is installed. Local restore restores disk state only and
reissues task tokens; inventory reconciliation must detect a restored older CLI digest
before issuing a route.

| CLI | Licence evidence and install source | Guest profile |
| --- | --- | --- |
| Codex | Apache-2.0, existing pinned recipe and notices | Existing `/etc/vegetableos/codex.toml`, `model_providers.vegetableos`, Responses `base_url`, `env_key=VEG_TASK_TOKEN`, `requires_openai_auth=false` |
| Claude Code | [Proprietary licence](https://github.com/anthropics/claude-code/blob/main/LICENSE.md), [vendor installation](https://code.claude.com/docs/en/setup) | `ANTHROPIC_BASE_URL` = node broker profile root, `ANTHROPIC_AUTH_TOKEN` = task child token, explicit approved primary/small/subagent models; isolated `CLAUDE_CONFIG_DIR` settings, no OAuth credential file |
| Gemini CLI | [Apache-2.0](https://github.com/google-gemini/gemini-cli/blob/main/LICENSE), [install](https://geminicli.com/docs/get-started/installation/) | `GEMINI_API_KEY` = child token, `GOOGLE_GEMINI_BASE_URL` = profile root, `GOOGLE_GENAI_API_VERSION=v1beta`; isolated `.gemini/settings.json` with `gemini-api-key`, not Google OAuth |
| Qwen Code | [Apache-2.0](https://github.com/QwenLM/qwen-code/blob/main/LICENSE), [install](https://qwenlm.github.io/qwen-code-docs/en/users/quickstart/) | `OPENAI_API_KEY`, `OPENAI_BASE_URL` = broker profile `/v1`, exact `OPENAI_MODEL`; isolated `.qwen/settings.json`, OpenAI-compatible auth, not Qwen OAuth in guest; disabled route at current pin |
| Kimi Code CLI | [Apache-2.0 for kimi-cli](https://github.com/MoonshotAI/kimi-cli/blob/main/LICENSE), [current vendor CLI migration](https://www.kimi.com/code/docs/en/kimi-cli.html) | Version-pinned provider `base_url`/`api_key` in task-private config referencing only broker and child token; recheck licence of newer replacement before pinning |
| Antigravity CLI | [Vendor installation](https://antigravity.google/docs/cli/install); treat as proprietary until exact artifact terms are recorded | Task-private config with broker base URL and child token only; credential-free endpoint override is an acceptance blocker, not assumed from OAuth support |
| Grok CLI | [Official install](https://docs.x.ai/build/overview), [CLI reference](https://docs.x.ai/build/cli/reference); npm `@xai-official/grok` and `grok-linux-x64` 1.0.70 declare Apache-2.0; verify bundled notices before redistribution | Verify vendor CLI's custom endpoint/key flags against selected pin; task-private config, xAI profile only; no guessed env names or third-party `grok` substitute |
| Devin CLI | [Vendor installation](https://docs.devin.ai/work-with-devin/devin-cli); treat as proprietary pending exact artifact terms | Verify custom endpoint and local-only operation at selected pin; task-private broker config, no cloud login/handoff token; incompatible if cloud authentication is mandatory |
| Muse Code | [Vendor installation](https://dev.meta.ai/docs/muse-code), restricted until artifact licence is verified | `META_API_KEY` = child token; isolated `~/.config/muse/settings.json`; custom base URL support must be proven at chosen pin before route activation |

For Gemini, [current configuration docs](https://geminicli.com/docs/reference/configuration/)
require HTTPS except loopback. Use a bounded **guest-loopback byte relay** for
such CLIs: loopback forwards to the node broker's fixed profile address, carries
only the task token, no host secret, no generic proxy destination. This avoids
inventing TLS exceptions or distributing a host private key to a guest. Check
each chosen CLI version's base-URL concatenation and auth header in a mock test.
The broker accepts `Authorization: Bearer`, `x-api-key` and `x-goog-api-key` only
as profile-specific task-token carriers, rejecting conflicting duplicate values.
Never place tokens in query strings, command arguments, logs or repository files.

Launchers get scoped tokens through the existing task token delivery path, write
necessary config only to task-private 0700 runtime directories/0600 files, and
remove them on exit/stop. Clear vendor OAuth env, unrelated API keys, credential
helpers and inherited cloud settings. Disable telemetry, auto-updaters, remote
control, cloud handoff and vendor hosted tools; deny their domains through the
egress policy. Config files are convenience, the node network and broker enforce.
Tokens copied into snapshots remain useless after expiry/restore revocation.

Licence/install investigation: the official Grok docs identify the
`@xai-official/grok` package; both its wrapper and Linux x64 native package metadata declare Apache-2.0,
which must not be confused with community Grok clients. Claude's repository
explicitly reserves all rights. The official Devin installer selects a versioned
`static.devin.ai/cli` manifest, while Muse's installer delegates to a launcher
that selects a channel and SHA-256 release manifest. Those install documents do
not establish an open-source grant for their shipped binaries; Antigravity's
assigned product “license” also is not an OSI software licence. Treat these as
restricted and require recorded artifact terms before installation. This is a
known evidence gap, not permission inferred from public downloadability. No
installer was executed and no binary/version pin is invented by this design.

Updates are explicit reviewed manifest changes: version, URL, digest, licence,
notices, protocol fixtures and inventory together. Decision 54's `veg update`
does not silently update guest tools or subscriptions. No `latest`, auto-updater
or installer that resolves an unpinned binary. Keep last locally installed
version for disk rollback, never promise that undoes external calls or spend.

## Canopy sign-in and approval

Use the signed-in owner session for account sign-in and sign-out, with no
additional passkey. Model-route enablement is a separate exact-policy passkey
operation verified at the affected node. No raw auth-file import is offered.
T62 already reads redacted account metadata directly from the root-only store,
without a management key. Preserve this path; the optional management reader
below is a queued enhancement, not a T70 prerequisite. The current T62 preflight
and login helper still enforce Codex-only stores and stop the adapter on login.

Sign-out stops the affected service before removing its account material, clears
readiness and terminates pending login under the shared login lock. Existing
route grants cannot silently broaden on re-login; removing an account cannot
fall back to another provider. Revoke affected active bindings and close streams;
logout cannot undo already accepted upstream requests. Preserve unrelated
providers when removing one. Session expiry/cancel invalidates pending login.

```mermaid
sequenceDiagram
  participant O as Owner browser
  participant U as Canopy via Access
  participant N as Hub node root controller
  participant P as Pinned login worker
  participant V as Vendor
  O->>U: Select provider in owner session
  U->>N: Relay session-bound login request
  N->>N: Verify owner session; create session-bound nonce
  N->>P: Start fixed provider flow in private staging store
  P-->>U: Sanitized authorization URL or device code
  O->>V: Browser consent
  O->>U: Paste loopback redirect URL when required
  U->>N: CSRF-protected POST bound to initiating session
  N->>N: Validate exact callback origin/path/state and single use
  N->>P: Deliver code to matching worker only
  P->>V: Exchange code with PKCE on hub
  N->>N: Verify identity, schema, ownership; atomic store commit
  N-->>U: Connected; route awaits explicit policy approval
```

One concurrent login on the hub; bounded memory, four-minute local deadline (or
shorter vendor expiry), no codes/URLs in ledger/journal/arguments. Extend the
existing model-login worker with typed provider parsers, not arbitrary shell
commands. Staging must not overwrite working credentials on failure. Verify
new file and intended identity plus success result, not exit status alone.
Atomic commit/reload pauses affected pool as necessary; preserve unrelated
providers and active stores. Worker cancellation kills the whole process group,
removes staging and invalidates the OAuth transaction. Restart requires a new
flow; stale browser pages cannot resume it.

| Provider | Owner flow on hub |
| --- | --- |
| Codex | Existing `--codex-device-login --no-browser`; display fixed verified OpenAI device URL and code; poll on hub |
| Claude | `--claude-login --no-browser`; PKCE authorization with `http://localhost:54545/callback`; owner copies the final failed-loopback redirect from browser into Canopy |
| Antigravity | `--antigravity-login --no-browser`; same paste flow for `http://localhost:51121/oauth-callback` |
| Kimi `.com` / `.ai` | Corresponding fixed device-login flag above; allowlisted regional verification host, hub polls; never mix regional tokens |
| xAI | `--xai-login --no-browser`; device authorization, hub polling |
| Meta | `--meta-login --no-browser`; device authorization and hub-side key minting; minted key remains host-only |
| Devin | `--devin-login --no-browser`; PKCE callback at recorded hub-loopback ephemeral port `/callback`; require full URL and exact state, reject raw session-token paste even if upstream accepts it |
| Gemini CLI / Qwen Code | No usable subscription login in current no-plugin artifact. Canopy says unavailable at this pin; do not launch vendor login inside VM. Reviewed integration must specify device/callback parameters before enabling |
| Vertex / AI Studio / generic API keys | Not subscription sign-ins; no UI import or hidden API-key fallback in this scope |

Prefer paste-over-session to a publicly reachable callback. Root controller
parses the URL as data: exact scheme, loopback hostname, recorded port/path,
matching state, one code, bounded length, no userinfo/fragment/extra parameters;
reject duplicates and provider/session mismatch. **Never fetch a pasted URL**.
Deliver parsed code/state over worker stdin or reconstruct a request to a fixed
hub-loopback listener. Preserve PKCE verifier only in that worker. Some upstream
listeners may bind wildcard: run workers in a private network namespace with
loopback callback and controlled outbound egress, or prove/fix loopback binding
before use; no new externally exposed port. No SSH forwarding, Access bypass,
public 54545 mapping or browser-local helper is required. Use POST, CSRF token,
Origin checks, no-store, no analytics/request-body logging; scrub pasted input
immediately. Session expiry cancels worker. Test malicious localhost URLs and
login swapping between tabs/providers as security boundaries.

## Read-only status through a closed root verb

Enable management only with `server.host=127.0.0.1`,
`management.allow-remote=false`, both panel and panel auto-update disabled, and a
random **separate** root-only management secret (0600 under 0700 parent). Broker
key cannot read management. Neither secret reaches the UI or spokes. CLIProxyAPI
management includes dangerous write APIs even on loopback; enforce access through
the root-only reader, not a claim that the upstream API has a read-only role.

Add a no-argument `model-status` control verb on the **hub node only**. It uses a
fixed set of bounded loopback GETs with management auth, and projects into a
closed DTO before returning through the existing node-bound control relay.
No verb parameters for URLs, method, path, filename, auth index or headers.
Canopy cannot turn it into an HTTP proxy. Cache for 30 seconds with a fetched-at
time, strict response/time limits and sanitized error enums. Never persist raw
responses. Management handlers include metadata and identity claims: allowlist
fields, do not forward JSON and attempt a token denylist afterward.

| Fixed upstream read | Projection/use |
| --- | --- |
| `GET /healthz` | Adapter process liveness only, not subscription validity |
| `GET /v8/management/credentials` | Opaque stable account ID, provider, owner-chosen label, enabled/status enum, last refresh/expiry, sanitized quota/cooldown observations and timestamps |
| `GET /v8/management/credentials/models?name=…` | Optional bounded per-account models, name selected internally from the preceding read; intersect with approved routes before displaying |
| `GET /v8/management/routing/model-definitions/{channel}` | Optional fixed approved channel catalogs; informational only, never auto-enables a model |

The v8 [management routes](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/api/server_management_v8.go)
use `/credentials`, not the legacy `/v0/management/auth-files` contract.
[Credential listing](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/api/handlers/management/auth_files.go)
includes passive `quota`/`model_quotas` observations. v8 active quota fetches are
plugin routes, and this artifact has **no plugins**. Display available observations,
reset times and staleness; show “not reported” rather than fabricate remaining
percentages from cooldown or from local token counts. No quota probing through
`requests/api-call`, no quota reset/refresh, config read/write, credential download,
auth contents, log readers or usage queues in `model-status`. Active quota probes
need a separately reviewed fixed adapter; they are not part of read-only status.

Canopy Connections shows accounts, connected/expired/unavailable/paused states, reported
quotas, freshness, enabled CLI/model routes, explicit per-CLI cross-vendor settings and
the first-party OpenCode on Codex restriction, read-only workspace usage and hub
reachability separately. A sign-in success does not certify subscription health; an
adapter liveness check does not mean an account works. Do not show access/refresh/id
tokens, raw claims, cookies, file paths, arbitrary status messages, auth files or
upstream error bodies. Reconnect/remove use the owner session; route changes use passkey approval,
not embedded management UI controls.

## Risks, validation and remaining evidence

- **Terms and bans:** founder accepts provider-specific risk; residential egress
  is operational consistency, not a guarantee or vendor approval. No resale or
  public user traffic. Disabling one provider must not route its traffic elsewhere.
- **Pooling:** only owner-controlled subscriptions, explicit same-provider pools;
  default session affinity, no automatic model/provider or retry failover. Affinity
  cannot prove compliance. Regional pools, account removal, refresh rotation and
  concurrent login require race tests; revoke affected bindings on removal.
- **Exhaustion:** bounded concurrency, request/byte admission and
  external quota pauses; shared hub is a single failure/throughput point. Status
  polling must not compete with panic/control capacity. Unknown quotas stay unknown.
- **Drift:** pin adapter, CLI and route-manifest revisions together. Upgrade review
  checks login flags, callback bindings, credential schemas, management DTOs,
  model aliases, retry behavior, limit stripping, token semantics and streamed
  framing. No artifact/panel/plugin self-update. Regression keeps route paused.
- **Licences:** proprietary runtime fetch is an explicit decision 57 extension to
  decision 52's OSI-only wording, not an Apache gate exception. Exact native Grok, Muse,
  Antigravity, Devin and current Kimi artifacts still need licence/endpoint audits.
  A missing endpoint override or mandatory guest account token blocks integration.

Required evidence before live activation: mock vendor-CLI sessions for each
protocol/profile; wrong-vendor/model/token and alias collision rejection;
parallel workspace admission and cross-provider scope/restart tests; split/duplicate/missing
usage and disconnect unknown-usage recording; hostile headers/URLs; passkey replay/drift and
partial batch application; login CSRF/state/session/cancel/timeout tests; status
secret-canary projection; artifact tamper/path traversal/offline-cache tests;
real two-node mTLS streaming/revocation and guest port/egress scans. Live owner
consent and one smoke turn per activated provider are later acceptance steps,
never required for this documentation commit and never replaced by fixture claims.

Founder answers (Lode, 2026-11-03) settle executable identity, multi-model cross-vendor
use, installed-but-unavailable integrations and first-party Codex continuity as
specified above. No policy question remains open in this revision.

Implementation evidence remains open: artifact/licence/endpoint audits, cancellation
propagation, safe Gemini/Qwen login and real containment/accounting drills.
This round is T18 then T70. All other original design tasks remain queued,
superseded in part by T70; they are not prerequisites for the current T38 gate.
The full architecture above is the queued target, not a claim of delivered code.
Existing bot, Assistant and CI Codex behavior must remain covered.
