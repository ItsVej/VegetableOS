# Simple multi-provider delivery (T70)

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

The existing exact-model route approval adds `claude-sonnet-4-5-20250929` beside
`gpt-6.1-sol`; upgrading a live GPT-only route requires its normal passkey.
The broker only forwards Messages to its fixed loopback adapter with a host-held
key and fixed `anthropic-version: 2023-06-01`. Guest authorization is replaced;
no arbitrary guest headers are forwarded. Experimental beta headers are not forwarded; media and server
tools are rejected. Existing byte/concurrency/deadline/revocation controls apply.
Usage includes input, output and parent cache counters; streamed output is
cumulative. Incomplete usage remains unknown. Count-tokens is not implemented;
Claude must use its local fallback. Other-node relaying remains T22: no second
adapter or guest provider credential is an acceptable workaround.

Claude Code 2.1.31's native Linux x64 artifact is pinned to the vendor's
[versioned manifest](https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.31/manifest.json)
(size 222680760, SHA-256 in `deploy/workspace-clis/claude-install.py`). The node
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

Parent bench evidence is required: live Claude login on the installed image,
a signed update and start/refresh, T3 SSH Claude provider turn invoking veg-mcp,
a stream with usage, account removal during a turn, and callback port isolation
from LAN and guest. Unit fixtures do not claim this acceptance evidence.

Host-issued `first_party` token bindings and CI runner bindings remain restricted
to the default Codex model. Assistant requests this scope explicitly; future
Rakazo token delivery must use `issue_first_party`, regardless of workspace name.
Legacy named Assistant/Rakazo bindings also retain their existing restriction. Model controls
are host bindings, never claims based on the guest executable name.
