# Host publisher

The staging listener is native Git receive-pack over a private Unix socket. It
accepts objects and only `refs/heads/agent/<task>` into a **host-owned bare repository per workspace**.
A root-owned update hook checks the exact ref in addition to receive.hideRefs. Replace refs are
disabled for every child. Staging success does not mean GitHub publication. The independent host
command
`veg-publisher publish CONFIG BINDING` applies the guards and forwards exactly one
immutable commit. There is no guest-facing token, approval or arbitrary URL API.

## Provisioning and integration seams

Provision one `veg-publisher@<workspace>.service` per workspace. Receiver workspace IDs must be 1–17
lowercase ASCII letters/digits with interior hyphens only, keeping `veg-publisher-<workspace>`
within systemd’s portable 31-byte user-name limit. Its dedicated dynamic `veg-publisher-<workspace>`
user
owns `/var/lib/vegetableos-publisher-<workspace>` (systemd manages ownership).
Provision a bare staging repo and its private ledger there while the instance is
stopped. The repo is 0700, Git config 0600, owned by the instance's state owner.
The receiver config must use the namespace-visible real ledger path
`/var/lib/private/vegetableos-publisher-<workspace>/ledger/events.sqlite`, never the
`/var/lib/vegetableos-publisher-<workspace>` symlink. The ledger continues to reject every symlinked
ancestor. Provision and open this real path inside the instance namespace.
The root publication supervisor uses its separate root-owned fleet ledger; the
receiver's ledger stays owned by the instance user. Provision `receive.lock` inside
the staging repo as the instance user, mode 0600 before either command runs (neither creates it).
DynamicUser state uses systemd’s private state directory mapping; provision through that instance’s
namespace/ownership, not a guessed numeric UID.
Both commands lock that same file with a 60-second acquisition deadline. Never mount state,
keys or configuration in a VM. Use a separate repo, ledger and socket per workspace.
The service reads root-owned, non-secret 0644 configuration at
`/etc/vegetableos/publisher-receivers/<workspace>.json`, with root-owned non-writable ancestors.
Publication uses a separate root:root 0600 config (with `ledger` pointing to the
root-owned fleet ledger) and root:root 0600 signing key.
Provision a separate root-owned bare `publish_repo` outside the receiver’s state,
with root-owned, non-writable ancestors and contents. Its config must contain
exactly `[core]\n\tbare = true\n\trepositoryformatversion = 0\n`; no alternates.
The supervisor imports the trusted default and expected head into this repository.
Root never invokes Git on staging or reads its config. It snapshots only regular
loose/pack object files through no-follow directory handles (1 GiB charged cap, at least 4 KiB per file, at most 65,536 files),
excluding refs, config, hooks and alternates, into temporary root-owned state.
A fetch from that sanitized snapshot imports only the bound commit closure into
`publish_repo`, verifies its commit ID, and inspects/pushes there. Temporary snapshots live in a
private root-owned sibling directory (`publish_repo.with_extension("import")`), removed on return;
stale snapshots are cleaned at the next import while holding the receive lock. The empty private
parent may remain. Imports have a 60-second overall deadline, including chunked copies and Git
children. Fetch/transfer fsck is enabled; automatic GC and maintenance are disabled. All transport
configuration comes from this fixed root
config and command-line policy. The receiver must not own publication state.
The receive process never opens the key. Configuration fields:

```json
{
  "node": "node-01",
  "task": "task-01",
  "workspace": "workspace-01",
  "repo": "owner/repository",
  "default_branch": "master",
  "staging": "/var/lib/vegetableos-publisher-workspace-01/staging.git",
  "publish_repo": "/var/lib/vegetableos/publisher/workspace-01.git",
  "receive_hooks": "/usr/libexec/veg-publisher-hooks",
  "ledger": "/var/lib/private/vegetableos-publisher-workspace-01/ledger/events.sqlite",
  "remote": "https://github.com/owner/repository.git",
  "api_base": "https://api.github.com",
  "app_id": 1,
  "installation_id": 1,
  "key": "/etc/vegetableos/github/publisher-app.pem"
}
```

Publication config and key must be root:root 0600 regular files, with root-owned ancestors
not writable by anyone else. The executable pins the remote to the configured
GitHub repository and pins the API to `https://api.github.com`. The library
allows loopback HTTP and local repositories for integration tests only.
Installation tokens request only that repository and `contents: write`.
OpenSSL signs a ten-minute RS256 JWT; Git receives the installation token through
a child-only HTTP authorization header environment variable. Git's global/system
config, hooks, credential helpers from user config, redirects and inherited
credential environment are disabled. No token or response diagnostics are logged.

`image/systemd/veg-publisher@.service` is installed but disabled by preset. It
serves staging only, has AF_UNIX access only, and cannot publish to the network.
Enable it only after provisioning a single workspace's configuration and private
state. The unit uses per-instance DynamicUser state and ProtectProc=invisible, a syscall filter,
restart-on-failure and write access only to its own state.
Provision additional workspace instances explicitly; never share a staging
socket between tasks. The host supervisor executes publication separately.

**P3T4/P3T6 seam:** route a workspace's Git stream through its authenticated host
broker/proxy endpoint to only that workspace's private socket. The proxy must
select the socket from host workspace identity; it must not accept guest paths,
task identity, repository URLs or arbitrary host-port destinations. No extra
LAN/host listener is introduced here. A host transport can use the byte bridge
`veg-publisher connect SOCKET`; local tests use Git's `ext::` transport. This
bridge carries Git data only. Network exposure and live Codex remain gated on
containment-2; this task does not enable them.

The supervisor pins task/repo/workspace at task creation. It submits a binding
with `id`, `repo`, `branch`, `expected_head`, `new_head` and `payload_digest`.
`expected_head` is the remote head before publication, or forty zeroes for an
absent branch. `payload_digest` is SHA-256 of the compact JSON array
`[node, task, workspace, repo, branch, expected_head, new_head]` (`Binding::digest`).
The commit ID, not `payload_digest`, binds the content. The SHA-1 commit ID
binds the complete tree, parents and commit metadata; raw guest descriptions are
never trusted. Only SHA-1 repositories are supported. Full tag destinations use
`refs/tags/<tag>` in `branch` and always remain pending. Deletions use a zero
`new_head` and always remain pending.

Receives and publishes share a per-staging-repo lock. The ledger lock is held
only during replay check/consumption and appends, never during receives or network
operations. The supervisor refreshes the publication repository’s default ref and imports the
expected old head before submitting a binding. All policy checks use local objects
before minting a token; remote default and target heads must still match those
inspected heads before pushing. IDs are consumed
before network work, across all UTC days, even on failure or restart. A failure
requires a new binding ID and a fresh remote-head observation. A successful push
uses an exact force-with-lease after checking ancestry; no actual force update
is pre-authorised. A crash after GitHub accepts a push may leave only the consumed
record, so reconcile the remote before retrying. Network pushes have their own ten-minute deadline.
After any push error, the publisher checks the target with `ls-remote` before revoking the
still-valid token: the exact new head records `published`; every other result records `PolicyDenied`
with `outcome_unknown` and returns an explicit unknown-outcome error. This decision does not claim
that the remote was unchanged. Always re-observe the remote before issuing a new binding. Local
snapshots cannot undo it.

Immediately before Git push, the publisher re-checks only the two node panic
barrier files (`/var/lib/vegetableos/panic.json` and
`/run/vegetableos/panic-fallback`), not broker or nft state. Path-query errors
refuse publication. If both barrier writes fail, this re-check cannot detect
panic; total persistent-storage failure has the recovery limits documented in
[owner authorisation](../../docs/owner-authorisation.md). A push already in
progress cannot be recalled.

## Policy and ledger

Only the owning task's `agent/<task>` branch can pass automatically. Default and
other task branches, tags, deletion, non-fast-forward changes, workflow/action
paths (including renames), action manifests and action-reference changes remain
pending for an exact-operation passkey. A pending ledger row is never authority.
The root supervisor uses `veg-node approve publish ROOT_CONFIG FRESH_BINDING --prepare`,
then `--approval FILE`. The original pending binding ID remains consumed; the fresh ID
retains the exact operation digest. The node constructs and verifies the owner operation,
while `publish_authorized` preserves the publisher replay check and consumes approval before
external effects. Only then may the bound branch/tag/deletion/force/workflow-path change
proceed. Workflow safety inspection and remote-head checks still fail closed. This host-only
library callback is not exposed by the receiver or normal `veg-publisher publish` command.
See [owner authorisation](../../docs/owner-authorisation.md) for canonical fields and failure rules.

Both default-branch and new-head workflow YAML must have explicit job permissions. Agent/PR jobs
permit read/none and issue/PR comment writes only; broader writes require exact
default-branch/tag push filters only. Dispatch (including dispatch mixed with a privileged push
trigger) requires review-level permissions. OIDC is refused. Duplicate
keys, merge keys, unknown triggers/permissions, reusable workflows, local `uses: ./...` actions and checkout
without `persist-credentials: false` fail closed. Existing ordinary shell steps
are not sandboxed by this parser. GitHub rulesets restricting the App to agent
branches, default-branch PR requirements and read-only org token defaults remain
owner provisioning requirements; local workflow inspection cannot prove those
organization settings.

Validated bindings are trusted consumption records with the request ID and new head. Consumption,
remote results and deterministic decisions are trusted host facts using existing
closed rule codes. Malformed metadata is represented only by a host-computed
digest and safe reason code. `Ledger::publisher_request_seen` is the only shared
API addition; schema v4 adds backward-compatible optional binding fields and an
expression index for durable request lookup. There is exactly one final decision
per request; replay does not add a second decision. Tokens are revoked best effort
after every attempted publication, including errors.

Staging receives have a 256 MiB pack limit, a 60-second socket I/O timeout, a total 600-second deadline (configurable via
`receive_deadline_secs`), at most one ledger row per connection and 60 rows per
minute per workspace, and
service memory/process limits. Every Git child output is capped at 1 MiB; a cap
breach stays pending for new-head inspection; any default-tree violation is a PolicyDenied refusal,
never an approval request. Git inspection uses a 1 MiB big-file threshold and ordinary inspection
children have a 30-second deadline, import children share the overall 60-second import deadline, and
network pushes have a separate ten-minute deadline. All captured children use process-group
termination. Action changes use a name-only pickaxe query, never a full
expanded diff. Provision a staging filesystem quota and cleanup
policy before enabling live tasks; these are not substitutes for disk quotas.

## Local validation

`cargo test -p veg-publisher --test publish` is **IT publish**: native staging
receive-pack, local bare repositories, a loopback Git smart-HTTP/API stub, an
ephemeral synthetic signing key and synthetic token. It verifies the JWT signature
and host HTTP authorization, negative guards, durable replay and absence of the
token from staging config and exported ledger records. It uses Python 3, Git and
OpenSSL, never the GitHub API or a real App. Temporary artifacts are removed.

## Tenant publish requests

The tenant MCP writes one `Untrusted` `TenantRequest` observation, never an
`Approval` or a trusted `PublishBinding`. The hex body contains the guest's repo,
branch, expected head, new head and request; the ledger actor and task are derived
from the token. None of these guest parameters establishes a publisher binding.
The owner plane must join a complete, untruncated request against the publisher's
host-owned workspace/repo/branch/task binding and trusted staged new head before
creating a canonical pending operation. It must never list an untrusted observation
as an approval. Only the node-verified passkey over that canonical operation can
authorise publishing. The publisher's independent staging and binding checks remain
mandatory.

## Repository binding (#VOBP9T52)

On the hub's workspace row, **Connect repository** refreshes App discovery and
lists installed repositories. **Prepare repository approval** creates a node
operation; it does not enable anything. Review the repository ID, installation,
default branch, workspace and both configuration digests in Approvals, then use
the owner's passkey. The node repeats discovery before consuming the assertion
and refuses metadata, configuration, previous binding or workspace identity drift.
A different repository always needs a new explicit approval. Remote fleet nodes
cannot bind: the App signing key and publication supervisor belong to the hub.
Fleet and tenant MCP tools cannot bind or unbind.

Binding on a hub with the workspace pool automatically creates a node-owned
4 GiB thin LV `veg-workspaces/veg-publisher-<workspace>` tagged
`vegetableos.publisher`, formats only that newly created LV as ext4, and mounts
it at `/var/lib/private/vegetableos-publisher-<workspace>`. The approval binds
pool, LV, size and a random filesystem UUID. A generated escaped-path `.mount` unit uses
`/dev/veg-workspaces/veg-publisher-<workspace>` and is enabled for `local-fs.target`; both publisher
units require this mount. The root-private `storage-<workspace>.json` descriptor in the GitHub directory
is persisted and the existing control generator emits the mount unit and local-fs
wants link at boot/reload. The control sandbox permits device-mapper access; no device or credential is exposed to a guest.

On a hub without a pool, mount an empty dedicated persistent ext4, XFS or Btrfs
filesystem of at most 4 GiB at that path before preparing approval (remove an
empty `lost+found` if necessary). Its UUID is also bound. The initializer still
checks capacity inside its DynamicUser namespace on every receiver start. Automatic storage also checks mounted MAJ:MIN against the exact LV device, never just a filesystem UUID.
Missing, ambiguous, volatile or oversized filesystems fail closed.

Receiver LVs are outside Incus's `custom_` and `virtual-machines_` prefixes,
workspace deletion, snapshot and restore. They are never deleted by unbind.
Pool admission reserves their full virtual ceilings conservatively in addition
to allocated data; live pool data/metadata alerts include their allocations.
Thin space is shared, so this is admission headroom, not a physical reservation.
Destructive integration fixtures and pressure drills refuse retained receivers;
reinstall refuses any target VG containing their name or tag, even inactive.
Never use `incus storage delete workspaces` or remove the VG while retaining them.
Export ledgers and move their backups off the disk before any manual removal.

The node disables staging, initializes the root publication repository, writes
separate exact configs, validates them, runs daemon-reload, starts
`veg-publisher-init@<workspace>` to initialize state as the receiver, reloads
again so the generator can resolve the newly created state alias/staging directory,
and only then enables/starts `veg-publisher@<workspace>`. ExecStartPre repeats namespace,
capacity, staging and ledger validation on every receiver start. Neither unit
has network access. Unexpected orphan configs or repository state are refused,
never repaired or adopted. An interrupted apply leaves a durable `binding-<workspace>.pending.json` in
`/etc/vegetableos/github`; Canopy reports `needs recovery` / `apply_incomplete`.
The last committed binding remains intact. Unbind does not need a live VM and
is allowed during capture/restore barriers, but still requires an exact passkey.
Deletion refuses a bound or pending repository. Missing workspace bindings are
listed separately in Canopy for unbinding.

The public receiver config is root:root 0644 at
`/etc/vegetableos/publisher-receivers/<workspace>.json` (directory 0755).
The separate root:root 0600 publication config stays at
`/etc/vegetableos/publisher/<workspace>.json` (directory 0700), preserving the
control generator and publication approval paths' private-file checks.
`/var/lib/vegetableos/publisher/<workspace>.git` is root-owned 0700 with inert
config/lock 0600. The receiver's 0700 state and staging repository, 0600
config/lock and private ledger belong to systemd's receiver state owner; no
numeric DynamicUser UID is guessed. The namespace initializer uses the real
`/var/lib/private/...` path; ordinary staging uses systemd's alias. Publication
uses the existing root fleet ledger. All state and configuration stay on the host.

**Unbind repository** requires its own exact-operation passkey. It disables and
stops staging and preserves configs, repositories and ledgers. Workspace readiness
requires matching identity, exact validated configs, a validated publication
repository, and an enabled, active receiver. App creation/installation alone is
never workspace readiness. Readiness is exposed in owner start-work status and
the workspace row; it does not claim that a push has succeeded.

Direct guest transport and a Canopy publish button remain separate work. Use the
[host-mediated bundle fallback](../../docs/runbooks/codex-live.md): commit to
`agent/<task>` in the workspace, pull a bundle over the host Incus file channel,
import it as that receiver inside its namespace, then stage over the private
socket with `veg-publisher connect SOCKET`. Do not mount sockets, state, configs
or keys in guests. Publication remains a separate root
`veg-publisher publish CONFIG BINDING` operation. Immutable-commit, replay,
workflow, remote-head and exact-operation passkey guards all still apply.
Configure the [GitHub rulesets](../../docs/runbooks/github-org.md) before live
publication. An ordinary owning-task branch can pass automatically; protected
changes require a fresh exact publication approval. The App lacks workflows
permission, so GitHub can still reject an approved workflow change.


Canopy installs the signing key at `/etc/vegetableos/github/publisher-app.pem` and
public App metadata at `/etc/vegetableos/github/publisher-app.json` (root:root 0600,
directory 0700). Hosts using the old `/etc/vegetableos/publisher-app.pem` runbook
must migrate on the hub before using Canopy: move the key to the new location,
create metadata with `id`, `slug`, and
`permissions: {"contents":"write","metadata":"read"}`, and update publisher configuration.
Do not create a second App. Canopy detects the legacy key and shows migration guidance.

The App deliberately lacks the `workflows` permission. GitHub rejects pushes
touching `.github/workflows`. Refresh GitHub status explicitly after installation;
polling uses only the local redacted inventory and shows its age. A failed refresh
retains the last inventory and does not prove the credential is broken.

### Interrupted binding recovery (root on the hub)

1. Stop and disable `veg-publisher@NAME.service`. Back up the committed and pending
   binding JSON, both configs, publication repository, receiver filesystem and
   ledger exports. Do not print the App key or copy credentials into a guest.
2. Inspect `binding-NAME.pending.json` and the journal for the initializer,
   receiver and generated mount. Compare config bytes with the pending plan.
   Never overwrite differing config bytes: archive unexpected state first.
   A fresh passkey operation redoes discovery and all preconditions; equal fresh
   configs (or the exact previous configs during rebind) are accepted on retry.
3. If a first apply stopped before creating storage, fix the failed prerequisite,
   archive/remove the pending marker only after verifying no receiver is running,
   and prepare a fresh bind. Equal partial configs can remain. Archive a partial
   publication repository if no pending marker will remain.
4. If a new LV exists, **never rerun mkfs on it**. Verify its tag, thin pool, size
   and `blkid` UUID against the pending parameters. If formatted and intact,
   write/repair the root:root 0600 `storage-NAME.json` descriptor in
   `/etc/vegetableos/github` containing only `storage_pool`, `storage_lv`,
   `storage_bytes` and `storage_uuid` from the pending plan. Run daemon-reload,
   start the generated escaped-path `.mount` unit, and verify capacity. Save the pending `parameters` as a root:root 0600 committed binding
   with `enabled:false`, fsync the file and directory, then archive/remove pending.
   Prepare a fresh bind and approve with a passkey. For an unformatted/invalid
   partial LV, export any recoverable data and manually remove that exact LV and
   mount unit instead; never format or adopt an unexpected existing LV.
5. For failed rebind, retain the prior binding and storage UUID. Correct the mount
   or service failure, archive/remove pending after backup and retry with a fresh
   passkey; configs must equal either the old or freshly discovered exact plan.
   If neither matches, archive both configs and restore their exact prior bytes
   from the committed record before preparing. Never edit identity/digests to
   bypass drift. A failed unbind can be retried with a fresh unbind approval.
6. After success check both units and ledger coverage. Keep recovery backups.
   A local restore never reverses GitHub writes.

### Retention, same-name workspaces and upgrades

A recreated workspace name cannot adopt the old incarnation's receiver or ledger.
Unbind the old record (also available under missing workspaces), export the ledgers,
and archive the configs, binding/pending records, root publication repository and
receiver filesystem before preparing a binding for the replacement. After verifying
backups, an operator may stop/disable the receiver and its mount, unmount it, remove
its exact `storage-NAME.json` descriptor and run daemon-reload, and manually `lvremove veg-workspaces/veg-publisher-NAME`.
Never remove the pool/VG. For manual storage, release it using its original storage
procedure. No bind, unbind or workspace delete removes these retained artifacts.

Before upgrading a hand-provisioned receiver, stop it and back up configs/ledgers.
Move its public receiver config to `/etc/vegetableos/publisher-receivers/NAME.json`
(root:root 0644, parent 0755). Keep the separate publication config under
`/etc/vegetableos/publisher/NAME.json` (root:root 0600, parent 0700). Update its receiver
ledger to the real private state path, verify its bounded UUID mount and run
`systemctl daemon-reload`. Confirm ledger export includes it before removing the old
copy. Do not blindly move a private config into the public directory: first separate
receiver/publication roles per this README. Canopy refuses unknown leftovers; archive
and reprovision them under a fresh passkey instead of silently adopting them.
