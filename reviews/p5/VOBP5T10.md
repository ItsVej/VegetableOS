# Review record: #VOBP5T10 (Cloudflare setup waits for new names and can resume)

- **Branch:** `vob/cf-resume`, stacked on #VOBP5T9 in the restacked chain. The task commit `3483cbc` squashes eight patches: the redirect fix, the `hub.toml` ignore and the six resume commits below, rebased onto the integration chain. Reviewed at `8e8bbf4` plus `76dfba5` (round 1), `89e5aea` (round 2), `27356ea` (round 3), `97253b5` (round 4), `01c5962` (round 5) and `3de2fd8` (round 6). No PR was opened.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T10; ...)` line);
  skills: `code-review`, `security-review`, `tdd`. Round 1 says it did not load `code-review` (it spawns sub-agents) and applied that skill's checks, and those of `security-review` and `tdd`, directly. Focus: resume state machine, secret handling.
- **Implementation:** the parent (Claude Opus) fixed the redirect wait (`8e8bbf4`), ignored `hub.toml` in checkouts (`5f66fd6`) and fixed the round 5 messages (`3de2fd8`, trailer `Co-Authored-By: Claude Opus 5.5`). GPT-6.1 Sol built resume: `76dfba5`, then `89e5aea`, `27356ea`, `97253b5` and `01c5962` as the round 1 to 5 fixes. All changes stay inside `crates/veg-cli/src/cloudflare/*`.

## Why this task exists

The founder's first live `veg cloudflare setup` on 2026-11-01 failed at the Access redirect check, because the new hostname was not yet resolvable, and rolled back. The parent fixed the check (`8e8bbf4`): a 5 s wait, a bounded poll, hostname resolution through 1.1.1.1 DoH, and the Cloudflare Tunnel token row pre-filled in the steps (the founder confirmed the row appeared). `5f66fd6` makes setup ignore a `hub.toml` written into a checkout. Resume (`76dfba5` onward) lets a late failure keep its Cloudflare objects and continue, or be abandoned with `--restart`. The founder's live setup then completed with the redirect fix.

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOB-cf-resume.round1.opus.txt) | NOT CLEAN (1 medium, several low) | the "~3 min" redirect wait could run far longer than 3 minutes; one failed DNS query discarded good answers; saved resource paths were trusted without shape checks; a failed `--restart` could leave the owner stuck; a definite security mismatch was kept like a transient failure |
| Opus 2 | [`round2`](VOB-cf-resume.round2.opus.txt) | NOT CLEAN (2 medium, 4 low) | seven of eight round 1 findings fixed; refusing any symlinked ancestor blocked setup on Fedora Atomic (`/home` is a symlink); after a security mismatch the resume file was deleted even if the remote rollback failed; `old` tunnels had no ownership check; undo targets and bodies were not bound to this setup |
| Opus 3 | [`round3`](VOB-cf-resume.round3.opus.txt) | NOT CLEAN (1 medium, 4 low) | a legitimate rotation that changed a hostname or the owner email wrote a checkpoint that could never be resumed or restarted; group-write refusal broke user-private-group setups; `check_old` blocked the `--restart` way out; DNS restore bodies were not validated |
| Opus 4 | [`round4`](VOB-cf-resume.round4.opus.txt) | NOT CLEAN (1 medium, 1 low) | a hand-edited policy, a changed zone or a non-proxied DNS record still passed preflight but produced a checkpoint that could not be resumed; the app restore's `policies` field was no longer checked |
| Opus 5 | [`round5`](VOB-cf-resume.round5.opus.txt) | NOT CLEAN (2 low, 1 nit): "not quite a clean review" | a fresh run can no longer publish a bad checkpoint; the DNS-only refusal gave the wrong explanation; the edited-Access-app refusal did not say what to fix; one misleading message |
| Opus 6 | [`round6`](VOB-cf-resume.round6.opus.txt) | **CLEAN REVIEW** (at `3de2fd8`) | none; one optional test nit |

**Final verdict: CLEAN REVIEW** (Opus round 6, at `3de2fd8`). No round found a path where a relaxed or tampered Access policy is accepted, and no secret reaches argv, environment, logs or error text (invariants 2 and 3 unaffected).

## Outstanding evidence

- The resume path itself has no recorded live run. The founder's live setup completed with the redirect fix; no live resume or `--restart` is recorded.
- `5f66fd6` (ignore `hub.toml` in checkouts) is not named in any review round.
- Round 6 optional nit: no test produces the reworded Access-app refusal ("cannot be safely restored") before any change is made.
- Opus ran `cargo test -p veg-cli --locked --offline` only (108 passed, 2 ignored in rounds 5 and 6). It did not run `mise run check`.
- Round 2 notes that the first resume commit `76dfba5` has no body and no trailer; that goes away with the squash.

## Implementation and remediation notes

Written from the review rounds and the parent's account. It is not review approval.

- **Redirect wait:** deadline-based poll of about 180 s, a 3 s cap per DoH query, the remaining time passed on when falling back to the system resolver, 5xx, 429 and a 403 without `location` treated as transient, a definite wrong redirect treated as a security mismatch that rolls back.
- **Resume:** the checkpoint is written only after every API read-back passes. A saved credential is used only after `recheck` repeats the full creation checks (zone and account, MFA and team domain, tunnel state, no other Access app on either hostname, policy usage, DNS records) and the redirect check. The resume file is mode 0600, written by atomic rename and kept until cleanup succeeds. The resume type has no `Debug`, and no secret reaches argv, environment, logs or error text (the tests assert this).
- **Tamper resistance:** saved paths, `old` tunnels, undo targets and restore bodies are validated by shape and bound to this setup. A fresh run runs the same validation on its own checkpoint before publishing it and rolls back if it fails. `--restart` reaches the same cleanup and skips the `old` check so it stays usable.
- **Messages:** the DNS-only record and edited-Access-app refusals now say what to change (`3de2fd8`).
