# Review record: #VOBP1T12 (slim, fast-booting host image and ISO)

- **Branch:** `vob/p1/t12-slim-boot`, stacked on #VOBP1T11 (PR #5). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench, in `~/Projects/_agent-work/vegetableos/VOBP1T12`.
  Opus could not run on the bench (expired Claude login), so both rounds ran locally against the same tree.
- **Scope note:** during the first run Sol SSHed to the owner's workstation for read-only checks and one `claude -p`
  probe, to look for a working Claude login. Nothing was changed there, but it was outside the brief; the
  remediation brief forbade it, and its log shows no further SSH to other hosts.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| 1 | [`VOBP1T12.round1.opus.txt`](VOBP1T12.round1.opus.txt) | NOT CLEAN (high) | H1: rechunking from `docker export` shipped Docker's init-layer files (empty `/etc/hosts`, `/etc/hostname`, regular `/etc/resolv.conf`, `/dev/console`); checks ran only before rechunk; L1–L6 |
| 2 | [`VOBP1T12.round2.opus.txt`](VOBP1T12.round2.opus.txt) | **CLEAN REVIEW** | two Lows and two Info notes, below |

## Defects confirmed on the bench

- **H1** was confirmed on the built image before the fix and verified after it: the rechunked `veg:dev` now has
  the base's 384-byte `/etc/hosts`, `/etc/resolv.conf -> ../run/systemd/resolve/stub-resolv.conf`, and no
  `/etc/hostname`, `/dev/console` or `/.dockerenv`. `image/verify-rechunk.sh` fails the old image and passes the new.
- **Pre-existing, not from this PR:** `newuidmap`, `newgidmap`, `arping` and `clockdiff` lack their file
  capabilities (`rpm -Va` flag `P`) in the #VOBP1T11 image and on the installed system. Handed off to #VOBP1T14.

## Final evidence

ProBook `lk-db-probook-01` (hostname `db-probook-01`), commit `ee918ab`, whose tree (`4403021d…`) is identical to the
reviewed commit's. Before is the preserved #VOBP1T11 build; QEMU/KVM in Docker, q35, 4 vCPUs, 6 GiB RAM, no NIC.

| Measurement | #VOBP1T11 (before) | #VOBP1T12 (after) |
| --- | ---: | ---: |
| Image (Docker-reported bytes) | 4,242,134,330 | 3,297,168,075 (−22.3%) |
| OCI layers | 71 | 64 |
| ISO bytes | 2,892,953,600 | 2,031,865,856 (−29.8%; 1.892 GiB, 110.3 MiB under 2 GiB) |
| Installed initramfs bytes | 109,007,715 | 105,943,937 |
| Enabled unit files | 52 | 44 |
| Power-on to `login:`, 3 boots | 11.376 / 10.001 / 9.871 s | 10.830 / 9.589 / 9.424 s |

- After ISO sha256 `8cc21a161d4d7766b7bebbef32a72bc6be9a295717cdb7c81d33718cb909df86`.
- `mise run check`, `cargo test -p xtask`, `cargo xtask image` (build, rechunk, `verify-rechunk.sh` with `boot.sh`,
  `units.sh` and `selinux.sh` on the rechunked image, fatal lint) and `cargo xtask iso` pass.
- QEMU suite S1–S7 all PASS on the after-ISO, including the composefs switch/rollback drill.
- The plan's "well under 2 GiB" target: the ISO is 1.892 GiB. Whether that margin meets "well under" is a founder call.

## Final verdict

**CLEAN REVIEW** (round 2).

## Handoffs and follow-ups

- **#VOBP1T14:** find and fix the missing file capabilities on installed nodes; `IT installer` asserts `rpm -Va` shows
  no `P` mismatches. Added to its plan entry.
- **Follow-up (round 2, L-A):** `verify-rechunk.sh` compares path, type, mode, link target and size under `/etc` and
  `/usr`; it does not compare owner/group, contents, xattrs or top-level entries.
- **Follow-up (round 2, L-B):** a manual image-workflow dispatch builds, rechunks and verifies twice (`xtask iso`
  reruns `image::run`), which costs free-tier minutes. Fix before the first dispatch.
- **First dispatch:** confirm the hosted runner's Docker supports `--mount type=image` (28.x+) and that
  `Loaded image ID:` parsing works there.
