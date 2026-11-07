# T3 workspace agents (T62)

Checked 2026-11-05 against the [upstream T3 README](https://github.com/pingdotgg/t3code#installation): Codex, Claude Code, Cursor, Grok Build, OpenCode, Antigravity and fx.

Codex and OpenCode support the existing OpenAI-compatible broker route and are
installed by default in template 3.5.0. OpenCode pins upstream 2.2.5
with its verified MIT licence; it does not install the operator service or fleet MCP.
Both use the workspace capability, never a provider credential. The existing
fleet instruction installer retains its per-harness MCP keys.

Decision 57 supersedes the earlier Claude exclusion; T70 adds Claude Code through
the broker with host-side installation. T70 installs Claude host-side through the broker; see
[simple multi-provider delivery](simple-multi-provider.md) for limits and bench evidence.
Other exclusions:

- [Cursor CLI](https://docs.cursor.com/en/cli/reference/authentication) requires
  a Cursor account/API key; a Cursor credential cannot be placed in the guest.
- [Grok Build enterprise docs](https://docs.x.ai/build/enterprise) support BYOK
  base URLs but require HTTPS. The workspace broker exposes HTTP on its isolated
  bridge, without a guest-trusted TLS listener. No TLS-bypass workaround is added.
- [fx custom providers](https://fx.sh/docs/lib/providers) likewise require HTTPS
  except for localhost. The broker is at `10.231.0.1`, not guest localhost.
- [Antigravity](https://antigravity.google/docs/cli/install) uses a Gemini-compatible
  endpoint; the existing broker exposes OpenAI Responses/Chat Completions only.

Decision 57 permits all supported providers. T62 implements ChatGPT only; T70
extends account management. This is an implementation limit, not a policy ban.

Models uses the existing root-only device-login service on the hub. Account
metadata is redacted before it crosses the control socket. Removing the provider
signs out all its accounts and stops CLIProxyAPI; this does not enable or widen a
model route. No management key or management API is needed. Account operations
share the login lock and require the owner session, without a passkey. Model
route enablement retains its existing passkey requirement.

`start_work` records prompts as untrusted data only. There is no selected default
agent or supervised prompt job lifecycle, so launching another agent alongside
T3 would introduce concurrent writers without a safe cancellation/retry contract.
The response explicitly reports ledger-only delivery.

Upgrade through the existing signed workspace template update path. Existing
3.3.0 and 3.4.0 configurations remain available; the default new workspace is 3.5.0.
No template image was built as part of implementation.

The upstream [OpenCode runtime](https://github.com/pingdotgg/t3code/blob/main/packages/provider-opencode/src/server/OpenCodeRuntime.ts)
starts `opencode serve` with a loopback hostname/port and optional local server
password. The workspace wrapper preserves that password for T3, replaces model
configuration with the fixed broker defaults, and passes the capability to the
stdio MCP. T3 owns the harness process lifecycle.

OpenCode's client compaction window is 32,768 tokens with an 8,192-token output
allowance. This leaves roughly 24k tokens for input and compacts ordinary English
requests before the broker's independent 131,072-byte input admission cap; token
counts do not prove a byte bound. Oversized JSON requests still fail closed at
the broker. The smaller client window avoids treating the model's full context
as available through this broker. The previous 16k/4k operator settings are not
suitable for the workspace's larger tool/instruction inventory.

The v2 MCP server config carries startup, catalog and execution timeouts; the
workspace sets each to 930,000 ms, matching Codex's 930-second tenant command allowance.

Required parent bench evidence before the phase gate: refresh a workspace with
the signed 3.5.0 template, connect T3's OpenCode provider, complete a broker-backed
turn that calls `veg-mcp`, and verify a peer command exceeding the default MCP
timeout completes. Confirm compaction and byte-admission behavior with the
installed instruction/tool inventory. Local config tests do not claim this live
acceptance result; no image build or bench access occurred here.


## OpenCode 2 migration (T73)

Founder direction on 2026-11-05: use OpenCode v2 instead of v1. Template 3.5.0
pins the latest stable 2.x release listed by the official
[releases](https://github.com/anomalyco/opencode/releases/tag/v2.2.5), not the
GitHub `latest` pointer, which still tracks v1. The workspace lockfile pins
`https://github.com/anomalyco/opencode/releases/download/v2.2.5/opencode-linux-x64.tar.gz`
with SHA-256 `09f44302c10fd036912f59c81fd1aef5df45dd06f649197f9dfc9bbe2a79614e`.
Downloaded bytes match the release asset digest. The archive now contains
`opencode`, not npm's `package/bin/opencode`. The operator recipe stays on 1.19.5.
The [v2 MIT licence](https://github.com/anomalyco/opencode/blob/v2.2.5/LICENSE)
is byte-identical to the retained operator licence. Bun's existing standalone
runtime licence obligations under decision 52 still apply; no linked dependency
or licence allow-list exception was added.

Checked the [changelog](https://github.com/anomalyco/opencode/blob/v2.2.5/CHANGELOG.md),
[v1 migration implementation](https://github.com/anomalyco/opencode/blob/v2.2.5/packages/core/src/v1/config/migrate.ts)
and [v2 schema](https://github.com/anomalyco/opencode/blob/v2.2.5/packages/schema/src/config.ts):

- `providers` replaces `provider`; `settings` replaces `options`. A dedicated
  `vegetableos` provider uses the bundled native OpenAI Responses implementation
  (`@opencode/ai/providers/openai/responses`). It inherits no public catalog
  endpoints or extra models. Client policy defaults allow only this provider. These settings are not a
  security boundary: earlier user config can override policy; the deterministic
  guest egress fence and broker enforce access. Only its workspace
  capability is supplied as `settings.apiKey`; provider credentials stay on the host.
- `small_model` becomes an explicit `agents.title.model`; compaction also uses
  the broker model. Context/output remain 32,768/8,192 tokens, with explicit
  24,576 input and 8,192 compaction buffer. Byte admission remains independent.
- `mcp.servers` replaces the flat MCP map; `disabled: false` replaces `enabled`.
  Startup, catalog and execution timeouts are each 930,000 ms. `codemode: false`
  retains individually visible tenant tools; ordered `permissions` rules allow them.
  The start-time fleet installer upgrades legacy flat entries, preserves custom
  servers, reconciles owner entries and restores the mandatory `veg-mcp` entry.
- `update: "disable"` replaces `autoupdate: false`; plugin policy disables plugins.
  The wrapper discards inherited configuration/provider overrides, keeps project
  discovery and model fetching disabled, and preserves T3's `OPENCODE_PASSWORD` (and the legacy server-password fallback).
  Provider login is blocked for both `auth` and ACP's `--login`.
  The obsolete default-plugin environment flag is removed.
  `OPENCODE_DISABLE_AUTOUPDATE=true` remains required because the terminal CLI
  updater reads global files and does not see inline config.

Compatibility verdict: **T3 Code 0.1.6 supports OpenCode 2**. Its pinned
[version probe](https://github.com/pingdotgg/t3code/blob/v0.1.6/packages/provider-opencode/src/server/versionProbe.ts)
selects the v2 driver for major >= 2;
[OpenCode2Server](https://github.com/pingdotgg/t3code/blob/v0.1.6/packages/provider-opencode/src/server/v2/OpenCode2Server.ts)
uses the v2 client and `OPENCODE_PASSWORD`. The CLI invocation remains
`serve --hostname=127.0.0.1 --port=PORT`. Local execution of the verified 2.2.5
binary with the wrapper environment passed authenticated `/api/info`, `/api/config`,
`/api/provider` and `/api/model` checks: the sole active provider was the broker.
The test used an isolated temporary home and a failing mock MCP command, with no
provider credentials or broker call. It is not a live T3/broker/MCP acceptance test.

Upgrade through the signed template refresh path. Keep 3.3.0 and 3.4.0 egress
configurations installed alongside 3.5.0. Existing workspaces retain their declared
config version until updated. Parent bench acceptance must use 3.5.0 and include
owner MCP add/remove, mandatory tenant MCP restoration, long tool execution and
compaction. No image was built here.

## OpenCode Console and Go (T110)

This supersedes T73's single `Broker` model configuration. OpenCode's picker uses
its own catalog names and metadata for the models served by the hub adapter.
The launcher discovers `opencode/*` and `opencode-go/*` aliases; native canonical
provider metadata supplies context, capabilities and names such as Big Pickle.
All inference still crosses the authenticated workspace broker and CLIProxyAPI.
T3 selects the managed OpenCode wrapper explicitly, preserving any owner binary
override or opt-out. The node refreshes the launcher on workspace start, including existing
templates; an OS update does not require rebuilding the guest just for this wrapper.

Free Console models need no provider key; select OpenCode Console and click
Connect free models to prepare a first connection. Saved keys can be removed
without signing out other providers. In Canopy's Models page, select
**OpenCode Go** to save the subscription key on the hub, or **OpenCode Console**
to explicitly enable pay-as-you-go credits. The two routes have distinct aliases
and credential groups, so a Go request cannot fall back to Console credits or
another subscription. Restart the OpenCode provider in T3 Code to discover changed models; its shared
server retains startup configuration across conversation threads. Saving a
key does not prove entitlement; OpenCode checks it when a model is used. Initial
host model-route enablement retains its passkey. Account setup and subsequent
model changes do not require additional model approvals.

The public model metadata is sourced from [models.dev](https://models.dev/)
([MIT source](https://github.com/anomalyco/models.dev/blob/dev/LICENSE)), captured
2026-11-07 in `deploy/cliproxyapi/opencode-models.json`. It includes every current
non-deprecated Console and Go entry; refresh that file when updating the catalog.
No vendor key is stored in a guest. The root-only key store is atomic. Derived configuration keeps its existing
inode so both the container file bind and the adapter watcher see updates,
without restarting active models.
CLIProxyAPI forwards the native OpenCode
User-Agent and conversation header for the subscription session requirement.
See [OpenCode Go](https://opencode.ai/docs/console/go/) and
[Console models](https://opencode.ai/docs/console/models/) for account setup,
availability, privacy and the provider's own limits.

Console documents that every text model also works through its other APIs, which
Console translates. Therefore both host groups use the documented
`/inference/openai/v1` and `/inference/go/openai/v1` endpoints with the compatible
Chat Completions wire, while OpenCode keeps native model capabilities and names.
This avoids recreating per-model protocol policy in VegetableOS.

### Go selection correction (T111)

A saved Go key does not change a selected Console/free model. Big Pickle is in
the Console/free catalog, not the current Go catalog. When Go aliases are served,
the launcher now defaults to Go's GLM-5.3-Flash (or the first served Go model),
while preserving every explicit model choice and the separate Console route.
Big Pickle is labelled Free and Console's provider label is explicit. No request
is silently rerouted to another model or subscription. Restart the provider in
T3 after key/model configuration changes; opening another thread alone does not
restart OpenCode's shared server.

Upstream HTTP errors keep their 4xx/5xx status and a safe standard HTTP reason,
instead of mapping quota/auth failures to “models paused”. Private upstream
error bodies remain hidden, redirects remain refused, and credential handling,
usage accounting and request payload forwarding are unchanged.
