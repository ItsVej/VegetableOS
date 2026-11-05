# Rakazo v0.3.5

The catalog requests one persistent 4-vCPU / 8-GiB bot VM. Exposed port 8080,
broker task-capability type and `exp.host:443` classify it `requires_change_set`.
The dashboard stores exact team configurations (up to sixteen named persistent
agents, roles and delegation targets) on the node. Add/remove edits submit a
replacement desired configuration. Requests remain pending for **Phase 6**;
there is no approval flag, free-install route or fleet-MCP bypass.

## Runtime payload

`manifest.json` pins every local payload and the v0.3.5 upstream source archive
by SHA-256. `build.py` verifies and unpacks that archive locally, applies
`harden.py`, then builds the upstream Dockerfile with its digest-pinned Node
base. It records the resulting app content digest in `app.iid`; `runtime.py`
refuses tags. PostgreSQL is pinned by registry digest. The app is built locally,
not a published VegetableOS image. Never redistribute upstream source, container
layers, dependency caches or archives in VegetableOS images/releases.

The source patch removes skill-create/update/delete tools and rejects their
execution and API service methods. The builtin skill catalog is empty: no
Rakazo skills have been approved in this catalog yet. Future skill additions
need digest-pinned catalog entries and review. The executor accepts only the
OpenAI-compatible provider and returns the fixed broker endpoint
`http://10.231.0.1:8444/v1` and scoped task token, never stored provider keys.
Both API and worker enable private endpoints, disable public model hosts, stdio
MCP, public model discovery, integrations, messaging signup and analytics.
Provider/integration credentials are absent. Runtime network enforcement still
belongs to the host broker/proxy policy, never the patch or model.

`install.py` copies payload files into the VM root; identical retries preserve
installed files, and mismatched or symlink payloads are refused. It never starts
Docker or publishes a hostname. `prepare.py` renders private files from trusted domain
configuration, the built image digest and a broker task token over stdin. The
host must deliver it via Incus exec stdin/file push, never Incus configuration,
cloud-init or `environment.*`. Compose mounts this private file read-only; the
launcher reads it only when executing the application. Only the task capability
enters the guest, never an upstream account/model credential. App database and
login secrets are generated locally, not imported fleet credentials. Preparation
retries require the same configuration/image binding and intact runtime files;
they rotate only the task token, preserving generated database/auth secrets.
An interrupted preparation without its completion binding requires private
recovery; it never guesses whether the database was already initialized.

Compose runs API/worker/web read-only, unprivileged, without host networking,
with dropped capabilities and bounded CPU, memory and processes. PostgreSQL has
its own writable data directory on an internal network. No Docker socket,
supervisor, updater, sandbox computer or integration service is mounted/run.
The web server serves `/connect-phone` and `/connect-phone.js` on the same guest
origin and proxies API traffic; it has the only published port. Its mounts contain
only public pages, launcher code and origin-only JSON, never runtime secrets,
task token or writable app data. The proxy drops client Forwarded and overwrites
X-Forwarded-For with Cloudflare’s CF-Connecting-IP, or the socket peer when absent.
Deny rules use the decoded, normalised path while upstream receives the original
path and query, preserving encoded slashes in route parameters. Ambiguous paths
that decode to percent signs, backslashes, query or fragment delimiters are refused.
`MCP_ALLOW_PRIVATE_ENDPOINT=true` also affects MCP, voice and memory; it is
not model-only. Host egress still denies those private destinations. Public
integration/skill mutation routes are denied as defence in depth.

## Node provisioning and ingress adapter contract

After node passkey verification and exact signed-diff revalidation, provisioning
uses the pinned local workspace-template fingerprint, declared CPU/memory/root
disk, persistent VM identity, bridge and fixed NIC address/MAC. Reapply validates
the existing expanded contract; it never silently resizes or replaces a VM.
Workspace declarations use workspace create/start; operator declarations use
`operator-fence` and `operator-start`, including the current-boot marker, live
ruleset validation, `boot.autostart=false`, no `raw.*` and the T1 pinned MAC.
The current operator manifest has no ingress; its application port 4096 stays
loopback-only. A future approved operator declaration can grant explicit ports
inside that fence without changing the start contract.

The bot has its own `veg_bot` bridge/inet/ARP tables on `vegbr-bot`, IPv4-only
`10.231.0.1/30`, guest `10.231.0.2` and pinned MAC `00:16:3e:23:10:02`.
The /30 occupies only the workspace allocator's excluded host range; its more
specific route coexists with `vegbr-ws`'s /16. Both Incus NIC filters and nftables
pin identity. Forwarding is disabled and has no accept exception. Guest-initiated
TCP reaches only the host broker and allowlisting proxy; manifest egress is
represented by scoped HTTPS proxy grants, never direct network exceptions.

Declared ingress requires provisioning on the hub node. The local Cloudflare
connector (or its local constrained forward) must originate using the declared
bridge's host address: `10.231.0.1` for bot, `10.232.0.1` for operator. These are
local host sources, never a LAN address or a remote-node forwarding source.
Within each fence only this source to the exact reserved VM address and signed
port set is accepted; reverse traffic requires established conntrack state.
Rakazo's only grant is `10.231.0.1 -> 10.231.0.2:8080`. No global host-input or
forward rule is installed. Other addresses, ports, bridges, IPv6, LAN clients,
VM peers, node API and tunnel destinations remain denied. The route remains
private until the separate Rakazo publication adapter completes its probes.

Every provisioning, staging, installer, grant, persistence or cleanup failure
attempts a forced stop and appends a denied `failed` change-set ledger decision;
stop or ledger failures are surfaced explicitly. No failure is reported applied.
Guest Docker override, app/database build and migration, task capability delivery,
desired-agent reconciliation and publication remain the separate Rakazo adapter's
responsibility. Provisioning does not call Cloudflare or put host credentials in
the VM.

## Phase 6 execution dependency — publication stays blocked

There is no approved recipe change-set executor in this Phase 5 base. Therefore
install requests cannot yet boot this VM, apply the deliberate Docker daemon
override, migrate/init its database, materialize the desired agents, or publish
its route. This is a real dependency, not a request for an approval boolean.
The desired slot is durable and revisioned; the UI never claims the VM is installed.
The future node executor must bind both manifest and configuration digests to
its exact diff, verify the owner's passkey, then:

1. Create the persistent 4-vCPU / 8-GiB VM and apply broker/proxy isolation.
2. Build/load the verified local app image and PostgreSQL digest. Install the
   payload and deliver the scoped task capability through the private pipe.
3. Apply generated daemon settings **inside this bot VM only**, with a host
   ingress rule allowing only this VM's web address `10.231.0.2:8080` from the
   constrained host forward. Never change the workspace template daemon defaults.
   Docker's `ip` default and the sole explicit Compose port bind keep publication
   on that address; host nftables must reject other published destinations.
   This is the deliberate decision 15 Access-bypass exception, not a general
   port-publication permission. Resolve the actual VM address in trusted node
   state before enabling anything; this payload's fixed address is a reserved
   deployment contract, not dynamic address discovery.
4. Initialize data ownership, run upstream `pnpm db:deploy`, seed the owner's
   password/OIDC identity while the origin is private, and reconcile the requested
   agents into the same space. Set every agent's modelProvider to
   `openai-compatible` and modelId to `gpt-5.4`, including helper roles.
   The patched model selector, pinned-run check, connected-model validator and executor accept that fixed broker
   model without a stored connection row or a Rakazo admin UI visit. All resolved
   credentials still come only from the task file. No deployment-credit default
   is used. Preserve stable agent IDs and conversation state.
5. Start the stack. Run `publish.py` against live API/worker flags and a real
   refused signup request. On timeout, missing services, unsafe flags or any
   response other than HTTP 400 with JSON `code == "REGISTRATION_CLOSED"`,
   refuse publication. Probe credentials are random per run. Any 2xx triggers a
   private database deletion of that random probe email, checks zero remaining
   users, and fsyncs `publication-cleanup.jsonl` before refusing. If cleanup or
   its verification fails, keep the origin private and repair/wipe the database;
   never retry publication with an unverified leftover account. An exclusive
   `publication-probe-pending.json` latches ambiguous/failed attempts off across
   retries; only remove it after private DB cleanup/recovery is verified.
6. Verify actual Cloudflare zone separation and owner-created WAF/rate limits;
   then create the exact guest route in `deploy/cloudflared/guest.yml`. No wildcard
   bypass, owner domain, API port, worker port or Docker socket can be forwarded.

Before accepting requests, provision root-controlled `bot-domains.json` in the
node state directory with `owner_access_zone` and a nonempty `fleet_hostnames`
list from trusted install/tunnel configuration. Requests cannot supply these.
The control path reads the pinned enrolled owner's RP and refuses missing policy
or any guest equal to/below that RP, Access zone or fleet hostname.
One SQLite desired slot replaces the old content-addressed queue: edits increment
the revision, identical retries retain it, and status lists only the current
revision. Phase 6 must compare revision and manifest/configuration digest under
the same node operation lock immediately before approval/execution; stale
revisions and all legacy queue IDs are ineligible. Do not consume old queue files.

The hub uses `systemd-run --expand-environment=no` for every node control call,
including workspace start operations. The image already requires systemd >=257 in
`image/checks/cliproxyapi.sh`; this option exists since 254. Local systemd 262
round-trips literal `$$` and `${X}` unchanged.

Domain validation checks canonical DNS names and containment against trusted
owner hostnames/zones; it does not prove registrable-domain ownership or query
Cloudflare. Those values must come from host configuration, not a guest request.
WAF/rate-limit comments describe required owner resources, not deployed rules.
`publish.py` is only a fail-closed preflight and emits a public origin; it cannot
create DNS or alter Cloudflare. No other publication path is implemented here.

## Phone QR contract

Canopy renders a QR locally containing only
`https://<guest-hostname>/connect-phone`. It carries no secret, session or auth
expiry. The address remains useful while the origin exists. The served page has
a client-side copy button and stock iPhone/Android app links. Scan, copy the
public server origin into the stock app's custom-server screen, then sign in
with password or OIDC. Expo push is disclosed and uses `exp.host:443` through
the proxy. The pinned source patch attaches an explicit Undici ProxyAgent to
upstream’s `dispatcherFetch` for both Expo send and receipt requests at
`http://10.231.0.1:4750`; Node 22's
HTTPS_PROXY environment behaviour is not relied on. Store/APK links are marked
unverified pending upstream/phone acceptance. **One-scan session pairing is PENDING for the founder** and requires
upstream support or a founder-approved custom mobile build; URL QR is not sign-in.

## Validation and licences

`cargo xtask itest recipe-rakazo --dry-run` verifies the manifest, rendered
hardening, source patch (when the local archive is present) and publication
refusal without Docker/Incus. The live invocation fails explicitly on the Phase
6 dependency; it must not emit a live pass based on fixture/static assertions.
The ProBook still needs actual install, synthetic-broker delegation, direct
socket negative controls plus packet capture, signup refusal, stdio and tool
checks. Phone sign-in and the real guest domain remain live acceptance items.

Decision 52 permits upstream OSI software fetched into the owner's VM, not
redistribution. The manifest discloses Rakazo (Apache-2.0), Node (MIT), PostgreSQL
(PostgreSQL), sharp/libvips LGPL components and cairo (MPL-1.1). Preserve upstream
notices in the local build. **A complete transitive image/dependency licence
inventory is not yet established**; do not treat these component declarations
as a complete audit. Repository licence gates remain unchanged.

The API guard conservatively refuses all WebSocket upgrades and any batch-named request header, plus bare RPC endpoints including trailing slashes. Rakazo v0.3.5 sources were not available in the repository or searched local cache for offline router verification. These restrictions must remain until exact upstream transport shapes are verified offline.
