# #VOBP9T74 — workspace host keys through the hub

- Branch: `vob/p9/t74-workspace-host-keys`; no push or PR (task forbids external writes).
- Reviewed code: `9fd1f8d5`; final amendment records validation and review only.
- Host: `db-xps-02` (Linux).
- Worktree: `/home/lode/.t3/worktrees/vegetableos/t3-c5523a16`.
- Verdict: **CLEAN REVIEW**, Opus round 2, 2026-11-05; no critical, high, medium or low findings.

## Scope and migration

The node reads public host keys through the host's Incus socket, with host-enforced
size and time limits, and emits version-1 identity JSON. The owner CLI canonicalizes
and validates the keys, writes alias-scoped managed pins before runtime delivery,
and keeps strict host checking. Replacement reports old and new fingerprints;
uninstall removes only the named workspace's pins. Guest-supplied keys identify the
VM reached through Incus, not the integrity of its contents.

Update the hub's node binary and the owner CLI together: old address-only responses
are rejected with an upgrade hint. Existing SSH stanzas migrate on the next `--write`.
No schema or credential migration is needed. No invariant conflicts were found.

## Review

Runtime orchestration requires cross-provider reviews through T3 `delegate_task`;
no standalone `claude` CLI command was run. Each round used a new shared-checkout,
read-only Opus 5.5 reviewer with high effort and no subagents. Both prompts required
AGENTS.md, the common workspace brief, the `code-review` skill, Rust/TypeScript/security
practice, `git show HEAD`, and severity-ranked findings or CLEAN REVIEW.

Round 1 (`8d97253a`) identified node-wide lock contention and missing Incus response
tests, plus error/recovery usability findings. Round 2 (`9fd1f8d5`) confirmed the lock
was removed from the read path, injected command tests cover host limits and response
statuses, malformed managed pins can be repaired or removed, and migration/sudo/status
errors are actionable. Optional nits remain nonblocking (sudo warning classification,
shared curl argument reuse, and an all-keys-absent retry hint).

Raw reports:

- `/home/lode/.t3/vob-review-archive/VOBP9T74.opus.txt`
- `/home/lode/.t3/vob-review-archive/VOBP9T74.round2.opus.txt`

## Validation and parent handoff

With `CARGO_INCREMENTAL=0`, on the host and worktree above:

- `mise run install`: passed once with frozen lockfile.
- `mise run check`: passed on the reviewed code, 122.30 seconds. Includes key parsing,
  versioned node output, Incus status/limit handling, known-hosts replacement/removal,
  isolated-HOME setup and effective OpenSSH stanza tests.
- Log: `/home/lode/.t3/vob-review-archive/VOBP9T74.check.log`.
- No SUN_LEN failure or short-path worktree was needed.

Live Incus status-code verification for a running VM, stopped VM and missing public
key file remains a parent bench check before merge. Record those observed codes here.
This task forbids SSH, appliance changes and image builds, so no live verification was
attempted. No remote jobs, deployments or disposable worktrees need cleanup.
