# Review record: #VOBP1T9 (generic live installer ISO, no Anaconda)

- **Branch:** `vob/p1/t9-generic-iso`, stacked on #VOBP1T8 (PR #2). The commit is kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`, `tdd`
- **Implementation:** GPT-6.1 Sol (initial), Claude Opus (remediation).

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| 1 | [`VOBP1T9.round1.opus.txt`](VOBP1T9.round1.opus.txt) | NOT CLEAN | H1 automatic mode wiped disks holding data; H2 ISO not USB-bootable; M1 reinstall loop; M2 unreadable serial path; L1–L4 |
| 2 | [`VOBP1T9.round2.opus.txt`](VOBP1T9.round2.opus.txt) | NOT CLEAN (low) | "nothing written" after bootc started; `pttype` untested; stale plan entry |
| 3 | [`VOBP1T9.round3.opus.txt`](VOBP1T9.round3.opus.txt) | NOT CLEAN (low) | `xtask iso` created `--out` before validating it |
| 4 | [`VOBP1T9.round4.opus.txt`](VOBP1T9.round4.opus.txt) | NOT CLEAN (low) | a bare invocation counted as live: it waited 10 min and then powered off a dev host |
| 5 | [`VOBP1T9.round5.opus.txt`](VOBP1T9.round5.opus.txt) | **CLEAN REVIEW** | non-blocking nits only |

## Defects found by verification itself, not by review

- The `oci-archive` payload was untarred into the RAM-backed `/var/tmp`, which exhausted a 6 GiB machine. The payload is now an OCI directory layout, read in place.
- Diagnostics went only to `/dev/console`, which is the serial port. They are now also written to `tty0`.
- `getty@tty1` cleared the physical screen and hid the abort diagnostics. The unit now `Conflicts=getty@tty1`.
- The screen showed raw JSON and Rust debug serials. It now shows a readable one-line-per-device table.

## Final evidence (ProBook, commit `1968645`; code-identical to the reviewed and pushed tip, only this record and the PNG differ)

- `mise run check` passes, with 31 selector tests, 3 binary tests and 5 xtask tests.
- ISO size 2,646,814,720 bytes, sha256 `33b12f1f998b3aec649a3aa45054f56e940a4ccef0c3f5410e58b6a684980df2`. GPT layout with an appended EFI system partition.
- QEMU suite, 6 GiB VMs, every scenario PASS:

  | Scenario | Result |
  | --- | --- |
  | S1: two blank disks | Abort; 0 bytes written |
  | S2: data disk + blank disk | Installs to the blank disk; data disk byte-identical |
  | S3: data-only disk | Abort with `veg.disk` hint; VGA screenshot below; disk untouched |
  | S4: `veg.disk` names the data disk | Installs |
  | S5: ISO as a USB stick on xHCI, firmware + GRUB | Installs, then powers off |
  | S6: installed disk alone | Boots to login |

- Abort screen as a physical monitor sees it: ![S3 abort screen](VOBP1T9-s3-abort-screen.png)

## Final verdict

**CLEAN REVIEW** (round 5).

Deferred non-blocking nits, carried into #VOBP1T14, the installer-suite task:

1. a duplicate comment at `main.rs:208-209`;
2. the screen fallback should point to "the journal and serial console", not "above";
3. escape control characters in serials and device names before printing them to `tty0`;
4. a fixture test for the `candidates()` table and its state labels.
