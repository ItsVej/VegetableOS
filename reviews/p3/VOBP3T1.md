# Review record: #VOBP3T1 (per-node ledger with JSONL export)

- **Branch:** `vob/p3/t1-ledger`, stacked on #VOBP3T9 (`vob/p3/t9-real-hardware`, PR #30); implemented on `master`
  (`2e5e1e1`) and rebased unchanged. The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T1; …)` line);
  skills: `code-review`, `tdd`; focus: schema, permissions, trusted and untrusted tagging.
- **Implementation:** GPT-6.1 Sol (high reasoning) on `db-xps-02`; the round-2 and round-3 fixes by the parent (Claude
  Opus).

## What it does

`veg-common::ledger` is a per-node, host-only SQLite ledger (`/var/lib/vegetableos/ledger.sqlite`, root 0600 in a 0700
directory, opened with `O_NOFOLLOW`, WAL asserted). Records are append-only: the API only inserts, and SQLite triggers
reject `UPDATE`, `DELETE` and replacement. Every record carries a mandatory trust tag (trusted host fact or untrusted
guest/model-derived), node, actor, kind and a validated payload. Vej scores can only be untrusted; verified or consumed
approvals can only be trusted. A correction must keep the kind, may not let an untrusted record correct a trusted one,
must reference an earlier record, and each record has at most one direct correction (a unique index). Strings are
restricted identifier, repository and branch grammars, and decisions use a closed rule code, so free text (and with it
secrets) cannot be stored. The schema covers tasks, decisions (linked to request, reservation and operation digest),
spend reservations (with route, subscription by default), approvals (operation and expiry), publish bindings, snapshots
and Vej scores, with forward-only migrations and an extensible kind table. `veg-node ledger export` writes one UTC day
as deterministic 0600 JSONL, opening the ledger read-only.

New crates: `rusqlite` with bundled SQLite (public domain), `libsqlite3-sys`, `hashlink`, `hashbrown`, `foldhash`,
`thiserror`, `fallible-iterator`, `fallible-streaming-iterator`, `sqlite-wasm-rs`, `rsqlite-vfs`, `pkg-config` and
`vcpkg` (MIT, Apache-2.0 or Zlib).

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T1.round1.opus.txt) | NOT CLEAN (4 medium, 5 low) | tests assumed gid = uid (would fail on CI runners); unconstrained corrections let untrusted records override trusted ones; free-text fields could hold secrets; schema too thin for the broker and publisher |
| Opus 2 | [`round2`](VOBP3T1.round2.opus.txt) | NOT CLEAN (3 low) | correction lookup without an index; a silent default for the reservation route; tests depended on the checkout's directory modes |
| Opus 3 | [`round3`](VOBP3T1.round3.opus.txt) | NOT CLEAN (1 low, test-only) | the test helper's ancestor check was looser than the ledger's |
| Opus 4 | [`round4`](VOBP3T1.round4.opus.txt) | **CLEAN REVIEW** | none |

## Final evidence

On `db-xps-02` at the final commit: `mise run check` passes (16 ledger and 2 export tests among the Rust tests) and
`cargo deny --offline check` passes (advisories, bans, licences, sources; the advisory fetch is not available to the
implementer, so the cached database was used).

## Final verdict

**CLEAN REVIEW** (Opus round 4).

## Follow-ups

- Optional review nits: a test for the unique index on its own; collapsing the unreleased v1–v3 migrations into one;
  a read-only open with no WAL sidecars present.
- The nightly export timer and the transfer to the workstation are scheduled with the operations work.
