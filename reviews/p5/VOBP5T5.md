# Review record: #VOBP5T5 (Web Push notifications)

- **Branch:** `vob/p5/t5-webpush` (`13ffe88`), then `vob/p5/t5-webpush-r1` (`cf57e07`), reworked on `vob/p5/stack-r2` (`e34cee3`) and `vob/integration-t5r2` (round 2 fixes, then `ffd76e7` after round 3); stacked on #VOBP5T4 (final restack `922a4f9`, later replay `a07a04f`). No PR was opened.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T5; ...)` line);
  skills: `code-review`, `security-review` (round 4 says it applied the code-review and TDD criteria by hand); focus: payload content, key handling.
- **Implementation:** GPT-6.1 Sol on `db-xps-02`; the round 3 fix (`scroll-once`) was made by the parent (Claude Opus).

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T5.round1.opus.txt) | NOT CLEAN (2 medium, 6 low; the second medium was unconfirmed) | wrong parent and alert pushes connected to nothing; Apple's push service might reject the placeholder VAPID subject; no `Urgency` header; delivery failures left no trace; no tests of the send path |
| Opus 2 (stack follow-up) | [`VOBP5-stack-r2`](VOBP5-stack-r2.opus.txt) | NOT CLEAN (3 low, plus nits), at `e34cee3` | all round 1 findings fixed; pushes delayed the node's response (T5-L1); tapping an alert did not scroll to it (T5-L2); the T4 write-trap fixture missed the new `active` table (T5-L3) |
| Opus 3 | [`round3`](VOBP5T5.round3.opus.txt) | NOT CLEAN (1 low) | T5-L1, T5-L3 and the nits fixed; the page kept scrolling back to the alert on every refetch |
| Opus 4 | [`round4`](VOBP5T5.round4.opus.txt) | **CLEAN REVIEW** (at `ffd76e7`) | none |

**Final verdict: CLEAN REVIEW** (Opus round 4, at `ffd76e7`). The rework `VOB-integration-r2` (CLEAN) lists this task's later
commit `a07a04f` as new on top of the reworked chain and ran `cargo test -p xtask -p veg-node` there; it did not review this
task's content, so the clean review rests on round 4 alone.

## Outstanding evidence

- Real-phone evidence, still outstanding in every round: Apple's push service accepts the VAPID subject (`https://<hostname>`), enrol, receive, tap through with a fresh passkey, and revoke.
- Round 4 optional nit: a component-level test that a second fetch with different `points` does not scroll again (the helper is unit-tested instead).

## Implementation and remediation log

Written by the implementer and the parent. It is implementation evidence, not review approval.


Branch: `vob/p5/t5-webpush-r1`. Parent: `198dd87` (#VOBP5T4 on #VOBP5T1).
Original implementation: `13ffe88`. No PR has been opened or pushed.
This is the implementer's remediation record, not an independent clean-review verdict.
The parent agent retains independent review and phase-gate responsibility.

### Round 1 remediation

1. **Medium 1:** restacked onto monitoring, preserving monitoring maintenance,
   digest startup, both inbox fields and both OpenAPI additions. Threshold rules
   now persist active state and record raises/recoveries instead of repeating each
   bucket. Offline/recovery edges retain their existing behavior. The blocking
   monitoring adapter selects committed new transitions under its mutex, releases
   it, then calls `notify`. Shared SQLite integer IDs become `/#alert-<id>` in
   payloads, service-worker validation and UI anchors. Regenerated OpenAPI and TS
   types include recovery rules. Mock-service integration decrypts the two pushes
   for a raise and recovery, proves no repeat across buckets and checks exact
   generic title/deep-link payloads.
2. **Medium 2:** derive VAPID `sub` from the validated owner config hostname as
   `https://<hostname>`. Signing refuses an unset subject. No placeholder remains.
   The runbook records Apple's subject validation and requires checking iOS
   delivery first in the outstanding phone test.
3. **Low 3:** immediate transport uses `Urgency: high`; the digest uses `normal`.
4. **Low 4:** POST uses the checked `url.as_str()`.
5. **Low 5:** invalid subscriptions and encryption failures skip/prune that device;
   404/410 prune, other provider errors retain the device. Delivery continues to
   the remaining devices. The bad mock entry sorts before the valid entry.
6. **Low 6:** failed devices log only the fixed `push delivery failed` line.
   An atomic counter is exposed through the owner-session settings API and UI,
   scoped to the current hub process. No endpoint, response body, key or payload
   is logged.
7. **Low 7:** typed API status errors let settings show a busy/retry message for
   503, separately from the passkey message. UI tests cover both and the counter.
8. **Low 8:** local mock HTTP service drives the actual deliver function, checking
   VAPID authorization format, aes128gcm, TTL, urgency, encrypted payloads,
   404/410 pruning, 403 retention and refused redirects. Loopback HTTP is enabled
   only by a test-build field; production retains the exact HTTPS allowlist.
   OpenSSL independently verifies signatures produced by this signer. The RFC
   8292 example test is explicitly verification-only, not a signer vector; the
   RFC 8291 encryption vector remains byte-for-byte. Tests assert approval
   immediacy and actual coalesced digest delivery.

### Validation and remaining evidence

Validation commands and results are recorded in the implementation handoff.
No Incus or ProBook bench tests are needed for this change. Real iOS PWA delivery,
receipt/tap-through, expired-session sign-in, fresh operation-bound passkey and
revocation evidence remain required at the phase gate. Local mocks do not claim
Apple acceptance or real-device delivery. Push remains advisory and best effort;
failed digest delivery can lose a notification, never unblock an action.

On `db-xps-02` in this checkout:

- `mise run install`: PASS (frozen lockfile).
- `cargo run -p veg-hub --locked -- openapi` and
  `pnpm --filter ./apps/ui generate`: PASS; checked-in artifacts regenerated.
- `mise run fmt`: PASS (existing broken image symlink warning).
- `mise run check`: PASS, `/tmp/vob-t5-r1-check-final.log`; includes workspace
  Rust fmt/clippy/tests/build, JS lint/types/tests/build, licences/advisories,
  Markdown links and script tests. Earlier attempt failed new-code lint checks;
  those were fixed before this successful full rerun.
- `mise run deny`: PASS, `/tmp/vob-t5-r1-deny.log`; advisories, bans, licences
  and sources pass with existing duplicate-version warnings.
- `pnpm --filter ./apps/ui test`: PASS, 33 tests in 8 files,
  `/tmp/vob-t5-r1-ui-final.log`.
- `cargo test -p veg-hub --locked`: PASS, 40 tests,
  `/tmp/vob-t5-r1-hub-final.log`.

No remote execution, credentials, pushes, PRs or GitHub writes. No active remote
jobs or cleanup. Only ignored checkout-local build outputs/dependencies remain.

### Stack follow-up

Monitoring push selection suppresses offline/recovered pairs whose offline edge
is observed during the first five minutes after opening the hub store. Recovery
after grace remains suppressed by matching the persisted offline edge. History,
pre-existing outages, later outages and other alert kinds remain available. A
persisted-store restart regression covers these cases. Urgency rules document
the tradeoff: a genuine outage beginning during grace also receives no push.
Final-stack validation is reported in the handoff; no fresh independent approval
or live phone evidence is claimed.

Follow-up validation on db-xps-02: `mise run check` passed with default
parallelism (99.00 s on rerun); `mise run deny`, the requested hub/node/common
Rust suite and UI tests passed. The first full gate hit an unrelated publisher
contention test `WouldBlock`; its unchanged test passed on the full rerun. Both
former MCP flakes passed 50 times each with four concurrent test workers.

### Round 2 remediation

Base: `cabe5d4`, amended on `vob/integration-t5r2` in the dedicated
`t3-e0000024` worktree on `db-xps-02`. This records implementation fixes,
not an independent clean-review verdict.

- **T5-L1:** the shared monitoring adapter collects committed events under the
  database mutex, drops the guard, and starts detached blocking delivery. Neither
  the metrics response nor maintenance awaits the push service. A mock service
  delays its 503 response by two seconds; the regression requires metrics to
  return 204 within one second, maintenance to finish within one second, the
  sample to remain stored and the eventual delivery failure to be counted.
- **T5-L2:** the per-node monitoring component scrolls to a validated
  `#alert-<id>` after its measurements render, following the approvals effect
  pattern. A deferred-query UI test proves no early scroll and verifies the
  loaded alert receives the scroll.
- **T5-L3:** the fleet MCP metrics fixture traps INSERT, UPDATE and DELETE on
  `active` as well as every pre-existing monitoring table.
- **Saved-sample errors:** push-event selection errors log the fixed safe failure
  message and increment the push counter, without rejecting committed work. A
  regression deliberately breaks the selection query after ingest commits and
  checks success, the saved row and the failure count. Digest persistence errors
  also increment the counter. Transport errors already log/count per device.
- **Legacy uniqueness:** retained the bucket column and UNIQUE constraint to
  preserve existing database compatibility. The code now explains that bucket
  is a distinct sequence rather than time-based deduplication; the active-state
  table controls transitions.
- **Proxy:** the push HTTP agent explicitly uses `proxy(None)`, ignoring
  environment proxy configuration. HTTPS host validation and disabled redirects
  remain in effect.

No remote execution, credential access, pushes, PRs or GitHub writes. No Incus
bench test is needed for these fixes. Real iOS delivery, Apple subject acceptance,
tap-through with authentication/passkey and revocation still need phone evidence.

Round 2 validation on db-xps-02 in this worktree:

- `mise run check`: PASS, default parallelism, 145.46 s;
  `/tmp/vob-t5-r2-check.log`. Includes Rust fmt/clippy/workspace tests/build,
  JS lint/types/tests/build, dependency checks, links and script tests.
- `mise run deny`: PASS; `/tmp/vob-t5-r2-deny.log` (existing dependency
  duplicate/unused-allowance warnings only).
- `cargo test -p veg-hub --locked`: PASS, 44 tests;
  `/tmp/vob-t5-r2-hub.log`.
- `pnpm --filter ./apps/ui test`: PASS, 34 tests in 8 files;
  `/tmp/vob-t5-r2-ui.log`.

The full gate reports existing lint information/warnings and the existing broken
image symlink warning. No validation was skipped. Checkout-local ignored
dependencies/build outputs remain; no remote jobs or cleanup remain.

### Round 3 remediation (parent)

- **T5-L2 (round 3):** notification deep links scroll once per link: `apps/ui/src/lib/scroll-once.ts` remembers the hash it
  scrolled to, so the 60 s monitoring refetch (and the approvals queue refetch, which had the same pattern) no longer
  pulls the owner back. `scroll-once.test.ts` covers a repeated call and an item that appears later.

