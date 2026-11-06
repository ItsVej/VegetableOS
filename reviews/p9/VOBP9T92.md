# #VOBP9T92 — T3 Connect relay download review record

Branch: `vob/p9/t92-t3-relay-download`; base: `master` at `f7a9dbf2`.
Reviewed implementation commits: round 1 `24ecafdebc450da24dad1dcd248d0c7889096a39`,
round 2 `428077ebeff467a98b0a75682b26fc4991a4507c`,
round 3 `3a162842a0757c624f5c842512545e6cecb52dd5`.
These are successive amendments of one task commit. No PR was requested or opened.

## Problem and founder decision

The founder observed live on 2026-11-06 that T3 0.1.6 login succeeded but
`t3 up` could not download cloudflared after the guest installation window expired.
The founder replaced the initial host-delivery brief with decision 72:
T3-enabled workspaces permanently allow the three exact GitHub release-download
hosts on CONNECT 443. T3 maintains and verifies its own relay pin.
VegetableOS adds no cloudflared pin, cache or guest delivery.
The error patterns and guest boot-service log path come from that live inspection,
not independent upstream verification.

## Change

- Rust and proxy policy agree on permanent `github.com`,
  `release-assets.githubusercontent.com` and `objects.githubusercontent.com`.
  The remaining installation hosts expire after one hour. Non-T3 workspaces and
  TCP 7844 are unchanged.
- Creation and enablement passkey screens share the complete network disclosure.
  The T3 Connect panel explains permanent GitHub write exposure.
- Failed `t3 up` reads at most 2048 log bytes added during that attempt.
  Fixed strings explain the account tunnel limit and relay-client download failure.
  Newest matching lines win; unknown text is suppressed. Existing exact diagnostic
  sanitisation and stage/exit-code fallback remain.
- Decision 72, invariant 4, the runbook and the plan/dependency list are updated.
  `CLAUDE.md` is a symlink to `AGENTS.md`.

## Verification

All checks ran locally on `db-xps-02` in
`/home/lode/.t3/worktrees/vegetableos/t3-0f8a518b`; no live hub or bench access.

- `mise run install`: passed.
- `CARGO_INCREMENTAL=0 mise run check`: passed after the final code fixes,
  log `/home/lode/.t3/vob92-gate8.log`; archive `VOBP9T92.gate.log`.
  No short-path worktree or SUN_LEN workaround was needed.
- `PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s deploy/smokescreen -p test_guard.py`:
  12 passed.
- `node --test scripts/t3-login.test.mjs scripts/t3-connect.test.mjs`: 6 passed,
  also included in the full gate. Covers log bounds, stale-byte exclusion,
  detected truncation, exit status, and matching policy/approval hosts.
- Full gate also covers Rust fixed-reason/stream tests and React approval/risk tests.

## Independent Opus review

Each round used a fresh read-only invocation naming the `code-review` and
`security-review` skills/checklists. The reviewer applied both checklists directly
without spawning agents. Exact commands, with actual newlines in the archived prompts:

```sh
claude -p "$(cat /home/lode/.t3/vob-review-archive/VOBP9T92.round1.prompt.txt)" --model opus < /dev/null
claude -p "$(cat /home/lode/.t3/vob-review-archive/VOBP9T92.round2.prompt.txt)" --model opus < /dev/null
claude -p "$(cat /home/lode/.t3/vob-review-archive/VOBP9T92.round3.prompt.txt)" --model opus < /dev/null
```

Each command redirected stdout/stderr to the corresponding raw output:
`/home/lode/.t3/vob-review-archive/VOBP9T92.round<N>.opus.txt`.

Round 1 found missing creation-screen host disclosure and stale/overlong log-tail
handling. Fixed with shared copy, per-attempt log size accounting, matching 2 KiB
caps, newest-pattern selection and behavior tests.

Round 2 verified those fixes and found the T3 Connect panel still described
GitHub as one-hour-only. Fixed its risk text and added an exact assertion;
decision 72 now explicitly covers existing enabled workspaces.
The full gate passed again after these changes.

Round 3: **CLEAN REVIEW**. No actionable findings remain. Optional notes retained:

1. Historical decisions 58/68 retain their old wording; decision 72 explicitly amends them.
2. The runbook's earlier statement that the one-hour grant remains unchanged refers
   to its mechanism; the decision-72 section explains the changed host lists.
3. Upstream message/path changes safely fall back to the generic error. Diagnostics
   written after command exit can also be missed; no raw output is exposed.

Final verdict: **CLEAN REVIEW**.
