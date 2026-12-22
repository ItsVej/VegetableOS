# Fleet updates

Decision 54 defines the update policy. In Canopy's **Updates** card, review the
release, the selected machines and the running workspaces the restarts will stop,
then choose **Update**. Canopy prepares the approval and asks for your passkey in
place. Before signing, the browser checks that the operation names exactly the
selected machines and the release, image and manifest digests it showed. The
Approvals page remains the fallback for another device. One passkey assertion
covers that exact batch. Each node checks
its own pinned owner, origin, RP ID hash, expiry and single-use operation before
staging. An owner session or fleet MCP cannot authorize an OS update.

Nodes verify the detached Ed25519 release signature using [pinned release
keys](../releases/keys.json), which pin the owner's production key (decision 61). With an empty
list, OS checks and staging refuse with **no release key pinned yet**. Keys are provisioned through the
[signed release procedure](releases.md). A local source never bypasses verification.

The default source is
`https://github.com/ItsVej/VegetableOS/releases/latest/download`. Local root may
set `/etc/vegetableos/update-source` to another HTTPS asset directory, a directory
containing `manifest.json` and `manifest.json.sig`, or a manifest file (with its
`.sig` sidecar). Keep the source root-owned and not writable by guests or the hub.
Offline benches use the same format and pinned production keys. Test keys belong
only in hermetic fixtures, never in production pins.

While the repository is private (decision 62, until beta exit) the default GitHub
Releases source returns 404 to unauthenticated requests, so `veg update` and the node
update check fail with "release download failed". Put the signed `manifest.json`
and `manifest.json.sig` in a root-owned local directory on the hub and point
`/etc/vegetableos/update-source` (or `VEG_RELEASE_SOURCE` for the CLI) at it.
Verification against the pinned key is identical for every source.

**No downgrades:** the target digest must differ from the booted digest. When a verified signed release exactly matches the booted image, the node saves `{tag, image_digest, created}` in root-owned, mode-0600, atomically written and fsynced `/var/lib/vegetableos/installed-release.json`. It also records a verified matching release after a healthy update. Guests and the hub cannot supply this record. Checks retry recording on the next idle check if a workspace or update operation holds the node lock. A recording failure after a healthy update is recorded as a warning without leaving health pending. A valid signed tag for the same booted image can repair a malformed recorded tag; otherwise malformed tags refuse. For that booted digest, only a strictly greater signed `v`-prefixed SemVer 2.0 tag is an update (numeric prerelease identifiers compare numerically; build metadata has no precedence). Invalid tags refuse. A republished tag for the same image cannot lower its recorded version. Without a matching record, manually deployed bench images retain the fallback: signed manifest `created` must be later than the booted image build timestamp; missing or malformed times refuse. Offer, approval consumption (before spending the assertion), and stage all enforce the same rule. Canopy shows the refusal reason, including unavailable image time, instead of silently claiming the machine is up to date (#VOBP9T88).

**From 0.1.0-beta.23 or older:** the hub of those releases can hang in the middle of an
update. Update the hub itself once over SSH. The new hub then updates the other machines from
Canopy as usual. First:

- Thaw the hub if it is frosted. The commands below would let its workspaces go.
- Stop Windows workspaces on the hub in Canopy, again if it is refused, and start them afterwards.
  Windows can need longer to shut down than the 30 seconds it gets here.
- Run `sudo jq .pending_health /var/lib/vegetableos/update.json`. If it says `true`, an earlier
  update of the hub stopped half way. Install the version it names in `.target.image_digest`: the
  health check goes back from any other.

Then, with the 64 characters after `sha256:` in `image.digest` of the signed manifest:

```sh
sudo bootc switch ghcr.io/itsvej/vegetableos@sha256:DIGEST
sudo incus admin shutdown --force && sudo systemctl reboot
```

Those releases cut their workspaces off at a restart. The second line lets the hub's own
workspaces shut down first; the new version starts them again. This one start
has no automatic way back. `sudo bootc rollback` and another restart return to the old version.

Only the manifest's registry reference with `@sha256:…` is passed to `bootc switch`.
Tags are never upgrade inputs. Stage persists a durable pending-health marker before bootc can create a deployment, and does not reboot. Apply stops workspace task
bindings and cleanly stops VMs, then
reboots through a fixed root service.

**A new version gets one start.** bootc writes its boot entry at shutdown. Right
after that `veg-node update-trial` keeps the old version as the boot default and
lets the new one start once. Whatever goes wrong next, a kernel panic, a hang you
end with the power button, or a failed check, the following start is the old
version. A machine that cannot load the new kernel, fails before systemd takes
over, ends in emergency mode or is not up after half an hour restarts by itself.

`vegetableos-update-health.service` makes the new version permanent. For up to ten
minutes it waits until the machine runs the approved digest, its own services are
up (on the hub, the hub too, which reports ready only after checking itself), and
the hub accepts this machine. That must hold for a full minute. If it does not, the
machine restarts into the old version, records `rolled_back` and starts the
workspaces the update stopped. A good version also goes back when the hub or the
network is down for those ten minutes: approve it again afterwards. An unapproved boot has no pending-health marker and
cannot trigger this recovery flow. Updating from a release without this mechanism
still rolls back a version that starts but fails its checks; one that cannot start
at all needs the previous entry picked in the boot menu. No update repartitions disks or installs Homebrew on the host.

Three rare cases still need you at the machine, to end a hang or pick the previous
entry in the boot menu: a kernel that hangs before systemd starts the hardware
watchdog (or on a PC without one), power lost in the seconds between bootc writing the new entry and
`update-trial`, and firmware that refuses to store the boot default. The last one
shows in the journal as `veg-node: update-trial`.

The OS update revokes running workspace bindings. Apply records the workspaces
it stops, including Windows workspaces, in the update record. On every boot,
`vegetableos-update-resume.service` runs after the health check. Once health has
recorded a healthy boot or a completed rollback, it starts each recorded workspace
once through the owner start path, which issues a fresh binding. The same start
checks apply: a workspace needing an explicit configuration upgrade, a paused
task, a frozen machine or changed isolation stays stopped. The record's
`restarted` map holds each result (`pending` until its start finishes), and
Canopy's **Updates** card lists every workspace that did not start. An unhealthy
machine starts nothing. A rollback to an image that predates this service leaves
its workspaces stopped. Existing task pauses still require passkey approval on
the machine's sheet, under Frost and thaw.

If rolling back to a version that predates Windows instruction delivery, stop
the Windows workspace and detach its context disc on the node with
`sudo incus config device remove VM context` before starting it again. Keep the
context volume so the node can reuse it after upgrading.

The hub stages all selected nodes, applies one at a time and waits for health;
it updates itself last. A download may take up to five hours, survives short
interruptions and leaves workspaces alone. If it fails in the end, nothing has
changed on that machine: approve the update again. Rollback, failure or timeout stops further nodes.
Node update state is durable. The hub saves its rollout record (IDs, digests,
epoch-second phase times and fixed reasons, never an assertion) to
`/var/lib/vegetableos-hub/update-rollout.json`. `GET /owner/updates/progress`
returns it without contacting any machine, so Canopy can poll it every two
seconds for its progress bar. While the hub restarts itself the record stays
`restarting_hub`; afterwards the hub reads its own local outcome and records
`applied` or `failed`. A record left mid-rollout by a hub service restart loads
as `interrupted`: inspect every machine before requesting another update.
Never automatically replay an ambiguous operation.

Before the passkey, each machine's update check reports advisory `preflight`
blockers (a frozen or transitioning workspace, the safety switch) and the running
workspaces that will stop. Preparing refuses a blocked machine, a running rollout
or a release disagreement with a short reason. A new request replaces an unsigned
pending one. Fixed node refusals reach the owner through the relay; other node
output collapses to a generic line.

A rollout that stops after a machine staged the release (for example, the apply
found a frozen workspace or the hub lost the orchestration) leaves that
deployment waiting with `pending_health`. A fresh owner approval, of the same release
or a newer one, removes it and downloads the approved one. Apply waits
up to 20 seconds for the node lifecycle lock instead of refusing on contention with a
periodic job. A machine
left `restarting` because its apply unit never ran is cleared by its next boot's
health check; the hub gives up on it after its health wait.
The [fleet drills](dev-bench.md) run staging, health checks and rollback on real
bootc machines in KVM.

In Canopy, open a workspace’s **Settings → Replace system disk** and confirm.
This is maintenance and recovery, separate from routine agent CLI updates, which
run inside the workspace with each CLI's own update command. If the machine
refuses, Canopy shows its reason. This template refresh moves that workspace to the
release's signed workspace template. Format 3 adds an optional-in-older-formats
`workspace_template` object containing `version` and an immutable Incus image
`digest` (`sha256:…`); formats 1 and 2 remain verifiable and report that no
workspace template is available. Pass a JSON object with these two fields to `cargo xtask release manifest`
with `--workspace-template PATH` to include it before signing.
Member machines install the hub's imported copy of this alias automatically and
check its size and SHA-256. Refresh still requires that copy's Incus fingerprint
to match the signed digest. Import the signed image on the hub before refreshing;
the update never follows an image alias or downloads through a guest egress route. The template version must match the node's supported
configuration version; update VegetableOS first when necessary. Template 3.6.1
refreshes existing 3.2.0, 3.3.0, 3.4.0, 3.5.0, 3.5.1 and 3.6.0 workspaces through this path once the node supports
`ubuntu-26.04-3.6.1` and that exact signed fingerprint is imported. This installs
the workspace-peer MCP tools, Pi 0.84.1 and the broker-backed coding client configurations.

A checkpoint snapshot comes first. The existing explicit template-upgrade path
validates isolation and records snapshot compatibility, then Incus refreshes only
the root disk from a stopped, networkless instance of the signed fingerprint.
The copy uses `instance_only` to preserve existing checkpoint snapshots; direct
Incus rebuild cannot run while snapshots exist. The separately attached `/workspace`
data disk, its size, and the VM's isolation configuration stay intact. The
workspace stays stopped after refresh. An interrupted root refresh leaves a durable
marker that blocks startup; inspect the checkpoint and root image before recovery.
Active task bindings refuse unless explicitly forced through the API, even when
the VM is stopped. Forced refresh pauses broker tasks before stopping the VM.
Checkpoint failure blocks the root refresh. Results are reported per workspace.

Template moves retain the same egress and credentials and require no passkey;
the existing metadata-upgrade path requires none. The template deliberately
removes apt sources and has no Homebrew. No in-guest apt/brew upgrade runs and no
update widens egress or adds repositories or credentials. Brew is future work only
if the agent toolkit adds it. Restore covers local disk only and cannot undo
pushes, messages or spend.

`veg update --check` reads the fleet plan through `VEG_HUB_URL` (the HTTPS dashboard
origin). `--os-only` prepares an OS approval and prints the dashboard link;
`--workspaces-only` selects workspace maintenance. `--yes` never authorizes OS
changes. Owner HTTP authentication is still required; if the CLI cannot reach an
authenticated owner API, use the dashboard. The optional `VEG_OWNER_COOKIE_FILE` supplies the already authenticated owner browser session cookies as one Cookie header from a private 0600 file owned by the calling user. Keep it on the owner computer or node only; never put it in a workspace, source checkout or ledger. Expired sessions must be renewed through dashboard sign-in. `--self` verifies the configured release
(`VEG_RELEASE_SOURCE`, default as above). Format-1 manifests list no CLI artifact, so the CLI explains that limitation. Format 2 may list platform binaries with signed sizes, SHA-256 digests and release asset URLs. Self-update verifies the chosen artifact before atomically replacing the binary, and refuses a release that is older than the running one; absent platforms leave it intact.

## Approval timing and failure recovery

An assertion expires 900 seconds after the request is issued, including owner
review time. The hub first asks **every** selected node in parallel to verify and consume it;
no image pull or staging starts until all nodes accept. Release verification and
local approval consumption happen in this phase; they must finish before expiry.
If expiry occurs mid-batch or any node refuses, nothing is staged. The hub sends undo to the nodes that consumed, clearing their approval. Request a fresh
approval; consumed assertions are never retried. Staging and rolling apply may
continue after expiry because authorization was already consumed on every node.

After all nodes consume, the approval POST returns with `state=staging`.
A spawned task owns staging, undo and rolling apply, independently of the HTTP
connection. The progress route exposes the rollout record; the Updates plan
still embeds it as `result.rollout` beside each node's durable `progress`.
`update-status` reports a node's stored failure as `last_error`, because the
relay treats a top-level `error` as a refused command.
Stage failures undo every attempted node in reverse order, including the failing
node whose reply might be lost. Apply failure, failed/rolled-back health and the
40-minute wait timeout undo every remaining staged node in reverse order.
A node whose apply was attempted is excluded because reboot may be in flight.
Nodes already on the target release are refused before approval consumption.

**Undo after the download.** `bootc delete-deployment <verity>` removes the staged
version, so the next restart keeps the running one. bootc hides that command from its
help; `bootc rollback` would also change the boot order. The same command removes a
version that the machine went back from before that release is downloaded again: its old
copy would bring back the `/etc` of its first start. `undo_failed` means that bootc could
not remove the version; it can then still get its one start at the next restart.

The inbox removes failed requests and drops expired OS-update entries. Only an
`os-update` operation for node `batch` and target `fleet` is a batch request.

## Live hardware evidence still required

- Prove Incus refresh preserves existing root snapshots (including the new
  checkpoint), devices and configuration, and refreshes a 15 GiB source onto
  the existing root. Hermetic request-body assertions do not prove these semantics.
- Exercise CLI and browser approval against a deployed owner API.
