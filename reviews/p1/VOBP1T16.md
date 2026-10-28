# Review record: #VOBP1T16 (personalised install config and setup wizard)

- **Branch:** `vob/p1/t16-config-media`, stacked on #VOBP1T15 (PR #9). The commit was kept local and amended until clean.
- **Reviewers:**
  - Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`, `tdd`.
  - Claude Fable for UX and copy (`claude -p "<UX brief>" --model fable`), skill `ui-ux-pro-max`: the founder asked
    for a "really nice interface / setup wizard".
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench, plus a final copy pass by the parent.
  Sol also ran eight Opus rounds on the bench with its own prompts; those were implementer-driven and are not counted
  here. Every round below was commissioned independently by the parent and ran locally.
- **Founder input during the task:** keys selectable by GitHub username; `veg iso personalize` as a polished wizard;
  hostnames `vegos.lodekennes.com` / `vegos-ssh.lodekennes.com` (decision 38); a `serial` target may erase a data disk
  after typing `ERASE` (AGENTS.md reworded).

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`VOBP1T16.round1.opus.txt`](VOBP1T16.round1.opus.txt) | NOT CLEAN (medium) | GPT parser rejection paths untested (the browser configurator contract); licence exception too broad; zeroize coverage; serial-target policy; Wi-Fi passphrase charset; test gaps; optical-boot note for #VOBP1T17 |
| Fable 1 | [`VOBP1T16.ux1.fable.txt`](VOBP1T16.ux1.fable.txt) | 6/10 | errors on every keystroke; final confirm defaulted to No and lost all answers; review screen a dense dump; no "have ready" list or way back; personal domain as default; NO_COLOR cursor; stale closing note |
| Opus 2 | [`VOBP1T16.round2.opus.txt`](VOBP1T16.round2.opus.txt) | NOT CLEAN (low) | Quit offered to save secrets with Yes as default and no warning; output name stale after a hostname change |
| Fable 2 | [`VOBP1T16.ux2.fable.txt`](VOBP1T16.ux2.fable.txt) | 8/10 | key picker overflowed 80 columns; redundant second confirm; Ctrl-C reported as failure; Change forgot current values; plain-mode spinners; silent comment clipping |
| Opus 3 | [`VOBP1T16.round3.opus.txt`](VOBP1T16.round3.opus.txt) | CLEAN REVIEW | two observations (below) |
| Fable 3 | [`VOBP1T16.ux3.fable.txt`](VOBP1T16.ux3.fable.txt) | **9/10**, no must-fix | two hints over 80 columns; model error copy; Ctrl-C frame closing; doc duplication; plain spacing |
| Opus 4 | [`VOBP1T16.round4.opus.txt`](VOBP1T16.round4.opus.txt) | **CLEAN REVIEW** | confirms the parent's final copy pass |

## Final evidence

ProBook `lk-db-probook-01`, at the code tree reviewed in Opus 3 (`353e7bc9…`), then the final copy pass (tree
`676bc039…`, identical to this commit's code) which touched only `wizard.rs` and the docs.

- `mise run check` and `mise run deny` pass (87 Rust unit tests at the Opus-3 tree, plus the parent's copy pass).
- `cargo xtask image`, `cargo xtask iso`, `cargo xtask itest installer` **S1–S8 PASS** on the generic ISO; a
  personalised ISO boots as installer media from a virtual CD.
- Personalising a real ISO changes only bytes inside `VEGCONFIG` (644 bytes); identical input gives identical bytes;
  39 versioned parser-rejection vectors and the FAT test vector are the contract for #VOBP4T8.
- A real 80×40 terminal (tmux) shows no stale spinner frame and no wrapped key rows.
- Wizard sessions at the final tree, all PASS: hub (GitHub keys, internal-disk rule, Wi-Fi, Cloudflare, Change an
  answer), node (local key file, serial target, pairing), plain (screen reader), env-plain, cancel (Quit with save),
  interrupt (Ctrl-C during the write). Plain-text copies: [`VOBP1T16-wizard/`](VOBP1T16-wizard/).

## Final verdict

**CLEAN REVIEW** (Opus round 4); UX **9/10** with no must-fix (Fable round 3).

## Follow-ups

- Ctrl-C during the write closes the wizard frame differently from Quit (message printed by `main` outside the frame).
- Only SIGINT is handled during the write; a SIGHUP/SIGTERM (terminal closed) could leave the hidden 0600 staging file
  with secrets in the output directory. Handle termination signals too.
- Optional doc nits from Opus 4: one long line and a comma splice in `docs/personalised-install.md`.
