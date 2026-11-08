# #VOBP9T118 — owner network settings

PR #119, reviewed production commit
`1dcfccc81f59d2a045c41aae55cbeba862f85bdc` (final amendment only completes this record). Branch `vob/p9/t118-internet-proxy`, base
`36c7e88bdf80889a00a5a7547fd6f9216fcd2f4e`.

## Incident and founder decisions

The owner had all three network permissions enabled. The live xps-01 guest could
reach github.com but its proxy returned CONNECT 403 for api.github.com and npm.
The guard did not consume the owner network grant at all. Its DynamicUser also
cannot read the original 0600 policy under a 0700 directory. A separate global
port exclusion denied ordinary LAN SSH before authentication. The owner requested
full internet/LAN semantics, including SSH to the Mac mini, and authorized GitHub
CLI sign-in in guests for PR workflows. Decision 78 records this. Model credentials
remain on the hub; no owner credentials are read or distributed by the fix.

## Evidence and limits

Evidence: `/home/lode/.cache/vob-t118` on db-xps-02. The real proxy handler test
failed in four owner-enabled cases before the change, then passed for enabled and
disabled policies, HTTP and CONNECT, DNS/private/control denials and header
isolation. The source fence retains protected-address and guest-class exclusions;
port exclusions remain only for same-node workspace peers, while owner-approved
LAN/public services are unrestricted. The generated guest marker is informational;
only the root-owned host grant changes authority. Built-in guidance is upgraded
without changing owner text.

Live emergency rules first opened only xps-01 to the requested Mac mini port 22;
an SSH banner was verified without reading or supplying a private key. A scoped
proxy runtime override plus non-secret grant permission repair allowed npm and
public HTTP (200), GitHub REST (200) and a successful GitHub API CONNECT tunnel.
Unauthenticated GraphQL still returns GitHub's own error; owner OAuth and PR
creation remain owner acceptance, not claimed by those probes.

The first independent authorized Sol review found two blockers: a spoke's local
addresses were absent from hub-derived grants, and instructions migration was
skipped when no saved owner config existed. Local kernel routing information now
independently blocks host addresses, including secondary addresses. An append-only,
root-written protected registry is synchronized to enrolled nodes every minute
and before permission changes; its exclusions apply to persisted grants too.
A failed fence update is retried even when metadata is unchanged. Empty-config
provisioning migrates only built-in text and preserves existing owner instructions,
skills and MCP settings. Regression tests exercise these precise cases.

The final independent Sol review found two scoped issues: synchronization ran
before the existing workspace operation lock, and the hub regression still
expected two calls. Synchronization now runs behind that same lock and checks
panic containment before any fence reconciliation. A real dispatcher contention
regression failed before this fix and passes afterward; this serializes registry
updates with owner permission revocations. The hub regression now includes the
additional narrowing-only sync call. No additional blockers were found in proxy
scope, DNS pinning, metadata permissions or guidance migration. Parent resolves
these exact small findings and reruns the focused tests and full gate; no extra
review agent is started for those fixes.

## Review invocation and final validation

Opus was not invoked: the founder explicitly authorized independent Sol review
and continuation. Read-only native reviewers were `t118_network_review` and
`t118_final_review`, model `gpt-6.1-sol`, reasoning `high`, using `code-review`
and `ponytail` criteria. Their briefs covered the proxy, packet fence, protected
addresses, permission migration and inherited instructions against decision 78.
The findings and resolutions above faithfully retain their original blocking
verdicts. The parent verified each small resolution rather than requesting
another delegate.

The final MCP status addition returns `already_allowed` only after authenticating
the workspace and reading its root-owned internet flag. Disabled, malformed and
forged-workspace cases retain their refusal/pending behavior. The broker receives
only a read-only bind of that non-secret directory; image checks retain their
credential-store denials. This small status addition was verified by the parent,
after the independent reviews.

Validation on db-xps-02:

- `mise run check`: passed, 117.32 s; 118 script, 332 UI, 46 configurator and
  92 install-config tests, plus the complete Rust gate. Log:
  `/home/lode/.cache/vob-t118/check-final-head.log`.
- `python3 -m unittest discover -s deploy/smokescreen -p 'test_*.py'`: 21 passed.
- Focused node tests for no-config guidance, repeated workspace start and locked
  control synchronization passed; the lock regression failed before its fix.
- The owner network hub regression and authenticated MCP permission regression
  passed. Guest OAuth completion, SSH authentication and second-physical-node
  acceptance remain distinct from network reachability.

Final parent verdict after resolving all independent findings: **CLEAN REVIEW**.
Runtime deployment is recorded separately in the local operational receipt;
the existing beta.6 installer predates this fix.
