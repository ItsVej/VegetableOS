# Review record: #VOBP3T7 (headless Brave replaces Chrome for Testing)

- **Branch:** `vob/p3/t7-brave`, the bottom of `vob-p3-broker`, on `master` (`2e5e1e1`, the approved Phase 2 tip). The
  commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T7; …)` line);
  skills: `code-review`, `security-review`; focus: sandbox and launcher parity, policy hardening, licences, no network.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench (`lk-db-probook-01`); decision 45, the plan
  entry and the round-1 fixes by the parent (Claude Opus).
- **Founder decision (2026-10-31):** decision 45, headless Brave as the workspace browser (Phase 2 gate run 2, F2).

## What it does

Template 3.0.0 installs Brave 1.98.62 (Chromium 156), the newest stable release in Brave's signed repository before the
template's 2026-10-29 snapshot. The key, `InRelease`, `Packages` and `.deb` are hash-locked, `InRelease` must be signed
by the pinned fingerprint, and the package is unpacked offline without maintainer scripts, apt source or updater.
Google's Chrome for Testing and chrome-headless-shell are removed; Playwright stays at 1.60.0.

Every path Playwright resolves (its headless-shell and Chromium paths, `/opt/google/chrome/chrome`) and Brave's own path
is the same root-owned launcher from #VOBP2T5: it strips sandbox-disabling switches in every form, adds hardening
switches before any bare `--`, and execs `/opt/brave.com/brave/brave.real`, which carries the only AppArmor `userns`
profile. 27 managed policies turn off Rewards, Wallet, VPN, Leo/AI, Tor, News, telemetry, crash upload and component
updates, and each is checked at runtime through `brave://policy`.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T7.round1.opus.txt) | NOT CLEAN (3 low) | a caller's bare `--` turned the launcher's hardening switches into plain arguments; the "no network" claim was broader than a connect-only offline trace; decision 45 cited an updater policy that does not exist |
| Opus 2 | [`round2`](VOBP3T7.round2.opus.txt) | **CLEAN REVIEW** | none |

## Final evidence

ProBook dev bench, Docker and the disposable dev VM, at `8e88682`. `cargo-deny` ran `--offline` against the cached
advisory database there; `mise run check` and `mise run deny` also pass on the workstation with a fresh one, at the final
commit.

- The template built twice with identical `tools.json` and notices (94 tools).
- `cargo xtask itest template` passes: Playwright renders a local page through Brave from the global and a project-local
  package in three launch forms; browser, zygote and renderer run `brave.real` under the `vegetableos-brave` label with
  extra user and PID namespaces and seccomp; launching `brave.real` directly with `--no-sandbox` renders and then fails
  the same assertion; all 27 policies are mandatory platform policies with their expected values; `strace` shows no
  outside connect attempts during launch, render and shutdown. `itest workspace` and `itest worktree` pass on the new
  template.
- **After the VM run (parent):** the launcher now places its hardening switches before a bare `--`. Without a `--` the
  exec'd arguments are byte-for-byte the same as in the VM run, and Playwright never passes one; a new unit test covers
  the `--` case and fails against the earlier launcher. The VM suite was not rerun for this change.

## Final verdict

**CLEAN REVIEW** (Opus round 2).

## Follow-ups

- As in #VOBP2T5, switches that change how child processes launch (`--renderer-cmd-prefix` and similar) are outside the
  launcher's guarantee.
- Review Brave's bundled third-party notices (`brave://credits`) before any template distribution.
