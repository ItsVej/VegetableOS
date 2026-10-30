# Node storage pool

As root on an installed node, explicitly start the local Incus daemon and name a
blank, dedicated partition by its stable identity:

```sh
systemctl start incus.service
veg-node pool ensure --device /dev/disk/by-partuuid/00000000-0000-4000-8000-000000000001
veg-node pool admit
```

A `/dev/disk/by-id/…-partN` partition path is also accepted. There is no default
device, disk guessing, wipe, force-reuse or repair option. Creation refuses whole
disks, read-only or mounted partitions, signatures, existing PVs and conflicting VGs.
For safety, any mounted sibling (including swap, bootc root and ESP) excludes the
entire disk. A kernel-enforced writable/exclusive open also rejects busy targets
(including mounts in other namespaces) before handing creation to Incus. This
requires a separate storage disk from the boot disk. The partition must be at
least 16 GiB. The operator prepares it separately; this command does not partition
disks. Keep other root storage administration stopped
while provisioning; a node-local file lock serializes these pool commands.

Incus creates and owns pool `workspaces`, VG `veg-workspaces` and thin pool
`IncusThinPool`. A matching existing pool is checked against its original device,
configuration, sole PV and live thin-pool metadata allocation and left unchanged.
The blank/not-in-use checks apply only to creation: mounted child volumes are
expected on an existing pool and do not block a matching `ensure` or `admit`.
A mismatch or an interrupted creation needs operator inspection; the command
never adopts, repairs, deletes or rewrites conflicting state. Stable aliases of
the same partition are equivalent.

A create request that reaches the 120-second client deadline can leave Incus
still finishing the operation. Before retrying, inspect
`incus storage show workspaces`, `incus query /1.0/operations`, and `pvs`, `vgs`,
`lvs -a` for pool
status, the original source, sole PV, thin pool and metadata spare. Let an active
operation finish and confirm the state matches; the command leaves partial or
conflicting state for the operator rather than repairing it.

Thin metadata is explicitly **1 GiB**, rather than a device-size-dependent
implicit default, with a verified 1 GiB LVM metadata spare allocation. This gives a
predictable baseline for snapshots without excessive metadata overhead on the
minimum-size disk. Incus allocates the remaining thin data area. **15% of both
thin data and metadata capacity is admission headroom**, with an early alert at
80% and refusal at 85%. The metadata headroom is at least 153.6 MiB; data headroom
scales with disk capacity. These are reserves against new VM admission, not
unallocated VG extents or a hard write quota: existing VMs can consume them.
Growing or repairing storage is outside this task.

Admission takes `max(data_percent, metadata_percent)` from live LVM counters.
Either counter at **80%** alerts; either at **85%** returns a nonzero refusal.
Missing, nonfinite or out-of-range metrics and failed Incus resource queries also
refuse admission. Incus's pool resource endpoint reports byte capacity but does
not report metadata pressure, so free byte capacity alone never admits a VM.
Future VM creation must call this check immediately before allocating storage;
this task does not create VMs or implement a telemetry/notification service.

The REST client is a private module of `veg-node`. Its socket is fixed at
`/run/incus/unix.socket` and is never configurable, forwarded, mounted into a
guest or published as a service. The client reuses Fedora's installed curl for
HTTP framing, with curl configuration/proxies disabled, a 3-second connection
timeout, 120-second request deadline, 1 MiB response limit and no redirects.
Only server info, storage pool get/create and pool resources are implemented.
It rejects clustered servers and servers configured with TCP/debug listeners or a
trust password.
No credentials or remote endpoints are used. Reporting commands have a 15-second
deadline. Both pool commands require effective UID 0.

Incus remains preset-disabled in the image. `systemctl start` above starts it
only for the current boot; this task does not enable any unit or listener. Later
node lifecycle work must arrange local service startup explicitly.

## Integration proof

```sh
cargo xtask iso
cargo xtask itest pool
```

The suite uses the same Docker/KVM dev VM machinery as `cargo xtask devvm`, with
a disposable profile under `target/itest/pool/pool-devvm/` and container
`vegetableos-devvm-pool`. It leaves the ordinary shared dev VM untouched. A
serial-checked, sparse 20 GiB QEMU disk gets an explicit GPT partition. The suite
checks boot-partition, signature and VG refusal, provisions twice with a thin
filesystem mounted, and compares Incus configuration, PV/VG/LV identities, VG
sequence number and allocations to
prove the second command changed nothing.

A separate disposable, unformatted thin LV then receives zero writes through
direct I/O until the real thin data allocation exceeds 85%. Thin LVM allocates these writes
without compression/deduplication. Admission must return nonzero with the refusal
marker, rather than merely fail for an unrelated reason. The thin filesystem
stays mounted through ready, alert and refusal checks. This tests the actual
production metric path; no production metric injection switch exists. The unit
tests cover both counters exactly at, immediately below and immediately above
80% and 85%, plus malformed metrics.

The profile reuses the installer suite's offline boot-drill credentials to run
the script and capture a separate serial log. QEMU has **no NIC**; Docker has no
network or published ports. No SSH keys are generated for this profile. This is
test orchestration, not a metric-injection mechanism. The pool/LV state is
deleted in the guest. The script powers off on success or failure, with an outer
20-minute QEMU deadline. The harness then removes disks, firmware and the script,
retaining serial logs. If the VM cannot stop it retains storage for inspection
rather than deleting active VM disks. No privileged storage or QEMU command runs
on the bench host.
