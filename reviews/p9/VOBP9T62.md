# #VOBP9T62 review

Implementation: `vob/p9/t62-agents-cliproxy`, based on #VOBP9T61
(`4192e2041349de794e99b09b9aa0cc81b2724149`).

Opus 5.5 independently reviewed `git show HEAD`, repository guidance, the common
P9 workspace brief, code-review skill and relevant Rust/TypeScript/security
practice. Reviews ran through T3's cross-provider delegation interface (rather
than the CLI invocation in the brief), read-only on this checkout.

- Round 1: two medium and five low findings, plus nits. Fixed MCP timeouts,
  OpenCode compaction limits, sign-out ordering/timeouts, auth argument parsing,
  model whitelist/labels, test coverage and supporting documentation.
- Round 2: all original medium/low findings resolved. Fixed remaining sign-out
  copy, redundant route enablement, installer assertions, smoke markers and
  explicit parent bench requirements in the plan.
- Round 3: **CLEAN REVIEW**, implementation commit
  `a11abe123b0ed7fdfeb5969605e916a483aa90d5`. Subsequent changes only add this
  review record and update the plan's review evidence.

Raw review outputs on db-xps-02:
`/home/lode/.t3/vob-review-archive/VOBP9T62.opus.txt`,
`/home/lode/.t3/vob-review-archive/VOBP9T62.round2.opus.txt`,
`/home/lode/.t3/vob-review-archive/VOBP9T62.round3.opus.txt`.

## Validation and limits

Work ran locally on db-xps-02, with `CARGO_INCREMENTAL=0` for Cargo/mise commands.
`mise run install`, full `mise run check`, focused config/account/lock tests and
36 focused Models/ChatGPT UI tests were run. Final gate evidence is archived at
`/home/lode/.t3/vob-review-archive/VOBP9T62.gate.log`.
An unchanged workspace-overview UI test timed out in one full run; it passed
alone on retry, and the full gate was rerun before handoff.

No image build, SSH, push or PR was performed. Parent bench evidence remains
mandatory before #VOBP9T38: signed template refresh, live T3/OpenCode/broker turn
with tenant MCP, long peer execution and compaction/byte-admission verification.
Existing guests need the signed template refresh to install OpenCode; a
configuration-only template upgrade does not install guest software.

Unchanged founder decisions still exclude Claude and non-ChatGPT providers.
Other harness transport/auth incompatibilities and ledger-only prompts are
recorded in [the decision record](../../docs/decisions/t3-workspace-agents.md).
No provider credentials enter guests; account changes require the owner session,
and model-route enablement retains node-verified passkey approval.

```mermaid
flowchart LR
  Canopy[Canopy Models] --> Owner[Hub owner session API]
  Owner --> Login[Root login service and shared lock]
  Login --> Accounts[Hub CLIProxyAPI accounts]
  T3[T3 Code] --> Agents[Workspace Codex and OpenCode]
  Agents --> Broker[Host broker with workspace capability]
  Broker --> Accounts
  Agents --> MCP[veg-guest tenant MCP]
```
