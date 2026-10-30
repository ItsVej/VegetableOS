# Review record: #VOBP2T6 (isolated project workspace lifecycle)

- **Branch:** `vob/p2/t6-workspace-lifecycle`, stacked on #VOBP2T5 (PR #21). The commit was kept local and amended until
  clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T6; …)` line);
  skills: `code-review`, `security-review`; focus: isolation config, nftables default deny.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench.
- **Decisions for this task (parent):**
  - The workspace volume is an Incus custom **block** volume, formatted btrfs inside the guest; the host never mounts
    guest data.
  - **The node image does not ship the `veg` CLI** (decision 32, slim host; it would also carry `veg cloudflare setup`
    and `veg iso personalize` to every node). The Phase 2 entry point is `veg-node workspace create|start|stop|delete
    <project>` as root on the node. The owner CLI's `veg workspace` only hands off to `/usr/bin/veg-node` where it
    exists; owner-side control goes through the hub API in Phase 4. This deviates from the plan entry's
    `veg workspace` wording.

## What it does

`veg-node workspace` creates one persistent Incus VM per project from a versioned template, after #VOBP2T1 pool admission and
the #VOBP2T2 precondition: it refuses to create or start while any AF_VSOCK listener is held by a process other than
`incusd`. Each VM has a 12 GiB root on the LVM-thin pool and a dedicated 4 GiB custom block volume. The guest formats it
btrfs and mounts it at `/workspace` with `compress=zstd:1,noatime`; the unmounted path is root-owned and mode 0555, so a
missing disk fails loudly instead of letting agents write to the root disk. The expanded VM config must match the exact
expected device list (no host paths, sockets, proxies or passthrough devices), and privilege, nesting, raw QEMU and
cloud-init keys are refused. Autostart is off, so a node reboot cannot bypass the gates.

The VMs sit on `vegbr-ws`: no host address, NAT, DHCP or DNS, with mandatory port isolation and MAC/IPv4/IPv6 spoofing
filters. Independently of Incus's own rules, veg-node installs bridge and inet nftables tables at priority -300 that drop
everything to and from the bridge, with a counter on every drop rule. The tables are installed atomically before the
bridge exists and compared exactly at create and start. No network API, egress exception or guest command channel is
added.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T6.round1.opus.txt) | NOT CLEAN (3 medium, 2 low, 3 nits) | no test showed the veg fence itself blocks traffic (Incus's filters masked it); node-image changes never built; the full `veg` CLI shipped to every node; fence checked only at start; a missing workspace disk fell back to the root disk |
| Opus 2 | [`round2`](VOBP2T6.round2.opus.txt) | **CLEAN REVIEW** | none |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), with Incus, nftables and LVM inside the NIC-less
disposable dev VM in Docker, at `6341b3a`. `cargo-deny` ran `--offline` against the cached advisory database there;
`mise run check` and `mise run deny` also pass on the workstation with a fresh one.

- `mise run check` (214 Rust tests) and `mise run deny` pass. The cached-image boot and unit checks pass with the current
  `veg-node` and assert `/usr/bin/veg` is absent; the Containerfile and Docker build context are unchanged from the
  parent, so no image rebuild is needed.
- Template **2.4.0** built twice with identical `tools.json`; the diskless template smoke passes at the original
  `6341b3a` evidence revision. T7 subsequently advanced the stack to 2.5.0; T10 advances it to 2.6.0 and records fresh
  template/workspace coverage separately. The historical T6 run is not evidence for those later template versions.
- `cargo xtask itest workspace` passes: create, write, stop, start, the file persists; btrfs mounted with `zstd:1` and
  `noatime`; the agent can write only to the mounted volume; delete removes the VM and its volumes and leaves the peer.
- **Fence is load-bearing:** the drop counters rise after the containment probes. A scratch probe VM with Incus's
  filtering and port isolation off is blocked from the node and the peer with the veg tables present, reaches both with
  only those tables removed, and is blocked again after `start` reinstalls them.
- **Red checks:** a planted AF_VSOCK listener blocks `create` and `start`, which work again once it is removed; a missing
  fence is refused and restored.

## Final verdict

**CLEAN REVIEW** (Opus round 2).

## Follow-ups

- #VOBP2T9: run `veg-node workspace verify` periodically in the containment drill (the fence is checked at create and
  start, not monitored).
- Phase 3: when the broker and proxy exceptions open the bridge chains, test the inet input rule directly; it becomes the
  barrier against a guest reaching the node's own addresses.
- Phase 4: owner-side `veg workspace` through the hub API.
