# Review record: #VOBP1T14 (dev VM bench, committed installer itest)

- **Branch:** `vob/p1/t14-devvm`, stacked on #VOBP1T13 (PR #7). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `tdd`, `security-review`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench, in `~/Projects/_agent-work/vegetableos/VOBP1T14`,
  barred from contacting other hosts (its logs show none). The parent fixed one defect locally (below). Opus ran
  locally, from a checkout outside `~/Projects/_agent-work`.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| 1 | [`VOBP1T14.round1.opus.txt`](VOBP1T14.round1.opus.txt) | NOT CLEAN (low) | capability repair limited to four files; plan still described a bridged NIC and remote SSH; workspace path not comma-checked; nits |
| 2 | [`VOBP1T14.round2.opus.txt`](VOBP1T14.round2.opus.txt) | NOT CLEAN (low) | `rpm --setcaps -a` is a full `--restore` in RPM 6 (resets every file's mode and owner; errors swallowed); test fixture nits |
| 3 | [`VOBP1T14.round3.opus.txt`](VOBP1T14.round3.opus.txt) | NOT CLEAN (low) | README still described the old mechanism |
| 4 | [`VOBP1T14.round4.opus.txt`](VOBP1T14.round4.opus.txt) | **CLEAN REVIEW** | none (one wording nit, applied) |

## Defects found outside review

- **File capabilities (the #VOBP1T12 handoff).** Root cause: the registry layers carry `security.capability` on the
  OSTree objects that `/usr/bin` hardlinks to, and Docker drops those xattrs when it materializes hardlinked layer
  entries (reproduced with a hardlink-versus-regular-file import). `image/restore-caps.sh` reapplies only the
  `%{FILECAPS}` values for every package, fails on any error or missing file, and proves with a before/after
  `rpm -Va --nofiledigest` comparison that only `P` flags disappear. The live-root extraction now keeps
  `security.capability` too.
- **Test portability (parent).** Two new xtask tests assumed the checkout lives under `~/Projects/_agent-work`, so
  `mise run check` passed on the bench but failed in any other checkout. The path validators now take the agent root
  as a parameter; production still uses `~/Projects/_agent-work`.

## Final evidence

ProBook `lk-db-probook-01` (hostname `db-probook-01`, Docker 29.9.2, `kvm_intel` nested `Y`), clean checkout of the
commit with tree `e5a11fe8…`. The reviewed commit differs from it only in `image/README.md` and `reviews/`.

- `mise run check` passes (53 Rust tests, 6 script tests, 1 UI test), also locally outside `_agent-work`;
  `cargo test -p veg-install -p xtask`: 52 tests (33 selector, 3 binary, 16 xtask).
- `cargo xtask image` (including `restore-caps.sh`: `RPM-CAPS-ONLY-PASS`, and `caps.sh`: `RPM-CAPS-PASS`) and
  `cargo xtask iso` pass. ISO 2,068,981,760 bytes. `getcap -r /usr` shows `newuidmap`, `newgidmap`, `arping`,
  `clockdiff` and `gst-ptp-helper` with their RPM capabilities.
- `cargo xtask itest installer`: S1–S7 PASS, including the CD-ROM firmware boot and El Torito validator, distinct A/B
  `bootDigest`s, BLS counts, `systemd-boot-update.service` results, nothing staged after rollback, and S6's `rpm -Va`
  with no `P` mismatch.
- `cargo xtask devvm up` (reused the retained installed base disk; the rebuilt image itself was tested installed by S6/S7; 11 GiB, user-mode networking, SSH on `127.0.0.1:2222`),
  `cargo xtask itest smoke` (`SMOKE-SSH PASS`, `SMOKE-KVM PASS: /dev/kvm present inside dev VM`), `devvm down`.

## Final verdict

**CLEAN REVIEW** (round 4).

## Deviations and follow-ups

- **Deviations (recorded in the plan):** the dev VM uses QEMU user networking with SSH forwarded to the bench's
  loopback instead of a bridged NIC (a bridge needs owner-approved host network changes); xtask runs on the bench, not
  over SSH; nested KVM is read, not changed (it is enabled).
- **Threat model:** installed images accept `ssh.authorized_keys.root` and `systemd.extra-unit.*` through SMBIOS
  credentials, which the suite and the dev VM rely on. On bare-metal appliances the firmware is trusted, but the node
  threat model should record it.
- **Nit:** `rm -rf /boot/*` in the Containerfile now only guards bootc lint; its original reason (`--restore`
  recreating `/boot/efi`) no longer applies.
- **Limitations:** nested-KVM detection reads `kvm_intel` only (AMD hosts unsupported for `smoke`); global image tags
  mean one checkout uses the bench at a time.
