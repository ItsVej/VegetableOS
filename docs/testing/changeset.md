# IT changeset

Run on the disposable ProBook dev bench after importing the workspace template,
starting the broker, enrolling a test owner passkey and staging verified recipes.
`cargo xtask itest changeset` boots a NIC-less disposable dev VM with a
read-only template/binary transport and a serial-number-checked scratch disk.
It enrolls the existing software authenticator fixture, builds a local test
catalog, executes the assertions in `xtask/itest/changeset.sh` and requires the
`CHANGESET-SUITE-COMPLETE` marker and graceful shutdown before reporting success.
`cargo xtask itest changeset --dry-run` checks shell syntax and prints this
protocol without provisioning. Dry-run is not live acceptance.

1. Configure root-owned `/etc/vegetableos/catalog.json` with `recipes` and `skills`
   maps. Each entry has an absolute `path` and trusted `sha256`. Recipe paths are
   directories with the manifest and all fetched artifacts; skill keys are their
   content digests and paths identify single reviewed files.
2. Call fleet `install_recipe` for a plain recipe in the existing running
   workspace. Verify the installed marker. Plain recipes and skill changes never
   create or start workspaces: task intake remains template-only. A running
   workspace gets a `change-*` checkpoint before execution, in an isolated
   retention class of eight pairs (expired after 24 hours). Only free changes
   are rate-limited: the default interval is 600 seconds per workspace, configured
   by `VEG_TENANT_CHECKPOINT_INTERVAL_SECONDS`. Admission precedes approval
   consumption, freezing and writes; approved changes bypass the interval.
   Capture failure refuses the change without stopping it. Identical recipe
   re-installs without additions skip checkpoints and installation; a declared
   runtime must exist and be running to skip provisioning. Otherwise it is
   started or created through the approved path without a checkpoint.
   Checkpoint restore covers local disk only.
3. A reviewed pinned skill requires a passkey; free-form text is refused.
4. A synthetic bot recipe exposing 8080 creates a pending `change-set` without
   creating its VM or fence. Fleet approval verbs and an empty assertion fail.
5. Alter installer bytes after signing and assert the artifact digest error,
   unchanged stored state and no bot VM. Restore the bytes and apply successfully.
6. Replay each successfully executed skill/bot approval. Assert
   `approval already consumed` from the approval store and unchanged stored state.
   This is separate from the artifact-drift check.
7. With real listeners on 8080 and 8081, allow the connector source to 8080;
   refuse 8081, another host source, and a workspace peer. First verify that
   the workspace peer reaches its allowed broker endpoint as a positive
   control. No public route or Cloudflare change is made.

HTTPS egress additions use the per-workspace proxy policy with a node-chosen
expiry at most one hour after proposal. The signed expiry stays fixed during
apply and is shown as local human-readable time on the approval screen. Active
existing grants are excluded from additions, and the writer preserves any shorter
expiry; a change set cannot silently extend it. Non-workspace egress and
`broker-task-token` recipes are refused before approval consumption until the
source identity and token delivery adapter in #VOBP6T5. Rakazo is also refused
before approval consumption or stop/provision effects. No credential is delivered
by this suite. Unit tests cover these refusals, runtime validation, bounded expiry,
reinstall history and failure cleanup. Ledger event implementation is unit-tested;
the live suite does not assert ledger rows, address assignment or every signed-field
mutation. Those are not claims of live acceptance.

## Pinned runtime envelope

Every manifest now has a required `runtime` field: explicit `null` keeps the
existing workspace defaults. An object declares `vcpu`, `memory_gib`, `disk_gib`,
`bridge` (`workspace`, `operator`, `bot`), `reserved_address`, `ingress_ports` and
`guest_docker_override`. Any object requires a passkey, even if its values equal
the workspace defaults. All values are copied into the node-computed canonical
diff as well as being covered by the manifest digest. Ingress ports must be
unique, nonzero and included in the application's declared `ports`.

The current operator manifest reserves `10.232.0.2` and grants no TCP ingress
or Docker override: its UI stays guest-loopback-only. Rakazo reserves `10.231.0.2` and
declares only port 8080 for ingress. Workspace declarations cannot claim either
reserved address or override Docker. These declarations describe requests;
they do not authorize listeners or routes. The executor provisions these envelopes through the bridge-specific fences;
it cannot silently fall back to workspace defaults. The live changeset suite
uses a synthetic bot recipe with listeners on both 8080 and 8081. It verifies
8080 from the connector source succeeds, while 8081, another host source and a
workspace peer are refused. No public route or Cloudflare changes are made.

## Rakazo selection binding

Rakazo proposals include the current SQLite desired revision, manifest digest,
canonical configuration and its digest in the signed diff. `with_selection`
holds an immediate SQLite writer transaction while rechecking the selection and
running the supplied executor, preventing replacement by another SQLite writer.
The node operation lock remains required. Missing/legacy slots and any stale
revision or digest are refused. The application adapter remains blocked before
approval consumption; this binding does not itself install or publish Rakazo.

## Bot bridge bench check

The bot's reserved `10.231.0.2/30` uses gateway/source `10.231.0.1`, also held
by the workspace `/16` bridge. A distinct gateway cannot be used within this
reserved `/30` without changing its guest address/subnet contract. On the ProBook
bench, verify Incus accepts both bridges, `ip route get 10.231.0.2` selects
`vegbr-bot` via its more-specific `/30`, and the connector-source and peer tests
above pass. Golden fence fixtures alone do not establish this. This remediation
was validated without Incus; live routing acceptance remains outstanding.
