# Host-fetched workspace CLIs

The node fetches reviewed runtime artifacts into its private cache when a
workspace starts. `install.py` handles Claude and Grok, records availability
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
