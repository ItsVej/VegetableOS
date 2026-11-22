# Host-only CLIProxyAPI

## Current multi-provider policy

The [current model policy](../../docs/decisions/simple-multi-provider.md) delegates all
model availability and request validation to CLIProxyAPI. The broker authenticates
workspace capabilities, injects the host credential and records usage. It has no
per-model grants, catalog preflight, input/output token or body-size cap, per-workspace
concurrency cap or generation timeout. The adapter body-size setting is zero (unset).
Model discovery stays within each harness's native provider family. Antigravity's
foreign Claude/GPT/Grok aliases and Meta's foreign aliases remain excluded so native
subscription accounts stay separate. No API-key provider or metered fallback is configured.
Initial host connection retains its passkey approval; subsequent model additions
need none. Existing legacy broker model/cap fields are ignored.

The remaining older implementation and bench notes describe historical behavior;
decision 73 supersedes their model allowlists, quota and request-limit requirements.
Credentials, loopback-only transport, disabled management, revocation and sandbox
requirements still apply.

Provider sign-in preserves a running adapter and its verified configuration and
ready marker. Existing models stay available while another account connects or
its consent is cancelled. A stopped adapter keeps the original preparation flow;
first-time model connection still needs the owner passkey. Sign-in does not start
services or edit the approved broker route.

## Provenance and pin

Canonical upstream: [router-for-me/CLIProxyAPI](https://github.com/router-for-me/CLIProxyAPI).
Its release, Go module path and configuration/source agree on that identity; do
not substitute similarly named forks or the management UI repository.

- Version: **v8.0.48**, MIT (vendored [licence](LICENSE)).
- Artifact: <https://github.com/router-for-me/CLIProxyAPI/releases/download/v8.0.48/CLIProxyAPI_8.0.48_linux_amd64_no-plugin.tar.gz>
- SHA-256: `fb3bada1cdd05a8ef84b9f3b777c1019092c87def6405d057fbe1b2be9def22f`.
- Downloaded once anonymously and independently hashed on a development host; matches
  GitHub release asset digest. No binary is committed. Static x86-64 ELF, plugins
  excluded. The image build verifies the same archive with `ADD --checksum`.

A binary pin makes the executable auditable independently of mutable upstream
container tags, and avoids Go/build dependencies in the host. Quadlet runs it
read-only in the same digest-pinned Fedora 44 base used by the image's logo stage.
The MIT notice is shipped in the host. Bumps require source/config review and a
new archive hash. The host image carries only this operator component. The build uses skopeo to
bundle the digest-pinned Fedora base as `/usr/share/vegetableos/cliproxyapi/base.oci.tar`.
Before start, Podman imports that local archive; `Pull=never` prevents any registry
access. The archive travels with each bootc image revision (including rollback).
No mutable tag is resolved at runtime; the local name is populated from the archive.

## Security boundary

The Quadlet has no Install section, requires an owner-created ready marker, and
is never enabled by presets. `Network=host` plus `server.host=127.0.0.1` binds
8317 only on host loopback; no published port, bridge listener or guest mount.
The only configured API client key is a random local broker key, stored 0600 in
`/var/lib/vegetableos/cliproxyapi/broker-key`. The OAuth store and parent are
root:root 0700; OAuth files are 0600. Host root is trusted. Unprivileged host
processes cannot authenticate; guests never receive either credential class.

Management secret is empty, remote management and the panel are disabled. No
management password/environment is passed to the container. No alternate API-key
providers are configured, and non-Codex OAuth channels exclude every model.
Before every start the checker regenerates the config from the immutable template
plus the local key when it differs (for example after an OS update ships a new
template; a running adapter picks it up on its next restart) and rejects any credential file whose type is not Codex. The no-plugin
binary prevents provider plugins. Do not import other providers' stores. Root
can change policy and is outside the guest threat boundary.

The container drops all capabilities, prohibits privilege elevation, has a
read-only filesystem, no writable tmpfs, and bounded processes/memory. Only its
OAuth directory is writable. Application/request logging is disabled; the
read-only root prevents error-log files. Podman launcher stdout is discarded; launcher stderr and container diagnostics
go to the journal so failures are visible. Do not put credentials in
error messages.
The broker unit overlays fleet state with a read-only temporary filesystem and
binds only the broker client key read-only from the adapter directory; neither
the OAuth store nor adapter config is exposed, including files created later.
The broker also uses `PrivatePIDs=yes`, hiding host/adapter processes from its
private `/proc`, including the alternative `/proc/<adapter pid>/root` and `mem`
paths. The host image is Fedora 44, which ships
[systemd 259](https://packages.fedoraproject.org/pkgs/systemd/systemd/fedora-44.html).
[PrivatePIDs was added in 257](https://www.freedesktop.org/software/systemd/man/258/systemd.exec.html#PrivatePIDs=);
the image check requires both systemd >= 257 and the effective unit setting.
No adapter user namespace is added: the PID boundary closes this path without
changing the host-owned OAuth store and login/preflight ownership contract.
Tmpfiles creates both adapter directories root:root 0700 before service startup.
The mandatory key bind intentionally refuses broker startup before owner login; it injects and redacts only the local
proxy client key. Its ledger contains route decisions/reservations, never keys
or provider output. Embedded catalogs avoid background catalog downloads.
CLIProxyAPI writes per-request error logs, including request headers (with the
`Authorization` key) and bodies, under `WRITABLE_PATH`, or otherwise into the
token store, where they also fail the boot check. The container sets
`WRITABLE_PATH=/tmp` on its read-only root (`--read-only-tmpfs=false`), so error
logs are never persisted; image checks pin all three settings.

## Owner device login on the hub

This is an owner-operated command, not a fleet MCP action. No login was performed
in implementation or validation. On the installed **hub**, over the normal
owner SSH session or console (no forwarding):

```sh
sudo veg-model-login
```

The helper stops the service, generates the broker key if absent, and invokes the
pinned host binary with `--codex-device-login --no-browser` in a clean environment.
Open the printed `https://auth.openai.com/codex/device` URL on the owner's browser,
enter the short-lived code and complete consent. Do not record the terminal or
copy tokens. If device login is unavailable, leave models paused; do not enable
SSH forwarding or use another provider. Relogin stops the route until the store
passes validation; an unsuccessful refresh can leave old valid files, so confirm
the upstream's success message and account identity before restarting.

Pinned source evidence: [CLI flag dispatch](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/cmd/server/main.go),
[device login command](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/cmd/openai_device_login.go),
[device authenticator](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/auth/codex_device.go).
It prints a device URL/code, polls OpenAI, exchanges the result and saves Codex
credentials. No callback listener or forwarded port is needed. Some upstream
login errors return exit zero; the helper validates the store independently.
[The config template](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/config.example.yaml)
and [management registration](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/api/server.go)
justify the v8 layout and empty-secret management disablement. JSON is used as
valid YAML to make deterministic template verification possible with host jq.

After successful login, edit the existing root:root 0600 broker configuration
`/etc/vegetableos/broker/config.json` locally, retaining all quota and workspace settings:

```json
{
  "route": "subscription",
  "upstream": "http://127.0.0.1:8317",
  "credential_file": "/var/lib/vegetableos/cliproxyapi/broker-key",
  "models": ["gpt-6.1-sol"],
  "price_micros": 0
}
```

The broker’s configured models must include `gpt-6.1-sol` for fleet runner reviews.

This is a field fragment, not a complete broker config. Select only models the
subscription actually supports. The broker restricts models to OpenAI names,
retains token/request quotas and records the selected route at each restart.
`upstream: null` leaves it paused. `metered` always pauses, even with an origin.
No guest request can select a route or destination.

After #VOBP3T4 egress and #VOBP3T6 containment-2 pass, opt in manually:

```sh
sudo systemctl daemon-reload
sudo systemctl start cliproxyapi.service
sudo systemctl restart veg-broker.service
```

Do not add a boot enablement symlink until owner approval and the containment gate.
A reboot leaves the adapter stopped. Loopback and API authentication protect this
endpoint now; the actual guest port scan and live Codex acceptance belong to
containment-2 and were not performed here. No firewall or SSH policy is changed
by this task. Terms risk is recorded in [the decision](../../docs/decisions/openai-terms.md).

## Review round 1 deployment checks

The unit and container both use umask 0077. Three failures within 60 seconds hit
the systemd start limit; inspect `journalctl -u cliproxyapi.service`, fix the cause,
then use `systemctl reset-failed cliproxyapi.service` before retrying. Kernel
tunables/clock restrictions are removed from the Podman launcher because its
runtime needs namespace setup; the container still drops capabilities and is
read-only with no privilege escalation.

The v8.0.48 [provider registration switch](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/cliproxy/service_models.go)
and [executor switch](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/cliproxy/service_executors.go)
were checked against [provider constants](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/constant/constant.go).
Non-Codex native providers are gemini, gemini-interactions, vertex, aistudio,
antigravity, claude, kimi (including kimi-ai/kimi.ai/kimi.com), xai, devin and meta.
Decisions 57/73 supersede those initial exclusions: the checked template now
keeps only Antigravity/Meta foreign-model exclusions. Decision 74 adds separate
OpenCode Console/Go compatibility groups from the public catalog and root-only
owner keys. Plugins remain absent; the store checker accepts the supported
subscription providers. Console translates every text model across API wires;
both compatibility groups use the documented OpenAI endpoint. The checked
`oauthExcludedModelsForConfig` looks up the provider key directly for non-API-key
auth; credential-level exclusions can override globals, which is why excluding
models is defence in depth rather than the credential boundary.

The release archive listing was fetched anonymously and confirms the executable
member is exactly `cli-proxy-api`; its SHA-256 matches the pin above.

Containment-2 (#VOBP3T6) must verify offline first start and bootc rollback with
the bundled archive, Quadlet generation and local image naming, SELinux mounts,
Podman/conmon/crun startup under the remaining unit restrictions, journal error
visibility and start-limit exhaustion, OAuth refresh preserving 0600, broker
inability to open the OAuth store or rewrite the adapter config, guest port
isolation, and live Codex compatibility. These are not claimed by fixture tests.

## Review round 2 source checks and containment-2 handoff

Checked public tag v8.0.48 anonymously, without credentials or live model calls:

- Client authentication uses `access.api-keys`: the
  [v8 config decoder](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/config/config_v8.go)
  maps it to the internal SDK APIKeys field, removing the top-level provider map
  before decoding. Top-level `api-keys: {}` means no upstream key groups.
  The [access provider](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/access/config_access/provider.go)
  validates those keys. The template is correct; no key-field migration is needed.
  The same v8 mapping places retry control under `routing.retry`; corrected
  the template's ignored `upstream.retry` block.
- [Auth selection handling](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/api/handlers/handlers_errors.go)
  defaults `auth_not_found` / `auth_unavailable` to HTTP 503 (preserving an
  explicit status). However the
  [public error builder](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/api/handlers/handlers.go)
  emits `internal_server_error` for plain 5xx selection errors. That generic
  code cannot prove non-generation: it remains charged, without matching messages.
  Terminal refresh/auth failures instead emit `upstream_authentication_required`;
  the broker releases that exact code on 5xx, using a bounded JSON read, and
  releases all 4xx as before. Other refresh/transport failures remain ambiguous.
- The [Codex Responses translator](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/translator/codex/openai/responses/codex_openai-responses_request.go)
  and [Codex executor](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/runtime/executor/codex_executor_request.go)
  strip `max_output_tokens` (also `max_completion_tokens`). Keep the broker's
  injection/reservation; the adapter accepts it but does not enforce it upstream.
  Subscription admission always reserves `max_input_tokens + config.max_output_tokens`,
  regardless of the guest's requested output. The host `max_output_tokens` must
  cover the model's real output limit, including hidden reasoning; alternatively
  input plus output bounds must cover the full model context window. Cover the
  largest limits across all configured models. This reserves the upstream worst
  case by construction, at the cost of fewer simultaneous requests within quota.
  Verify model limits before opt-in: the name allowlist accepts future models and
  aliases, so a fixed startup minimum table would not cover the allowed set.
  Actual usage still settles; the durable overrun pause is a tripwire for
  misconfigured model limits. It is not the budget enforcement mechanism.
- Guest peers connect directly to the broker bridge listener; the broker's
  `TcpStream::peer_addr().ip()` drives header limits before any outbound request.
  The only new hop is broker-to-adapter on loopback with host networking.
  It cannot collapse inbound guest addresses. This base still fences guests off;
  P3T4 owns bridge admission. No inbound relay is introduced here.

Additional required containment-2 evidence (not run here):

1. Start the broker with its synthetic/client key present, then perform owner
   login and verify `auth/` and `config.json` remain unreadable inside the
   running broker mount namespace. Inspect effective unit/drop-ins and mounts;
   also verify a fresh installation's tmpfiles and missing-key startup failure.
2. Loopback requests with no API key and a wrong API key must each get 401;
   the configured broker key must authenticate. Guests must not reach port 8317.
3. Record exact status and public error code for an empty store, all credentials
   unavailable, expired/revoked refresh and transient refresh failure. Generic
   5xx remains charged; verify the specific terminal-auth code releases quota.
4. Live Codex acceptance must confirm stripped limits, reported actual usage,
   overrun pause surviving restart and explicit owner-controlled recovery.
   Verify host output limits cover each enabled model's real output maximum
   (or input plus output covers its context window). With these bounds the
   worst-case reservation meets the spend cap despite stripped guest limits.
   Deployment remains disabled pending this configuration check and containment.
5. With P3T4 integrated, connect two distinct guests and verify distinct observed
   peer IPs and independent header limits during a one-guest slow-header flood;
   no relay/SNAT may merge their inbound identities.

6. From the running broker's mount **and PID** namespaces, with the adapter up,
   `ls /proc/*/root/var/lib/vegetableos/cliproxyapi/auth` must fail to expose any
   auth store; opening/reading the adapter's `/proc/<pid>/mem` must also fail.
   Enter both namespaces and use the broker's uid and empty capability set;
   do not test from an unrestricted host-root shell or only a mount namespace.
   Verify the broker and adapter PID namespaces differ and the adapter is absent
   from the broker's procfs (a host PID may collide with an unrelated local PID).
   Repeat after starting the broker before login and after adapter restart.
   Confirm the running Fedora kernel supports PID namespaces: systemd may ignore
   PrivatePIDs on a kernel without that support. These are live containment-2
   requirements, not claims established by the image fixture tests.

7. `systemctl stop veg-broker` and `systemctl restart veg-broker` complete within a
   few seconds: with `PrivatePIDs=yes` the broker is PID 1 of its namespace and has
   no SIGTERM handler, so the unit stops it with `KillSignal=SIGKILL`. After the stop,
   `systemctl show -p Result,ActiveState veg-broker` must report `Result=success` and
   `ActiveState=inactive` (`SuccessExitStatus=SIGKILL`), not a failed unit.

## Account routing

Models → Account routing configures CLIProxyAPI's native session affinity. It is
enabled by default with parent-account inheritance for subagents, 60-minute
binding retention and quota/access-failure rebinding. New conversations use the
native round-robin selector. Temporary failures can fail over for one request
without permanently moving the conversation.

The signed-in owner may disable affinity, toggle subagent inheritance, set binding
retention (1–1440 minutes), or rebind after any account-attributed failure. These
are stored root-only in `routing.json`; explicit overrides survive config rebuilds.
Saving while the adapter runs regenerates its existing config inode for its native
watcher, without restarting workspaces. Changing settings can reset bindings.
Session/parent headers and original request bodies reach CLIProxyAPI unchanged;
credentials remain host-only. Retention does not extend provider cache TTL.
