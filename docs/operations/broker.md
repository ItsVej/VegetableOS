> Decision 64 supersedes all historical spending ceilings, reservations, settlement and overrun-pause instructions below. The broker now rechecks bindings before dispatch and records per-workspace `usage` after requests. Missing usage is unknown; no cost is reserved or inferred. Request size/time/concurrency, authentication, panic, restore and update-pause checks remain enforced. Legacy ceiling configuration is ignored.

# Host model broker

`veg-broker [config-path]` defaults to `/etc/vegetableos/broker/config.json`. The
configuration, optional upstream credential file, and ancestors must be root-owned,
private and free of symlinks (files 0600, ancestors not writable by group/other).
State lives in a root:root 0700 directory, never mounted into a workspace. There
are no provider keys, environment proxy settings, guest-selected upstream URLs,
redirects, management endpoints or fallback routes exposed to guests.

The generic image ships the static, hardened `veg-broker.service`; it is not enabled.
Start it explicitly only after configuring a host upstream and the containment
rules in P3T4/P3T6. The network sandbox permits exactly loopback (including CLIProxyAPI) and the
workspace subnet `10.231.0.0/16`. Configure the guest listener at
`10.231.0.1:8444`. The unit orders after Incus and retries failed binds every two
seconds without a start limit, so starting before on-demand bridge creation is safe.
Until the bridge exists, the broker is unavailable; it never falls back to another address.
Listen addresses must be loopback or exactly `guest_bridge_address` (default `10.231.0.1`).
The bridge address cannot be unspecified, multicast, broadcast or loopback.
The host must configure that address to the guest bridge, never the LAN.
Broker state is confined to `/var/lib/vegetableos/broker`; workspace markers
are read-only. Private read-only temporary filesystems hide all other fleet state
and configuration, including files created after startup. Only snapshots, broker/config.json
and `/var/lib/vegetableos/cliproxyapi/broker-key` are bound read-only;
`StateDirectory=` binds broker state writable. `PrivatePIDs=yes` also hides host/adapter processes and their `/proc` roots and
memory from the broker. The CLIProxyAPI auth directory must
never be bound into the broker. If its upstream key path changes, adjust only that
specific file bind. The snapshot directory must exist before the unit starts. The broker requires
`workspace_dir` to equal `/var/lib/vegetableos/snapshots` in production and checks
that it and its ancestors are real root-owned directories without group/other write access. There is no automatic metered fallback.
An explicitly configured future remote upstream also requires a reviewed systemd
network policy change. Root owns policy; changing limits is a node passkey change
set in the later owner API, never a task-token operation.

## Canopy opt-in and bootstrap defaults

On a fresh install, Canopy's Review ChatGPT settings creates the complete broker
configuration after device login and a separate node-verified passkey approval.
No hand-written config is required. The operation binds previous state **absent**
with a domain-separated digest; a config appearing before apply is refused.
The node rebuilds the exact config before consuming approval. Crossing a UTC day
before approval requires preparing again, so the initial epoch is today's UTC day.
An existing config keeps all quotas, paths and other non-route settings; only
route, upstream, credential reference, model allowlist and price change.
Legacy `/etc/vegetableos/broker.json` must be migrated first, never reset.

The bootstrap adopts the documented example's limits as the decision-56 setup
defaults: **1,000,000 tokens and 100 requests per task; 10,000,000 tokens and
1,000 requests per UTC day across all tasks**. Dollar limits and subscription
price are zero. Per request, maximum input and output are each 131,072 tokens;
default requested output is 8,192. Subscription admission reserves the full input
plus output maximum (262,144 tokens) even for a smaller requested output, because
the adapter strips the upstream output cap. These bounds cover the configured
`gpt-6.1-sol` route; review bounds before changing the model allowlist.
Header readers per peer are 4, maximum workspaces 16, concurrency per workspace 4,
and upstream total timeout 1,800 seconds (the broker's existing default).

State and workspace paths are `/var/lib/vegetableos/broker` and
`/var/lib/vegetableos/snapshots`. The listener is `10.231.0.1:8444`, with
`guest_bridge_address` `10.231.0.1`, matching `vegbr-ws` and the nft fence's exact
broker endpoint. It never binds the LAN or a wildcard address. The unchanged
containment check must pass before approval is consumed; guests still reach only
the broker and allowlisting proxy, never the loopback adapter at port 8317.
Upstream is `http://127.0.0.1:8317`, credential reference is
`/var/lib/vegetableos/cliproxyapi/broker-key`, models are `["gpt-6.1-sol"]`, and
route is `subscription`. Credentials remain host-only.

Approval shows limits plainly and the exact config under Technical details.
Apply stages root:root 0600 in the tmpfiles-created root:root 0700 broker directory,
validates policy and upstream, rechecks drift, consumes the passkey, atomically
installs and fsyncs file/directory, then runs daemon-reload, adapter start, broker
start and broker restart. Explicit start re-evaluates the unit's
`ConditionPathExists` after creation. No service is enabled for future boots.

To change limits later, use the node-verified owner change-set flow; there is no
limit editor in this Canopy opt-in and fleet MCP cannot raise quotas. Local root
maintenance can edit the root-private config and restart `veg-broker.service`;
retain `epoch_day` and accounting state so spend is never reset. Re-running
Review ChatGPT settings preserves those limits.

Example configuration (contains no secret; bootstrap replaces the paused route
fields below and sets `epoch_day` to today):

```json
{
  "state_dir": "/var/lib/vegetableos/broker",
  "workspace_dir": "/var/lib/vegetableos/snapshots",
  "epoch_day": 20757,
  "listen": "10.231.0.1:8444",
  "guest_bridge_address": "10.231.0.1",
  "header_readers_per_peer": 4,
  "max_workspaces": 16,
  "workspace_concurrency": 4,
  "upstream": null,
  "credential_file": null,
  "route": "subscription",
  "models": ["gpt-5"],
  "price_micros": 0,
  "default_output_tokens": 8192,
  "max_output_tokens": 131072,
  "max_input_tokens": 131072
}
```

Set `epoch_day` to the first accounting UTC day (Unix seconds / 86400); it is pinned
on first open and cannot move forward to discard spend. The sample is illustrative.
Set `upstream` to an OpenAI-compatible **origin** (no path/query/userinfo), e.g.
`http://127.0.0.1:8317`. An optional `credential_file` supplies the outbound Bearer
header, replacing the guest token. Without upstream configuration generation
returns 503. `/v1/models` returns only the host allowlist and consumes request quota.
HTTP origins are restricted to loopback; HTTPS verifies certificates.

Guests send `Authorization: Bearer <task-token>`. Task and workspace identity come
only from that binding; guest identity headers are ignored. Authentication precedes
body reads and any ledger write. Unauthenticated calls return a generic 401 and
produce only a rate-limited, identity-free log line. Authenticated denials are
limited to four fsynced records per task per minute (all attempts increment an
in-memory counter); budget denials share that limit. On the next denial after
a window ends, one trusted `suppressed_denials_<count>` summary records skipped
denials from that window and consumes one of the new window's four record slots.
An idle final window remains in memory until another denial; shutdown can lose it.
The supported endpoints are `/v1/chat/completions`, `/v1/responses`, and `/v1/models`.
Text and function tools are supported. Media, stored conversations, hosted tools,
background generation and other remotely expanded inputs are refused because the
broker cannot bound their input cost from the request. Generations require a
positive `max_tokens`/`max_completion_tokens` (chat) or `max_output_tokens`
(Responses). When Codex omits the Responses limit, the host's `max_output_tokens`
ceiling is injected. Chat requests without a limit use `default_output_tokens`
(default 1024), capped at `max_output_tokens`. Set both explicitly for the chosen
model. Explicit values above that maximum are refused. On the subscription route,
CLIProxyAPI strips the forwarded output limits. Admission therefore always reserves
`max_input_tokens + config.max_output_tokens`, regardless of a smaller guest limit.
The host `max_output_tokens` must be at least the selected model's real output
limit (including hidden reasoning), or the sum of input and output bounds must
cover its full context window. For multiple models, cover the largest limits.
There is no fixed per-model startup minimum: the OpenAI-name allowlist permits
new model names and subscription aliases whose limits must be verified by the
owner before enabling routing. Larger reservations reduce quota concurrency. Multi-completion requests are refused. Input reservation uses the host-configured full upstream input context
`max_input_tokens`, plus maximum output tokens, so host-injected instructions
cannot escape reservation. Set this input bound to the upstream model's maximum
context size, including any host prompt; request bytes may not exceed it. The
entire request's byte count conservatively bounds guest text input tokens. `price_micros` is the worst input/output price per token, rounded **up** in
integer millionths of USD. A zero subscription price still enforces both quotas.

## Host control and restore seam

The root-only `state_dir/control.sock` accepts one newline-terminated JSON command
per connection and replies with `{"result":...}` or a generic error:

- `{"command":"issue","workspace":"project","task":"task-1","ttl":3600}`
  returns a random 256-bit token once; only its SHA-256 hash is stored.
- `{"command":"revoke","token":"..."}` durably revokes that token.
- `clear_pause` accepts only a verified node-issued `operation` on the root-only
  socket. The node first verifies and consumes the fresh passkey assertion using
  its pinned owner store, which remains inaccessible to the broker. Bare commands
  and bearer credentials fail. Prepare through Canopy's paused-task control or
  `POST /owner/nodes/{node}/tasks/{task}/clear-pause` (local root:
  `veg-node control prepare-clear-pause TASK`); then approve in Canopy's queue.
  The operation binds kind, node, task, current pause reservation ID (`pause`), ID
  and expiry. Prepare refuses unpaused tasks; the broker rejects a changed pause
  and records the verified operation digest before clearing it.
- `{"command":"invalidate_workspace","workspace":"project"}` durably revokes
  every binding for that workspace, without issuing any replacement.
- `{"command":"renew_binding","workspace":"project","task":"task","hash":"…"}`
  extends the exact live binding to 24 hours from now if 23 hours or less
  remain. The root socket returns `"true"` for a saved renewal and `"false"`
  when the binding is already fresh. A blocked or missing binding fails.

- `{"command":"reissue_workspace","workspace":"project"}` revokes all old
  bindings durably before issuing replacements with the same tasks and remaining
  TTL. Returns a JSON-encoded task-to-token map. Requires the node restore barrier
  throughout rotation; do not call manually on a running workspace.

Restore writes `broker-refresh-required` before rollback, then automatically
calls re-issue and saves the map to the root-only host snapshot journal's
`broker-tokens.json` (outside both restored disks). Only then does it clear the
broker marker and restore journal. The VM stays stopped. Its next node workspace
start delivers the replacement to `/run/veg-task-token` through Incus file push
with stdin, mode 0600 and UID/GID 1000, then deletes/fsyncs the host map. Fresh
workspace starts issue a 24-hour token for task ID equal to the workspace name
through the root-only broker socket. Fleet MCP and hub template starts use this
same node lifecycle. The MCP and Codex launcher read the file when their
`VEG_TASK_TOKEN` environment variable is absent. Stop/delete invalidates all
workspace bindings and removes the guest file; `/run` is guest tmpfs. Start
failure removes the guest copy and stops the VM, reporting cleanup failures.
Before successful restored-token delivery, it preserves the private host map and
live broker bindings so retries retain the original task ID and absolute expiry.
Fresh-start failures revoke workspace bindings. Before delivery, the node checks
the restored token's live broker scope. A dead or expired binding is replaced
with a fresh 24-hour token under the original task ID; paused tasks still refuse
issuance. Only successful delivery deletes/fsyncs the map. Starting an already
running workspace re-runs network and T3 provisioning, keeps a live token
("already running; token unchanged") and replaces a dead or expired one under the
same task ID ("already running; token replaced"); a provisioning or token-check
failure revokes and stops the VM. Restart clients after a replacement or any other
rotation; an explicit environment token takes precedence.

Deleting an absent VM and volume skips broker revocation and works while the
broker is down. Deleting an existing workspace requires successful revocation;
if the broker is down, deletion refuses and leaves the workspace intact.
Only one restored task can be delivered to the current single-user launcher;
multiple restored tasks fail closed and require explicit host provisioning.
`veg-node workspace take-broker-tokens WORKSPACE` remains a root-only recovery
escape hatch, deleting/fsyncing the host map before returning its bytes. Never
log those bytes. No Incus configuration, cloud-init or `environment.*` carries a
token. Re-issue failure retains barriers and reports that the workspace is
blocked. Keep it stopped: inspect the restored disks and
broker state before local recovery; never simply remove the barriers. If issuance
partially failed, revoke every workspace binding and explicitly re-provision its
known tasks under the barrier before completing recovery. Expired bindings have
no replacement; restore never extends TTL, clears pauses or resets quotas.
Paused task bindings are replaced too, but remain denied at admission. Multiple
bindings for a task preserve the longest remaining TTL. Each rotation is ledgered.
The node allows 120 seconds for control replies, covering the ledger's 5-second
SQLite lock wait and per-task fsyncs under normal disk latency. Disk stalls are
unbounded: a timeout is an indeterminate result; retain barriers and inspect the
ledger before recovery, never retry by clearing barriers.

This socket is not an HTTP route and must never be forwarded or mounted into guests.
Revocation is synchronous for admission. A stopped task loses access within
5 seconds, including in-flight streams. Every event checks the token and restore
barrier; a one-second watchdog also checks while the upstream is silent and closes
the request's upstream sockets. Aborted streams settle at worst case.
The `revoke` command also accepts `hash`, or `workspace` plus `task`,
so the node need not retain the raw token. Expired bindings are pruned on writes.

### Automatic renewal

`vegetableos-task-renewal.timer` runs `veg-node workspace renew-tokens`
after boot and every 15 minutes. Under the workspace lock the node verifies
the running VM, checks containment and snapshot recovery, then sends the hash
from the root-owned `delivered-binding.json` with its exact task and workspace
to the broker. The broker checks pause, panic, restore, scope and expiration
before saving a new expiry. Guest requests cannot extend a lease. A busy
workspace lock defers work until the next check.

The bearer stays the same, including in running clients. Any copy remains
usable while the lease is renewed. Revoke a suspected leak immediately.
Renewal never issues a replacement, clears a pause, or resets usage.
Inspect `systemctl list-timers vegetableos-task-renewal.timer` and
`journalctl -u vegetableos-task-renewal.service` on the node. If the broker
or timer stayed unavailable past expiry, resolve the outage and use the
owner start path above. Restart clients that cached the old token.

## Accounting and failures

The broker writes typed schema-v3 events through the ledger API. A lifetime file
lock excludes a second broker using the same state directory; a mutex serializes
admission and settlement across the bounded worker pool. A reservation is durable
before forwarding. Ledger replay rebuilds all task and UTC-day totals from the
entire broker ledger, independent of timestamps (including future records after
a clock correction). Per-task and per-day running totals avoid rescanning history on admission. Reserved + committed totals must fit both limits; denials return
429 `paused`. Task IDs identify one host task across its lifetime; reusing them
retains their spend. Daily limits are node-wide across tasks, not per-token.

Usage on JSON responses, chat SSE usage chunks and Responses completed, incomplete and failed terminal events
settles actual tokens and dollars. Model-derived usage and settlement decisions
are untrusted; host policy decisions, reservations and recovery are trusted.
Missing/malformed usage retains the worst case. Usage above the reservation is
recorded in full, flagged as `usage_overrun`, and pauses the task by revoking its
tokens and refusing new token issuance until root clears the durable pause; this unexpected upstream breach can exceed the ceiling and is never hidden
by clipping accounting. Replay preserves the pause after a crash, without silently deleting token records,
and appends a missing trusted overrun decision once before admission.
Pause clears are ordered ledger decisions; later overruns pause again.
Confirmed upstream 4xx rejection releases the reservation; ambiguous transport
errors, partial streams, 5xx and crashes conservatively charge the worst case.
Restart recovery commits unfinished reservations before accepting requests. A
second crash during recovery is safe: replay sees either reserved or committed.
Refunds cannot undo remote spending, and restart never creates extra budget.

No prompts, outputs, headers, raw tokens or credentials enter the ledger. Upstream
errors and headers are suppressed. JSON/SSE string values and keys redact a literal
credential canary (including JSON escapes); this is defense in depth, not a general
model-output secrecy guarantee. SSE events are parsed and bounded before forwarding.
Bodies are limited to 1 MiB, headers to 16 KiB, and individual responses/events to
4 MiB. Header and body reads share a ten-second total deadline. Each workspace
has `workspace_concurrency` slots (default 4); excess authenticated requests return
429. Header readers have a node-wide bound of `max_workspaces` ×
`header_readers_per_peer` (default 64, maximum 256) and a per-peer-IP bound of
`header_readers_per_peer` (default 4), with 503 on saturation. Each guest must
retain a distinct peer address through the ingress path: a shared loopback relay
would merge their header quotas. The worker pool and node-wide active request cap
are `max_workspaces` × `workspace_concurrency` (default 64). Startup rejects
zero or overflowing capacities, streaming capacity above 64 and header capacity
above 256, rather than silently capping them. `issue` refuses a new workspace
once `max_workspaces` distinct workspaces hold unexpired tokens; more bindings
for an existing workspace remain allowed. Expiry or revocation frees capacity. Active requests include
body readers and streams; saturation returns 503, without silent queue drops.
Upstream connect timeout is ten seconds; idle reads time out after 120 seconds;
`upstream_total_seconds` defaults to 1800 (30 minutes). Downstream writes have a
two-second timeout. Interrupted `.new` files are removed under the exclusive
process lock before replacement. Never delete the ledger/epoch to unpause a task.

## Local verification

`cargo test -p veg-broker` includes `IT broker` using only a loopback stub upstream,
streaming settlement, restart accounting, token timing/scope/restore, canary
confinement and exhaustive concurrent quota properties. No VM, upstream account or
real model request is used. Image assertions verify unit packaging and hardening;
actual image builds and nftables reachability remain later integration evidence.

## Codex request compatibility

Checked the public `openai/codex` source at commit
`67f0994b532b8740f14b5b738af7b7b2a915b1d6`:
`codex-rs/codex-api/src/common.rs` (`ResponsesApiRequest`),
`codex-rs/codex-api/src/requests/responses.rs`, and
`codex-rs/protocol/src/models.rs` (`ResponseItem`), and
`codex-rs/tools/src/tool_spec.rs` (`ToolSpec`). Rechecked against public `main`
on 2026-10-31, which resolved to that same commit.
The fixture in `crates/veg-broker/tests/fixtures/codex-responses.json` covers
ordinary text/function-tool history, reasoning and encrypted reasoning,
`store: false`, `include: ["reasoning.encrypted_content"]`, cache keys,
service tier, text controls and client metadata. `store: true`, unknown include
values, hosted tools, media, and server-side conversation expansion remain refused.
This validates request compatibility against source and a local stub, not a live
subscription account.

Function/custom/namespace and client tool-search declarations are supported,
as is legacy `local_shell` (not present in current ToolSpec). Compaction,
compaction_summary, context_compaction, configuration_update, agent messages,
client tool-search and web_search_call history are accepted. Historical web search
records do not enable new hosted searches. `ghost_snapshot` is accepted for older
clients but is absent from this commit's ResponseItem wire enum. Schema parameters
and properties, and client_metadata, are opaque data to the media key filter;
request size limits still cover them.

Workspace Codex configuration must set `web_search = "disabled"` and disable
image-generation tools (`features.image_generation = false`). Hosted `web_search`,
`image_generation`, image/audio/file input and other hosted tools remain refused;
old sessions containing media history must start fresh. `access_programs` is also
refused; workspace templates must leave special access programs unset. These
restrictions require matching template configuration in the live Codex task.


Pinned CLIProxyAPI v8.0.48 strips the forwarded output ceiling on its Codex
channel. The host-sized worst-case reservation preserves the spend invariant
when the configured bounds cover the upstream model limits. Actual usage settles
normally; the durable overrun pause remains a tripwire for a misconfigured limit,
not the mechanism that enforces the budget.
See the [source evidence and containment-2 checks](../../deploy/cliproxyapi/README.md).

After upgrading, refresh existing guest templates/veg-guest to advertise the read-only `usage` tool. Older guests still advertise the removed `budget` tool, which is refused; their model requests remain supported. Prompt records use one untrusted `work_prompt` row per successful workspace start, storing the full UTF-8 prompt as bounded hex data.

Work prompts must be nonempty, at most 8192 UTF-8 bytes, and contain no control characters except tabs and line breaks. Remote node dispatch sends their JSON on stdin, never as process arguments. The root-only stdin entry point applies the same closed fleet control validation.
