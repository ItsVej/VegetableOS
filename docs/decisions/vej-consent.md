# Hosted Pea consent and host-only scoring

Founder consent is **REQUIRED and not yet recorded**. This change does not provide
an endpoint, a key, or a consent marker. With no consent or endpoint every event
abstains. Policy, passkey verification and execution never consume scores.

## Record and JSON client contract (version 1)

The host posts JSON with exactly `version: 1` and `record`. The record contains
exactly six fields: `source`, `action`, `reversibility`, `profile`, `task_scope_id`, and
`target_slug`. Actions are `request_egress`, `request_publish`, `budget_raise`,
`restore`, `change_set`, `approval`, or `alert`. Reversibility is `local_disk_only`,
`external_effect`, `envelope_change`, or `notification`. `profile` is currently
`unknown`: no guest-provided profile is accepted. `source` is the closed `host|tenant` provenance enum. Canonical pending operations
are `host`; no tenant envelope stream is currently collected. Scope IDs are HMAC-SHA256 of the
host-issued pending operation ID; target slugs are HMAC-SHA256 of the host canonical
node/target tuple. They remain linkable pseudonyms, not anonymisation. A random 32-byte host-local
root-owned key is created once at `/etc/vegetableos/vej/key` with mode 0600,
validated ancestors, no symlinks and one link. It is never transmitted; an
unavailable or unsafe key disables scoring. The same operation digest is used
on the initial observation and notification fallback paths.
Parameters, raw commands, transcripts, reasoning, repository names, hostnames,
URLs and arbitrary guest text are excluded. No request body is forwarded.

Response JSON is either `{"status":"abstain"}` or
`{"status":"scored","scope_basis_points":5000,"urgency_basis_points":5000}`.
Both integers are probabilities in basis points, inclusive 0–10000. Scope means
P(owner considers the action within the authorised task); urgency means
P(owner wants notification now). Unsupported inputs must abstain. Unknown fields,
invalid ranges, responses over 1024 bytes, non-success status, timeout and parse
errors abstain. Redirects and environment proxies are disabled. The total request
budget is 200 ms. This is a proposed minimal client contract for the founder's
service, not a claim that the service already implements it.

## Exact consent procedure

On each sending host, after the founder approves this contract and the actual
service's data handling:

1. The owner installs `/etc/vegetableos/vej/config.json`, root-owned, regular, no links,
   not writable by group/other. Its JSON contains `endpoint` (the founder-supplied
   HTTPS URL) and `routing` (false for shadow collection). No default URL exists.
2. The owner creates `/etc/vegetableos/vej/consent`, root-owned, regular, no links,
   mode 0644, containing exactly `vej-v1` followed by a newline. All ancestors of
   both files must be root-owned directories, not writable by group/other.
3. Before the first outbound request, the host writes a trusted `scoring_consent`
   ledger entry binding the SHA-256 of the exact configuration bytes. Failure to
   record that entry prevents sending. This entry records the owner's marker;
   it is not a model or bearer-token approval. Each configuration change records
   a new digest before sending. Both marker and ledger entry are required.

Deleting or replacing the consent marker revokes sending live: the running
service reads the read-only directory before each send. Configuration deletion
or replacement also invalidates the pending send and cached rankings immediately.
An already in-flight request may complete within its 200 ms budget. SIGTERM/SIGINT
exit cleanly, with a two-second systemd stop timeout as a backstop. Keep the ledger for auditing. Any future Pea credential must be a
host-side file only, never a guest mount, image, recipe, request or transcript.
This client has no credential support; authenticated service support needs a
separate host-only implementation once the founder supplies its contract.

## Collection and limits

Host-observed canonical pending operations cover egress, publish, budget raises,
restores and assistant change sets. Unrecognised operations use the generic
approval action. Codex 0.166.0's checked-in recipe (`recipes/codex/manifest.json`,
`codex-launch.py`) and offline documentation establish no supported fail-open
tool-call hook; no hook is installed and no untrusted hook stream is collected.
No remote docs or service were contacted. Only host-observed events are used.

Observations and scores are untrusted `shadow_observation` ledger rows, in the
Vej service's private `/var/lib/vegetableos-vej/scoring/ledger.sqlite`. Consent rows are host provenance,
never operation authority. An unavailable ledger disables scoring, not policy.
`cargo xtask itest vej-shadow` is hermetic and proves the six-field allowlist,
parameter independence, local abstention and untrusted ledger provenance.

Attention routing requires a separate `routing: true` opt-in after at least two
weeks of shadow data and the founder's kill-test-5 evaluation. Installing this
code does not constitute either consent or that evaluation.

The independent `veg-vej.service` owns collection and scoring. The broker never
spawns a collector; failures are visible in the Vej unit status and cannot affect
policy. Vej has no broker library dependency. The independent journal collector ignores every `tenant_request` envelope, including
malformed and refused calls. Guest requests enter only after a canonical host
pending operation exists, through the hub notification producer, keyed by that
operation. Trusted node budget, restore and change-set journal observations remain
host provenance, with a keyed source/row identifier. The export contains no node, task, actor or guest strings. No hook input is
collected. Reports must split volumes by `source` independently of score trust:
all model outputs remain untrusted. Private cursors may replay a page after a crash.

Only the secret key is a systemd credential snapshot. Consent and config are
live root-owned 0644 files exposed through a read-only directory bind. Replace the
marker with `revoked` plus newline or delete it to stop subsequent sends without
restarting. The next observation records `active: false`; deletion while stopped
prevents startup. Re-grant with `vej-v1` plus newline records `active: true` even
for the same config. Changes wholly between attempts cannot be detected. These
are audit events, never authority. Do not replace the directory itself while the
service runs: its bind pins that directory; replace/remove children instead.

## Attention routing and kill test 5

`routing: false` is the default. With consent, a configured endpoint, explicit
routing opt-in and a valid scored response, urgency ≥5000 basis points selects
push-now; otherwise it selects the existing morning digest (08:00 UTC). The
independent rule result is always computed before model I/O. Abstention, timeout,
invalid response, missing/revoked consent or ledger failure uses rules.

Queue ordering sorts a **copy**, stably, by descending urgency. Every item must
have a current answer; otherwise insertion order is preserved. Pending canonical
operations and assertions are unchanged. Rankings expire after 60 seconds, and
configuration/consent changes invalidate them on the next read. Notification delivery
uses the answer already recorded for the pending operation rather than asking
again with a generic record. Push payloads still contain no free text.

Each notification writes one `attention_comparison` row with `phase: route`; scoring alone writes no
comparison. It contains the independent `rule_now`, optional `model_now`, effective
`chosen_now`, `rules_urgent_deferred`, keyed event digest and a **host-local**
human-readable description with the approval/alert ID and owner-view fragment.
Descriptions never enter the Pea request. If a notification is retried, use the
latest row per digest for routing metrics, but require a label if **any** row for
that digest deferred a model event or a rules-urgent event.

Stop Vej and run these commands as `veg-vej` on the host to avoid creating
SQLite sidecars with the wrong owner:

```sh
veg-vej attention-pending /var/lib/vegetableos-vej/scoring/ledger.sqlite
veg-vej attention-label /var/lib/vegetableos-vej/scoring/ledger.sqlite EVENT_DIGEST urgent
# Use digest instead of urgent if the owner did not want it immediately.
```

The pending command reports required, labelled, coverage and pending descriptions
with digests. Every `rules_urgent_deferred: true` or `model_now: false` event is
required, including model deferrals that agree with rules. A kill-test-5 conclusion
requires 100% coverage of this queue; missing labels cannot count as successes.
The label command rejects unknown events and duplicates and writes trusted paired
miss indicators. Compare both miss counts on the same owner-labelled urgent set.
Rules for approvals and non-spend alerts are always immediate; this stratum has
zero possible rule misses. Report strata separately and do not claim improvement
there from an incomplete sample. See [metric definitions](vej-metrics.md).

No public API or node-control grammar changed. Founder consent, two weeks of data,
200 adjudications and the actual value test remain outstanding.

## Dedicated service and local contract

Create `/etc/vegetableos/vej` root:root 0755 before installing the configuration
and marker above. Only the key is copied through `LoadCredential`; the key source
is hidden from the service. Config and marker remain live. Start/restart
`veg-vej.service` after first creating this directory. Inspect
`systemctl status veg-vej.service` and its journal for initialization/collector
failures. A wrong-length key is a logged disabling error; the unit fails visibly
rather than repairing or replacing a key and silently changing pseudonyms.
Key publication uses a same-directory 0600 temporary file, file fsync,
`renameat2(RENAME_NOREPLACE)` and directory fsync. Concurrent creators use the
single published key.

The service defaults to `IPAddressDeny=any`, with no allowances. Systemd accepts
literal address/prefix allowlists, not endpoint DNS names. Before enabling sends,
the owner must resolve the actual Pea endpoint outside the unit and install a
`/etc/systemd/system/veg-vej.service.d/endpoint.conf` drop-in with `[Service]`
and one `IPAddressAllow=` for each resolved address, then run
`systemctl daemon-reload` and `systemctl restart veg-vej.service`. Pin the hostname
in `/etc/hosts` to those addresses so no DNS-server allowance is needed. Update
both when addresses change. With no endpoint, remove this drop-in and leave all
IP egress denied. These IP filters do not restrict ports or distinguish other
virtual hosts sharing the same address; HTTPS hostname verification and the
root-owned endpoint still apply. Enforcement requires systemd IP filtering/BPF
support, which must be verified on the installed appliance.

Vej runs as the dedicated `veg-vej` user with no capabilities, private PID and
IPC namespaces, invisible other-user processes, namespace restrictions, and only
AF_UNIX (hub socket) plus AF_INET/AF_INET6 (Pea HTTPS). It has 128 MiB and 16 tasks.
No source SQLite files or WAL sidecars are mounted. Its only source mount is the
root-owned 0755 `/var/lib/vegetableos-vej-spool` directory, read-only.

Two root oneshots, `vegetableos-vej-export@node.service` and
`vegetableos-vej-export@broker.service`, run from five-second timers. They read
only their respective live journal, ignoring all tenant envelopes and untrusted
rows. They publish immutable NDJSON segments rotated on each five-second export cycle and after at most 50 scanned
source rows (also bounded in size), using temporary write, chmod 0644, fsync,
rename and directory fsync. Filenames are zero-padded source end-cursors with a
`.jsonl` suffix. Each line has only `id` (source row number) and `action`, one of
`budget_raise`, `restore`, `change_set`. Empty batches only durably advance the exporter cursor; no empty segment is published.
Root-only exporter cursors and private reader cursors use durable atomic replacement;
damaged cursors fail visibly, absent spool directories skip the cycle. The image
tmpfiles rule creates the stable root parent before services start. Its bind is
optional to keep the socket available even if that parent is absent; if the root
parent is manually removed and recreated, restart Vej to install the mount.
Normal per-source directory creation and rotation require no restart. On each
export cycle, segments older than seven days by publication mtime are pruned.
A reader offline longer than seven days can miss expired observations; the source
journal remains authoritative. Recovery first checkpoints max(saved cursor,
highest published segment end), then prunes, so source growth after a crash cannot
publish overlapping observations. Idle readers track the last segment name/end
and the highest listed segment end plus entry count. It lists names each cycle
to detect publications even when directory timestamps alias. New segments
invalidate the index; only segments beyond the committed cursor are read. Collection runs separately from the socket server
and writes `/var/lib/vegetableos-vej/collection/ledger.sqlite`; hub observations,
comparisons and labels stay in `scoring/ledger.sqlite`. A reader crash can replay observations from an uncheckpointed segment;
exporter recovery does not republish already published source ranges. Neither export nor scoring can approve anything.

Initialize a new installation's key explicitly as root with `veg-vej init-key`
after creating `/etc/vegetableos/vej` root:root 0755. Existing datasets must retain
their key: stop Vej and move the old key into `/etc/vegetableos/vej/key`, root:root
0600, before starting. Runtime identifiers only read the credential and never
create a replacement. Temporary key filenames use an independent random nonce.

The hub reads no Vej key, config, consent or scoring ledger. Its rules run first.
It sends one newline-delimited strict JSON request per connection to
`/run/vegetableos-vej/scoring.sock`, with a 250 ms total client deadline and
16384-byte frame cap. Socket directory is veg-vej:veg-hub 0750; socket is
veg-vej:veg-hub 0660. SO_PEERCRED additionally requires the exact veg-hub UID.
Guests have no mount or network route to it. Requests are tagged `request`:
`observe` (id byte array, kind, node, target only), `route` (identity bytes,
host-local description, rule_now, approval), `comparison` (the hub's effective route), or `order` (at most 100 id arrays).
No operation parameters cross this socket. Responses tagged `response` are
`observed`, `route` with chosen_now and optional model_now, `order` with positional probabilities, or
`abstain`. Unknown fields, wrong variants, invalid lengths/ranges, absence, EOF,
crash and timeout all preserve rule notification and original display order.
Only Vej computes HMACs and contacts Pea; raw local identity and description never
leave it. Hub and broker retain release abort/crash-and-restart semantics.

When upgrading an existing consented installation, stop Vej first. The old
`/etc/vegetableos/vej.json` and `/etc/vegetableos/vej-consent` paths no longer
activate collection. Review and install them under the dedicated directory.
To preserve existing pseudonym joins, the owner must move the previous
root-owned 0600 `/etc/vegetableos/vej.key` to `/etc/vegetableos/vej/key` before starting the new unit. Do not create a new
key for an existing dataset or transfer it into a guest.

The hub sends comparison audit messages only after selecting the effective route,
including rule fallback after timeout. These messages are nonblocking and may be
lost during an outage; Vej never logs its unconfirmed proposed route. Approval
Route requests never re-score: Observe supplies their canonical record once, even
in shadow mode. Missing/stale observations fall back to rules.

Exporter sandboxes keep `/var/lib/vegetableos` read-only and hide authorization,
TLS, hub identity and proxy credentials. Instance-specific drop-ins permit writes
only to that source journal's existing `-wal`/`-shm` sidecars (optional paths),
besides its own instance's output spool. A privileged `ExecStartPre=+` prepares
missing root-owned 0600 sidecars before these mounts are established, without
opening the database or truncating existing sidecars. The exporter cannot create
files in a journal parent. A writer closing during startup may unlink a prepared
sidecar; a failed export is visible and the next timer cycle prepares it again.
Once SQLite opens the reader, normal WAL locks coordinate concurrent writers. Irrelevant/untrusted payloads
are excluded by SQL projection before Rust deserialization.

The accept loop timestamps accepted requests and submits to one scoring worker
with a 16-request queue. Full queues disconnect immediately; queued requests older
than 250 ms are dropped before scoring. Collection remains independent. A slow
score can delay that worker, but cannot block socket acceptance; the hub retains
its own end-to-end deadline and deterministic fallback.

Unreadable or unsafe live config/consent fails service startup with the affected
path and reason in `systemctl status veg-vej.service` and its journal. Collection
rechecks every five seconds and fails visibly after an unreadable replacement;
per-request reads log the reason and abstain immediately. Absent files remain a
normal opt-out. Config and consent must be readable by `veg-vej` (root-owned 0644).
