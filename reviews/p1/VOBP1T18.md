# Review record: #VOBP1T18 (personalised headless installs in QEMU)

- **Branch:** `vob/p1/t18-itest-personalised`, stacked on #VOBP1T17 (PR #11). Tests only; no product code changed.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `tdd`,
  `security-review`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench, including the round-1 fixes.

## Scenarios

- **S9:** a personalised hub ISO installs with no keyboard, by an internal `rule` with `wipe = true`, onto a SATA disk
  that holds data. A second data disk stays byte-identical (`qemu-img compare` over every guest-visible byte). The hub
  comes up with the fixture hostname and role and `firstboot: ok`. SSH accepts the configured owner key and refuses
  passwords and keyboard-interactive login. The rendered tunnel config matches the image template with the origin
  Access block. The fake credentials and `config.yml` are 0600 root:root. There is no acknowledgement, the tunnel is
  disabled and inactive, and the T15 preflight refuses with ENOENT on the acknowledgement.
- **S10:** an ambiguous rule (two matches), a rule without `wipe = true`, and a `bus = usb` rule each abort visibly and
  leave both data disks byte-identical. The CLI refuses the no-wipe config; a test-only writer then builds media with it
  through the shared FAT writer, and the installer refuses it independently.
- **S11:** before the install, the personalised ISO's VEGCONFIG range holds the fixture (a positive control). After it,
  the stick's VEGCONFIG reads back as 16 MiB of zeros with `O_DIRECT`. The fixture secrets appear nowhere else: not in
  the exported journal (every field), `/var/log`, `/usr`, the composefs image, `/etc`, `/var`, `/root`, the ESP, the
  serial logs or the CLI log. The mutable scan skips files named like the two intended destinations
  (the all-zero-UUID tunnel JSON and `vegetableos-wifi.nmconnection`). A grep or find error fails the test.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`VOBP1T18.round1.opus.txt`](VOBP1T18.round1.opus.txt) | NOT CLEAN (2 should-fix) | the journal scan saw only message text; S11 never scanned `/etc`, `/var`, `/root` or the ESP; nits: preflight reason, `config.yml` mode, positive control, CLI log scan, stall diagnostics, a stray mode change |
| Opus 2 | [`VOBP1T18.round2.opus.txt`](VOBP1T18.round2.opus.txt) | NOT CLEAN (record only) | every round-1 item fixed without making a scan vacuous; this record named the wrong tasks; nits listed under follow-ups |
| Opus 3 | [`VOBP1T18.round3.opus.txt`](VOBP1T18.round3.opus.txt) | **CLEAN REVIEW** | record accurate; three wording nits, applied (skills `code-review`, `tdd`) |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker for all privileged and QEMU work, at
`9043f4e` (tree `36e445e9…`, parent `4804129`); only the `reviews/p1/VOBP1T18*` files changed afterwards.
Image builds used cached release inputs matching the committed pins, and `cargo-deny` ran `--offline` against the
existing advisory database, because the implementer was barred from contacting GitHub.

- `mise run check` and `mise run deny` pass (111 Rust tests).
- `cargo xtask itest installer` **S1–S11 PASS**. Product code is identical to #VOBP1T17, so this run reused the ISO
  built and checked (`cargo xtask image`, `cargo xtask iso`) at the first #VOBP1T18 commit from that product tree.

## Qualification note

The first full-suite run of the round-1 fixes failed the new S11 positive control before S9 booted: the test expected the
decoded tunnel secret stored literally, but the fixture stores it in base64. Only the test expectation changed. That run
also showed the ERR trap writing `S9 FAIL` as intended. The final complete run then passed.

## Known flake risk

One pre-commit S9 run stalled in the UEFI firmware before Linux started. Neither data disk changed, and the cause was
not found. The identical rerun and two later complete S1–S11 runs passed. The suite fails such a stall closed: the
timeout ends the run with a named `S9 FAIL` line, keeps the scratch for diagnosis, and the gate needs all eleven PASS
lines. The Phase 1 independent review gate should watch for a repeat.

## Follow-ups

Untracked; the Phase 1 gate files or schedules them.

- On a personalised abort, the installer's closing hint still suggests appending `veg.disk=<serial>` at the boot menu.
  That hint is written for the generic flow; with a config present, the right fix is usually the config. Product
  wording, for the next task that changes the personalised installer.
- Opus 2 nits on the S11 harness: exclude the two destinations by exact path rather than by file name; print the
  matching file names and an `S11-MUTABLE-SECRET-SCAN-FAIL` line when the mutable scan finds a leak (the VM powers off
  and `/run` is lost); consider scanning `/run` with exclusions for credentials and the inspector's own files.

## Final verdict

**CLEAN REVIEW** (Opus round 3).
