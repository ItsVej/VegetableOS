# #VOBP9T65: Deploy skills per workspace

Branch `vob/p9/t65-workspace-skills`, based directly on T61 as assigned. No push or PR.
Restacking after T64 must combine the workspace Set up disclosure with T63.

Independent Opus 5.5 high-effort reviews use T3 cross-provider delegation as required
by the runtime, instead of the CLI invocation in the brief. Each reads the common
workspace brief, repository guidance, code-review skill and Rust/TypeScript/security
practice, then reviews `git show HEAD` read-only along Standards and Spec.

Round 1 (`c4f62efd662b7f6ec840d7bcab97c21b34a456e7`): two Medium and five Low findings.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T65.opus.txt`.

Corrections: drafts retain their starting revision; scoped Canopy controls only
change that workspace; exclusions preserve all-workspace defaults elsewhere;
target metadata stays on hosts; node identity uses the validated shared reader;
CLI lists omit contents, reject malformed/nonprivate cookie files and missing
skill names, and distinguish conflicts. Stale API/draft and scoped UI regression
tests pass. The runbook documents upgrade-before-targeting for older nodes.
Existing guest tests cover managed-skill cleanup; new shared tests cover selection
and exclusion removal. The full local gate passed again after these corrections.

Round 2 (`9894ecfad42635051b8dc4257dba021a22048dfd`): **CLEAN REVIEW**; no blocking findings or invariant conflicts. Optional CLI note addressed: re-pinning preserves omitted targets/exclusions, with a focused test. Raw output:
`/home/lode/.t3/vob-review-archive/VOBP9T65.round2.opus.txt`.

Validation: db-xps-02, this checkout, `CARGO_INCREMENTAL=0 mise run install` and
`CARGO_INCREMENTAL=0 mise run check`. Final gate evidence:
`/home/lode/.t3/vob-review-archive/VOBP9T65.round2.gate.txt`.
No SSH, image builds, external writes or invariant conflicts. Live CLI/Canopy/guest
fleet validation remains a parent bench task.
