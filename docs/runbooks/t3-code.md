# T3 Code workspace remote access (#VOBP4T9)

Status: transport implemented for the **combined beta hub/node**. Local checks are
recorded in the task handoff; the Incus suite and a real desktop/Access session
still require the ProBook bench and owner workstation. This is not live evidence.

## Reproducible source findings

Inspected on 2026-11-01: public upstream `pingdotgg/t3code`, commit
`575579d68ac4bae09f8426a345d4a3eac1e90c67`. All links below pin that commit;
no credentials or private sources were used.

- [SSH command implementation](https://github.com/pingdotgg/t3code/blob/575579d68ac4bae09f8426a345d4a3eac1e90c67/packages/ssh/src/command.ts):
  `resolveSshCommand` selects system OpenSSH. `resolveSshTarget` invokes `ssh -G`.
  `buildSshHostSpec` keeps the supplied alias, and `baseSshArgs` sets batch mode,
  connection timeout and optional port. `runSshCommand` does not pass `-F /dev/null`
  or override `ProxyCommand` or `ProxyJump`. Thus the source preserves OpenSSH's
  normal alias configuration, including a workspace `ProxyJump` whose hub alias
  uses `cloudflared access ssh`. This is source evidence, not a live Access test.
- [Tunnel implementation](https://github.com/pingdotgg/t3code/blob/575579d68ac4bae09f8426a345d4a3eac1e90c67/packages/ssh/src/tunnel.ts):
  the desktop starts/reuses a remote server bound to `127.0.0.1`. Its system SSH
  tunnel uses `-N -L <localPort>:127.0.0.1:<remotePort>`. The default remote port is
  3773 with a scan window of 200. Guest `AllowTcpForwarding no` would break this
  launch. The guest policy allows local forwarding only to the
  loopback port window 3773–3972, never remote, stream-local, agent or X11 forwarding.
- [Desktop connection platform](https://github.com/pingdotgg/t3code/blob/575579d68ac4bae09f8426a345d4a3eac1e90c67/apps/web/src/connection/platform.ts):
  `ensureDesktopSshEnvironment` calls `ensureSshEnvironment` with
  `issuePairingToken: true`. `provisionDesktopSshEnvironment` rejects a missing
  pairing credential and calls `bootstrapSshBearerSession` with that credential.
  The reconnect path can request `false` when it already has a bearer token;
  that does not provide a token-free initial connection.
- The tunnel implementation's `REMOTE_PAIRING_SCRIPT` executes
  `auth pairing create --base-dir "$HOME/.t3" --json` **on the remote target**.
  [The auth CLI](https://github.com/pingdotgg/t3code/blob/575579d68ac4bae09f8426a345d4a3eac1e90c67/apps/server/src/cli/auth.ts)
  implements that command by calling `createPairingLink`. The lack of a manual
  pairing screen does not mean this transport avoids pairing tokens.
- [The server package](https://github.com/pingdotgg/t3code/blob/575579d68ac4bae09f8426a345d4a3eac1e90c67/apps/server/package.json)
  identifies itself as `t3` version `0.1.6`, requiring Node
  `^22.16 || ^23.11 || >=24.10`. The workspace's existing Node 24.19.0 satisfies
  that range. This is the **inspected upstream candidate**, not a VegetableOS runtime pin.
  The owner’s desktop selects and manages its own runtime version.
- [Upstream remote-access documentation](https://github.com/pingdotgg/t3code/blob/575579d68ac4bae09f8426a345d4a3eac1e90c67/docs/user/remote-access.md)
  describes desktop-managed SSH, runtime downloads into `~/.t3/runtime`, required
  `curl`/`wget`, `tar`, and SHA-256 utilities, and persistent remote sessions.

## Founder and parent resolution: owner-installed software

[Decision 51](../../research/council/beta-conclusion.md) permits only the credential
created by `t3 auth pairing create` for the server on the same guest's loopback
interface, reached through the owner's SSH tunnel via the hub. Decision 58 separately permits
T3 Connect OAuth only after per-workspace approval; all other guest credentials remain forbidden.
The parent decision for this implementation is explicit: VegetableOS does **not**
ship, bake into the template, pin or redistribute the T3 runtime. The owner's own
T3 Code desktop installs it into `~/.t3/runtime` in their workspace, through the
egress proxy, only after the owner approves the needed release hosts with a
passkey using #VOBP4T2. It is third-party software the owner chooses to install,
like any package an agent installs. The repository's Apache-compatible rule
covers VegetableOS code and dependencies and is not engaged by that choice.
The observed bundled Cursor SDK terms below are the owner's concern; the
repository's licence gates do not assess that downloaded runtime.

The release archive inspected on this host on 2026-11-01:

- URL: `https://github.com/pingdotgg/t3code/releases/download/v0.1.6/t3-0.1.6-linux-x64.tar.gz`
- SHA-256: `7cf31da90dee41f524dd5b679ebb6d404637ca5d9dc6fd8bc019511d57bb77e6`
- Matches the entry in the release's `SHA256SUMS` (same release URL prefix).
- Both `node_modules/@cursor/sdk/LICENSE.md` and
  `node_modules/@cursor/sdk-linux-x64/LICENSE.md` inside that archive reserve all
  rights and make use subject to Cursor's Terms of Service. Their package
  manifests declare `SEE LICENSE IN LICENSE.md`, rather than an allowed SPDX licence.
- The pinned source's server manifest explicitly depends on `@cursor/sdk` 1.0.38
  and `@anthropic-ai/claude-agent-sdk`. T3's top-level MIT licence is not evidence
  that these third-party components have an Apache-compatible licence.

Reproduce without executing any downloaded runtime:

```sh
curl --fail --location --output /tmp/t3-0.1.6-linux-x64.tar.gz \
  https://github.com/pingdotgg/t3code/releases/download/v0.1.6/t3-0.1.6-linux-x64.tar.gz
sha256sum /tmp/t3-0.1.6-linux-x64.tar.gz
tar -xOf /tmp/t3-0.1.6-linux-x64.tar.gz \
  t3-0.1.6-linux-x64/node_modules/@cursor/sdk/LICENSE.md
tar -xOf /tmp/t3-0.1.6-linux-x64.tar.gz \
  t3-0.1.6-linux-x64/node_modules/@cursor/sdk-linux-x64/LICENSE.md
```

No T3 archive or SDK is a VegetableOS dependency. No runtime is installed by
workspace provisioning, on install media, or on either host.
The bundled Claude and Cursor SDK providers stay unconfigured; their service hosts
are never approved for egress. No Claude model or agent runs in the fleet.

## Owner setup

1. Run `veg cloudflare setup` on the owner workstation. This remains the single
   writer of `veg-hub-<fleet-id>` and its Access ProxyCommand. Verify Access and
   the hub host key as described in the Cloudflare runbook.
2. On the combined hub/node, create and start the workspace. `veg-node init --hub`
   provisions `veg-jump` with only canonical owner public keys. Each workspace
   start replaces its SSH policy and owner public keys through Incus vsock,
   generates a per-instance host identity, then enables SSH. The generic template
   remains key-free with SSH masked. Owner key rotation takes effect for a guest
   on its next workspace start, including a repeat start while running; rerun
   init with the complete owner key set first. Repeat start refreshes network
   registration/configuration and T3 provisioning. It checks the delivered broker
   binding: live tokens stay unchanged; dead tokens after expiry or panic/thaw
   are replaced through normal issuance and delivery under the same task ID
   (paused tasks still refuse issuance). Output says "token unchanged" or
   "token replaced" accordingly. Missing host delivery records use fresh issuance.
   A repeat-start provisioning failure goes through `finish_start`, revoking the
   binding and stopping the VM to fail closed; cleanup/stop failures are reported.
   Restored-token recovery maps retain their failure/retry semantics.
3. Run `veg workspace ssh-config <workspace>` on the workstation. It reads the
   single hub alias from `~/.ssh/config`, queries that hub's public node workspace
   identity, validates every interpolated value and prints a stanza. Install the
   stanza **before** broad `Host *` defaults (OpenSSH uses first values). The
   command refuses ambiguous fleets; it never guesses the allocated address.

   ```sshconfig
   Host veg-workspace-example
       HostName 10.231.2.3
       User ubuntu
       Port 22
       ProxyJump veg-jump@veg-hub-00000000-0000-0000-0000-000000000001
       ForwardAgent no
   ```

   The displayed address is illustrative; use the actual command output.
   Verify and pin the guest's host-key fingerprint over the trusted node/vsock
   path before accepting it on the workstation. Never copy an owner private key
   or forward an agent. The root hub alias is only for operator administration
   and the read-only identity query, never a T3 environment target.
4. Request workspace-specific, expiring egress grants via #VOBP4T2 before the
   desktop bootstrap. The pinned upstream
   [release URL helper](https://github.com/pingdotgg/t3code/blob/575579d68ac4bae09f8426a345d4a3eac1e90c67/packages/shared/src/cliRelease.ts)
   uses `https://github.com/pingdotgg/t3code/releases/download/v<version>/`.
   The pinned tunnel script fetches `SHA256SUMS` and
   `t3-<version>-linux-x64.tar.gz`, follows redirects with curl `-L` or wget,
   verifies SHA-256 and extracts into `~/.t3/runtime`. The release redirect host
   observed for 0.1.6 on 2026-11-01 is `release-assets.githubusercontent.com`.
   Request **github.com** and **release-assets.githubusercontent.com** on HTTPS
   port 443. The pinned code does not need `api.github.com` for guest bootstrap;
   desktop release discovery is separate. No wildcard domain grant is needed.
   Redirect hosts can change: a new destination must fail closed until separately
   approved by passkey; never bypass the proxy or add automatic grants.
   Both lowercase and uppercase proxy variables are provided by the template's
   login environments; loopback and the broker at `10.231.0.1` are excluded. Node 24.19.0, curl, tar and
   sha256sum already ship as generic prerequisites. No additional dependency.
5. Add the workspace alias in the owner's T3 desktop using **SSH**, without
   T3 Connect or provider login. The desktop installs its runtime and creates
   only decision-51 guest-local pairing state for the guest's loopback server.
   Codex must use the existing broker route, never guest provider credentials.

## Enforcement

Guest SSH permits only `ubuntu`, public-key authentication with the node-supplied
owner public keys, no root/password/interactive authentication, no user RC or
environment hooks, no agent, X11, tunnel, stream-local or remote forwarding.
Local forwarding has exactly 200 `PermitOpen` entries, `127.0.0.1:3773` through
`127.0.0.1:3972`. Neither another address nor another port is permitted.
Guest root is untrusted; host enforcement does not depend on this SSH policy.

The hub's separate `veg-jump` principal has shell `/usr/sbin/nologin`,
`MaxSessions 0`, no PTY, no ForceCommand, local forwarding only and exact `PermitOpen <allocated-address>:22`
entries, or `none` when empty. Only owner public keys authenticate it. Workspace
create/delete refresh the jump list and fence under the lifecycle lock. Reservations
remain as tombstones so collision probing stays stable; only existing instances
enter the jump list and nft SSH set. Routine refresh stages and validates syntax
and effective root/jump policies before atomically installing and reloading SSH.
It never stops SSH. A staging or validation error leaves the last good configuration
running; reload failure restores the previous configuration and reloads it, reporting
any rollback error. Bootstrap still fails closed with SSH stopped on invalid policy. The root operator retains
`DisableForwarding yes` and its original key-only policy. A reviewed Match include
is appended at the **end** of the main sshd configuration, outside Fedora's early
drop-ins; arbitrary Match blocks/includes are still rejected. Both effective root
and jump policies, and the systemd sshd invocation, are validated before activation.

The nft exception matches `vegbr-ws`, source `10.231.0.1`, exactly the allocated
addresses and TCP destination port 22. Replies match the reverse endpoints,
source port 22 and established conntrack state. Equivalent guards appear in all
traversed bridge and inet hooks; no forwarding-chain exception exists. Bridge
hooks run at -150, after bridge conntrack at -200 (`nf_conntrack_bridge` is loaded).
The exact validator rejects missing or extra guards. All broker/proxy exceptions,
spoofing filters, port isolation and final drops remain. Guests still initiate
only broker/proxy traffic, never guest peers, host ports, LAN or the node API.
The pinned egress fixture retains its captured-listing normalization cases with
the new bridge priority; those priorities were hand-edited. The SSH rule shape,
singleton/set normalization and bridge conntrack behavior with both `br_netfilter`
and `nf_conntrack_bridge` loaded still require a kernel capture on the bench.

This beta supports **hub-is-also-node only**. Phase 8 must supply an authenticated
hub-to-node transport and unambiguous routing: per-node workspace subnets currently
overlap. No LAN forwarding, remote-node reachability or subnet-wide SSH grant is
implemented or implied here.

## Validation and remaining live evidence

`cargo xtask itest t3-access` is written for the disposable ProBook dev VM; **do
not run it on this implementation host**. It runs the entire existing egress suite
unchanged, then checks owner/wrong-key login, root refusal, the jump's SSH banner
path and denied destinations, effective root/jump/guest policies, loopback port
window boundaries, remote-forward refusal, alternate source/port denial, guest
peer denial, guest credential scans, and removal of jump/nft destinations on delete.
Only synthetic dev-VM keys are generated on the test host; no private key enters
a guest. The generic template smoke test checks runtime prerequisites and absence.

The guest scan reports no candidate bytes. It permits guest SSH host identities,
owner public keys and guest-local T3 state, but continues to scan `.t3` for provider
keys and account-token JSON. It is a heuristic, not proof against arbitrary secret
encodings; inspect new upstream state formats when changing the desktop version.
After a real desktop session, run the scan again in the guest using the node's
vsock channel, inspect T3's state for account/cloud/provider credentials, verify
its listener is loopback-only, and verify no runtime/agent runs on either host.
Record Access, host-key verification, SSH launch, reconnect and broker model use
on a real owner workstation. The plan remains unticked pending this bench/desktop
evidence and independent review.

## T3 Connect opt-in (decision 58)

In Canopy, open the machine's workspace list and select **Enable T3 Connect**.
Review the canonical operation in Approvals and approve with your passkey. The node checks
its pinned key, digest, single use and expiry; a hub session cannot enable it. Approval stops
the workspace to close existing connections. Start it again using its approved task template.
Then SSH or T3 Code into it as `ubuntu`:

```sh
curl -fsSL https://t3.codes/install.sh | sh
t3 connect login --headless
t3 up --connect
```

Approve the device code in your browser. T3 starts its background service. VegetableOS writes
only `~/.t3/service.env`, idempotently through Incus on every start, with `NODE_USE_ENV_PROXY=1`,
`HTTPS_PROXY` and `HTTP_PROXY` set to `http://10.231.0.1:4750`,
`NO_PROXY=localhost,127.0.0.1,::1`, `T3CODE_TELEMETRY_ENABLED=false` and
`TUNNEL_TRANSPORT_PROTOCOL=http2`. No credentials are supplied by VegetableOS.

**Use a dedicated T3 account for the fleet.** The founder accepts T3's OAuth and refresh token
(scopes `openid profile email offline_access`) at
`~/.t3/userdata/secrets/cloud-cli-oauth-token.bin` in each opted-in guest. According to the
[T3 source](https://github.com/pingdotgg/t3code), compromise permits listing account environments
and devices, unlinking or untunnelling other environments, and linking attacker environments
visible in the owner's apps. The reading of the upstream T3 source on 2026-11-03 is that it cannot drive other environments; this was not independently verified. All model, GitHub, SSH,
other cloud and production credentials remain forbidden.

Any process in this workspace can run cloudflared with an attacker tunnel token over TCP 7844, opening a bidirectional internet channel and effectively ending egress-allowlist protection for this workspace. The T3 hosts are not bound to the owner’s account. The one-hour install window opens write-capable services (`github.com`, `api.github.com`, `registry.npmjs.org`) usable with guest-supplied credentials. VegetableOS still supplies no such credentials.

The workspace-specific grant is root-owned at
`/etc/vegetableos/egress/workspaces/t3-connect/NAME.json`, separate from ordinary expiring
workspace grants so revocation preserves unrelated policy. The proxy adds exactly
`clerk.t3.codes` and `relay.t3.codes` on CONNECT 443 while enabled. For one hour after approval
it also adds `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com`,
`api.github.com`, `registry.npmjs.org` and `t3.codes`. To renew installation access in Canopy, disable then enable T3 Connect and approve each
operation. This takes two passkey approvals, and each stops the workspace.
T3 fetch needs Node's env-proxy switch, including in the background service. The relay uses
ordinary HTTPS; no websocket exception is needed. The specified cloudflared candidate is
[2026.10.4 linux-amd64](https://github.com/cloudflare/cloudflared/releases/download/2026.10.4/cloudflared-linux-amd64).
VegetableOS does not download or redistribute it.

cloudflared bypasses HTTP proxies. Only the approved workspace IPv4 source to
`198.41.192.0/24` and `198.41.200.0/24`, TCP destination port 7844, is DNAT'd in inet
prerouting to `10.231.0.1:7844`. The bounded host TCP relay checks the source's current
grant and Linux `SO_ORIGINAL_DST`, then opens a host socket to that exact edge address.
TLS stays end to end. Established replies use conntrack's reverse DNAT; there is no
masquerading or bridge/inet forwarding exception. Direct connections to the relay's host
address fail its original-destination check and the nft original-destination match.
No UDP 7844 or IPv6 is opened. The relay rechecks revocation during each connection.

Incus `ipv4.routing=false`, per-interface `forwarding=0`, bridge addresses and all
non-T3 fence rules remain unchanged. Kernel IP forwarding requires the ingress forwarding
flag even after nft accept; local DNAT terminates in INPUT and avoids that requirement.
Bridge prerouting admits the original edge tuple before br_netfilter's inet prerouting;
bridge input admits the original edge tuple as well as the translated, source-bound tuple
with an approved conntrack original destination. Inet input/output admit only the translated tuple. The host relay's outbound socket does not traverse guest forwarding.
Boot reconstructs approved rules from root-owned reservations before Incus starts.
Existing workspaces require no bridge migration, including those without any T3 grant.

Semantics references (not fetched during this offline implementation):
[Linux IP sysctls](https://docs.kernel.org/networking/ip-sysctl.html),
[nftables NAT](https://wiki.nftables.org/wiki-nftables/index.php/Performing_Network_Address_Translation_(NAT)),
[Incus bridge settings](https://linuxcontainers.org/incus/docs/main/reference/network_bridge/).

Guests otherwise have no DNS. A bounded host UDP listener at `10.231.0.1:5354` accepts only
approved source addresses, and only SRV `_v2-origintunneld._tcp.argotunnel.com` and A
`region1.v2.argotunnel.com` / `region2.v2.argotunnel.com`. It forwards those requests to the
node's `127.0.0.53` resolver. Guest systemd-resolved routes `~argotunnel.com` to this listener;
there is no general DNS grant, TCP fallback, arbitrary subdomain or AAAA resolution. The guest
gets routes only for the two edge IPv4 prefixes through `10.231.0.1`. This avoids relying on
an unverified cloudflared `--edge` override. DNS failure remains fail closed.

Network references: [Cloudflare tunnel firewall requirements](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/configure-tunnels/tunnel-with-firewall/),
[cloudflared run parameters](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/configure-tunnels/tunnel-run-parameters/),
and [systemd-resolved DNS routing and port syntax](https://www.freedesktop.org/software/systemd/man/latest/resolved.conf.html).
The requirements and prefixes above were supplied from source inspection with this task. This
implementation was performed offline: current published lists, upstream code and live DNS /
cloudflared behavior were **not independently fetched or verified**. Confirm them on the bench
before release. T3's raw TCP self-check can reach these edges; its HTTPS tunnel-hostname check
may warn because the relay deployment's hostname is unknown and is not wildcard-allowed.
Request a separate exact-host passkey grant if that check is needed; `--publish-only` cannot
serve mobile clients.

To disable, select **Disable T3 Connect** and approve with your passkey. Its dedicated proxy
grant and firewall/DNS exceptions are removed first, then a bounded stop with forced fallback is attempted, and the next start removes
service.env, routes and resolver configuration. Existing ordinary grants remain unchanged.
Revocation does not delete the owner-managed T3 token or undo account changes; unlink/revoke
the login in the T3 account separately. A failed stop is reported after revocation; it does not restore the network exceptions.

The relay and resolver units use `SystemCallFilter=@system-service`; the relay requires
`getsockopt(SO_ORIGINAL_DST)`, which is included in that syscall group. Live systemd
sandbox execution still requires bench verification; Python unit tests do not prove it.

The ProBook bench gate is `mise run check:bench`; its `test:netns` task sets `VEG_REQUIRE_NETNS=1`, so missing
isolated nft support fails rather than skipping the packet-path checks.

Workspace work uses fleet MCP `start_work` / `stop_work` directly (decision 64), without task templates or spending budgets. Model usage remains read-only in the ledger.
