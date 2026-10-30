# Project workspaces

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
`ubuntu-26.04-2.4.0` image alias, resolving it to a fingerprint before creation.
Each VM has a 12 GiB root and its own 4 GiB custom **block** volume, also named
`ws-<project>`, on the `workspaces` LVM-thin pool. There are no profiles or host
mounts. The custom disk is attached by pool and volume name; the host never
mounts its filesystem. Template 2.4.0's guest-side service formats only the
blank disk with the exact Incus serial `incus_workspace`, refuses other
filesystems, and mounts it at **`/workspace`** with `compress=zstd:1,noatime`.
The `ubuntu` account owns the mounted filesystem. The underlying empty
mountpoint is root-owned mode `0555`, so an absent or unmounted disk cannot
silently redirect agent writes onto the root disk. The service binds to and
starts after the exact `dev-disk-by\x2did-virtio\x2dincus_workspace.device`;
a missing disk produces a dependency failure after a bounded device timeout.
Template smoke VMs intentionally omit this disk, assert the dependency failure
and denied agent write, and run their tool checks in `/home` and `/tmp`.
#VOBP2T7's worktrees belong on the mounted volume.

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
`incus.service` MainPID, whose executable is checked to be `incusd`. Port numbers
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
nftables tables: bridge prerouting/output drops every workspace L2 frame, and
inet input/forward/output drops both IP families in both directions. Incus's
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
