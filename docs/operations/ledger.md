# Node ledger

Host components use `veg_common::ledger::Ledger` to append typed events to
`/var/lib/vegetableos/ledger.sqlite`. The immediate directory must be root:root
0700 and the database root:root 0600. Existing insecure paths are rejected rather
than silently repaired. WAL sidecars inherit the database's private mode. Never
mount the directory in a workspace or expose a write API to guests.

Every event has an increasing node-local ID, UTC Unix-second timestamp, node,
component, explicit trust, kind and closed JSON payload. Trust describes the
source: guest/model-derived observations must be untrusted, even when recorded
by a host component. Vej scores are always untrusted and shadow-only. Neither a
score nor a recorded approval authorises an operation: deterministic host policy
and node-side passkey verification remain responsible for enforcement.

Corrections append another record with `corrects` referencing an earlier ID of
the same kind. An untrusted record cannot correct a trusted one. Only one direct
correction per record is allowed; further revisions must correct that correction,
forming a chain. The API validates this inside an immediate transaction and a
BEFORE INSERT trigger enforces it for raw SQL. There are no update/delete methods, and SQLite triggers also reject update, deletion
and replacement. Root can still alter the database or remove triggers: there is
no hash chain or tamper-proof claim. Migrations are transactional and forward
only; newer schemas fail closed. SQLite uses WAL, FULL synchronous writes and a
60-second busy timeout. SQLite's native bounded busy backoff lets `BEGIN IMMEDIATE`
wait through bursts of FULL-synchronous appends on loaded disks; persistent
contention still returns an error. This connection-level setting also covers
migration and egress writes. Append is not replayed, avoiding duplicate events. Keep the database and its WAL together for live backups;
JSONL is the portable daily export.

Reservations record reserved/committed/released events with task, reservation ID,
UTC day, integer millionths of a US dollar, and token/request quantities. The
broker task must implement atomic ceiling checks and reservation transitions;
this ledger task provides storage, not budget enforcement. Snapshot events retain
workspace, clean/crash kind, pair name, creation/expiry and restore outcome. The
existing snapshot recovery journal remains authoritative for lifecycle recovery.
Restore only covers local disks; it never reverses pushes, messages or spend.

## Nightly export

Run as root after UTC midnight, for the previous UTC day:

```sh
utc_day=$(( $(date -u +%s) / 86400 - 1 ))
veg-node ledger export "$utc_day" "/var/lib/vegetableos/exports/$utc_day.jsonl"
```

Provision `exports` root:root 0700 first. Output files are created exclusively,
0600, one object per line in ascending record-ID order, then synced. Existing
files are never overwritten. An empty day produces an empty file. Failed writes
are removed for retry. Export completed days after writers have finished any
late records; re-export to a different filename if needed.

A future root systemd oneshot and timer should run this command at 00:10 UTC with
`Persistent=true`. Timer installation and authenticated workstation transfer are
not part of this task. No service or transfer credentials are stored in the
ledger. Closed payload schemas reject unknown fields. Identifier-like values,
including optional decision detail, use `[A-Za-z0-9._-]{1,128}`. Repositories use
exactly two such components (`owner/name`, excluding `.` and `..`); branches use
Git's branch ref grammar, bounded to 255 bytes. Digests are lower-case hex.
Decisions use a closed `RuleCode`, never a URL, header, model response or free-text
reason. These grammars constrain metadata; callers must still never supply a
credential disguised as an identifier.

## Payload versioning and broker integration

Every payload schema change MUST increment SQLite `user_version`, including
changes that need no DDL. Older binaries reject newer databases rather than fail
partway through export. `Ledger::open_read_only` requires an existing matching
schema and WAL mode; export never creates or migrates the database.

Version 3 adds decision `request`, optional `reservation` (denials before reserve
have none), optional `operation_digest`, `rule: RuleCode` and optional identifier
`detail`. Approval adds `operation: OperationKind` and `expires_utc` (Unix seconds).
Verified/consumed approvals must be trusted; this records verification, never
performs it. Reservation adds `route: ReservationRoute`; its Rust/serde default is
`Subscription`. `Metered` is explicit historical/accounting metadata, not authority
to fall back or enable that route. The broker owns expiry, replay, transitions,
spend policy and route enforcement.

The v2-to-v3 migration removes legacy free-text reasons, marks decisions
`legacy_record`, assigns request `legacy-<record-id>` with no reservation/digest,
adds subscription routes, and marks old approvals `operation=legacy`, expiry 0
(already expired). These markers do not assert a historical operation or verified
link. Incompatible old approval trust fails closed. The one-time table rebuild
preserves IDs and original records; subsequent kind additions insert into
`record_kinds` within a versioned migration, without rebuilding `records`.

`Ledger::open_owned(path, (uid, gid))` supports explicit host ownership for
integrations/tests; node production and export always require `(0, 0)`.

Guest-authored egress requests and their `egress-host-*` Decision records are
`Untrusted`, even though the broker authenticates the workspace and writes them.
The chunks use `Deny` / `ApprovalRequired` to store pending request metadata in
schema v3, not a host policy denial. Decision consumers (including rollups and
Vej scoring) must filter on trust before treating records as host policy decisions.
The request label identifies the host chunks for preimage recovery; see the
[egress encoding](../../deploy/smokescreen/README.md).
