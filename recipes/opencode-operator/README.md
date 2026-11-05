# OpenCode operator VM — 1.19.5

This recipe installs upstream OpenCode in one persistent Ubuntu 26.04 template
VM, `op-operator`. Port 4096 and credential types classify it
`requires_change_set`. It cannot use `free_payload`. Canopy can prepare this install; only the node-verified passkey approves it. P6T2 owns the node-verified passkey executor; P6T3 owns chat ingress.
There is no fleet MCP install or approval bypass.

## Contract for the approved-change-set executor

Bind the exact manifest SHA-256, VM identity, template digest, resource allocation,
NIC/MAC/address, proxy configuration digests, host credential references and unit
files to the node's canonical diff. Verify the owner's passkey on the node before
any VM, listener, route or credential binding is created. Never serialize secret
values into the diff, ledger, instance metadata or logs.

1. Host-fetch all `manifest.json` artifacts, checking the repository-trusted
   `manifest.sha256` then every artifact with `veg_node::recipe::verify`. Keep
   downloaded archives in the node's private fetch cache. Copy the verified
   guest payload and run `install.py /` offline. It neither boots nor enables a
   unit. Never install host-proxy files in the guest. Never execute a fetched
   installer before verification.
2. On the node run `veg-node operator-fence` **before** any guest vCPU starts.
   It loads bridge netfilter, atomically installs independent bridge/inet/arp
   `veg_operator` tables and creates/validates `vegbr-op` with `10.232.0.1/30`,
   no IPv6, DHCP, DNS, NAT or forwarding. The existing workspace tables remain
   independent. It records successful validation under `/run` with the current boot ID.
   Start the configured VM only through `veg-node operator-start`, which checks
   the boot record, live rules, bridge and expanded install contract before Incus
   start. `veg-node operator-check` is the read-only proxy pre-start guard.
   Reapply/validate before each boot; on failure leave the guest
   stopped. The reserved operator subnet must not overlap any host/LAN route.
3. Create a persistent 4-vCPU/8-GiB VM from the pinned template, with
   `boot.autostart=false`, `security.guestapi=false`, `security.nesting=false` and **only one NIC**, `eth0`, on `vegbr-op`.
   Reserve `10.232.0.2`, pin `host_name=op-operator`, and pin `hwaddr=00:16:3e:23:20:02`.
   Set `security.mac_filtering=true`, `security.ipv4_filtering=true` and
   `security.ipv6_filtering=true`, `ipv4.address=10.232.0.2`,
   `ipv6.address=none`. Refuse extra NICs, routed devices, host sockets,
   host mounts, nesting, proxy devices or any `raw.*` config key (including
   `raw.qemu`, `raw.qemu.conf`, `raw.apparmor`, `raw.lxc` and `raw.idmap`). Apply the workspace vsock-listener
   check (decision 44); the only exception is Incus's own per-VM agent channel.
   Configure guest static address `10.232.0.2/30` without DNS or default route.
4. Install `host-proxy.py` as `/usr/local/libexec/veg-operator-host-proxy` on
   the **host**, and `host-proxy.service` as
   `veg-operator-proxy@.service`. Use instances `fleet` and `model`.
   Root-owned mode-0600 `/etc/vegetableos/operator-fleet.json` contains
   `kind=fleet`, `upstream=https://<owner-access-host>/mcp`, `bearer`,
   `access_client_id` and `access_client_secret`. These are the dedicated
   per-client fleet MCP identity and Access service token from P5T1, never an
   owner approval credential. Only the host loads them using `LoadCredential`.
   `/etc/vegetableos/assistant/model.json` contains only `kind=model` and
   `upstream=http://10.231.0.1:8444`. Start proxies only after fence validation.
   They bind exactly `10.232.0.1:4750` and `10.232.0.1:8444`; refuse other peers,
   paths and redirects. Model forwarding accepts only `POST /v1/responses` and
   retains the task capability, never injects a provider key. Fleet forwarding
   overwrites Authorization/Access headers and drops cookies and forwarding
   headers. A proxy failure closes the request, with no alternate upstream.
5. Issue a broker task capability bound to this persistent VM/task and its
   owner-approved quota. Deliver via Incus exec stdin/file push into
   `/run/veg-task-token` with ubuntu ownership and mode 0600, as in P5T8;
   never `environment.*`, cloud-init, argv or Incus config. The broker must
   bind this operator identity/source in trusted host state. Revoke/rotate on
   stop, panic, restore or expiry, and re-deliver before restarting the server.
   The launcher supplies this capability to the bundled OpenAI Responses
   provider. No external SDK installation is needed. All helper models use
   the same broker/model; subscription unavailable means models paused.
6. Enable/start `veg-operator.service`. It binds **guest loopback only** on
   4096; the firewall has no guest UI exception. OpenCode's own
   `OPENCODE_SERVER_PASSWORD` must stay unset: setting it would put the UI
   password in the guest. P6T3 must enforce basic auth/session authorization
   at its host ingress, storing its password only on the host, and relay the
   session stream over an Incus exec/vsock loopback connection. Do not publish
   a raw guest TCP route or send the host password downstream. No tunnel client
   runs in the VM and there is no Rakazo-style Access bypass.
7. Probe the actual pre-registered fleet MCP, broker Responses call and loopback
   `/global/health`/`/doc`; compare API version and pinned binary version with
   [the recorded evidence](../../docs/decisions/opencode-api.md). Run
   the disposable harness `cargo xtask itest operator` on the isolated ProBook bench. A dry run is not
   installation acceptance. Keep chat ingress disabled until these pass.

On failure stop both proxies and the server, revoke the task capability, and
leave the VM stopped and UI unpublished. Retain fences until the VM's NIC is
removed. Retry only through the same verified approved-operation recovery path.
Restore affects local disk only, never messages, spend or external actions.

## Isolation and licences

The fence mirrors the workspace design, including tap-prefix drops for reserved
MAC bypasses, conntrack reply checks, IPv4 identity guards and per-source connection
limits. No SSH exception, forwarded peers, LAN, workspace VM, hub node API,
tunnel, general egress proxy or DNS is available. Fleet MCP tools can request
work but cannot approve or widen the envelope. OpenCode permissions are defence
in depth; neither the model nor its config is the security boundary.

OpenCode is MIT; its Bun runtime includes JavaScriptCore/WebCore (LGPL-2.0-or-later) and tinycc (LGPL-2.1-only).
The manifest declares these under decision 52. Preserve OpenCode's MIT notice;
Bun/JavaScriptCore upstream notices and corresponding-source obligations apply
if the owner redistributes. VegetableOS never vendors/mirrors/redistributes the
binary, archive, dependency cache or upstream source in images or releases.
Repository dependency licence gates remain unchanged. See upstream
[OpenCode licence](https://github.com/anomalyco/opencode/blob/v1.19.5/LICENSE)
and [Bun third-party notices](https://github.com/oven-sh/bun/blob/main/LICENSE.md).

`cargo xtask itest operator --dry-run` checks local pins/configuration/proxy
header handling and offline installation without Incus. For the live suite,
build the current ISO and pinned workspace template first, and host-fetch the
manifest's upstream archive into `target/template/operator-recipe/`, preserving
its filename. The transport builder verifies every SHA-256 before staging.
`cargo xtask itest operator` uses the existing disposable, NIC-less QEMU dev VM
harness. It runs workspace egress controls, creates the operator according to
the contract above, applies and validates the real kernel fence, installs the
verified recipe offline and starts the shipped `host-proxy.service` as
`veg-operator-proxy@{fleet,model}.service`, with synthetic TLS fleet-MCP and
broker stubs and root-owned fake credentials via `LoadCredential`. It checks
stale-boot refusal through `ExecStartPre` and non-root `DynamicUser` execution;
a fixture-only drop-in trusts the disposable TLS certificate. This test-harness deployment
is not a product approval path. It asserts stale-boot/missing-fence startup
refusal, expanded devices exactly root + eth0 with the pinned MAC, nesting and
all `raw.*` keys off, positive fleet and
broker responses, authentication refusal and live negative host/LAN/node API/
tunnel/workspace/peer/public/IPv6/spoof probes. The spoof probe installs and
removes a temporary host return route, requires the bridge-prerouting drop
counter to increase and verifies a correct-source connection still succeeds. Logs remain in
`target/itest/operator/pool-devvm/`; the harness removes disposable disks after
shutdown. Packet capture and reserved-MAC escape coverage still belong to the
ProBook containment gate. No live pass is claimed by a dry run.

## Canopy setup

Use **Set up the Assistant** after turning on ChatGPT. The node stages the pinned
recipe in its private cache, binds host channel artifacts, credential references,
model config digest, services and reload action to the canonical change set, and
performs the setup after one passkey approval. No manual chat password or channel
installation is needed. The operator now uses `openai/gpt-6.1-sol` for both main
and helper models, through the existing broker task capability and Codex route.
Capability renewal runs every five minutes and after boot, revalidating the approved config
and operator isolation. Tokens rotate only within two hours of their 24-hour
expiry (or after revocation or loss of the guest runtime token), with the previous token
revoked after delivery. Busy locks, broker/Incus startup and panic containment
retry without revoking the working capability. Proven model or operator-contract
drift fails closed. Model changes require preparing setup again.

Setup also needs the dedicated fleet MCP and Cloudflare Access identity in
root-0600 `/etc/vegetableos/operator-fleet.json`. Owner-side Cloudflare setup
provides it (see below); the node cannot mint Cloudflare tokens. Setup refuses
before approval when it is missing. The
isolated ProBook live API/isolation acceptance remains a release gate; runtime
checks validate the exact fence and API contract, without claiming a live bench run.

Setup acceptance also probes the actual fleet MCP initialization and a bounded
16-output-token Codex request through the guest capability and host proxies. A
refusal keeps chat ingress disabled. Model usage is recorded per workspace, without spending budgets (decision 64);
this does not certify future subscription availability.

### Assistant access identity

New installs receive the identity automatically from owner-side Cloudflare setup,
including inline `veg iso personalize`. The service token is dedicated to the
operator, valid for one year, and accepted only by the Access application for
`https://<ui-hostname>/mcp`; the UI and SSH applications remain owner-only. Setup
requests the additional account permission **Access: Service Tokens — Edit**.
The [service token API](https://developers.cloudflare.com/api/resources/zero_trust/subresources/access/subresources/service_tokens/methods/create/)
requires Service Tokens Write; no API Tokens Edit permission is needed.

For an existing hub, on the owner's computer run:

```sh
veg cloudflare setup --operator-access
```

Enter the existing fleet ID, domain, hostnames and owner email when prompted
(the fleet ID can be read from the existing `hub.toml`). The existing
`veg-hub-<fleet-id>` SSH alias must work as the owner with passwordless sudo.
Setup uses the same hidden, short-lived Cloudflare API-token input and sends
only the resulting identity through SSH stdin to
`sudo -n veg-node operator-access import`. Revoke the setup API token afterward.
No tunnel or DNS rotation occurs in this mode; no hub block is written.

Rerunning rotates the service-token secret in place and replaces the local
operator bearer, revoking its predecessor. The bearer has the fleet MCP's
closed read/task/checkpoint/change-proposal operations, excluding fleet panic;
it cannot approve, restore, thaw, edit policy or workspace setup. Both credentials
stay on the hub. The importer binds the identity to the installed owner
hostname, team and email, writes `/etc/vegetableos/operator-fleet.json` as root
with mode 0600. It also renders the exact UI hostname's `/mcp` and `/mcp/...`
ingress before the owner UI rule, with only the MCP AUD. It requires the current
tunnel config and acknowledgement to match a known renderer output (including
the legacy config without MCP); edits cause refusal without tunnel-file changes.
It replaces both tunnel files atomically as root, mode 0600, runs `restorecon`,
and try-restarts cloudflared, hub and fleet proxy. Re-importing the same AUD is
idempotent; a new AUD replaces the MCP rule. Later node init preserves it from
public `/etc/vegetableos/fleet-mcp.json` Access inputs. New installs stage those
inputs before init; the owner-verified digest includes the MCP rule.
Failed cloud or SSH delivery is recovered by rerunning the same command; the
previous service-token secret is no longer usable after rotation.

Ordinary setup reruns preserve an existing Assistant identity; use
`veg cloudflare setup --operator-access` to rotate and deliver it to an installed hub.
Rotation also refreshes expiry, and setup requires at least 30 days of validity
from the token read-back. The importer replaces the fleet MCP service identity
and audience, including values previously set by `veg-hub mcp configure`;
only one fleet MCP service identity is supported.
