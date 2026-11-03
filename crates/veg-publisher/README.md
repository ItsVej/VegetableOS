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
`/etc/vegetableos/publisher/<workspace>.json`, with root-owned non-writable ancestors.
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
