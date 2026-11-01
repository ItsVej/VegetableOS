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

## Review record

- **Branch:** `vob/p3/t10-pool-partition`, stacked on #VOBP3T5 (`vob/p3/t5-publisher`, PR #35).
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench; the round 1 follow-up (thin-pool zeroing
  check, installer storage command timeouts) by Sol. Founder decision 48 recorded by the parent (Claude Opus).
- **Opus review:** `claude -p "<OPUS template>" --model opus`, skills `code-review`, `security-review`, `tdd`; focus:
  partition discovery on the running root's disk, blankness checks, sizing boundaries, installer safety.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T10.round1.opus.txt) | **CLEAN REVIEW** (1 low, 2 nits) | the thin pool should be refused unless zeroing is on; storage commands after bootc had no timeout |
| Opus 2 | [`round2`](VOBP3T10.round2.opus.txt) | **CLEAN REVIEW** | all round 1 items fixed (`lvs --binary` zero column, `timeout --signal=KILL 120` on every later storage command) |

**Final verdict: CLEAN REVIEW** (Opus round 2, at `d01eab4`).

## Bench evidence

- Bench run 2 (ProBook, ISO from the Phase 3 + Phase 4 stack): `IT pool` PASS, including the zeroing check.
- Bench run 3 (ProBook, ISO `9da5777e…` from the integrated Phase 3–5 stack): installer S1–S19 all PASS, including
  S18 (200 GiB disk, 100 GiB root plus the reserved pool) and S19 (64 GiB disk, no pool, refusal reported).
