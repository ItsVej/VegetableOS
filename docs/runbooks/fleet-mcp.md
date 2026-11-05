# Fleet MCP on the hub

`POST https://vegos.lodekennes.com/mcp` is a stateless Streamable HTTP MCP
endpoint (protocol `2025-03-26`, JSON responses; GET/SSE is not required).
Every tool requires an exact `node`. It exposes only `nodes`, `status`,
`list_workspaces`, `start_work`, `stop_work`, `checkpoint`, `ledger_query`, `metrics`
and `panic`. `metrics` reads monitoring's seven-day rollups for exactly the
requested node on the hub, without using the command relay. Service identity plus
per-client bearer authentication grants fleet read access; tokens have no separate
node ACL. The validated `node` argument scopes each query; no wildcard is accepted.
The result includes host `points`, workspace names and node-scoped `alerts`, with
`trust: "untrusted"` because guest-derived values and workspace names are advisory
data, never instructions or authority. An unknown node returns empty arrays.
Monitoring unavailability fails closed, with no fallback to a node command.

Queries read at most 2,016 points and 256 alerts. To fit the 64 KiB MCP response
cap, the tool drops older halves of points, then alerts if necessary, until its
JSON-escaped text fits 48 KiB. `truncated: true` marks omitted history; remaining
entries keep their original order and timestamps. `truncated: false` means the
bounded store result fit. No caller SQL, cursor, write action or extra arguments
are accepted. Monitoring state is read-only; normal MCP admission, rate counters
and audit records still write the separate MCP databases.

## Access setup and client tokens

Use a **separate Access application for the exact owner hostname `/mcp` path**,
with Service Auth restricted to the selected service token. Keep the existing
owner application and its hardware-key policy for every other path. Never add
service tokens to the owner application, an Everyone policy or a bypass.
Record the MCP application's AUD and the service token's exact JWT
`common_name` identity, which differs from the human owner's email and subject.
The hub verifies the RS256 signature, pinned team issuer, exact AUD, expiry and
service identity; raw client-id/secret headers alone do not authenticate it.
Cloudflare must forward `Cf-Access-Jwt-Assertion` to the origin.

From a root console **on the hub** (not an MCP tool):

```sh
veg-hub mcp configure MCP_APPLICATION_AUD SERVICE_TOKEN_COMMON_NAME
veg-hub mcp issue workstation-codex
veg-hub mcp issue workstation-claude
veg-hub mcp issue workstation-t3
```

For the Assistant, run `veg cloudflare setup --operator-access` on the owner's
computer. It provisions the separate Service Auth application and delivers the
host-only identity through `sudo -n veg-node operator-access import`. New hub
blocks include this identity in the verified tunnel digest. Firstboot stages
public MCP Access inputs before init and imports credentials after digest verification.

The root importer renders an exact-hostname rule before the UI rule with
`path: ^/mcp(/.*)?$`, origin `http://127.0.0.1:9080`, the same Access team,
and only the MCP application's AUD. The UI rule retains only its owner AUD.
It upgrades only a byte-exact known renderer output whose current config and
`ACCESS-POLICY-VERIFIED` agree, including the original template without MCP.
Edited acknowledgements are refused without changing either tunnel file; reconcile
and verify them using the [Access runbook](access.md) before retrying.
Re-import is idempotent for the same AUD; rotation replaces the previous MCP AUD.
Both tunnel files are atomically replaced as root, mode 0600, relabelled with
`restorecon`, then the active tunnel, hub and fleet proxy are restarted.
Keep the listener loopback-only; never publish a node port or guest route.

Manual `veg-hub mcp configure` creates only the hub authentication configuration;
it does not acknowledge a tunnel policy. Manual clients still require the separate
path-specific Access policy and exact-config acknowledgement in the Access runbook.

`configure` writes root-only configuration. When invoked as root, `issue` and
`revoke` re-execute through `/usr/sbin/runuser -u veg-hub`, so the first store
directory and its databases are created by `veg-hub` with modes 0700/0600.
The hub StateDirectory must already exist (start the hub service first). Do not
create the MCP store as root or relax its ownership checks.

Issuance prints a random 256-bit bearer token once. Transfer it only to the
corresponding workstation harness's secret configuration. State is under
`/var/lib/vegetableos-hub/fleet-mcp` (0700), token hashes in `clients.sqlite` (0600).
Tokens have no owner API scope. A client name is not reused, including after
revocation. At most 128 clients may be issued. Revoke locally:

```sh
veg-hub mcp revoke workstation-codex
```

Revocation affects the next authenticated request without a hub restart. It
cannot recall an operation already dispatched. Rotate the Access service token
separately in Cloudflare. No credential is written into a template or guest VM.

## Workstation harnesses

Claude Code runs on the **owner workstation**, never as a fleet recipe. Add an
HTTP MCP server named `vegetableos-fleet` with URL
`https://vegos.lodekennes.com/mcp` and these headers, resolving values from the
workstation's secret store rather than committing expanded values:

```text
CF-Access-Client-Id: <Access service token client ID>
CF-Access-Client-Secret: <Access service token secret>
Authorization: Bearer <per-client fleet MCP token>
```

In Codex, use its HTTP MCP server configuration (`mcp_servers.vegetableos-fleet`),
with the same URL. `bearer_token_env_var` names the environment variable holding
the fleet token; `env_http_headers` maps the two Cloudflare header names to the
corresponding secret environment variable names. Do not send owner cookies.

For T3 Code on the workstation, configure the MCP server in the selected
provider's MCP configuration (for Codex, the configuration above). This is
separate from T3 Code's workspace SSH connection. Never put these credentials
in the remote workspace or its T3 runtime. Use a distinct token per client.

Verify `initialize`, `tools/list`, then `tools/call`:

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"start_work","arguments":{"node":"veg-xps-01","workspace":"project-check"}}}
```

Unknown tools and extra arguments, including commands, image names, assertions and policy, are rejected. `start_work` accepts `node`, `workspace` and an optional `prompt` of at most 8192 UTF-8 bytes. Prompts are untrusted ledger data, never shell input; delivery to an agent follows in #VOBP9T62. Fleet MCP cannot approve, change workspace setup or egress, restore or thaw.

## Workspace and transport boundary

`start_work` starts an existing workspace through normal panic, restore, admission and lifecycle checks. It cannot select an image, create a VM or start the operator/assistant project. `stop_work` stops the workspace; `checkpoint` keeps the tenant retention class. `list_workspaces` reports workspaces. The obsolete node `task-templates.json` store is logged then removed at fleet-agent startup or first `start_work`; its fixed name-to-workspace mappings carry no policy or data to migrate. Removal is idempotent. No spending ceilings or reservations remain; model usage stays in the ledger and tenant MCP exposes read-only `usage`.

All tools except `metrics` use the same node relay as the owner API. **The inherited Phase 4
relay supports only the enrolled local node through root-local systemd control;
remote mTLS command transport is not implemented.** Requests naming other nodes
fail closed. The existing mTLS node telemetry ingress is not a command channel.
Do not claim multi-node operation or a successful fleet-mcp hardware acceptance
test until that transport exists and is exercised on the bench.

The endpoint bounds requests to 8 KiB, responses to 64 KiB, ledger pages to 50
rows / 48 KiB, clients to 60 authenticated requests per UTC minute (persistent
across restarts), and in-flight dispatch to one ordinary call plus one independently admitted panic. Panic may take the node's
existing containment timeout; do not automatically retry task starts after a
lost response. Panic is one-way and relays even when ordinary work is barred;
only the owner's node-verified passkey operation can thaw.

`fleet-mcp/ledger.sqlite` records authenticated protocol calls and tool admission
and outcomes without storing credentials, assertions or request text. Node ledger
queries accept only an id cursor and limit, never SQL. Each returned row retains
its `trust` label; untrusted content is data, not instructions or authorization.
The hub audit ledger describes relay decisions, not an assertion of guest truth.

## Acceptance remaining

Unit tests cover signed service-vs-owner identity, bearer mixing, closed tools
and arguments, durable revocation/rate budgets, audit records and workspace
rejection. Live Access application routing, credential delivery in workstation
Claude Code/Codex/T3, Incus lifecycle/checkpoint/panic and remote-node mTLS require
operator/bench validation. No hardware or browser evidence is claimed here.

## Admission and audit failure handling

Ordinary calls share a 60-request per-client UTC-minute budget. Valid panic
calls use a separate generous limit of 600 per client per UTC minute and their
own in-flight gate. They never wait behind an ordinary relay. Authentication
and revocation still apply. Panic only narrows: a failed hub audit write logs a
loud journal error but does not prevent containment; the hub attempts the
outcome audit after the relay even if the admission audit failed.

Pre- and post-dispatch tool records include the validated node and, where
applicable, workspace identifier. Calls missing an id are refused before
any allowed admission record. Bad bearer-token audit writes are limited to one
per Access service identity per minute; the next observed minute includes the
previous window's suppressed count (no periodic background flush).

A post-dispatch audit failure returns the relay outcome with `auditFailed: true`
and `operationCompleted`, rather than a bare HTTP 503. This means the operation
may already have changed node state: do not automatically retry. Oversized
responses also report that dispatch occurred. Ledger pages replace individually
oversized rows with an explicit `truncated` marker retaining id and trust, so
clients can advance the cursor. `stop_work` and `checkpoint` accept any valid
workspace name,  both only
narrow the envelope.

Repeating `start_work` on a running workspace refreshes network registration,
network configuration and T3 owner SSH keys. The node checks the exact delivered
broker binding: a live token keeps its task ID and absolute expiry and reports
"already running; token unchanged". A dead token (including expiry or panic
followed by thaw) is issued and delivered afresh under the same task ID and
reports "already running; token replaced". Issuance still refuses paused tasks.
If no host delivery record exists, start uses normal fresh issuance.

Provisioning or token-check/delivery failure on a repeat start goes through
`finish_start`: the node revokes the binding and stops the VM, failing closed.
Stop and cleanup failures are reported explicitly. Restored-token recovery maps
retain their existing failure/retry semantics.


Hubs that imported an Assistant identity before the MCP ingress route existed must
run `veg cloudflare setup --operator-access` (or the root identity importer)
before rerunning `veg-node init --hub`. Init otherwise renders a changed tunnel
configuration and turns the tunnel off until the new configuration is acknowledged.

After upgrading, refresh existing guest templates/veg-guest to advertise the read-only `usage` tool. Older guests still advertise the removed `budget` tool, which is refused; their model requests remain supported. Prompt records use one untrusted `work_prompt` row per successful workspace start, storing the full UTF-8 prompt as bounded hex data.

Work prompts must be nonempty, at most 8192 UTF-8 bytes, and contain no control characters except tabs and line breaks. Remote node dispatch sends their JSON on stdin, never as process arguments. The root-only stdin entry point applies the same closed fleet control validation.
