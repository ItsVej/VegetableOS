# Host-fetched workspace CLIs

The node fetches reviewed runtime artifacts into its private cache when a
workspace starts. `install.py` handles Claude, Grok and Antigravity, records availability
separately, and skips repeat delivery only when the executable and launcher
match. Installation failure leaves other clients available. No vendor executable
is run on the host or baked into a redistributed image. The host image embeds
only the installer and launchers.

## Grok (#VOBP9T102)

The official `@xai-official/grok-linux-x64` **1.0.77**
[versioned package](https://registry.npmjs.org/@xai-official/grok-linux-x64/1.0.77)
declares Apache-2.0 and carries third-party notices. Installation remains runtime
only; this does not claim an independent redistribution audit of every bundled
binary. The vendor [source](https://github.com/xai-org/grok-build) and the exact
build's extracted configuration guide describe custom Responses backends.

- Archive: `https://registry.npmjs.org/@xai-official/grok-linux-x64/-/grok-linux-x64-1.0.77.tgz`
- Archive bytes: `57051508`; SHA-256: `09025f571741742aac83edaeebab934288b0ad816acae05003a85f849b888e51`.
- Executable bytes: `201655392`; SHA-256: `b702950aa5827d855e493278ab6215a4e0f5bceb5bba6c6243a9f55cdd143b0a`.
- The archive was independently downloaded, its npm SHA-512 integrity checked,
  and its Brotli payload decoded and hashed on `db-xps-02`. The pinned executable
  reports `grok 1.0.77 (50ca579fa996)`.

The node checks the archive before transfer. Inside the VM, the installer reads
only two bounded regular members and decodes the Brotli payload as ubuntu using
its existing Node runtime. Exact output size and SHA-256 are checked before the
executable is atomically made visible. The guest receives the vendor notices.
No upstream npm lifecycle script or vendor installer runs.

The launcher reads `/run/veg-task-token`, discovers only approved, currently
served `grok-*` models, and generates a private `.veg-grok` profile with broker
Responses URLs. Its `XAI_API_KEY` and `VEG_TASK_TOKEN` contain only the short-lived
workspace capability. Vendor auth/config environment is removed. There is no
vendor credential or OAuth store supplied to the VM. Updating, remote catalog
fetching, codebase indexing, telemetry, traces and feedback are disabled; the
node firewall and broker remain the security boundary. T3 Connect's existing
7844 exception remains the accepted limit on guest egress containment.

Default inference is the exact native `grok-4.7` model, described by the vendor's
[developer guide](https://docs.x.ai/developers/grok-4-7). The host route's fresh
passkey approval adds that exact ID; old policies remain unchanged. The broker
requires a matching live hub catalog entry and accepts Grok only on Responses.
Signing into xAI does not add a guest grant. There is no cross-vendor substitution
or automatic metered fallback. CI remains limited to the default Codex model.
Other upstream routes remain excluded.

T3 registration runs after runtime installation, for SSH and Connect alike,
and preserves owner opt-outs. The pinned T3 0.1.6 driver may report auth as
unknown because the server has no xAI credential. Its child still authenticates
with the broker capability: the real Grok build accepts T3's `cached_token`
authentication path without launching OAuth. This was exercised with the actual
native executable, not an emulated ACP server.

## Validation and operation

Run `node --test scripts/workspace-grok.test.mjs` for bounded installer/profile
checks. `python3 deploy/workspace-clis/probe-grok.py --binary /path/to/pinned/grok`
checks the pinned binary and runs real ACP initialize, capability authentication,
model discovery, session creation, session MCP discovery and tool use, a
streamed file-read/tool-result/follow-up and cancellation against a synthetic local Responses endpoint. No provider account
or real model request is involved; this is separate from a live T3 fleet turn.

After deploying, sign into xAI from Canopy's Models page and approve the updated
model route with the owner's passkey. Restart the workspace to install Grok and
register it. Verify T3 readiness and a native Grok streamed tool turn through the
broker, plus usage and expiry/cancellation. A missing account, missing approval,
failed artifact verification or unavailable model must stay visibly unavailable.
The local probe does not establish subscription entitlement or real usage.

## Antigravity (#VOBP9T103)

Google's ACP **1.4.1** runtime is fetched from its
[versioned archive](https://dl.google.com/agy-extensions/releases/linux/agy-acp-server-1.4.1-linux-x86_64.zip).
It is proprietary and runtime-only: no vendor binary or extracted source is
redistributed in the image or template.

- Archive: `336170339` bytes; SHA-256 `2e37012ceb2a5c7fc7309b6e6596234fb637ee3c62a5199f65d4cbe777871384`.
- `agy_acp_server.par`: `930826753` bytes; SHA-256 `57e7c4c505fdc8787993d4ff868274f44fd7aa4e4c82cf424fece3bf6c487643`.
- `localharness_external`: `131187512` bytes; SHA-256 `5ba6f2f24faffa6bceaf9344871ccc8624ebeccb27a7d0d45a9ffdda851d72c7`.

The installer requires exactly those two regular ZIP members, streams them to
fixed root-owned destinations, and verifies both before publication. It runs
the runtime's `--notices` command only as ubuntu inside the VM and retains its
notices under `/usr/share/doc/vegetableos/antigravity`. Vendor code never runs on
the node. Allow disk space for the roughly 1 GiB runtime and its temporary PAR
unpacking. The launcher and companion harness share a version directory because
T3 checks that the companion exists beside the selected real executable path.

The pinned runtime supports a custom gateway. Its extracted gateway/auth sources
and a real local probe establish that plain HTTP to the isolated broker is
accepted. Google's [gateway documentation](https://docs.cloud.google.com/gemini/enterprise/docs/ai-developer-tools/connect-enterprise-gateway)
describes the upstream feature; VegetableOS uses its own broker and the hub's
subscription adapter, not a Cloud billing or API-key route.

T3 0.1.6 eagerly requests `oauth-personal` and cannot select `gateway`. The
launcher changes only ACP `authenticate` parameters to `methodId: gateway` and
passes the native response unchanged. All other ACP lines, including T3's MCP
definitions, pass through as opaque bytes within the guest; they are not logged,
written by the adapter, or sent to the host control plane. The broker capability
is supplied through the child's gateway environment. No Google token, browser
sign-in, API key, or successful-authentication response is fabricated.

A private gateway profile beneath T3's `GEMINI_HOME` retains native conversation
history for session resume. It does not replace T3's own auth profile. Direct
launch uses `~/.veg-antigravity`. Only skill and instruction links are inherited;
OAuth settings and global MCP credentials are not copied. T3 supplies its own
disposable `TMPDIR` for native unpacking. Native stdout is passed directly to T3.
An explicit owner binary override or disabled provider entry is preserved.

The only default grant is exact `gemini-3.8-flash-high`, added through a fresh
node-verified model-route passkey. The native runtime sends the base
`gemini-3.8-flash` plus `thinkingLevel: high`; the broker binds that combination
to the exact approved high model and forwards its canonical high-model path.
Both approval and a matching live hub catalog entry are required. CI remains
Codex-only. The adapter permits Antigravity Gemini models, excludes its Claude,
GPT and Grok routes, and keeps direct Google API/Vertex providers excluded.

Only Genai text and client function tools are accepted on bounded
`generateContent` and `streamGenerateContent` paths. Media, hosted Google tools,
server caches, arbitrary query parameters and unknown request fields are
refused. Client tool arguments/results and JSON schemas remain opaque data.
Client-local `sessionId` is removed before forwarding. Usage counts input,
output and thinking without double-counting cached input. A stream needs a
Gemini finish reason and complete EOF; later usage frames are retained. Missing
or inconsistent usage remains unknown. Revocation and disconnect use the
existing broker watchdog and settlement path.

Run `node --test scripts/workspace-antigravity.test.mjs` for fixture extraction,
digest refusal and auth/profile checks. The opt-in native probe is:

```sh
TMPDIR="$HOME/.cache/agy-probe" python3 deploy/workspace-clis/probe-antigravity.py \
  --binary /path/to/agy_acp_server.par --harness /path/to/localharness_external
```

Create that private temporary directory first. The probe verifies the exact
native pins and exercises initialize, T3 eager-auth compatibility, the native
high model, file and MCP tool/result turns, streaming, cancellation and T3 `session/resume` with a follow-up turn against
synthetic local Genai responses. It uses no provider account. Live Antigravity
subscription entitlement, Google sign-in on the hub, owner passkey approval and
a real T3 fleet turn remain separate deployment acceptance checks.

To replay actual native request bodies through the broker's local HTTP test,
add `--requests /private/path/native-requests.json` to the probe. That optional
file is created with mode 0600 and contains only this synthetic session's wire
requests. Keep it local: native instructions and tool schemas are not repository
fixtures or redistributed artifacts. Then run:

```sh
VEG_AGY_NATIVE_REQUESTS=/private/path/native-requests.json \
  cargo test -p veg-broker --test broker gemini_replays_real_native -- --ignored
```

This reuses the ordinary broker roundtrip assertions: exact high-model route,
validated native payloads, host key injection, guest-capability exclusion,
redaction and usage settlement. The native probe also passed in an isolated
Linux network namespace with only loopback enabled, including file/MCP tools,
cancellation and resumed prompting. That does not replace actual fleet firewall
or subscription acceptance.
