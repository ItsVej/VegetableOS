# Vej metric definitions

Use host-local scoring ledgers, grouped by source, bundle and collection window.
All scores are untrusted; labels and consent transitions are trusted provenance.

- Required-label coverage: labelled distinct required digests / all distinct
  required digests. Required means any comparison deferred a rules-urgent event
  or any model prediction selected digest. Require coverage 1 before drawing a
  missed-urgent conclusion. Also report overall label coverage to expose selection.
- Missed urgent: paired rule and effective-model misses on the same owner-labelled
  urgent events. Keep approval, spend and other-alert strata separate.
- Digest load: distinct latest phase=route comparisons with chosen_now false. Repeated
  notifications use the latest phase=route comparison per event; required labels use any row.
- Scoring latency: shadow_observation.latency_micros measures local elapsed time
  from consent/audit preparation through the bounded transport and parsing, before
  the observation append. Report scored and abstained attempts separately; compute
  p50/p95 over scored attempts for hosted end-to-end latency. This is not local
  inference latency and cannot establish kill test 5's local latency bar.
- Urgency calibration: join shadow_observation.record.task_scope_id to
  attention_outcome.event_digest. Choose the latest scored observation preceding
  the final comparison. Brier is mean (p-y)^2; ECE uses ten equal-width probability
  bins, weighting absolute mean confidence minus mean owner_urgent by bin size.
  Include label coverage, bin counts and reliability diagram; never count missing
  labels as negative. Scope and urgency are different targets.

Scope ECE against approve/deny is **not currently computable**. The node journals
record consumed/verified approvals and decisions in node-local operation-digest
spaces; the hub scoring ledger has no verified terminal deny stream or durable
join to those outcomes. Urgency adjudication is not a scope label. Do not infer
scope labels from disappearance, expiry, consumption or an urgent/digest label.
A later host-only outcome export must join the canonical operation ID through
the same host-local HMAC and explicitly record approve/deny and source before
scope ECE, false-clear rate or prompt-reduction bars can be evaluated. Therefore
these changes cannot establish a full kill-test-5 pass or justify post-beta gating.

The dedicated Vej service owns the routing ledger at
`/var/lib/vegetableos-vej/scoring/ledger.sqlite`, including hub observations,
routes, consent and owner labels. Collection observations are separate in
`/var/lib/vegetableos-vej/collection/ledger.sqlite`; they have source/row pseudonyms
and cannot be joined to canonical approval IDs. Run offline labels as veg-vej
with the service stopped.
Socket timeout/crash/invalid-response fallbacks occur in the hub and may have no
comparison row; reconcile notification counts against service outages before
claiming complete metric coverage. The 250 ms hub socket deadline is distinct
from Pea's 200 ms HTTP budget. Neither changes the local-inference latency bar.

Comparison rows come from the hub after its effective route is selected. Timed-out
proposals are never recorded as effective model routes. Fire-and-forget audit loss
can reduce coverage; reconcile against notification counts and never count missing
rows as successes. Collection runs on its own thread and ledger.
