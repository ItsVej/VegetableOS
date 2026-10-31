# Review record: #VOBP3T8 (largest-internal-SSD install target)

- **Branch:** `vob/p3/t8-largest-disk`, stacked on #VOBP3T7 (`vob/p3/t7-brave`, PR #28). The commit was kept local and
  amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T8; …)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: disk-selection safety, abort paths, schema compatibility, docs.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench (`lk-db-probook-01`, hostname
  `db-probook-01`), built on `2e5e1e1` and stacked unchanged on #VOBP3T7. After round 2 the parent (Claude Opus) added
  the unprovable-larger-disk abort and the host-retimer rule, plus decision 46, the plan entry and the `AGENTS.md`
  sentence.
- **Founder decision (2026-10-31):** decision 46. `veg-xps-01` installs to its internal disk, and personalised media
  can target the largest internal SSD without a serial.

## What it does

A fourth install target, `{ version = 1, largest = "internal-ssd", wipe = true }`, for single-machine and fleet media
and per-machine overrides. At install time it considers only whole disks that are proved internal (no USB,
Thunderbolt or USB4 ancestry, no external-facing or removable PCI ancestor), non-rotational, non-removable,
non-hotplug, at least 64 GiB, not in use and not the boot medium. It aborts, with every disk's facts and exclusion
reason, when:
- there is no candidate;
- the top two are within 2% (a tie);
- any Thunderbolt/USB4 device beyond the host routers and their own retimers is attached, or the topology is unreadable;
- a disk that could not be proved internal is at least 98% of the best candidate.

The whole selection runs again just before writing. The wizard offers it with the `ERASE` gate; `veg iso inspect`
and the installer screen show it.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T8.round1.opus.txt) | NOT CLEAN (2 medium, 4 low) | a larger USB4/Thunderbolt enclosure could count as internal and be erased; "tie" meant identical byte sizes only; the NVMe path was never tested live; aborts gave no reasons; doc gaps |
| Opus 2 | [`round2`](VOBP3T8.round2.opus.txt) | NOT CLEAN (1 medium, 4 low) | a larger disk that could not be proved internal was skipped silently, so a smaller one would be erased; the host's own USB4 retimers would abort an install with nothing attached |
| Opus 3 | [`round3`](VOBP3T8.round3.opus.txt) | **CLEAN REVIEW** | three nits (wording, two extra boundary tests) |

## Final evidence

At `3697059` on the ProBook dev bench. `mise run check` and `mise run deny` pass on the workstation (`cargo-deny` with a
fresh advisory database); the bench used its cached one offline.

- The real `cargo xtask image` and `cargo xtask iso` pass. ISO SHA-256
  `1f5a5feb209629680c645e44c9e1efa8a89a7b9be3bf384069bdf04cb058d047`.
- `cargo xtask itest installer` passes all **21** scenarios (S1–S17 and S12b–e), including:
  - S13: the largest internal SSD wins over a larger USB disk and a larger rotational disk; the others are unchanged.
  - S14: a tie aborts with no write.
  - S15: a fleet stick using this target.
  - S16: a live QEMU NVMe is chosen over a smaller SATA SSD.
  - S17: a single internal NVMe, the `veg-xps-01` shape.
  - The NVMe cases record `LIVE-NVME-PROBE-PASS` and choose `/dev/nvme0n1 … bus=nvme; config: largest internal SSD`.
  - Every snapshot records `thunderbolt_attached: false`.
- The parent's round-2 fixes have unit tests that fail against the round-2 code; 80 installer tests pass.
- An earlier run of this suite ran out of bench disk and was discarded; this is the complete rerun.

## Final verdict

**CLEAN REVIEW** (Opus round 3).

## Follow-ups

- Round-3 nits: a clearer abort message when no candidate exists at all; a 98% boundary test for the unprovable-disk
  rule; reflow one long docs line.
- Capture `/sys/bus/thunderbolt/devices` from `veg-xps-01` after install to confirm the retimer rule on real hardware.
