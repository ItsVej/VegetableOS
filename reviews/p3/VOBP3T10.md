# Implementation note: #VOBP3T10

The installer uses bootc 1.17.1's supported `--root-size` option, then appends
and verifies a blank Linux LVM partition named `vegetableos-pool`. The default
100 GiB root requires a disk >=167 GiB: 64 GiB minimum pool plus 3 GiB boot/GPT
and alignment headroom. Smaller supported disks install without a pool and
report that limitation. Strict versioned storage settings work in v1, v2 and
fleet machine overrides; omitted settings retain the default.

`veg-node pool ensure` discovers only the exact reservation on the running
root's physical disk, resolves its PARTUUID and retains the existing blank,
busy-device, signature, PV/VG and matching-pool checks. Explicit separate
storage remains supported. Hub init and first boot never create a pool; the
owner starts Incus and runs `veg-node pool ensure`. Existing whole-disk roots
are not migrated by an update.

The first QEMU run exposed bootc's 1 MiB BIOS partition and 2 GiB ESP; a
regression now covers that layout, and 3 GiB headroom preserves a full 64 GiB
pool at the 167 GiB threshold.

Sizing and discovery regressions were first shown failing, then passed. Unit
coverage includes schema compatibility/strictness, sizing boundaries, exact
label/type and same-disk discovery, blankness and GPT preservation. Installer
S18 installs/boots 200 GiB, verifies the 100 GiB root and remaining pool,
provisions twice without a device path and checks admission. S19 installs/boots
64 GiB without a pool and verifies the report and refusal; S1–S17 stay enabled.

Implementation and validation run only on `db-probook-01`, with disk operations
confined to image files inside Docker/QEMU. The parent records the founder
plan/decision changes and independent Opus reviews.

Image checks, ISO packaging and all 23 installer checks pass on the dev bench.
The local commit gate runs `mise run check` and `mise run deny`, using the
permitted cached advisory database offline. Scratch VMs and disks are removed;
the generic ISO is retained in `target/iso/`.

## Round 1 follow-up (parent)

Opus round 1 was clean with one Low and two nits; all three are addressed:

- **Low, thin-pool zeroing:** `veg-node pool` now reads the thin pool's `zero` attribute (`lvs --binary -o …,zero`)
  and refuses to create, reuse or admit on a pool that does not zero new chunks, because the pool sits on a disk tail
  that `bootc --wipe` only cleared of signatures. Evidence: `cargo xtask itest pool` on the bench must pass with this
  check (it shells out to the real LVM).
- **Nit, installer timeouts:** every storage command after bootc, including the `sfdisk --append` write, now runs
  under `timeout --signal=KILL 120`, so a hung tool fails closed with a message.
- **Nit, ESP size:** the threshold comment pins the 2 GiB ESP to bootc 1.17.1 and says to re-check S18 on a bootc bump.
