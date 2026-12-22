# Node-verified owner authorisation

The node owns `/var/lib/vegetableos/authorization` (0700). Its
`owner.sqlite3` (0600) holds the pinned credential public key and credential ID,
exact PWA RP ID and origin, registration state, signature counter and consumed
operation IDs. It stays outside workspace snapshots. Never delete or restore
this database to recover ownership or a workspace: that would reset replay protection.

## Bootstrap and rotation

Bootstrap registration happens **once per fleet**, with a stable fleet-owner
user handle. Registration options exclude the currently pinned credential.
Additional nodes import the same public pin, never re-register the owner:

```sh
# On the first node (public credential id, COSE public key, RP and exact origin):
veg-node approve export-owner > owner-public.json
# On the additional node, via trusted local root console/CLI:
veg-node approve pin-owner owner-public.json
```

Import refuses an existing pin; it cannot reset counters or replay state.
[Node adoption](adoption.md) and fleet media (decision 40) distribute this same pin,
with atomic passkey verification and operation consumption before pinning.
The export includes the credential counter/backup metadata along with its key.

### Trusted bootstrap registration & console recovery

Only a trusted operator may start and finish bootstrap passkey registration.

#### Option A: From your preparation computer via SSH
If you have SSH access to the machine with your owner SSH key:
```sh
# Generate registration options from the hub (refuses to overwrite existing files):
veg owner register-start <rpId> <origin> [--out options.json]
# Import options.json into the VegetableOS PWA ("Lost setup code? -> Recover via local root console"), create passkey, then submit registration.json:
veg owner register-finish registration.json
```
If 120 seconds elapse or an error occurs, specify a fresh `--out` destination or remove the stale options file, as `register-start` refuses to overwrite existing files to protect in-flight ceremonies.

#### Option B: Directly at the physical console
If network SSH is unavailable or the setup code was lost/expired:
> [!NOTE]
> Physical console sign-in requires that an optional console password was configured during media preparation. Root password login is disabled by default (decision 55); if the console password was skipped during media preparation, the `owner` account has no password and physical monitor/keyboard login is locked, making Option A (SSH with your owner key) the sole local recovery route.

```sh
# On the hub machine directly as root:
veg-node approve register-start <rpId> <origin> --first-node > options.json
# Import options.json into the PWA recovery form, create passkey, and run:
veg-node approve register-finish registration.json
```

> [!IMPORTANT]
> **Distinction between First-Node Bootstrap and Lost Passkeys**:
> - **First-Node Setup**: On an unpinned node, `register-start` requires `--first-node`; it generates new WebAuthn options for bootstrapping the fleet owner.
> - **Lost Already-Pinned Passkey**: use [`veg owner recover`](#i-lost-my-passkey). `register-finish` still refuses to replace a pinned owner without the existing credential's assertion. Never delete or roll back the authorization database: its counters and consumed operation IDs protect against replay.

The registration options expire after 120 seconds. UP (User Presence) and UV (User Verification) are strictly mandatory. The RP ID must match the exact HTTPS origin hostname. The initial registration is trusted local bootstrap, not a remotely accessible first-writer-wins endpoint.

After initial pinning, `registration_finish` refuses replacement without an
assertion from the currently pinned credential. `rotation_operation` verifies
the candidate registration and returns the canonical operation to display and
sign: kind `rotate-owner`, target `owner`, node identity, and parameter
`credential` = lowercase hexadecimal SHA-256 of the serialized candidate owner
record (RP, origin and complete credential). The node issues a fresh random 32-byte ID and a bounded expiry,
and persists the canonical operation as pending. Finishing registration revalidates the candidate and
consumes the old key's approval in the same transaction as replacing the pin.
Replay IDs remain consumed across rotations. Only [recovery of a lost
passkey](#i-lost-my-passkey) replaces a pin without the old key.

## Canonical operation and verification

`Operation::digest` is SHA-256 over these bytes, in order:

1. ASCII `VegetableOS/owner-approval/v1` followed by a zero byte.
2. Kind, destination node, target: each UTF-8 field prefixed with its byte length
   as unsigned 64-bit big-endian.
3. Parameter count as unsigned 64-bit big-endian, then each key and value encoded
   as above, sorted by key (`BTreeMap`, byte-equivalent UTF-8 ordering).
4. Raw 32-byte single-use ID, then expiry (Unix seconds, unsigned 64-bit big-endian).

JSON is a transport only, not the signed encoding. Parameter values are strings;
callers must construct them canonically from the actual action. Callers construct
the expected operation themselves, never trust action fields returned by a relay,
and use the digest bytes as the browser's WebAuthn challenge. Assertion options
must specify the pinned credential, exact RP ID and `userVerification: required`.

The node persists pending operations before returning them. TTL defaults to five
minutes and cannot exceed fifteen minutes. `consume` requires a still-pending
node-issued ID and byte-equivalent canonical operation including the recorded
expiry; it also rejects expiries beyond now plus fifteen minutes. Expired
operations cannot be revived by changing their expiry. Issuing an operation prunes
expired pending rows. Verification also rejects IDs recorded in `consumed`, even
if a pending row reappears.

`Store::consume` checks the destination node and expiry, reads the pinned
credential inside an immediate SQLite transaction, and checks the raw client
origin for exact string equality. `webauthn-rs-core` then checks credential ID,
client data/type/challenge, origin and cross-origin policy, exact RP hash, UP,
UV, authenticator data, signature and increasing nonzero counter. Zero after a
previous nonzero counter is also rejected. No AppID fallback or subdomain/port
relaxation is enabled. Only then are the single-use ID and updated counter
committed together with SQLite `synchronous=FULL`. The action runs after commit;
a failed action or crash burns the ID, requiring a fresh approval.

Core is used because the high-level API generates random ceremony challenges.
A narrow adapter builds core 0.5.5's pinned serializable `AuthenticationState`
with the node's operation digest and node-held credential, retaining library
verification rather than implementing WebAuthn parsing or signature checks.
Dependencies are unmodified. Per-crate MPL-2.0 exceptions follow beta-conclusion
row 27, without widening the global licence allow list.

## Restore

```sh
veg restore project clean-123-0 --prepare > pending.json
# Display operation and digest; sign that digest with the owner passkey.
veg restore project clean-123-0 --approval approval.json
```

This remains a root-local CLI delegated to `veg-node`. The approval JSON contains
only `id` (32-byte array), `expires` (Unix seconds) and `assertion` (browser
WebAuthn response). The node reconstructs kind `restore`, its enrolled `tls/local.json` node credential
identity (read once), target project and the `snapshot` parameter from the actual CLI
arguments. Verification/consumption completes before entering the existing
restore implementation. Bare restore commands are rejected.

The pre-existing root operator recovery capability remains explicitly available:

```sh
veg restore project clean-123-0 --break-glass
```

This is **local root recovery (decision 49)** and requires effective
UID 0 on the node. Before restore it appends a JSON event to
`authorization/break-glass.jsonl` (0600 inside 0700), fsyncs the file and directory,
and emits a journal message with `logger`. Audit failure prevents restore. The
application only appends; local root can still alter host state. The per-node ledger receives a Trusted Decision with the closed `break_glass_restore`
rule, project and snapshot before either audit sink and before restore. A ledger failure
refuses restore. Schema v5 adds this rule through a forward-only migration. It
must never be relayed by the hub, exposed in an owner HTTP handler or offered
through fleet MCP. Root already controls the host and its authorization store.
Restore affects local workspace disks/configuration only; it cannot undo pushes,
messages or spend.

## Egress and publish

These root-local commands are the host supervisor seams; no guest listener exposes them:

```sh
veg-node approve egress project REQUEST_LEDGER_ID --prepare
veg-node approve egress project REQUEST_LEDGER_ID --approval approval.json
veg-node approve publish ROOT_CONFIG FRESH_BINDING --prepare
veg-node approve publish ROOT_CONFIG FRESH_BINDING --approval approval.json
```

Egress loads the Untrusted pending request and its ordered preimage chunks from the
per-node ledger. It validates the node, workspace, canonical HTTPS hostname, port 443,
expiry and recomputed request digest. The node-issued operation has kind `egress`,
target workspace, and workspace/host/port/expiry/task/request parameters. After `consume`,
a Trusted Consumed approval is appended before an atomic, fsynced workspace policy write.
The guard combines template policy with only that workspace's live grants, checking expiry
on each CONNECT. Removal remains a local root policy edit. Existing tunnels retain their
one-hour maximum lifetime. An expiry prevents new connections, not bytes on an existing tunnel.

Publish requires a live Trusted pending publisher record with the exact `Binding::digest`.
Use a **fresh binding ID** after the original pending attempt; the original ID stays consumed.
The node checks enrolled node identity, the per-node ledger path, root config/key permissions,
publication repository and production destination. Kind `publish`, target workspace and
parameters bind operation_digest, request ID, repo, branch, expected_head, new_head, task and
workspace; the operation itself binds the destination node. The digest includes all of
repo/branch/new_head/task/node/workspace and expected_head. The publisher's root-only
`publish_authorized` callback consumes the assertion after its durable binding replay check,
then appends a Trusted Consumed approval before external effects. Failed attempts burn both IDs.
The normal publisher command cannot bypass pending guards. No ledger row alone grants permission.

An exact approval permits branch/tag/deletion/force or workflow-path changes that were pending;
workflow safety validation and remote-head CAS still apply. Unknown or oversized workflow
inspection remains blocked even with approval. For workflow/path content that fails deterministic
safety checks, fix the commit before requesting approval. The callback is a host library seam,
not a guest-callable authorization API. Authz key material and assertions never enter the ledger.

## Integration boundary and residual risks

The hub only transports canonical operations and browser responses; it has no
signing key. Access sessions, bearer tokens and node credentials cannot call
`consume` successfully without a valid assertion. Egress and publisher adapters call `consume` with their own exact operations before
mutating policy or publishing. Hub routes and browser UI follow
in P4T3/P4T4. Hardware-backed browser registration and live Incus restore have not
been exercised by these software-authenticator tests.

A compromised hub or Cloudflare-served PWA can misrepresent what the owner is
asked to sign (the beta's accepted residual risk).

`veg-hub` runs as the system user `veg-hub`, with writable state confined to
`/var/lib/vegetableos-hub`. It cannot write the node's authorization store or
access the system D-Bus/PID 1 control sockets. A fixed root startup helper renews
node TLS enrollment and publishes only the server leaf through systemd
`LoadCredential`; the hub never receives the fleet CA private key.

Root publishes the public owner pin atomically to
`/var/lib/vegetableos-hub-public/owner.json` after `pin-owner` and
`register-finish`. Run `veg-node approve sync-owner` locally as root to repair a
failed publication or migrate an existing pin. Sign-in reloads this read-only
copy every ceremony and retains counters in its own private store. A pin change
replaces the sign-in pin; sign-in never changes node counters or replay state. Root startup republishes an
existing pin as well. Access configuration is published read-only at startup;
restart the hub after changing its root-owned configuration.

For existing installations, stop the hub before upgrading. Preserve the old
`monitoring.sqlite`, `push` and `fleet-mcp` stores from `/var/lib/vegetableos`
under `/var/lib/vegetableos-hub`, owned by `veg-hub` with private permissions,
before starting the new unit. Never move `tls` or `authorization` into that
user-owned directory. Fresh installs create new hub stores automatically.

Node operations use `vegetableos-node-control.socket`, activated as root with
`veg-node control socket`. SO_PEERCRED admits only the non-root hub UID. JSON
argument arrays have a closed grammar: panic, prepare-thaw, prepare-clear-pause, paused-tasks, bot-status, request-bot and
apply (only today's passkey operation kinds). The existing fleet MCP relay admits
nodes/status/list_workspaces, start_work, stop_work, checkpoint, ledger_query and panic;
it cannot approve or thaw. Metrics and telemetry are projections of node pushes,
so they require no additional control verbs. Requests and responses are limited
to 1 MiB, reads/writes have deadlines, and systemd bounds runtime and connections.
No executable, unit name or pipe descriptor is accepted from the hub.

Protect the root state store
and system clock; rolling back either is outside the guest/relay threat model.
Consumed IDs are retained indefinitely; pruning needs a separately designed
clock/retention policy. The `veg-common/authz` feature is enabled by veg-node, veg-hub and the explicit itest
helper. The hub uses it for passkey sign-in only; the node still verifies every
operation approval. The CLI does not pull in authz or OpenSSL; every daemon already links the per-node ledger's bundled SQLite. OpenSSL is
vendored (Perl and make required at build time) and links statically into veg-node. This does not
claim that glibc itself links statically.

## Changes to the list of machines

Removing a machine needs your passkey, but no other machine checks that approval.
The hub does. A machine that is dead or sold could not check it. The list lives in
the hub's own database, so someone who takes over the hub's web process can change
the list without your passkey. That changes only whom the hub talks to. It gives the
hub no authority over any machine: each one still verifies your passkey itself before
it restores, updates, deletes or resumes anything, and keeps its own pin.

## Restore integration fixture

`cargo xtask itest restore` builds the opt-in `restore-authenticator` binary
(`xtask --features itest-authenticator`) into read-only test transport. It is
never shipped in the image or copied into a workspace guest. The NIC-less dev
node uses synthetic enrollment and an ephemeral software owner key under `/run`,
registers through the local bootstrap path, then uses pending operations and
valid assertions for happy-path restores. Fault-injection restores use explicit
break-glass so every existing barrier assertion still reaches its target.

## Hub sessions and panic recovery

The owner listener is loopback-only and requires a verified Cloudflare Access
JWT for every response, including static files and sign-in routes. Owner API
calls additionally require a passkey session bound to the Access subject and
email, renewed on use for 12 hours and ending 7 days after sign-in. Sign-in uses a single-use 48-byte random challenge, a
120-second lifetime and the root-published owner pin with separate sign-in counters.
It never creates or consumes a pending operation. Sessions and challenges are
bounded in memory and lost on restart. The session cookie is Secure, HttpOnly,
SameSite=Strict and host-only. The temporary owner-session file has been removed;
there is no remote recovery bypass. See the [Access runbook](runbooks/access.md).

Panic writes `panic.json` and a fallback marker under `/run/vegetableos`, drops
egress with separate bridge/inet `veg_panic` tables, and revokes broker tokens
before waiting up to 60 seconds for the workspace lock. Timeout triggers
force-stop-all and reports incomplete containment. Lifecycle commands refuse
immediately if another workspace operation holds the lock. Partial panic never
rolls containment back. Thaw binds a random per-panic epoch and resumes only the
VMs recorded as owned by panic. Proven interrupted capture recovery clears its
journal without resuming; restore and uncertain-mutation barriers remain blocked.
A failed thaw reasserts containment and invalidates outstanding thaw operations.

The `veg_panic` nftables tables do not survive reboot. This is safe because the
durable panic marker blocks workspace starts, VM configuration disables autostart,
and broker token revocation persists. The `/run` marker backs up a failed durable
write during the current boot. A passkey thaw never restores revoked tokens.

Egress and publication assertions received through the hub queue are relayed to
P4T2's existing node adapters. Publication uses the host-owned service config
`/etc/vegetableos/publisher/WORKSPACE.json` and reconstructs the binding from the
canonical operation; the adapter checks it against the host ledger before acting.

Access-widening operations (create, start/resume, and egress, publish,
and restore applies) are refused when either
barrier exists, the root-local broker reports durable panic revocation, or nft
reports either `veg_panic` table. Failed broker/nft queries refuse those operations; a successful nft exit with
stderr warnings is accepted. Stop, delete, snapshot-tick and local root
`restore --break-glass` check only the barrier files; `snapshot <p> --stop`, which
restarts the VM afterwards, takes the full check up front. Any snapshot recovery
resume still requires the full broker/nft check, so a crash capture first runs that
check and skips the capture (leaving the VM running) when it fails: a broker outage
costs crash snapshots, never freezes running workspaces.
The broker persists `panic-revoked` in its configured state directory before
revoking all tokens and refuses new tokens until passkey thaw clears that state;
thaw never restores old tokens. Its root-only control socket adds `panic_status`,
`panic_revoke` and `panic_clear`; the hub HTTP API and OpenAPI do not change.

If both node barrier writes fail, panic reports **CRITICAL: BOTH PANIC BARRIER
WRITES FAILED** and still attempts every containment step. Broker state supplies
an independent durable barrier; drop tables supply a current-boot barrier.
If all persistent writes fail, no software can promise that containment survives
a reboot. Keep the node offline and repair storage through local root recovery;
do not treat a volatile drop table or `/run` fallback as durable evidence.

Thaw checks the same panic epoch immediately before removing the fence and each
barrier. A mismatch reasserts containment and fails. Panic reasserts both barrier
files and drop tables after its lock wait, including timeout and instance-list
failure paths. Publication checks both node barrier paths again immediately
before its Git push; a push already in progress cannot be recalled by panic.

If panic cannot revoke through the broker control socket, its fallback stops
`veg-broker.service`. A manual stop does not trigger `Restart=on-failure`.
Root must run `systemctl start veg-broker.service` on the node before retrying
thaw, and resolve any broker startup/configuration error first. Restarting the
broker retains durable revocations. Thaw requires a successful `panic_status`
response before consuming the passkey approval, resuming VMs or removing the
fence. An unavailable broker leaves the approval unconsumed and containment in
place; retry the approval only while it remains valid, otherwise request a fresh
one. Thaw still recontains if the broker fails later during cleanup.

### Unreadable durable panic barrier

An older node interrupted during an in-place write may have an empty or invalid
`/var/lib/vegetableos/panic.json`. Operations remain refused, but preparing or
applying thaw cannot parse it. Do not delete the marker or the authorisation
database to bypass this state. From a trusted root console on the node, run
`veg-node control panic` again to establish a fresh epoch and reassert containment. If it
reports incomplete containment, resolve the reported disk, broker or Incus errors
and repeat panic before preparing a fresh passkey thaw. An unreadable old record
cannot prove which already-frozen VMs panic owned: inspect those VMs locally and
keep them frozen until their ownership and recovery state are established; the
new thaw does not automatically resume them. Revoked tokens stay revoked.

Barrier writes now atomically replace a same-directory, 0600
`<filename>.tmp` file after syncing its contents, then sync the directory. Writers
serialize on the directory lock; the next write unlinks a stale temporary entry
without following symlinks. A crash before rename retains the previous target;
a crash after rename leaves a complete replacement (directory sync makes the
rename durable). A leftover temporary file never authorises thaw.

## Tenant requests are observations

Tenant MCP requests, including egress and publishing, are `Untrusted`
`TenantRequest` ledger rows, never `Approval` rows. A pending response means only
that a request was recorded. The owner queue must resolve host-owned policy and
publisher staging/bindings before proposing the node's canonical operation; it
must reject truncated requests. The broker stores at most 1 KiB of request bytes
(2 KiB as hex), plus the full-body digest, and refuses dispatch or a pending
response when the retained body is truncated. Guest-chosen repo, branch, head or
text never provides authority. Tenant checkpoints take the full panic check (barrier files, broker revocation
and nft fence) before pruning or capture; active or unverifiable containment refuses
the checkpoint. Tenant checkpoints and change-set checkpoints each use their own
isolated retention class (eight pairs, with expired pairs removed by the tick
after 24 hours). Tenant checkpoints and free change sets have a node-enforced
interval of 600 seconds per workspace; passkey-approved change sets bypass the
interval while retaining the eight-pair cap. Free change admission occurs before
freezing or writes, and feasible approved-change refusals precede approval
consumption. Identical re-installs without additions skip checkpoints.
Operators may
set `VEG_TENANT_CHECKPOINT_INTERVAL_SECONDS` to a positive number in the node
tenant service environment; the workspace lock serialises budget checks and capture.
The broker sees only `/run/vegetableos/node-tenant.sock`, with fixed identity,
metrics and checkpoint verbs. Identity is resolved once at startup, before the
broker mutex exists; tenant rate rejection precedes all action I/O. Enrolled
identity is required; the explicit
`VEG_TENANT_DEV_NODE` override applies only when the identity file is absent,
never unreadable or invalid. Set it only in disposable development VMs.

Media-installed hubs offer **Set up your passkey** in Canopy: after Access login,
enter the single-use code shown at personalise and register the key. The root node
verifies the stick-carried domain-separated hash (14-day expiry), rate-limits and
atomically pins the first credential. No owner session is issued. A valid code can
replace an interrupted ceremony; only the latest ceremony is active and must finish
within 120 seconds. The code is closed once an owner passkey is pinned. Failed code
attempts increment the persistent 5-attempt lockout budget across reboots; valid
ceremony starts do not consume attempts. If cancelled or interrupted, the ceremony
can safely be retried with the same code. If the code is lost, expired, or locked
after 5 failed attempts, use the trusted root-console flow above. Additional nodes
still import the same public pin.

Publisher provisioning must run `systemctl daemon-reload` after installing or
changing root-owned `/etc/vegetableos/publisher/*.json`. The node-control systemd
generator adds exactly each configured staging directory (resolved through the
root-owned systemd DynamicUser state symlink) and publication parent to `ReadWritePaths`.
Both must already exist as real directories; receiver-owned repository symlinks are
rejected. Generated mounts use the optional `-` prefix so later removal cannot
prevent panic or thaw from starting. Only the egress `workspaces` directory is writable. The parent
also contains the import scratch directory. Paths must be plain absolute paths
under `/var/lib`; configuration errors fail closed with the base read-only mounts.
Git temporary HOME uses the control service's private `/tmp`.

## Adoption signing boundary

Root keeps the fleet CA private key and `hub-identity.pkcs8`, both root-only.
The unprivileged hub loads only serving leaf material, never `FleetTls` with
`ca_key` or the hub identity private key. The root control socket admits only
veg-hub's UID using SO_PEERCRED. Its typed, unknown-field-rejecting operations
are `adoption-mint {node_id}` and `adoption-sign {domain,message}`.
Mint accepts only `^node-[0-9a-f]{58}$`, issues server/client leaf credentials,
and returns no CA key. A locked root-owned, fsynced journal records the node ID
and certificate fingerprints without keys and enforces 64 mints per rolling hour.
Signing accepts only the exact `VegetableOS/hub-adoption/v1\0` transcript and
`VegetableOS/hub-provision/v1\0` envelope domains, validates length framing and
the 192,000-byte envelope cap. It cannot sign arbitrary domains.

Root verifies installer identity binding during preparation. Systemd
LoadCredential passes only adoption configuration and the join verifier from
fleet.json (verification only), never either private signing key. The adoption
database remains hub-owned under `/var/lib/vegetableos-hub`, without CA or
identity private material. Node leaf keys pass through the hub during provisioning and remain in its
existing provisioning database; compromise while retained exposes them.
Moving issuance to node-generated keys remains a follow-up.

Port 443 requires a root-owned systemd activated socket bound to bootstrap's
chosen LAN address. The hub receives the listening descriptor through standard
input, checks its exact address, and has no CAP_NET_BIND_SERVICE. The root
systemd generator derives that socket from root-owned adoption configuration.

Multi-node activation keeps root enrollment in the fixed root startup helper.
The socket grammar additionally admits argument-free `activate` and
`adoption-fence`; neither accepts paths, executables, units or nft arguments.
`panic` retains its full 900-second service budget even when the fleet HTTP
response reaches its independent nine-second deadline. Local routing reads only
the public node identity; remote routing remains certificate-bound. The hub
checks `veg_adoption` through `adoption-fence` before accepting bootstrap traffic,
and never receives nft rights. Root bootstrap reloads the generated LAN socket
and restarts leaf/config preparation when its LAN configuration changes.

Residual risks (accepted for the beta):

- The hub unit uses `StandardInput=socket` for the adoption socket. If that socket unit itself fails to start (for example, port 443 already taken on the chosen address), systemd will not start the hub. Bootstrap and fence failures degrade to "adoption disabled" as intended; `FreeBind=yes` and `Wants=` make the remaining case unlikely.
- Unauthenticated LAN hellos and provisioning deliveries share one root signing budget (4 concurrent, 32 per second). A LAN peer can delay adoption deliveries but cannot stall the owner API, the node API or panic.

## Workspace network exception (decision 65)

The signed-in owner session may change the three per-workspace network checkboxes
without another passkey. This is the explicit exception to invariants 3 and 4;
it grants no authority to the Assistant, fleet MCP, tenant MCP or guests. Every
change is recorded before persistence in the node ledger. Each enabled box widens
what a compromised workspace can reach: other workspace VMs, other private LAN
devices, or public internet destinations. See [workspace network](workspaces.md#network).

The host fence remains deterministic. The exact broker/proxy and owner SSH rules
remain the only host inet TCP/UDP INPUT/OUTPUT exceptions. Direct routing adds no host listener.
Forwarded control service ports are excluded for every permission, even on hub and
node LAN addresses. The hub root service additionally supplies its interface
addresses and pinned adoption bind for an all-port exclusion (including 443).
The node validates and persists these exclusions with the grant. The hub requires
a DHCP reservation or static address; address changes require stopping workspaces
and refreshing their Network settings before restarting them. Browser JSON
cannot override them. Scoped related ICMP routing errors are permitted for active grants. IPv6 and
other guest-class networks remain denied. Non-workspace transit routing stays blocked. Unchecking
stops the VM and atomically removes its forwarding rules; there is no general
established-connection bypass. A failed update leaves the VM stopped. Restore
still covers the local disk only, not data already sent or remote effects.

## I lost my passkey

First try a synced copy: a password manager may have it on another device. If none
is left, run this on the computer you set up your fleet with:

```sh
veg owner recover
```

It shows a Canopy address and a code. Open the address, enter the code and make
your new passkey. The command then tells every machine to trust it and lists each
one. Machines and workspaces keep running; you sign in to Canopy again.

It reaches the hub as `veg` always does and the other machines over your local
network, with your SSH key. If a machine was off, it still trusts the lost passkey.
Turn it on and run:

```sh
veg owner recover --finish
```

If the hub does not know where a machine is, add `--machine lode@192.168.1.20`.
The machine itself checks that it is one of those the hub lists.
The command names the machines it changed; no other machine is done. One that you
let back into the fleet later may still trust the lost passkey: run
`veg owner recover --finish` again after it is back.
`--finish` makes no new passkey. If your code expired before you made one, run
`veg owner recover` again.

SSH may ask whether you trust a machine you have not connected to before; answer yes
if it is on your own network.

If a machine cannot be reached over SSH after you made the new passkey, use its
console: `sudo veg-node approve export-owner` on the hub writes the new passkey,
`sudo veg-node approve recover-owner <file>` on the other machine trusts it. A
recovery starts only with an SSH key. If you lost that too, sign in at the hub's
console and [add a new key](owner-user.md) first.

The `veg` command, the hub and every other machine need a release that has this. On
a machine, `sudo veg-node approve recover-owner` answers with a usage line that
names `recover-owner` if it does. Updating a machine through Canopy takes a passkey
it trusts, so update the fleet while you still have yours.

Make new install sticks afterwards: old ones carry the lost passkey. If you ever
rebuild the hub from a copy made before the recovery, it trusts the lost passkey
again and the other machines refuse that; run `veg owner recover` once more.

Your SSH key is the authority here. [Why that is safe, and what an attacker could
do](decisions/lost-passkey.md).

## Replace my passkey

In Canopy open **Settings → Safety & account → Replace my passkey**. Keep the current
passkey available: every replaced machine refuses it immediately. If you no longer
have it, see [I lost my passkey](#i-lost-my-passkey); an owner session cannot replace it.

1. Create a replacement with the local node's `registration_start` options, at the
   pinned RP ID and exact origin. The node validates the response before exporting
   the public candidate. No private key leaves the authenticator.
2. First confirm possession of the NEW passkey. The browser verifies that assertion
   locally with the candidate public key and hashes the exact canonical candidate
   string from the node. It refuses a swapped key or signed candidate digest before
   asking the old key to authorise anything. Then review **Replace the owner passkey**: candidate credential digest, RP ID, origin
   and exact machine IDs. Sign once with the CURRENT key. The batch uses
   `rotate-owner`, node `batch`, target `fleet`; its parameters are exactly
   `credential`, `rp_id`, `origin`, and `nodes` (sorted unique JSON array, at most 64).
3. Each selected node independently checks membership, recomputes the candidate
   digest and verifies both the NEW key’s proof and the old pin’s approval over the
   same digest, expiry and replay ID. Consumption
   and pin replacement share one FULL-synchronous SQLite transaction, just as the
   local `rotation_operation` / `registration_finish` path does. The hub goes last.
4. Check status. Sign in to Canopy with the new key once the hub confirms replacement.

### Partial replacement and retry

This is deliberately not a distributed transaction. A refused or unreachable node
retains its valid old pin; committed nodes retain the new pin. No node has a gap
without a valid key. Canopy shows each machine separately. A lost response means
**unconfirmed**, never proof that the old key remains. Check status to read the
actual pinned public credential before retrying. Status also republishes the
root-owned sign-in copy if a crash interrupted publication after commit.

The root node saves the validated public candidate, original machine list and old
credential ID before signing. Preparation refuses any candidate other than that
record. Canopy also keeps a browser copy. Keep both passkeys through completion. Retry creates a fresh operation for only the unconfirmed/old-key
machines, using the same candidate and the OLD key. Already replaced nodes refuse
that old assertion; they are skipped after status confirms the new credential.
Expiry, hub restart or a new sign-in do not erase node pins or consumed IDs. The
node's replay store survives replacement. The browser's saved credential ID moves
to the new key only after hub replacement is confirmed. After clearing browser storage or changing browsers, choose **Resume saved
replacement** to load the root node’s durable record; arbitrary imported candidates
are never accepted. A new candidate cannot overwrite a replacement already in
progress. **Finish replacement** rechecks every original machine before clearing
the public recovery record; it never deletes either passkey.

Adoption reads the root node’s current pin for every batch, including after an
interrupted public-copy update. Root refuses new adoption while replacement is
active. Adoption delivery and replacement selection are serialised; issued node
identities, including deliveries awaiting acknowledgement, enter the selected
inventory before rotation. Completion rechecks the entire current inventory,
not just the saved set. It never uses the old boot-time pin to approve or
seal a new adoption. The hub retains its old media pin in the signed rotation
history atomically with the swap: boot accepts that superseded pin only on this
already-pinned hub. Unrelated media pins still refuse. **Re-personalise install
sticks that carry the old owner pin before joining more machines**; new nodes
still enforce their exact media pin and cannot silently accept its replacement.

Neither the fleet MCP, guests, Access nor an owner session can supply the old key's
signature.

### Abandoning or restarting a partial replacement

**Abandon this replacement** requires an approval by the hub’s CURRENT passkey
(kind `cancel-owner-rotation`, binding the exact candidate, original node set and
last batch expiry). It is refused until every previously issued rotation batch
has expired. Root atomically consumes that approval and archives the validated
public record; no machine pin, counter or consumed ID is rolled back or deleted.
This works before any replacement, or with a partial fleet and a permanently
unreachable machine. It does not claim that the unreachable machine was changed.

The owner can create a fresh replacement after archiving, or choose **Archived
replacements** to resume the retained candidate later. A fresh or resumed flow
reads each machine’s current credential ID. If machines trust different keys,
Canopy asks for each distinct CURRENT key over the same batch, as well as the new
key’s proof. If a machine's current key is lost, use [recovery](#i-lost-my-passkey) instead.
Keep both keys when archiving a partial result. Adoption can resume after the
active record is archived; future replacement includes the then-current fleet.
The browser’s **Discard cached view** control changes only local public state;
it cannot cancel an approval or erase the root’s recovery record.

## Dismiss an approval request

In Canopy, open the expired or unconfirmed request and choose **Dismiss**. To do the same from the owner
CLI, use **Copy ID** under **Technical details** and run:

```sh
veg owner approval-dismiss <request-id>
```

The CLI uses `VEG_OWNER_URL` and `VEG_OWNER_COOKIE_JAR` from the
[owner CLI session setup](workspaces.md#network). Dismissal
removes the request from the hub queue. If the result was unconfirmed, check the
workspace or machine directly before preparing another request.
