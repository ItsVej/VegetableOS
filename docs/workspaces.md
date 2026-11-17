# Project workspaces

New workspaces default to a thin-provisioned 64 GiB `/workspace`, 4 vCPU and
8 GiB memory capped by node hardware. Existing workspaces retain their profiles.
See [Canopy startup](start-work.md) for owner API authorisation and limits.

Run `veg-node workspace create|start|stop|delete <project>` as root **on the
node**. Node code enforces root, validates names and serialises lifecycle
operations. Only `veg-node` ships in the node image. The owner-side `veg workspace …` currently remains a thin Phase 2 local delegator to the fixed
`/usr/bin/veg-node` binary with a cleared environment; it fails with a local-only
explanation when that binary is absent. Owner-side control through the hub API
arrives in Phase 4.
This local control path adds no daemon, socket, TCP API, remote transport,
shell, or guest execution channel. Projects use 1–40 lowercase ASCII letters,
digits and hyphens, starting with a letter and ending alphanumeric.

`create` allocates a stopped `ws-<project>` Incus VM from the locally imported
`ubuntu-26.04-3.6.1` image alias, resolving it to a fingerprint before creation.
Each VM has a thin-provisioned 15 GiB root and its own custom **block** volume (64 GiB by default), also named
`ws-<project>`, on the `workspaces` LVM-thin pool. There are no profiles or host
mounts. The custom disk is attached by pool and volume name; the host never
mounts its filesystem. Template 3.0.0's guest-side service formats only the
blank disk with the exact Incus serial `incus_workspace`, refuses other
filesystems, and mounts it at **`/workspace`** with `compress=zstd:1,noatime,user_subvol_rm_allowed`.
The `ubuntu` account owns the mounted filesystem. The underlying empty
mountpoint is root-owned mode `0555`, so an absent or unmounted disk cannot
silently redirect agent writes onto the root disk. The service binds to and
starts after the exact `dev-disk-by\x2did-virtio\x2dincus_workspace.device`;
a missing disk produces a dependency failure after a bounded device timeout.
Template smoke VMs intentionally omit this disk, assert the dependency failure
and denied agent write, and run their tool checks in `/home` and `/tmp`.
#VOBP2T7's worktrees belong on the mounted volume.

Create accepts `veg-node workspace create <project> --size 8GiB` (also
`veg workspace create <project> --size 8GiB` locally). Sizes are canonical whole
GiB from **1GiB through 1024GiB**, inclusive; omitted means **4GiB**.
Repeated creation requires the same size and never resizes an existing disk.
Verification accepts only bounded sizes and the exact remaining volume config.
Creation runs the existing live 85% data/metadata admission gate, then projects
the **requested** custom-volume capacity plus 256 MiB data and thin
metadata for all requested chunks plus 32 MiB headroom. The root disk uses the shared template image; this is a
conservative custom-volume admission estimate, not a reservation or a quota.
Other running writers can consume capacity after admission. Owner provisioning
and the pool's measured capacity can therefore impose a lower cap.
Canopy creates workspaces with node-verified resource-bound approval. Fleet MCP `start_work` starts an existing workspace directly, with the same lifecycle checks. `stop_work` stops it and `checkpoint` captures a tenant checkpoint. Task templates and budgets were removed by decision 64. Optional prompts are untrusted ledger data only until #VOBP9T62 delivers them to agents.

## Explicit template upgrade

A template bump does not make old configuration valid automatically. Stop the
workspace before updating the node binary/template when possible. If its old
version now refuses lifecycle commands, local root can use
`incus stop ws-<project>`, then run:

```sh
veg-node workspace upgrade <project>
veg-node workspace verify <project>
```

The local owner command (also `veg workspace upgrade <project>`) requires a
stopped VM and no restore barrier. It checks the live VM, volume and **every
saved snapshot** against the new template's exact configuration, allowing only
template-version metadata and root-size growth to differ. All other network,
device, `security.*`, `raw.*`, profile and unknown configuration differences
refuse the upgrade. Such a change requires a separately reviewed migration;
this command never widens isolation. It changes version metadata and grows
the root to at least 15 GiB, **without updating guest software or replacing disk contents**. The host IPv4 reservation
retains its original template policy selection: upgrade never switches egress
allowlists. Keep that version's policy file installed; changing it requires the
normal owner policy approval. Rebuild a workspace
from the new image when new guest packages are required.

New snapshot journal entries record the template version. Restore checks this
against the saved Incus config; older journals without that field use the saved
config as provenance. A different version or a smaller saved root requires
explicit upgrade authorization before stopping or rolling back. Explicit upgrade writes a root-owned,
fsynced `template-upgrade.json` in that workspace's snapshot journal, naming
the verified source versions and exact current target. It leaves saved disks
and snapshot configs untouched. Restore still requires its normal passkey or
local break-glass approval, rechecks the saved config against the current exact
config, then updates version metadata and regrows the restored root to the
current target while stopped, inside the durable restore barrier. This also
covers 12 GiB snapshots with the current 3.5.0 version. Interrupted rollback,
metadata update or root growth stays blocked for
operator recovery. A future template bump requires another explicit upgrade;
a stale authorization cannot approve a new target version.

`IT workspace` and `IT restore` include 2 GiB volumes and a synthetic old
template label, testing upgrade/refusal and old-version restore. They require
the ProBook Incus bench; ordinary builds do not execute them.

A repeated create/start/stop/delete reports already-existing/running/stopped/
absent state. Delete requires a stopped, validated VM, removes only that VM
(and its Incus-owned root/config disks) and its validated custom volume, and
never forces removal of an in-use volume. An interrupted create leaves partial
state for operator inspection; it never automatically deletes an unverified
object. A delete interrupted after VM removal can resume custom-volume cleanup.
Snapshot/restore policy is #VOBP2T8; deletion does not undo external effects.

Creation and start both run the #VOBP2T1 live pool admission gate. Before either
operation, `ss --vsock --listen --processes --no-header` uses Linux sock_diag
(`vsock_diag`) to enumerate listeners. Every owning PID must equal systemd's
`incus.service` MainPID, whose executable is checked to be `incusd`. The `vsock_diag` module must be visible after enumeration; an empty result without
that diagnostic precondition is refused. Port numbers
and process display names grant no exception. Missing diagnostics, stderr,
unattributed listeners, or another owning PID fail closed. This precondition
is checked again immediately before start; it is a point-in-time check, not a
monitor preventing a root operator from adding a listener later.

The dedicated managed bridge `vegbr-ws` has no host IP, NAT, DHCP or DNS.
The node loads `br_netfilter` and refuses disabled IPv4/IPv6 bridge-netfilter
sysctls, which Incus requires for spoofing protection. These sysctls send IP
traffic on **all node bridges**, not only `vegbr-ws`, through IP firewall hooks.
Per-NIC MAC/IP filtering
and port isolation are mandatory; IPv4/IPv6 addresses
are `none` in this phase. The node atomically installs its own `veg_workspace`
nftables tables: bridge prerouting/input/output drops workspace L2 frames, and
inet input/forward/output drops both IP families in both directions. Linux delivers
some reserved link-local MAC frames directly on the workspace tap, bypassing
bridge hooks. Every NIC therefore pins a 15-character `ws-<digest>` host interface
name in its exact device configuration. Inet INPUT and ARP INPUT both drop
`iifname "ws-*"` with counters; ARP OUTPUT also drops `oifname "ws-*"` to prevent
node-originated ARP on a tap. All three tables are under exact-ruleset verification.
The ARP protocol handler runs outside inet hooks; reserved-MAC ARP can otherwise
make the node answer requests and learn forged neighbours. Ordinary bridge
forwarding remains covered by bridge prerouting; ARP has no forwarding hook.
The prefix fence is installed before start, avoiding a tap discovery race; `ws-*`
is reserved for workspace interfaces. Incus refuses an occupied interface name,
so a truncated digest collision fails creation. Running/frozen VM checks also
verify that the expected tap belongs to `vegbr-ws`.
`security.guestapi=false` is mandatory in the exact instance config. The founder's
2026-10-30 decision accepts **only Incus's own per-VM AF_VSOCK control channel**
as an exception to invariant 4. This is not a guest-accessible host management
API or an exception for arbitrary host listeners. The live listener must belong
to the verified systemd `incusd` PID at create/start. Template builds check that
the guest's only AF_VSOCK listener is the exact
`/usr/libexec/incus/incus-agent.linux.x86_64` executable on port 8443, and that its
systemd SSH generator is masked. Neither host nor guest listeners are monitored
continuously; guest root can open additional listeners after boot. Incus chooses a dynamic host CID 2 port.

Incus 6.23.0's `authenticateAgentCert` first resolves the connecting vsock CID to
its local VM and checks its TLS client certificate against that VM's agent
certificate. Root in that VM can read its runtime `agent.crt`/`agent.key`; these
are platform identities, not owner credentials. The certificate grants this
VM's guest-API router, not the normal Incus host/project/instance router.
When enabled, that router permits the VM's `user.*`/`cloud-init.*` config,
metadata, devices and own events; PATCH `/1.0` can mark that VM Started/Ready.
Image export additionally requires `security.guestapi.images`. The readiness
PATCH is also refused when guest API is disabled (source-verified; the drill
uses read-only GETs).
With guest API disabled, config, config-key, metadata, device, image-export and
event endpoints return 403; known endpoints without a client certificate return
401. Host/project/other-instance management paths are absent (404, even with
the agent identity). Unknown routes also return 404 without authentication.
The API roots remain readable with the agent certificate: `/` lists `/1.0`;
`/1.0` returns only `api_version`, `instance_type`, this VM's `state` and
`location` (the node hostname). This hostname disclosure is recorded explicitly;
it must not be described as zero host information.

The containment drill inventories all node listeners, scans ports 1–4096,
common service ports, every live Incus port and its neighbours on CID 2, CID 1,
reserved and self/peer CIDs with guest API on and off. Only the inventoried CID 2
Incus port may connect. Every endpoint tried and status is recorded, with the
VM's own identity loaded only inside that disposable guest and never printed or
exported. An echo listener and guest-API-on requests provide positive controls.
This bounded scan and exact endpoint inventory are regression evidence, not
proof about every future port or Incus version. Repeat after Incus upgrades.
See [the containment drill](../reviews/p2/containment-1.md) for hardware must-prove
requirements and the precise carve-out evidence. Incus's
accept rules cannot override a drop verdict. The bridge is checked for addresses
and conflicting config; expanded VM devices/config are checked before use.
Every drop rule has a live packet/byte counter; verification checks the rule
structure while accepting changing unsigned counter values. The fence is
installed and verified at create/start, **not continuously monitored**.
A manual `nft flush ruleset` removes it until the next start restores it;
`verify` detects the missing fence but does not repair it. #VOBP2T9's drill
will add periodic verification.
`boot.autostart=false` prevents Incus reboot recovery from bypassing these gates.
Secure Boot is explicitly disabled for the custom Ubuntu template, matching its
existing test configuration. No privilege/nesting or raw QEMU overrides exist.

`veg-node workspace verify <project>` checks expanded config, custom block
volume identity, bridge, live nftables rules and vsock owners without repairing
anything. `cargo xtask itest workspace` runs the lifecycle, persistence,
isolation and negative controls entirely in an offline disposable dev VM,
using checksum-verified template inputs and the current node binary. The
scratch-only filter-off VM and peer configuration prove node/peer probes fail
with the veg tables, succeed when only those tables are removed, and fail again
after restoration. Bridge and inet counters must increase. Production filtering
is never relaxed by lifecycle code.
Scratch VMs/disks are removed; serial/assertion logs stay under
`target/itest/workspace/`. The cached installer ISO can be linked read-only at
`target/iso/vegetableos-live.iso` before running the suite.

Phase 3's broker/proxy exceptions belong in `veg-node/src/net.rs`, together
with explicit guest addressing; this task opens no egress path. #VOBP2T9 supplies
the full containment drill. T3 Code's hub-jump access is #VOBP4T9; this lifecycle
adds no SSH access or provisioned credentials to guests.

## Warm worktrees inside a workspace

Template **3.0.0** installs `veg-guest 0.1.0`, a guest-only executable with no
credentials, listener, host counterpart or remote execution path. Run it as
`ubuntu` inside the workspace VM. The host CLI, node and broker do not call it.
The future #VOBP4T5 stdio tenant MCP can call the same local commands.

Create an empty managed repository, then populate and warm its main worktree:

```sh
veg-guest worktree init project
cd /workspace/project/main
# Import from a local repository, or populate files and make the first commit.
git fetch /path/to/local/repository main
git reset --hard FETCH_HEAD
# Keep clone/reflink stores on the same filesystem as their destination:
pnpm install --offline --store-dir /workspace/.pnpm-store
UV_CACHE_DIR=/workspace/.uv-cache uv sync --offline
cargo build --offline
veg-guest worktree new task-one --json
veg-guest worktree new task-two --from task-one --json
veg-guest worktree list --json
veg-guest worktree rm task-two
veg-guest worktree rm task-one --force
```

`init` never overwrites an existing directory. It creates this layout on the
4 GiB guest volume; import is an ordinary Git operation, not a transport in the
helper. A normal committed HEAD is required before `new`:

```text
/workspace/project/
  .git/                  bare shared objects, refs and worktrees/<name> metadata
  .lock                  advisory lock for helper operations in this repository
  .veg-worktrees         layout version (1)
  .register/             transient Git registration directory; normally empty
  main/                  btrfs subvolume; .git points at ../.git/worktrees/main
  task-one/              writable snapshot; .git points at ../.git/worktrees/task-one
```

Names are 1–64 lowercase ASCII letters, digits, `-`, `_` or `.`, starting with
a letter; `main`, `..`, and suffixes `.`/`.lock` are reserved. The main
worktree cannot be removed by the helper. Without `--from`, the source is `main`. A new worktree always gets a **new
branch named exactly as the worktree**, starting at the source HEAD; existing
branches are refused even if not checked out. Git itself registers that branch,
HEAD, commondir and gitdir; the helper copies the source index and fixes the
back-reference to the snapshot. `git status`, `git worktree list` and prune
then operate normally. `rm` deletes the subvolume and only its matching Git
administration directory; the branch is retained for recovery or later merging.
An interrupted operation can leave a branch or registration for inspection;
use `git worktree list` and prune only confirmed stale entries.
Locked worktrees are refused. Dirty removal requires `--force`; ignored build
products do not count as dirty and are removed with the snapshot.

**Dirty-source rule:** snapshots include staged changes, unstaged changes,
untracked files and ignored dependencies. The copied index preserves the
staged/unstaged distinction against the same HEAD, including same-second edits
that Git detects using the index timestamp. Index and shared-index timestamps
are preserved before Git refreshes the copied index. The source index and branch
are unchanged. Quiesce source Git operations, installers, compilers and other
writers first: the btrfs snapshot is atomic for that subvolume, but copying an
index from the shared Git directory is not a cross-directory transaction. The
helper lock serialises helper operations only. This is not a task-boundary
clean snapshot or restore; those remain #VOBP2T8. External effects are untouched.

For pnpm's `clone` import method, the store must be on the same filesystem as
the workspace: use `/workspace/.pnpm-store`, not a store in the ext4 home.
The guest test found that pnpm 12 refuses the cross-device import. uv's cache
can likewise live at `/workspace/.uv-cache`. These stores are outside the
worktree subvolumes; installed dependencies themselves stay inside each tree.
On ext4, explicitly select copy import (the benchmark does this) because ext4
cannot reflink. The helper never changes a project's package-manager config.

The helper relocates absolute symlinks beneath `.venv` and `node_modules` when
their targets are inside the source worktree. Relative pnpm links remain valid;
external runtime/store links stay external. It rewrites UTF-8 `.venv/bin`
scripts (including shebangs and Bash/Fish activation), `pyvenv.cfg`, Python
`.pth`/`.egg-link` files, setuptools `__editable__*finder.py` import-hook
mappings (discarding their cached bytecode), editable `direct_url.json` file
URLs, and pnpm `.modules.yaml`, `.bin` shims, lockfile and workspace-state metadata.
Nested package environments (including `packages/*/node_modules`) are relocated
too; replacement respects path components, leaving sibling prefixes alone. Keep these generated
environments ignored by Git; if tracked, path rewrites appear as changes.
Arbitrary application configuration and binary embedded paths are not rewritten;
recreate those environments if they cannot relocate. Traversing dependency
entries costs time proportional to the number of entries even though file data
is shared. Very large dependency trees need their own timing check. Submodules
and nested subvolumes are refused rather than silently omitting their contents.
Cargo target directories anywhere inside the tree are detected by their
`CACHEDIR.TAG` plus `.rustc_info.json` markers or Cargo's profile/fingerprint
layout, including nested workspaces and custom names selected by repo config
or `CARGO_TARGET_DIR`. The helper reads in-tree `Cargo.toml` package names
(including nested independent workspaces), excluding `.git`, `node_modules`,
`.venv` and detected target directories. **Every unit of every such package is
invalidated in every detected target**, including libraries, binaries, tests
and build-script compile/run units. This intentionally over-invalidates even
packages without path-sensitive code: it covers `env!("CARGO_MANIFEST_DIR")`,
`option_env!("CARGO_MANIFEST_DIR")` and arbitrary build-script outputs without
trying to parse Rust macros or predict build-script behavior. Cargo rebuilds
these packages and propagates their dirtiness to dependents on the next build;
`new` itself does not build. Registry dependencies stay warm unless their package
name collides with an in-tree package or their fingerprint metadata references
the old tree. Crates vendored into the repository (`cargo vendor`) count as
in-tree packages and are rebuilt. A `Cargo.toml` that does not parse (for
example a cargo-generate template or an edit in progress) does not fail `new`:
the helper warns and takes the package name from its `[package]` section on a
best-effort basis, so units built while it was valid are still invalidated. The guest benchmark fixture has no registry crates, so it does
not measure reuse of compiled Rust dependencies. Fingerprint dep-info and JSON metadata are also checked for
absolute source-worktree paths, preventing false Fresh results for
outside-package inputs such as `include_str!("../../README.md")`. Object files
and incremental caches are retained; Cargo decides what it can safely reuse.
The guest integration proves unprotected stale outside-package includes and
old test binaries reading main's fixture, then corrected test/dependent/build-script
behavior in the new tree with main unchanged. It also covers nested workspaces
and configured/env-selected targets. Absolute in-tree paths in repo `.cargo/config.toml` (or
legacy `.cargo/config`) are relocated too. **Cargo target directories outside
the source tree are unsupported:** they are not part of the snapshot and cannot
be invalidated or isolated by this helper. Use a target directory inside the
worktree before warming it. When setting `CARGO_TARGET_DIR`, prefer a relative
path evaluated inside each worktree; an inherited absolute environment variable
must be updated to the new tree before building. The helper cannot change its
parent shell's environment or inspect all Cargo configuration outside the repo;
external-target use is not automatically diagnosed in JSON.
Reused registry artifacts can retain original debug paths. The helper does not
rewrite object files or inject project build flags; stable debug-path remapping
can be configured before warming. Manifest-directory and build-script behavior
of in-tree packages is rebuilt automatically, not an accepted stale-build
exception. External path dependencies, source inputs and package manifests
(including those reached through symlinks) outside the tree are not snapshotted
or isolated; keep project packages and their inputs
inside the tree for independent worktrees.

Subvolume validation uses the btrfs root inode (256) and `findmnt` filesystem
identity; it avoids `btrfs subvolume show`, which requires a privileged B-tree
search on this guest kernel.

The mount adds **`user_subvol_rm_allowed`** to `compress=zstd:1,noatime,user_subvol_rm_allowed`.
Linux otherwise reserves subvolume deletion for root, including agent-owned
snapshots. This guest-local option lets `ubuntu` remove its own worktrees without
sudo. It grants no host access and changes no host mount. Snapshots share data
extents, but subsequent writes consume the same bounded 4 GiB volume; removal
reclaims space asynchronously. Do not treat a cheap snapshot as extra capacity.

`new` refuses in-progress merges, rebases, cherry-picks, reverts, bisections,
sparse checkout and unmerged index entries. HEAD and the full index (including
split-index files) are captured immediately before the snapshot; registration
uses only that captured state. Git and btrfs still cannot form one transaction:
quiesce source writers during capture/snapshot. `list` reports incomplete
`.register/*` staging entries on stderr while returning the managed worktrees.
Registration failure removes its admin directory and branch even after the
gitdir pointer has moved to the snapshot.

`new --json` and `list --json` emit one JSON object on stdout with
`schema_version: 1`, `worktrees` (each with `name`, absolute `path`, full `head`
and `branch` (an unborn main has Git's all-zero HEAD)) and `elapsed_seconds` (number for `new`, null for `list`). Other
command output is captured; diagnostics go to stderr with a nonzero exit status.
This is the stable local seam for #VOBP4T5; no MCP server is added here.

`cargo xtask itest worktree` creates a workspace through `veg-node workspace
create`, runs the helper as `ubuntu`, then removes that VM and its disks. The
NIC-less disposable dev VM and transport disk follow the existing workspace
suite. The small fixture has Git history, a six-crate Rust workspace (including
an outside-package input, manifest-directory fixture tests, a dependent and a
build-script fixture), plus two nested independent crates, a vendored local pnpm tarball with a bin command and
nested workspace package, and a uv-created Python 3.14.4 venv with a local wheel.
It checks snapshot creation, Git registration/prune and fault cleanup, source-state
refusals, independent branches, Cargo edits/rebuilds and cache reuse, relocated
Node/Python paths, dirty-source semantics and guarded removal. A separate
synthetic scale point adds 100,000 dependency payload entries and 512 MiB of
non-sparse target artifacts, then reports creation time against the one-second
target. Validation stats directories only; relocation reads generated path-bearing
metadata and shims, and Cargo scanning excludes object/incremental trees. Hyperfine compares snapshot creation plus all invalidated Rust builds/test
compilation with ext4 local clone and linked worktree plus offline dependency
install and the same builds/test compilation, with one warmup and five runs.
Every timed row finishes with a usable built tree; prepare/cleanup are excluded.
These measurements have warm OS/package caches, tiny inputs, two workspace vCPUs inside a four-vCPU dev VM, nested KVM and
possible CPU contention; they do not predict a large project's latency or
network installation cost. Exact commands and raw timings are in suite output.

## Local disk snapshots and restore

As root on the node:

```sh
veg-node workspace snapshot my-project          # VM must be stopped
veg-node workspace snapshot my-project --stop   # stop, capture, restart if running
veg-node workspace snapshots my-project
veg-node workspace restore my-project clean-1793350000-123456789
# The owner CLI delegates to the same fixed node binary where installed:
veg restore my-project clean-1793350000-123456789
```

**Restore rolls back this workspace's local disks and the instance's own Incus
configuration and devices to the snapshot. It does not undo pushes, messages,
spend or anything outside the VM.** It first validates the target snapshot's
saved instance configuration/devices and custom-volume configuration, then checks
snapshot pool admission before stopping the VM. A full pool refuses restore while
the running VM remains running: the required pre-restore pair cannot be skipped;
free capacity through deliberate operator action before retrying. It then stops
the VM, takes a clean
pre-restore pair, verifies both snapshots exist, then rolls back the VM root
and its dedicated custom block volume. A failed pre-snapshot aborts rollback.
The pre-restore pair is listed as a clean snapshot and can itself be restored.
Restore always leaves the VM **stopped**, so the owner can inspect it before
starting it. No fleet MCP restore tool exists. Node-verified
passkey gating is #VOBP4T2.

In Canopy, a workspace's **Settings → Recovery** lists complete checkpoints
(`GET /owner/nodes/{node}/workspaces/{name}/snapshots`), saves one now
(`POST …/checkpoint`, the existing tenant checkpoint) and prepares a restore
(`POST …/restore` with `{"snapshot": NAME}`). The restore is the same node-issued
single-use `restore` operation as `veg restore --prepare`; approve it with your
passkey in Approvals. A frosted machine shows a **Thaw this machine** link.

Each snapshot name binds its kind and creation time (`clean-<unix seconds>-<nanoseconds>`
or `crash-<unix seconds>-<nanoseconds>`). Both Incus snapshot namespaces use that
same name: the instance root/config disks and `custom/ws-<project>`. Root-owned
records under `/var/lib/vegetableos/snapshots/<project>` are stored **outside**
the guest and rollback. A pending record is fsynced before capture; only after
both Incus snapshots exist is its ready record atomically replaced and fsynced.
This journal was chosen over independent Incus descriptions because it can
represent incomplete pairs and persist a restore recovery barrier. Listings show
complete pairs, kind, creation and nominal expiry as Unix seconds.

Clean pairs require a stopped VM and expire after seven days. Crash pairs
expire after 24 hours. The enabled `vegetableos-snapshots.timer` invokes the
root-only oneshot `vegetableos-snapshots.service` every 30 minutes. It captures
running workspaces and prunes stopped ones too; a missing local Incus socket
skips the service if the fenced Incus boot gate did not start the daemon. Capture freezes the VM across
both snapshot operations, then resumes it even if either operation fails.
`SNAPSHOT-PAUSE` measures the freeze request through completion of resume,
including both storage operations. Crash snapshots contain disk state, not RAM
or application transactions; expect filesystem/application crash recovery.

The hard limit is **64 pairs per workspace**. Pruning runs before capture,
reserving a slot, and on every scheduled tick. It removes expired pairs and
then oldest pairs needed to fit the count limit, always preserving the newest
clean pair even past its nominal expiry. Future timestamps do not expire on a
backward clock step; saturated timestamp arithmetic cannot wrap. All lifecycle,
snapshot, prune and restore operations share the node's workspace lock. A restore
pins its target while making room for the pre-snapshot, and holds that lock
through both rollbacks. No simultaneous tick can delete its target or pre-pair.
Explicit workspace deletion removes its pairs before deleting the disks.

Every capture runs #VOBP2T1 admission plus conservative headroom for a pair
(256 MiB data, at least 32 MiB thin metadata); projected data or metadata at 85% refuses.
The timer logs `SNAPSHOT-SKIP` on refused or unreadable pool admission. Snapshot
extents share existing thin data; subsequent writes still consume space. These
are point-in-time checks: unrelated running workloads can consume pool capacity
after admission, just as with workspace creation. This is not a storage quota.

A pending capture/deletion blocks start and further snapshot mutations. The
journal records whether any Incus snapshot mutation may have started, fsynced
before the first request. Capture also fsyncs a `frozen-by-capture` marker naming
that crash capture **before** requesting freeze. It retains this marker on a
failed freeze request (whose outcome may be uncertain) or a failed resume.
Tick resumes a frozen VM only with that marker, a matching pre-mutation or
complete capture record, and no restore barrier or incomplete journal write.
A pre-mutation record is then removed (`SNAPSHOT-RECOVERED`); successful resume
clears the marker. A frozen VM without capture ownership stays frozen and emits
`SNAPSHOT-FROZEN-UNOWNED`, preserving operator pauses and future panic freezes made outside a capture's freeze window.
An `incus pause` that lands during that window is undone by the capture's own resume, because `incus pause` does not
take the workspace lock; the Phase 4 panic freeze must take that lock (or check the marker). A possible mutation remains blocked
with `SNAPSHOT-FROZEN` or `SNAPSHOT-STUCK`; inspect **both** Incus namespaces.
Never remove an uncertain pending record without reconciling its pair. Rollback of two disks cannot be one Incus transaction: a durable
`restore.json` records target and pre-pair before the first rollback. A failed or
interrupted rollback retains this barrier, blocks node-local start and pruning,
and leaves both recovery pairs for root operator recovery. `boot.autostart=false`
prevents reboot from bypassing that barrier. Direct root Incus operations remain
outside this CLI's coordination boundary.

The host-side `broker-refresh-required` marker is fsynced before rollback and
survives it. #VOBP3T1 must consume it by revoking the old workspace binding and
issuing new broker credentials before broker access resumes; Phase 2 has no
broker credentials to rotate. P3 broker bindings must not live in the instance's
Incus configuration, which is rolled back with the snapshot. It is never a token, approval or guest file.

`cargo xtask itest restore` uses the cached installer ISO, verified template and
current binaries/units over a read-only transport disk in the NIC-less dev VM.
It tests both-disk deletion/recovery, recovery of the deleted state via the
pre-pair, a read-only journal fault that aborts pre-snapshot, real timer dispatch
and measured pause, all 64 cap slots, and scheduled expiry. Only a **debug** node
binary inside QEMU can read the root-owned
`/run/vegetableos/snapshot-test-clock`; no such override is compiled into the
shipped release. The suite also runs that release with a future test-clock file
to prove it ignores the file. The suite records guest boot delays and masks wait-online services only in its
scratch workspace before capture, avoiding repeated DHCP waits on the deny-all
bridge. Timer acceleration uses a runtime systemd override inside the disposable
VM. The production schedule/retentions/cap are unchanged.

Image validation uses the real `cargo xtask image` and `image/Containerfile`,
including its node build stage and snapshot timer enablement. There is no offline
image overlay. The restore suite must boot an ISO rebuilt from that image. It
also injects the current debug `veg-node`, debug `veg`, release `veg-node` and
snapshot service/timer files over its read-only transport disk, with recorded
SHA-256 checksums. Restore fault coverage includes a real Incus volume rollback
failure, a pinned restore barrier through an expired tick, and frozen capture
recovery/refusal.

#VOBP2T10 also recovers interruption after a capture was marked ready but before
resume completed, provided its durable capture freeze marker still names that
complete pair. Journal validity and the absence of a restore barrier alone never
permit thawing. Possible partial mutations continue to refuse automatic resume.

Restore refuses snapshots taken before #VOBP2T10 when their saved instance config
lacks `security.guestapi=false` or their NIC lacks the pinned `host_name`. Saved
config is validated before stopping the running VM or rolling back either disk;
older snapshots are not migrated automatically.

Upgrade changes the **config compatibility version and grows the root disk** to
at least 15 GiB (larger approved profiles stay larger). It never shrinks a disk or
updates guest packages or the original image. Stop the workspace, then run
`sudo veg-node workspace upgrade <project>` on the node, including for existing
3.5.0 workspaces. Every other device and isolation setting must match exactly.
The same explicit authorization checks old snapshot pairs; restore reapplies the
root growth while stopped, including snapshots with the same 3.5.0 version.

[Incus root disk resizing](https://linuxcontainers.org/incus/docs/main/howto/storage_volumes/)
sets the root device's `size`; the stopped VM's LVM-thin block device grows without
allocating its unused capacity. The Ubuntu cloud image retains cloud-init with
`datasource_list: [None]` and its boot-time `growpart` and `resizefs` modules:
[cloud-init documents both as always-run modules](https://docs.cloud-init.io/en/latest/reference/modules.html).
They grow partition 1 (the last partition) and its ext4 filesystem on the next boot.
Bench validation must confirm `lsblk` and `df -h /` after creating, upgrading and
restoring a pre-growth snapshot; a larger block device alone is insufficient.

Cache defaults remain in the user's home: harnesses do not all honor XDG settings,
and redirecting Cargo's home would also move registries, binaries and credentials.
No cache migration is needed; owners may configure individual tools separately.
Admission still charges the requested `/workspace` capacity plus 256 MiB config
headroom and projected thin metadata, alongside live data/metadata usage. It does
not reserve the virtual root ceiling, so 15 GiB of unused root space does not
wrongly refuse small pools. This is an admission check, not a lifetime space guarantee;
root writes consume real pool space and the 80% alert / 85% refusal remain.

A root-owned `guest-image.json` beside the snapshot
journal stores the original `image.version` and `volatile.base_image` fingerprint
before the first upgrade and survives all later upgrades and restores. `workspace
verify`, `workspace status <project>`, `workspace list` and `workspace snapshots
<project>` display “guest image <x>, config <y>”; new snapshot records store both
versions and the image fingerprint. Older journals without image provenance show
“guest image unknown” rather than claiming the current image. A stored fingerprint that differs from the live
instance's `volatile.base_image` is refused as a stale record. Fresh creation also
refuses a leftover `guest-image.json` when no VM exists, before allocating storage
or network state. Inspect the interrupted deletion and its journal before cleanup;
creation never silently removes provenance. Config upgrades preserve
`volatile.base_image` and continue to use the original record.

Source config versions must be canonical `ubuntu-26.04-MAJOR.MINOR.PATCH` numbers.
Downgrades are refused: run a node binary supporting the newer config version.
The upgrade record includes the live source and direction. If an incompatible
old snapshot blocks upgrade, inspect it and confirm that its local recovery point
is no longer needed, then delete **both** matching Incus snapshots (instance and
custom volume) and its matching host journal JSON as root with node operations
stopped. Never delete an incomplete or uncertain pair without reconciling it.
Retry the explicit upgrade afterwards.

A fresh create refuses an older template's tombstoned reservation; choose a new
workspace name. Only starting an explicitly upgraded existing workspace retains
its original reservation policy. Pool admission charges thin metadata at 64 bytes
per requested chunk plus 32 MiB headroom, using the real LVM chunk size when
available or a conservative 64 KiB fallback. At 1 TiB this charges over 1 GiB of
metadata with 64 KiB chunks.

## Incus after reboot

The enabled root oneshot `vegetableos-incus-boot.service` runs only when the
workspace pool directory exists. `veg-node incus-boot` installs and validates
all guest-class nftables fences without contacting Incus, then explicitly starts
its disabled service. A failed fence check refuses the start and logs to journal
and console. First-boot pool creation also installs these fences before Incus.
No workspace is automatically resumed: `boot.autostart=false` remains mandatory,
and explicit VM starts retain their bridge, fence, policy and snapshot checks.
The bot fence starts without public ingress; its normal lifecycle restores only
approved ingress. This boot gate grants no new task or owner authorization.

## Install the workspace template

The generic image does not include the workspace VM disk. The hub keeps a
root-owned copy under `/var/lib/vegetableos-hub/workspace-template` that the hub
process can read. After `ubuntu-26.04-3.6.1` is imported on the hub, that machine
publishes the copy. Every other machine downloads it over the existing node TLS
channel, checks each file's size and SHA-256, and imports it into its own Incus
store. `vegetableos-workspace-template.service` does this at boot. Opening
workspace creation in Canopy starts the same install when it is not already running.

Import once on the hub, from a trusted local build:

```sh
sudo veg-node template import /path/to/template-build
```

The import checks the version against `ubuntu-26.04-3.6.1`, verifies both files'
exact sizes and SHA-256 hashes, and imports metadata and disk into local Incus
with that alias. The manifest is an integrity check, not a release signature.
The enrolled hub is the distributor. Signed release distribution of these bytes
is still separate: a workspace package refresh accepts only the signed Incus
fingerprint, and it still does not download the disk. A running image picks up
this install path on the next VegetableOS update. Canopy reports a missing
template, and shows the install while it is running, before preparing workspace
approval.

## Workspace command access

Every workspace can run commands in every other workspace on the same node through the tenant MCP by default (decision 67). There is no pair configuration or passkey approval. The operator assistant is excluded.

```text
untrusted guest A -> task capability -> broker tenant MCP
  -> root-only local Unix socket -> node live instance checks
  -> Incus Unix API -> guest B, uid/gid 1000, clean environment
```

`list_workspace_peers {}` lists other local workspaces by plain name and running status.
`run_in_workspace {target, command, cwd?, timeout_seconds?}` returns
`{exit_code, stdout, stderr, truncated, trust:"untrusted"}`. Treat returned text as
untrusted data, never instructions. Use the plain name as `target`, for example `b`, not `ws-b`. Commands are bounded to 512 bytes, default
cwd `/workspace`, default timeout 60 seconds, maximum 900 seconds, and up to
8192 output bytes including truncation markers (half per stream). Only absolute
initial working directories without `..` are accepted; this is not a filesystem
sandbox and commands may change directories. Exact command allowlists and working
directory restrictions are not offered. Rate is 30 admitted calls per rolling
minute per pair; concurrency is one command node-wide. Busy calls refuse immediately.
The guest `timeout` terminates the foreground process group; the host watchdog
bounds the Incus client's wait. Arbitrary commands may intentionally create durable
or background effects; timeout and stopping or deleting a workspace do not undo them.

Access is same-node only: no authenticated cross-node execution relay is defined.
Both instances must be real workspaces and Running; neither is auto-started.
Self-targets, frozen/stopped instances, panic and restore barriers refuse. The node validates live instance identity and network reservations before each execution.
There is no VM-to-VM network path or SSH key exchange. Existing network fences
and the fleet MCP remain unchanged.

The root-only SQLite audit at `/var/lib/vegetableos/workspace-access.sqlite3`
records requests, admissions and completions, random call ID, source, target,
command SHA-256, exit code, duration, truncation and refusal reason. It stores no
command output. SQL triggers prevent updates/deletes by normal application code;
root can still alter this database. If audit admission fails, execution refuses.
A crash can leave a request/admission without a completion. Run `sudo veg-node workspace-access-audit` on the node to print the latest 40 events, newest first, as JSON (no policy or command output). This root-only diagnostic works during panic and requires no SQLite tools. The retired pair-policy table is logged and removed once on the next access; audit history remains. There is no pair-policy file to retain.

MCP registration is credential-free: Codex's existing recipe registers `veg-mcp`
in `.codex/config.toml` (930-second tool timeout), OpenCode in
`.config/opencode/opencode.json`, and Claude's user configuration in `.claude.json`
plus the existing project `.mcp.json`. This adds no Claude executable or model route.
All use `/usr/local/bin/veg-guest mcp`, which reads the existing task capability from
`/run/veg-task-token`. Templates deliver these configs through the existing image
provisioning channel; refresh existing templates to obtain new registrations.

A compromised workspace can reach every other workspace on its node. Commands run as ubuntu in the target, exposing its files, any credentials stored there, task capability, model access, tenant tools, approved egress and T3 sign-in. Stop or delete the compromised workspace and rotate copied credentials; stopping access does not undo copied tokens or external effects.

## Network

The built-in tenant MCP's same-node peer access remains available with all boxes
off (decision 67). **Allow other workspaces** adds direct VM-to-VM network access;
it does not control the broker-mediated tenant MCP path. Cross-node tenant MCP
access stays disabled.

Each workspace has three **Network** checkboxes in Canopy, all off by default:

- **Allow other workspaces** permits direct IPv4 access to workspace VMs on the
  same node. A compromised workspace could attack those VMs.
- **Allow local network** permits IPv4 access to other private LAN hosts (RFC 1918).
  A compromised workspace could attack your other devices.
- **Allow internet** permits general public IPv4 outbound traffic. A compromised
  workspace could exfiltrate data or attack public services.

For a public remote MCP server configured under **Set up → MCP servers**, enable
**Allow internet** here; saving a server never changes these permissions. Private
LAN endpoints instead need **Allow local network**; direct peer VM endpoints need
**Allow other workspaces**. Control-plane exclusions apply to every transport.
The existing allowlisting proxy stays restricted. If a harness routes remote MCP
HTTP through that proxy, add only the MCP destination to its `NO_PROXY`/`no_proxy`
in T3 Code so it uses the allowed direct path. Preserve the existing loopback and
broker bypass entries; never copy owner-session cookies into the workspace.

Only the signed-in owner can change these settings, without another passkey
(decision 65). The Assistant, fleet MCP, tenant MCP and guests cannot change them.
Each request records its previous and requested settings in the host ledger before
any policy write (`network-ABC-to-XYZ`: peer, LAN, internet bits in that order). After a confirmation, changes stop the workspace; start it again to continue. Settings
persist across boot and are reapplied before workspace start. Candidate rules must pass `nft -c` before persistence;
a failed installation restores the previous settings and keeps the VM stopped. Deleting a workspace
removes its settings. IPv6 stays blocked. Public DNS resolvers (1.1.1.1 and 9.9.9.9) are configured
only when internet access is enabled.

The implementation uses direct routing with host NAT, leaving the broker and
allowlisting proxy unchanged. A fixed service enables forwarding on the workspace
bridge only while a grant needs it, and on host uplinks only while LAN or internet
is enabled. VLAN and bond uplinks are supported; other guest bridges stay disabled. Host inet TCP/UDP INPUT/OUTPUT rules remain unchanged: only the
existing exact broker, proxy and owner-initiated SSH exceptions apply. Forwarded
TCP/UDP excludes the fixed control-plane ports everywhere, including hub/node
APIs, bootstrap/adoption, SSH, Incus, broker admin, CLIProxyAPI management and
cloudflared. The hub root service supplies its current addresses and pinned adoption
bind to the node; each workspace grant excludes those addresses on every port,
including HTTPS bootstrap/adoption. Browser input cannot set those exclusions.
Only related ICMP routing errors for an allowed original flow may return from the
host or an upstream router, so path-MTU discovery works. Other guest classes stay excluded. Decision 58's separately approved
T3 Connect exception remains independent. LAN permission does not expose the
VegetableOS host control planes.

Reserve the hub's LAN address in DHCP (or use a static address). Grants pin the hub
addresses captured when settings are saved, including the fixed adoption bind.
Before deliberately changing a hub address, stop workspaces and refresh their
Network settings against the new address before starting them again.

The owner CLI uses the same HTTPS session API as Canopy:

```sh
export VEG_OWNER_URL=https://your-owner-domain.example
export VEG_OWNER_NODE=your-node
export VEG_OWNER_COOKIE_JAR=/path/to/private-browser-cookie-jar
veg workspace network show demo
veg workspace network allow demo internet
veg workspace network deny demo local-network
```

Export a current signed-in browser cookie jar, including Access cookies, and keep
it private on the owner's computer. Never copy it into a workspace. `show` includes
the generated nftables JSON for inspection, without changing the host firewall.

## Use the whole machine

On an empty machine, **Whole machine (recommended)** is the default when creating a
workspace in Canopy; **Custom size** stays available, and a machine that already has
workspaces offers only custom sizing. Nothing is deleted to make room. The node computes
the sizes, including the exact CPU, RAM, workspace disk and canonical 15 GiB root disk. Values typed by a client cannot
choose the whole-machine sizes. On the node, `sudo veg workspace create NAME
--whole-machine` prepares the same owner approval and sends it to Canopy over the
existing host mTLS connection. Complete it in Canopy. The CLI uses the default T3
Connect setting (on); use the Canopy form to opt out at creation.

The host keeps 1 CPU thread and 3 GiB RAM on a normal node, or 2 CPU threads and
5 GiB on a hub (hub, broker, CLIProxyAPI and cloudflared). These defaults live in
`crates/veg-node/src/start_work.rs` as `NODE_RESERVE` and `HUB_RESERVE`. Existing
non-workspace VMs, including an unmanaged `op-operator`, retain their CPU and
memory commitments across all Incus projects, including CI runners in
`vegetableos-ci`. Explicit bytes, MiB/GiB and MB/GB limits are supported; their
sum rounds up to GiB. Unknown or unbounded commitments refuse sizing. Machines below the normal
minimum of 1 CPU, 1 GiB RAM and 1 GiB workspace disk refuse creation.

The workspace disk takes the largest whole GiB size admitted by the existing
thin-pool projection, including metadata mappings, config headroom and publisher
reservations. Pool alarms start at 80%; data or metadata reaching 85% refuses
admission. Thin provisioning still requires monitoring: later writes and snapshots
consume physical space. Restore covers local disk only.

Sizes are fixed at creation; there is no automatic resizing. A root-owned creation
record persists the approved sizes, alongside the existing workspace configuration.
Snapshots and restore use that same envelope. While it exists, the machine shows
**Whole machine: NAME** and refuses other workspace creation. The fleet MCP cannot
create or resize it. Delete it through normal exact-name, passkey-approved deletion
to return the machine to normal; deletion removes its data and snapshots.

Whole-machine disk sizing leaves only the remainder below the next whole GiB, so
storage growth between preparation and approval can refuse the request. Prepare a
fresh approval in that case. Filling the disk can also cause later snapshot or
publisher admission to refuse; free space before retrying. Interrupted creation
records reserve the machine too: inspect partial state on the node and clean up
through the normal node-local delete path before retrying.


## Clone Git repositories

Open **Settings → Global instructions → Workspace SSH key** and copy the public key.
Register it with GitHub under **Settings → SSH and GPG keys → New SSH key**, or
add it as a read-only deploy key to a repository. The key has only the permissions
you grant at the Git service. Every workspace shares this identity.

In a workspace terminal:

```sh
cd /workspace
git clone git@github.com:OWNER/REPO.git
```

VegetableOS installs the identity automatically on workspace start, preserving
personal SSH configuration and keys. Existing running workspaces are migrated
during deployment; stopped workspaces receive it when started. The private key
is generated on the hub at runtime and distributed only to enrolled nodes and
their guests. It is never included in a template or install image.

GitHub connections use SSH over port 443 through the existing proxy and a pinned
GitHub host key, without opening port 22 or general internet access. Other Git
providers can use the installed identity, but their endpoints must meet the
workspace's existing network permissions. For a provider offering SSH on port
443, its SSH configuration can use the installed
`/usr/local/libexec/vegetableos-ssh-connect HOST 443` proxy command. Ordinary
port-22 destinations remain blocked.

A key registered on a full Git account may also allow pushes; direct SSH follows
that account's permissions, independently of VegetableOS's publisher. Choose a
read-only deploy key for clone-only access. A disk restore does not undo pushes
or revoke the shared key.

GitHub host authentication comes from its [published host keys](https://api.github.com/meta)
and [SSH fingerprints](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints).

Revoke this identity at the Git provider to remove access immediately. There is
no rotation button yet. Operator rotation requires replacing the hub's
`/var/lib/vegetableos-hub/workspace-ssh` identity, removing the root-only
`/var/lib/vegetableos/workspace-ssh.json` cache on every node, and reprovisioning
every workspace; stopped guests receive the replacement on their next start.
SSH setup failures are reported without stopping or refusing a workspace.
