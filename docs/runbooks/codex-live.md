# First live Codex task

Live execution is **blocked** until `containment-2` passes on `veg-xps-01`.
This repository change alone is not permission to start it. Never provision a
metered OpenAI fallback. Subscription outages leave models paused (decision 47).

## Credential-free drill

1. On the ProBook dev bench, build the ISO and template from this commit with
   `cargo xtask iso` and `cargo xtask template`. Run `cargo xtask itest template`,
   then `cargo xtask itest containment-2` from the supported bench checkout
   under `~/Projects/_agent-work`. The latter composes the complete egress paired
   controls (LAN, metadata, host, routed destinations, IPv6, UDP, ICMP and peers)
   with the actual broker unit and synthetic adapter. Save the full serial/drill
   log, image IDs, template checksums, commit, unit properties and nftables counters.
2. On a dedicated test installation of `veg-xps-01`, provision two disposable
   workspaces `alpha` and `beta` with the current template and production fence.
   Do this before any real login or broker state exists. The hub performs **no
   builds**: no checkout, Cargo or toolchain is required. On the bench, export
   only the reviewed scripts and a SHA-256 manifest (replace `REVIEWED_SHA` with
   the accepted commit; retain that SHA and manifest in the evidence):

   ```bash
   reviewed=REVIEWED_SHA
   mkdir -p target/containment2-transfer
   git show "$reviewed:xtask/itest/containment-2.sh" > target/containment2-transfer/containment-2.sh
   git show "$reviewed:xtask/itest/containment2.py" > target/containment2-transfer/containment2.py
   (cd target/containment2-transfer && sha256sum containment-2.sh containment2.py > SHA256SUMS)
   ```

   Transfer those three files on removable media. Verify the manifest against
   the trusted bench record, not merely against a manifest on the same media.
   On the disposable hub installation, with the files colocated:

   ```bash
   cd /var/tmp/containment2-transfer
   sha256sum -c SHA256SUMS
   sudo bash containment-2.sh --node-fixture
   ```

   It refuses existing broker config/state or nonempty adapter state. It starts
   and stops the actual installed broker unit with synthetic state only. It
   records `ss -ltnH` across both families and tests each actual port at
   `10.231.0.1` (8444/4750 are the intentional allowed endpoints). An IPv6-only
   or loopback-only listener gets a temporary bridge-side positive sentinel at
   the same port. It also checks host loopback 8317/8443, UDP, ICMP, routed and
   IPv6 targets, peers and proxy denial. Identical guest probes must succeed
   without the fence, and fail with both, bridge-only and inet-only fences;
   negative runs must increment the surviving fence's drop counters.

   **Temporary changes, reverted on exit:** `10.9.0.1` and metadata addresses
   on `lo`; IPv6 and route_localnet sysctls on `vegbr-ws`; guest filtering
   toggles, IPv6 source, default route, loopback /32 route, sysctls and static
   neighbors; a `containment2-upstream` network namespace and `ct2-node` veth
   with forwarding for the routed control; synthetic listeners; temporary
   removal of only the three `veg_workspace` nftables tables (saved rules
   restored atomically); broker config/ledger/key and adapter canaries. Existing
   adapter/auth directories remain; tmpfiles-created ones are removed. The
   bench-only binary bind mount is unmounted. No credentials are used. Save
   stdout/stderr, counter deltas, script hashes and original unit/rule state;
   verify the final state matches it. If interrupted by power loss or SIGKILL,
   do not reuse the installation. Table restoration reloads the saved counter snapshot between variants;
   retain the printed counter deltas as evidence.

   **Wipe and reinstall this dedicated test installation from the generic
   secret-free ISO before go-live**, including its workspace pool and synthetic
   state. Do not promote the drilled installation in place. Re-provision the
   production fence/workspaces and inspect them before the owner login below.
3. Run the pinned CLI no-fallback test described in the
   [template README](../../templates/ubuntu-26.04/README.md). Record its PASS.
4. Check [CLIProxyAPI items 1–7](../../deploy/cliproxyapi/README.md) against the
   evidence. The stub covers missing-key startup, post-start auth/config hiding,
   no/wrong/right client keys, generic and terminal-auth 500 mapping, stopped
   adapter 503, separate guest header capacity, PID/mount isolation after adapter
   restart and broker restart, and prompt successful stop. It does **not** prove
   CLIProxyAPI's real empty/expired/revoked/refresh behavior or model limits.
   Record real-login items 1, 3, 4 and 6 during the owner acceptance below.
   Verify actual ledger refunds for terminal-auth rejection and worst-case charges
   for ambiguous errors; stub HTTP status alone is not accounting evidence.

## Owner go-live sequence (only after the gate)

1. Inspect the effective broker unit/drop-ins, namespace settings, bridge fence
   and proxy allowlist. Retain the gate evidence in
   [the evidence record](../../reviews/p3/codex-live.md). Do not open additional
   host ports, relay guest identity, enable a default route or whitelist OpenAI.
2. On the hub, run `sudo veg-model-login`. Complete ChatGPT device consent in the
   owner's browser. Do not record codes, tokens, cookies, auth JSON or terminal
   login output. Repeat the namespace probes after login and adapter restart;
   record only access denials and namespace identities.
3. Follow the [adapter configuration](../../deploy/cliproxyapi/README.md) and
   [broker operations](../operations/broker.md). Set subscription origin
   `http://127.0.0.1:8317`, the host broker-key path and an explicit model allowlist.
   Set `max_input_tokens` and `max_output_tokens` to cover each enabled model's
   actual context/output limits, including reasoning. CLIProxyAPI strips output
   ceilings: small client limits are not a spend boundary. Set finite task/day
   token and request quotas, price zero, current initial epoch day, and the
   bridge listener `10.231.0.1:8444`. Record the source/date for model limits.
   Start `cliproxyapi.service` and `veg-broker` using the exact unit names in the
   adapter README. Verify a tokenless broker call is 401 before issuing a token.
4. In the owner's GitHub account create a GitHub App for one disposable test
   repository. Grant only repository `contents: write` (plus GitHub's mandatory
   metadata read), install it only there, configure branch rules and read-only
   workflow permissions as described in the
   [publisher README](../../crates/veg-publisher/README.md). Keep the signing key,
   App identifiers and installation-token generation on the host.
5. Provision the publisher's per-workspace receiver, private staging ledger,
   receive lock, root publication repository and root-only publication config
   exactly as in that README. Enable only that receiver instance. Apply a
   filesystem quota. Record the trusted default and initial target head.
6. Start an owner-defined template-based task in a fresh workspace through the
   fleet MCP/hub, or run `veg-node workspace start WORKSPACE` as node root.
   The node issues a workspace-bound task handle through the root-only broker
   control socket and pushes it over Incus stdin to `/run/veg-task-token`, mode
   0600, owned by the template's ubuntu user (UID/GID 1000). The MCP and Codex
   launcher read that file when `VEG_TASK_TOKEN` is absent. Tokens never enter
   argv, logs, Incus configuration, cloud-init, `environment.*` or the template:
   restore rolls instance config back, which would put a revoked token back in
   the guest.
   Failed issue or delivery refuses task start and stops the VM; cleanup failures
   are reported explicitly. Fresh-start failure revokes bindings. Before restored
   delivery succeeds, failure retains the host map and live bindings for retry
   with the original task ID and remaining TTL. The task handle expires after 24 hours;
   stop/start through the node to obtain a new one without resetting task quotas.
   Stop/delete revokes all workspace bindings and removes the guest copy (the
   `/run` tmpfs disappears when a stopped VM shuts down).
   Restore rotates bindings behind its durable barrier and saves a private host
   map outside the restored disks. The VM stays stopped; its next workspace start
   delivers the replacement through the same Incus channel and deletes/fsyncs
   the host map only after successful delivery. A dead or expired replacement
   gets fresh 24-hour issuance under its original task ID, subject to pause checks.
   More than one active restored task refuses start and retains the map for
   root-only `veg-node workspace take-broker-tokens WORKSPACE` recovery: the
   current workspace launcher supports one task user/token.
   Repeating start on a running workspace re-runs provisioning and keeps a live
   token ("already running; token unchanged"), or replaces a dead one under the
   same task ID ("already running; token replaced"); a failure revokes and stops.
   Delete skips the broker when both VM and volume are absent; an existing
   workspace cannot be deleted while the broker is down because revocation must
   succeed first.
   Failed re-issue retains restore barriers; follow the
   [broker recovery procedure](../operations/broker.md), never remove the marker
   merely to resume. Run the launcher with an allowlisted model and ask for a
   harmless text change in the test repo.
7. Have Codex commit to `agent/<task>`. The guest-to-publisher Git transport is
   still a documented seam: do **not** invent a host port or mount the receiver
   socket. Until a workspace-identity-bound broker transport exists, transfer a
   Git bundle through the existing host-controlled Incus channel, import its
   objects as the receiver user, then push through that workspace's private Unix
   socket using `veg-publisher connect SOCKET` from the host. Treat all guest
   metadata/paths as untrusted. Bind the exact imported commit ID for publication.
8. Build the root-owned publication binding with a unique ID, repository,
   `agent/<task>`, expected remote head, exact new commit and computed digest.
   Run `sudo veg-publisher publish CONFIG BINDING`. Verify the branch on GitHub,
   record its commit/link and sanitized ledger export, then revoke the task token
   and stop the task. Never claim a local restore reverses the push.
9. Complete live acceptance: real credential failure/status mapping, stripped
   limits and reported actual usage, reservations/settlement, synthetic overrun
   pause surviving restart, and explicit owner recovery. Do not force real spend
   overruns. Unpause requires a new node-issued `clear-pause` operation and fresh
   passkey approval in Canopy for hub, bearer, Access and fleet MCP paths. Root on
   the host's broker control socket is trusted and can clear a pause directly.
   The ledger's `detail` field distinguishes `overrun_pause_cleared_node_relay`
   (the node relayed after consuming the passkey) from `overrun_pause_cleared`
   (direct host control). This provenance is host-asserted, not proof against root.
   Wrong digest,
   replay, expiry and bearer-only attempts must fail. Keep the live route paused if any evidence is missing or ambiguous.

## Evidence and remaining live checks

Fill the evidence template without secrets or prompts. Record host, UTC time,
commit, template digest, each command/result, both observed guest source IPs,
header-flood isolation, namespace IDs, startup/missing-key behavior and stop times.
Record exact public status/error and accounting outcome for empty store, no
usable credentials, expired/revoked refresh, transient refresh and stopped adapter.
Distinguish stub observations from pinned-adapter observations. Capture request
IDs, reservation/settlement rows and remaining quotas, including restart recovery,
plus the published branch and exact head. Leave incomplete sections empty.
