# Offline gate and containment evidence

When `CARGO_NET_OFFLINE=true`, `mise run deny` uses `cargo-deny --offline`. Its advisory verdict is limited to the locally cached database, which may be stale. An offline PASS is not evidence that current advisories were fetched. Record the database revision/date and rerun online before release in a separately authorized connected task.

The production-tap containment probe can be intercepted by Incus rules before reaching VegetableOS rules. A successful denial on that tap proves effective containment, not attribution to VegetableOS's drops. The isolated scratch-tap test proves the latter rules independently. Do not report the production result as VegetableOS counter evidence. Proving both on the production tap requires an isolated bench rule-order experiment and before/after counters; never disable an active fleet's fence merely to obtain attribution.
