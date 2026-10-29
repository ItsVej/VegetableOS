# Review record: #VOBP1T17 (headless install from `vegos.toml`)

- **Branch:** `vob/p1/t17-headless-install`, stacked on #VOBP1T16 (PR #10). The commit was kept local and amended
  until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`,
  `tdd`. No UX review: the task adds console lines and one overview row, not an interactive flow.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench; round-2 fixes by the parent.
- **Parent decision (Opus round 1, item 1):** the personalised config is **not** the owner's #VOBP1T15 Access
  acknowledgement. A headless hub installs the tunnel credentials and the rendered Access settings, but the tunnel
  stays disabled until the owner runs the step-6 acknowledgement at the console or over key-only LAN SSH.
  #VOBP1T20 reads the Access policy back from Cloudflare and may supply a verified acknowledgement later.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`VOBP1T17.round1.opus.txt`](VOBP1T17.round1.opus.txt) | NOT CLEAN (6 should-fix) | config treated as the Access acknowledgement; wipe read-back could hit the page cache; a stale temp could keep the secret config forever; rules accepted USB disks; evidence for a different tree; missing tests |
| Opus 2 | [`VOBP1T17.round2.opus.txt`](VOBP1T17.round2.opus.txt) | NOT CLEAN (2 should-fix) | a failed intent write deleted the transport and opened SSH as a generic install; a stale installer handoff temp was never removed; this record was stale |
| Opus 3 | [`VOBP1T17.round3.opus.txt`](VOBP1T17.round3.opus.txt) | NOT CLEAN (1 should-fix) | the stale-temp removal never ran: the unit started only when `firstboot.toml` existed; nits: comment wording, `O_NOFOLLOW` on the truncation, a symlink test |
| Opus 4 | [`VOBP1T17.round4.opus.txt`](VOBP1T17.round4.opus.txt) | **CLEAN REVIEW** | three nits: two folded in (no-result assertion, `!veg.install` guard check); one accepted (below) |
| Opus 5 | [`VOBP1T17.round5.opus.txt`](VOBP1T17.round5.opus.txt) | **CLEAN REVIEW** | confirms the 79-column tunnel row (the bench image check rejected the round-4 wording at 89 columns) and both folded-in nits; record nits fixed here |

## Fixes after rounds 2–4 (parent)

- A failed intent write now truncates and syncs the carried config instead of deleting it: the secrets are gone, the
  SSH gate stays closed, and the next boot records `failed:config`.
- A stale `firstboot.pending` from an interrupted installer handoff is deleted at the next boot. The unit now
  starts when either that temp or `firstboot.toml` exists (`ConditionPathExists=|…`), and the image check asserts both.
  The truncation opens with `O_NOFOLLOW` and a test pins that a symlinked transport is refused untouched.
- Staging cleanup runs only after a failed or interrupted run, so owner symlinks on a healthy system cause no noise.
- The overview's tunnel row is one line within 80 columns and points to runbook step 6; the image check now
  measures the width with the pending state (it caught a first wording at 89 columns). The exact command stays on
  the console and in the docs.
- The docs no longer overstate the wipe check: the read-back drops the kernel cache, but a counterfeit stick that
  fakes writes can still pass.

## Final evidence

All at `983bd1f` (tree `52ed3ec6…`, parent `a789a92`), the reviewed code; only this record changed afterwards.
ProBook `db-probook-01`, Docker for all privileged and QEMU work. Image builds used cached release inputs matching the
committed pins, and `cargo-deny` ran `--offline` against the existing advisory database, because the implementer was
barred from contacting GitHub.

- `mise run check` and `mise run deny` pass, with 111 Rust tests.
- `cargo xtask image` passes, including `FIRSTBOOT-CHECK-PASS` and the 80-column `OVERVIEW-ACCESS-PASS`.
- `cargo xtask iso` and `cargo xtask itest installer` **S1–S8 PASS**; S8 refuses passwords, keyboard-interactive and
  other keys on all three boots.
- Personalised hub ISO in QEMU: the rule chose the SATA data disk and left the other disk unchanged; hostname, role and
  owner key applied; `firstboot: ok`; credentials 0600, no acknowledgement, tunnel disabled and the T15 preflight
  refuses; the overview reads `disabled until owner Access check (runbook step 6)`; sshd accepts only the owner key;
  VEGCONFIG read back as 16 MiB of zeros with `O_DIRECT` from the host; no fixture secret in the journal, `/var/log`
  or the serial logs.
- SIGTERM and SIGHUP during the ISO write remove the private staging file (Sol's round-1 and round-2 runs; that code
  did not change afterwards).

## Final verdict

**CLEAN REVIEW** (Opus rounds 4 and 5).

## Follow-ups

- Accepted Opus-4 nit: if deleting a stale `firstboot.pending` fails, the unit logs `failed:cleanup` but writes no
  result, so SSH opens as on a generic install while the temp stays. It needs EISDIR, EPERM or EROFS on a fresh root,
  no owner key was placed, and it predates this PR. #VOBP1T18 may record a result for it.
- SIGTERM while the wizard waits at a prompt only sets a flag; the wizard exits at the next key press.
- #VOBP1T20 may supply a verified Access acknowledgement after reading the policy back from Cloudflare.
