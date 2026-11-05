# #VOBP9T67: Manage MCP servers per workspace

Branch `vob/p9/t67-workspace-mcp`, based on restacked T66
`c7206c75a915452c6a3aab43ce79d9a07ae5646c`. No push or PR.

Owner-session instruction store/API, scoped root node controls, CLI and Canopy
manage credential-free workspace entries. Existing instruction revision/retry and
start delivery apply them to Codex, OpenCode and Claude-compatible harness keys.
Mandatory veg-mcp, reserved managed namespace, offline host-verified catalog
packages, custom installed commands, HTTP/SSE, T3-only environment secrets and
write-ahead audit are described in `docs/decisions/workspace-mcp.md`.

Migration: omitted maps default to empty and older edits preserve them. Upgrade
nodes before saving the new fields. No new dependencies, guest egress changes,
model route changes, SSH, images or external writes. The founder decisions in
the common brief supersede the older AGENTS.md restrictions for workspace setup
and T3-managed MCP secrets. No additional invariant conflicts identified.

Validation: focused Rust, CLI, guest-script and UI tests, Clippy and typecheck passed.
Full `CARGO_INCREMENTAL=0 mise run check` passed on db-xps-02 in this checkout
(182.58s), archived at `/home/lode/.t3/vob-review-archive/VOBP9T67.gate.txt`.
The first gate caught missing Docker catalog COPY/allow-list and control-effects
audit entries; those were fixed before the passing run. Opus round 1 on `506e5053e795da8b05409d2343a692768d1cac1e` found one High,
one Medium and five Low findings (raw `VOBP9T67.opus.txt`). Fixed non-fatal
MCP delivery warnings for malformed/missing guest configs, expanded URL/argument
credential heuristics on host and UI, fixed JSON parse diagnostics, capped remote
bearer variables at one, documented node-local recovery overrides, made legacy
SSE limitations explicit with warnings, and extended fleet authorization negatives.
Final full `CARGO_INCREMENTAL=0 mise run check` passed (173.12s); archive
`/home/lode/.t3/vob-review-archive/VOBP9T67.round2.gate.txt`. A lint error in
the fixed JSON parse diagnostic was corrected before this passing run.
Opus round 2 on `e9b7dcec0411716428f85feced63ad4b7a7b5761` found one residual
Medium (deep-nesting parser exceptions) and four Low notes. Fixed broad per-file
and top-level non-fatal MCP exception handling with JSON/TOML recursion tests,
per-entry skip/warning for missing executables, HTTPS for bearer entries, host/UI
control-character checks and transport wording. Raw output:
`/home/lode/.t3/vob-review-archive/VOBP9T67.round2.opus.txt`.
Final full `CARGO_INCREMENTAL=0 mise run check` passed again (202.99s),
archived at `/home/lode/.t3/vob-review-archive/VOBP9T67.round3.gate.txt`.
The control-character predicate uses Unicode Cc to satisfy the regex lint.
Opus round 3 on `44d816bb0516894b55e2d4bc960b483b33c1c98f`: **CLEAN REVIEW**,
no Critical, High or Medium findings and no invariant conflicts. Raw output:
`/home/lode/.t3/vob-review-archive/VOBP9T67.round3.opus.txt`.
The optional Low UI transport-copy nit was corrected after review; no behavior
changed after the reviewed commit. Final affected UI, lint/format and Markdown
link checks accompany the final amendment. Images and live-VM validation remain
with the parent's bench work, as required by the common brief.

The runtime requires cross-provider T3 delegation for the Opus review rather than
the brief's CLI. The reviewer reads the common brief, repository guidance,
code-review skill and Rust/TypeScript/security practice and reviews `git show HEAD`
read-only. Raw outputs are archived under `/home/lode/.t3/vob-review-archive/`.
