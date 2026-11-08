# #VOBP9T120 — direct GitHub instructions

PR #121, reviewed production commit
`489178dea912e0419dacf4f9a219fbb0e0370011` (final amendment only completes this record). Branch `vob/p9/t120-direct-github`, base
`66ccf682cb7129383ea516afaaac8304ed8049bb`.

The owner reported an agent refusing to push/create a PR after successful GitHub
sign-in because a broker publish proposal remained pending. Live inspection found
the exact stale generated gh inventory entry: "publishing goes through
`request_publish`". Decision 78 already authorizes owner-approved guest GitHub
credentials and direct repository/PR work. No additional authority is required.

The toolkit/template inventory now explicitly says to use git push and gh pr
create directly for owner-requested work with that account. Start-time migration
replaces only the known stale built-in phrase, preserving owner fleet/workspace
text. Tenant catalog/response explain that request_publish is for the separate
host-managed publisher; pending remains pending, scoped and exact-bound, and is
not a blocker for direct GitHub commands. No approval is auto-consumed or granted.

Evidence: `/home/lode/.cache/vob-t120` on db-xps-02. Generator/migration tests failed
before the fix (`red.log`) and passed after (`green.log`), including idempotence
and preservation of owner text containing the same phrase. The broker regression
asserts host-only pending scope, the direct-GitHub guidance and unchanged absence
of approvals. Existing publisher security semantics remain intact.

## Review and validation

The founder authorized independent Sol instead of rate-limited Opus. Native
`spawn_agent(task_name="t120_review", fork_turns="none", model="gpt-6.1-sol",
reasoning_effort="low")` reviewed the uncommitted diff against the fixed base,
read-only using `code-review` Standards/Spec and `ponytail`. The self-contained
brief required exact migration, owner text preservation, compatibility, retained
publisher bindings and no extra authority or remote writes.

Verdict: **CLEAN REVIEW. Standards: no findings. Spec: no findings.** The reviewer
independently ran the generator/migration test (2 passed) and confirmed old
response fields and publisher validation remain intact.

`mise run check` passed on db-xps-02 in 121.42 s: complete Rust gate, 118 script,
332 UI, 46 configurator and 92 install-config tests, formatting, lint, typecheck,
build, license and link checks. Focused broker publishing test also passed.
Logs: `check.log`, `tenant.log`, `green.log` under the evidence directory.

Runtime deployment is retained in the local operational receipt. No automatic
PR, push, publisher approval or credential inspection is part of validation.
