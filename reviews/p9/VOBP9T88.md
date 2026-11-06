# #VOBP9T88: Refuse older signed releases as updates

- Branch: `vob/p9/t88-no-downgrade-v2`; parent `00e7d4af^`.
- Revision of v1 `00e7d4af`; one amended task commit.
- No PR or push; implementation task forbids external writes.
- Review: independent read-only Claude Opus, `claude -p "<prompt>" --model opus`, code-review Standards/Spec axes and Rust, TypeScript and security practices.
- Inputs: AGENTS.md, common workspace brief, task requirements, previous T88 review and `git show HEAD`.

## Round 1

Reviewed `8d17505ee671a12193c99780efd754fca569c7e5`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T88.round1.opus.txt`.
Verdict: not clean; external brief/skill/review reads were blocked, so round 2 embeds those inputs in its prompt.

Resolutions:

- Checks take the lifecycle lock only for recording, and skip recording while busy; a held-lock regression checks presentation still works. Serialization preserves the same-image version floor.
- Mixed-version hub batches compare authenticated version, manifest digest and image digest instead of optional target metadata.
- Share one canonical timestamp validator and remove the wrapper and double negative.
- Invalid recorded tags continue to fail closed, as required. A verified valid tag for the exact same booted image can repair an invalid tag; no timestamp fallback bypass is introduced.
- A record failure after blessing becomes a durable warning; completed health is not left pending. A fault-injection test covers this.
- The end-to-end flow now records an older SemVer tag, consumes through a stubbed passkey boundary exactly once, stages the newer release and records it after blessing. Its booted timestamp is deliberately later than publication, so eligibility must use SemVer.

## Validation and limits

On `db-xps-02`, the full `CARGO_INCREMENTAL=0 mise run check` passed before round 1 in the original worktree. The revised implementation also passed the full gate before round 2 (137.11 seconds; log `/tmp/t88-gate4.log`). No short-path copy was needed. No image builds, SSH, remote jobs or migrations. The new installed-release file is created locally from verified releases; unrecorded bench images retain the explicitly required timestamp fallback. A busy check retries recording on its next idle check. No invariant conflict.

## Round 2

Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T88.round2.opus.txt`.
Reviewed commit: `0fc9487cfc6d80508cbe0a9bec1013b6399396bf`.
Verdict: **CLEAN REVIEW**, zero Standards and zero Spec findings; all six round-1 findings resolved.
The only post-review changes fill in this review evidence and the plan verdict; implementation and tests match the reviewed commit.
