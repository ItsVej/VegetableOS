# Owner chat host channel

P6T3 supplies a fail-closed hub relay and this host ingress. It uses T1's Incus
agent channel to reach only `op-operator` guest loopback port 4096. No guest NIC,
listener, mount or vsock listener is added. Python 3 is in the operator template.
The operator must be on the hub host; no remote node ingress is created.

After the approved operator installation and T1 live API/isolation acceptance,
stage `channel.py` at `/usr/local/libexec/veg-operator-chat-channel` and
`channel.service` as `veg-operator-chat-channel.service`, root-owned and not
writable by others. Provision a random ASCII password (32–256 characters) in
root-owned mode-0600 `/etc/vegetableos/operator-chat-password`. Never put it in
guest configuration, environment, argv, transcripts or a change-set diff. The
hub reads this file; systemd injects it into the channel via `LoadCredential`.
Enabling the service belongs to the approved installation, after containment
acceptance. P6T3 does not automatically enable it.

The channel binds host `127.0.0.1:4097`, authenticates the hub with Basic auth,
then discards that header. Only fixed method/path arguments and text-only JSON
enter `incus exec`. The guest helper rejects redirects and ignores proxy
environment. It never receives the password. The browser uses only
`/owner/assistant/*`, under existing Access and passkey-session middleware.
There is one pinned owner and operator: sessions belong to that owner, never
to fleet-MCP identities. Bearer tokens grant no chat access.

Both hops reject configuration, provider/MCP mutations, query strings, unknown
paths and prompt overrides. Requests are limited to 32 KiB; responses to 4 MiB;
concurrent relays to eight globally and four per owner (at most two event streams, reserving capacity for prompts). Hub lifetime is 240 seconds, less than the five-minute
owner sign-in lifetime. Guest read timeout is 90 seconds; the host kills each
Incus helper at 240 seconds. The UI automatically reconnects with 1–30 second exponential backoff and reloads
history each time. Send stays available during reconnection and history errors.
History is limited internally to the most recent 50 messages and the latest 200
renderable parts. Oversized history fails safely with an actionable message;
it cannot disable sending. Browser callers still cannot supply query strings.
Stop posts only the allowlisted abort operation, without closing the event stream.
Dropping the downstream body shuts down its dedicated upstream agent/socket;
the channel watches downstream disconnects every 250 ms while awaiting output. No transcript or
session state is stored offline. Failure leaves chat unavailable.

Assistant text and tool state render as React text nodes. No Markdown/HTML
parser, remote images or assistant-supplied links are used. The fixed approval
link opens the existing Canopy queue, which reloads canonical node fields and
computes its own digest. Chat cannot sign or submit approvals. CSP is unchanged.
The event reducer follows the
[pinned upstream schema](https://raw.githubusercontent.com/anomalyco/opencode/v1.19.5/packages/sdk/openapi.json).

## Acceptance

Run `python3 crates/veg-hub/operator-chat/test_channel.py`, hub tests and UI tests.
Still required on the isolated ProBook bench with the owner:

1. Complete T1 live API/containment acceptance and P6T2 approved installation.
2. Sign in through Access and the passkey, open `/assistant/`, create a session,
   and ask for fleet status. Verify the result comes from fleet MCP.
3. Observe streaming text/tool output, Stop, reconnect and inspect history.
4. Request an envelope-widening operation. Follow the fixed approval link;
   verify node-derived canonical fields and absence of signing from chat.
5. Verify Access-only, bearer, expired session and guest network attempts fail.
   Record host/version/evidence without secrets. Unit tests do not establish
   manual fleet-operation acceptance.

## Pinned stream timing

OpenCode v1.19.5's [/event handler](https://github.com/anomalyco/opencode/blob/v1.19.5/packages/opencode/src/server/routes/instance/httpapi/handlers/event.ts)
uses `Stream.tick("10 seconds")` with `Stream.drop(1)` for `server.heartbeat`,
not a 30-second heartbeat. Verified against the tagged source during round 1
remediation. The 90-second guest read timeout leaves ample heartbeat margin;
the independent 240-second lifetime and 4 MiB cap intentionally rotate streams.
