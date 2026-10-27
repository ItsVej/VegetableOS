# Review record: #VOBP1T11 (systemd-boot and the composefs backend)

- **Branch:** `vob/p1/t11-systemd-boot`, stacked on #VOBP1T10 (PR #4). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`, `tdd`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench, in `~/Projects/_agent-work/vegetableos/VOBP1T11`.
  Opus could not run there (the bench's Claude login has expired), so every round ran locally against the same tree.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| 1 | [`VOBP1T11.round1.opus.txt`](VOBP1T11.round1.opus.txt) | NOT CLEAN | S7 never changed the boot payload (same `bootDigest`); ESP stored twice in the ISO; nothing updated systemd-boot after bootupd's removal; `boot.sh` gaps; no CD-ROM firmware boot; README limitations |
| 2 | [`VOBP1T11.round2.opus.txt`](VOBP1T11.round2.opus.txt) | NOT CLEAN (low) | all round-1 findings resolved; evidence named the bench commit; deferred work not yet in the plan; ISO boundary check only in the uncommitted harness |
| 3 | [`VOBP1T11.round3.opus.txt`](VOBP1T11.round3.opus.txt) | NOT CLEAN (low) | S7 table cited an earlier run's image digests; `editor no` had no owning task |
| 4 | [`VOBP1T11.round4.opus.txt`](VOBP1T11.round4.opus.txt) | **CLEAN REVIEW** | none (two optional Info notes) |

## Defect found by verification itself, not by review

Booting the ISO from firmware as a CD-ROM (added for round 1) exposed a zero-length El Torito boot
partition once the ESP moved out of the ISO9660 tree. `build-live-iso.sh` now passes
`-partition_offset 16`, and the harness's `validate-iso.py` asserts the volume-size boundary. USB boot (S5)
still passes.

## Final evidence

ProBook `lk-db-probook-01` (hostname `db-probook-01`), commit `8b9c9e3`, whose tree (`e3023335…`) is
identical to the reviewed commit's. QEMU/KVM in Docker, q35, 4 vCPUs, 6 GiB RAM, no NIC. The harness is
uncommitted; #VOBP1T14 commits it.

- `mise run check`, `cargo test -p veg-install`, `cargo xtask image` (`boot.sh`, `units.sh`, `selinux.sh`,
  `bootc container lint --fatal-warnings`) and `cargo xtask iso` pass.
- ISO: 2,892,953,600 bytes, sha256 `0097109038851dc044250dec7511ce393db23c60f9cbfec5b41b2e74d6607ed8`.

  | Scenario | Result |
  | --- | --- |
  | S1: two blank disks, ISO booted by OVMF as a CD-ROM | Abort; systemd-boot menu title on serial; disks untouched |
  | S2: data disk + blank disk | Installs to the blank disk; data disk unchanged |
  | S3: data-only disk | Abort with the `veg.disk` hint on screen |
  | S4: `veg.disk` names the data disk | Installs |
  | S5: ISO as a USB stick | Installs |
  | S6: installed disk alone | Boots to login; `bootctl` reports `systemd-boot 259.10-1.fc44`, Type #1 BLS entries; `bootc status` reports composefs, `bootloader=systemd`, `missingVerityAllowed=false`, `ostree: null`; `systemd-boot-update.service` succeeded |
  | S7: upgrade/rollback drill | PASS, below |

- **S7**, one QEMU process with guest reboots, driven by a oneshot unit injected through SMBIOS credentials
  (no network, login or credentials). Image B is A plus a marker file and an initramfs regenerated with one
  extra dracut module, so its boot payload differs.

  | Boot | Image digest | `bootDigest` | Marker | BLS entries |
  | --- | --- | --- | --- | --- |
  | A (installed) | `1b1d8b4b…` | `9995bc09…` | absent | 1 |
  | B (after `bootc switch --transport oci`, reboot) | `849a437a…` | `66d0c3c2…` | `B` | 2, default = booted |
  | A (after `bootc rollback`, reboot) | `1b1d8b4b…` | `9995bc09…` | absent | 2, default = booted |

- No `GRUB` or `GNU GRUB` appears in any live, installed or drill serial log. Kill test 11 did not fire.

## Final verdict

**CLEAN REVIEW** (round 4).

## Handoffs

- **#VOBP1T12:** flatten or rechunk the image so the base layer's original initramfs stops shipping
  (ISO 2,892,953,600 bytes against 2,646,777,856 at #VOBP1T10). Added to its plan entry.
- **#VOBP1T14:** commit the harness with `validate-iso.py`, `validate-s7.py` and the S7 checks, and assert
  nothing is staged after rollback. Added to its plan entry.
- **#VOBP1T15:** confirm the removable-media fallback boot on `veg-xps-01`'s firmware, across a power cycle and
  after a `bootc switch`. Added to its plan entry.
- **#VOBP1T15:** set systemd-boot `editor no` on the hub host's ESP and verify the boot menu refuses edits;
  the README lists the open editor as an accepted limitation until then. Added to its plan entry. Round 4
  notes that later nodes (`veg-probook-01` from week 8) need the same; the node bootstrap that #VOBP1T15
  builds should apply it to every node it initialises.
- **Watch:** after rollback bootc renamed the entries from `bootc_fedora-44-*` to `bootc_bootc-44-*`; the
  default and selected entry stayed correct. `systemd-boot-update.service` uses `--graceful`, so its success
  proves it ran, not that a loader update happened (B ships the same systemd-boot).
