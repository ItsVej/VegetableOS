# Node ledger

Host components use `veg_common::ledger::Ledger` to append typed events to
private component ledgers. The node ledger is `/var/lib/vegetableos/ledger.sqlite`;
the complete export inventory is documented below. The immediate directory must be root:root
0700 and the database root:root 0600. Existing insecure paths are rejected rather
than silently repaired. WAL sidecars inherit the database's private mode. Never
mount the directory in a workspace or expose a write API to guests.

Every event has an increasing ledger-local ID, UTC Unix-second timestamp, node,
component, explicit trust, kind and closed JSON payload. Trust describes the
source: guest/model-derived observations must be untrusted, even when recorded
by a host component. Scores in older ledgers, from the retired Vej service, are
always untrusted and shadow-only. Neither a score nor a recorded approval authorises an operation: deterministic host policy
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

The image enables `vegetableos-ledger-export.timer`: 00:10 UTC,
`Persistent=true`, backfilling missing files for the previous seven UTC days.
The root oneshot provisions `exports` as root:root 0700; files are exclusively
created, 0600 and synced. Failed writes are removed for retry. Existing files
are skipped successfully and never overwritten; re-export late records to another filename.

The authoritative inventory is `authoritative_ledgers()` in
`crates/veg-node/src/export.rs`:

| Source | Events |
| --- | --- |
| `/var/lib/vegetableos/ledger.sqlite` | Node approvals, egress grants, break-glass restore decisions, past publication decisions |
| `/var/lib/vegetableos/broker/ledger.sqlite` | Broker spend, reservations, model and tenant decisions, guest egress requests |
| `/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite` | Hub fleet-MCP allow/deny audit |
| Each `ledger` path in root-owned `/etc/vegetableos/publisher-receivers/*.json` | Decisions of the retired host publisher's receivers; normally `/var/lib/private/vegetableos-publisher-<workspace>/ledger/events.sqlite` |

Keep the receiver configs and ledgers of the
[retired publisher](#retained-publisher-data) while their history must stay in the export.
Fixed sources require root ownership; receiver ledgers retain their host service
uid/gid and private path checks. No guest path or guest-supplied inventory is used.
The hub's monitoring database is derived telemetry; its clients database contains
authentication state, not an event ledger. Snapshot lifecycle recovery files,
approval state and the restore journal retain their existing operational roles;
they are not SQLite event ledgers and are not included.

The first JSONL object is a coverage header (`{"coverage":[...]}`) listing each
source's `source_ledger`, `status` (`present`, `missing`, or
`not_applicable_for_role`) and, for failures, `error`. The fleet-MCP source is
expected only on a hub (`/etc/vegetableos/role` contains `hub`); on other nodes
it is not applicable. Missing includes unreadable, unsafe, corrupt or incompatible
sources: they are reported in the pulled file and journal while other sources
continue. A present source with no events is distinguishable from a missing one.

Subsequent JSONL objects retain the existing record fields and add `source_ledger`
(the absolute ledger path). Order is `timestamp_utc`, source path, then local
record ID; IDs and `corrects` references are scoped to that source. Consumers
should read the header separately and remove the provenance field before decoding
with the strict shared `Record` type. Payload schemas remain closed. An empty day
contains only the coverage header.

Trust labels are preserved, but are only as trustworthy as their source. In
particular a compromised receiver can self-assert labels in its own ledger;
`source_ledger` identifies that boundary. Export does not authenticate a label or
turn it into authority. Typed payload validation retains guest-text bounds
(tenant body at most 1024 bytes, hex encoded).

Reads use SQLite read-only WAL mode and a 60-second busy timeout, with no schema
migration or write transaction. The sandbox permits sidecar creation in the fixed
ledger directories. Receiver directories under `/var/lib/private` remain read-only:
if their WAL sidecars cannot be opened or recreated, their coverage is `missing`
with the open error, rather than suppressing every other source. Never use
`immutable=1` for a live ledger: it could omit committed WAL events. The merged
result is per-source consistent, not a simultaneous cross-daemon snapshot.

A malformed publisher config is reported the same way: its path appears in the
coverage header as `missing`, and every other source is still exported.

Daily files are never rewritten. To recover events a `missing` source left out
(for example a receiver volume that was not mounted at 00:10), mount it, then run a
manual export as root, outside the timer's sandbox, to a new file name:
`veg-node ledger export <day> /var/lib/vegetableos/exports/<day>.reexport.jsonl`.

On the owner's workstation, with the existing Access-protected hub SSH alias
configured (its ProxyCommand uses `cloudflared access ssh`), pull the hub's own export:

```sh
utc_day=$(( $(date -u +%s) / 86400 - 1 ))
mkdir -p ./ledger-exports
chmod 700 ./ledger-exports
umask 077
scp veg-hub:/var/lib/vegetableos/exports/"$utc_day".jsonl ./ledger-exports/
```

The alias selects the owner-authorized root account on the hub. Pull is hub-local
only for now. In Phase 8 (adoption, second node), the hub will collect non-hub
nodes' exports over the node mTLS link. Each node keeps its local timer/export so
its file is ready. No jump-host forwarding policy is widened. No node push,
outbound transfer job or new credential is installed. Retention is owner-managed.

No service or transfer credentials are stored in the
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
partway through export. `Ledger::open_read_only_owned` requires an existing
matching schema and WAL mode; export never creates or migrates the database.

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
integrations/tests; node production requires `(0, 0)`. Export uses
`open_read_only_owned` for receiver service ownership and root for fixed sources.

Guest-authored egress requests and their `egress-host-*` Decision records are
`Untrusted`, even though the broker authenticates the workspace and writes them.
The chunks use `Deny` / `ApprovalRequired` to store pending request metadata in
schema v3, not a host policy denial. Decision consumers (including rollups)
must filter on trust before treating records as host policy decisions.
The request label identifies the host chunks for preimage recovery; see the
[egress encoding](../../deploy/smokescreen/README.md).

The root exporter reads the fixed fleet-MCP ledger in a child running as `veg-hub`
(with supplementary groups cleared), merging its JSON rows into the daily export.
SQLite therefore creates any WAL sidecars as the hub user. The export unit has
`CAP_SETUID` and `CAP_SETGID` solely for this drop; it does not use `CAP_CHOWN`.
The `ledger hub-read <UTC-day>` helper refuses callers other than `veg-hub` and
can read only that fixed ledger path.

## Retained publisher data

Decision 79 retired the host publisher. A hub that used it before v0.1.0-beta.20
still has its data, and no update, workspace delete or restore removes any of it:

| Path | Content |
| --- | --- |
| `veg-workspaces/veg-publisher-WORKSPACE` | 4 GiB volume with the staging repository and receiver ledger, mounted at boot on `/var/lib/private/vegetableos-publisher-WORKSPACE` |
| `/etc/vegetableos/github/` | `storage-WORKSPACE.json` mount descriptors, binding records, and the GitHub App key and metadata |
| `/etc/vegetableos/publisher-receivers/`, `/etc/vegetableos/publisher/` | Receiver and publication configs |
| `/var/lib/vegetableos/publisher/WORKSPACE.git` | Root-owned publication repository |

Storage admission keeps reserving the full size of these volumes. To give the space
back, export the ledgers and copy the repositories off the disk first. Then, as root
on that machine, unmount the volume, remove its `storage-WORKSPACE.json` descriptor,
run `systemctl daemon-reload` and `lvremove veg-workspaces/veg-publisher-WORKSPACE`.
Never remove the pool or the volume group. Revoke an App you no longer use on GitHub.
