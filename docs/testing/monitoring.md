# Monitoring bench integration outline — #VOBP5T4

`cargo xtask itest monitoring` prints this outline and returns failure intentionally:
it must never claim an unexecuted Incus integration passed. Run later on the ProBook
bench in a disposable dev VM. Do not run against an appliance or create real pressure.

1. Boot the image with a provisioned pool, enrolled local node and configured owner
   Access. Start a workspace, bot and runner VM from the installed template. Verify
   the monitoring timer is enabled and submits once per minute. Confirm Incus has
   no TCP metrics listener; capture the Unix-socket `/1.0/metrics` response.
2. Compare host CPU and memory with `/proc/stat` and `/proc/meminfo`, PSI with
   `/proc/pressure`, filesystem usage with `statvfs`, network byte totals with
   `/proc/net/dev` (physical interfaces with `/sys/class/net/<name>/device` only:
   loopback, bridges, taps and veth links are excluded), and both pool percentages with `lvs`. Compare each default-project
   VM's selected OpenMetrics counters. Guest metric labels must not reach the UI.
3. Query owner node and workspace metrics with a valid owner session. Verify seven
   days of five-minute last-observation rollups, workspace projection, freshness and
   accessible gauges, sparklines and history tables. Anonymous callers, bearer-only
   callers, node certificates on the owner port and guest callers must be denied.
4. Submit synthetic samples to `POST /nodes/{id}/metrics` through a disposable enrolled node certificate: pool
   data/metadata 79.99 then 80, memory PSI 9.99 then 10, subscription quota 89.99 then
   90. Confirm only inclusive threshold crossings produce the corresponding alerts.
   No admission, budget or policy state may change because of monitoring.
5. For a running VM omit metrics for 299 then 300 seconds; confirm only the latter
   triggers `stuck_vm`. Recover metrics and repeat to verify timer reset. A stopped
   or idle VM must not trigger this rule. Stop collection for 179 then 180 seconds
   and verify `node_offline` using the hub's receipt clock, without an API reader.
   Repeated maintenance ticks and a hub restart must not repeat the outage event;
   ingestion emits one `node_recovered` event. Nodes unseen for seven days age out.
6. Advance the disposable store's test clock beyond seven days. Confirm samples and
   alerts prune, row counts stabilize, SQLite reuses pages, and the page ceiling is
   enforced. Restart the hub and check retention, alerts and monotonically increasing
   notification cursor IDs survive. Exercise a full disk and confirm an error rather
   than successful ingestion or unbounded growth.
7. Attempt another node ID, oversized JSON, unknown host metrics, negative host
   values and non-finite numbers. Confirm refusal and unchanged rollups. Invalid
   workspace entries instead drop independently with a counted log diagnostic;
   the host and valid neighbours must survive. Test guest device labels with commas,
   quotes, equals, long text and invalid UTF-8, malformed numbers, and sums above
   the wire bound. Only the offending line/entry may disappear. Post generic
   `tasks`/`completions` to `/nodes/{id}/telemetry` and confirm both owner projections
   remain intact after metrics ingestion.
8. Reserve broker tokens/requests near the task and day limits; compare the root-only
   `monitoring` control command to reserved plus settled totals. Confirm its command
   issues no credentials, reservations or ledger entries. Dollar quotas are not used
   on the subscription route. Verify no secrets appear in telemetry or alerts.

Record Incus/image versions, resource overhead, commands, expected/observed results
and artifact locations in the phase review. A real browser/phone is still required
for layout and accessibility verification. Web Push delivery belongs to #VOBP5T5;
`Store::notifications(node, after_id)` is its persisted, bounded read-only hook.

All SQLite open/register, ingest, maintenance and owner query work runs through
`spawn_blocking`, with a database mutex separate from the async inbox mutex.
The shipped fleet MCP `metrics` tool authenticates Access and per-client bearer
credentials, validates the exact node argument, and reads `Store::query` through
`rollup::run`. Fleet clients have fleet read scope; workspace selectors and extra
arguments are rejected. The monitoring query performs no writes or approvals;
MCP admission and audit state still update separately.
