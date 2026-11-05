# T3 workspace agents (T62)

Checked 2026-11-05 against the [upstream T3 README](https://github.com/pingdotgg/t3code#installation): Codex, Claude Code, Cursor, Grok Build, OpenCode, Antigravity and fx.

Codex and OpenCode support the existing OpenAI-compatible broker route and are
installed by default in template 3.4.0. OpenCode reuses the repo's pinned 1.19.5
archive and licence; it does not install the operator service or fleet MCP.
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
3.3.0 configurations remain available; the default new workspace is 3.4.0.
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

The [pinned MCP implementation](https://github.com/anomalyco/opencode/blob/v1.19.5/packages/opencode/src/mcp/index.ts)
carries each configured server timeout into the tool entry; the workspace sets
930,000 ms, matching Codex's 930-second tenant command allowance.

Required parent bench evidence before the phase gate: refresh a workspace with
the signed 3.4.0 template, connect T3's OpenCode provider, complete a broker-backed
turn that calls `veg-mcp`, and verify a peer command exceeding the default MCP
timeout completes. Confirm compaction and byte-admission behavior with the
installed instruction/tool inventory. Local config tests do not claim this live
acceptance result; no image build or bench access occurred here.
