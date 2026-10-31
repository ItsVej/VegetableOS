# #VOBP4T1 review round 1 remediation

- Reviewed commit: `0930d985d6385a3e4c7a28cfd542379800ee9fb5`.
- Fix branch: `vob/p4/t1-roles-r1`. No PR created.
- Supplied independent verdict: **"Not a CLEAN REVIEW."**
- The supplied review names `code-review`, `security-review` and `tdd`. Its exact invocation
  was not supplied; no new independent review was run by this implementation sub-agent.
- Status: findings addressed below; independent re-review remains required before merge.

## Findings and resolutions

1. **M1, renewal:** startup reissues both leaves from the persisted CA when either expires within
   30 days, including expired leaves. A root/owner-only renewal journal is written and fsynced before
   replacing material and registry; each replacement uses a synced temporary file, rename and directory
   fsync. Startup replays the journal against the old/new pins, preserving the CA and node identity.
   The journal is removed and its directory synced only after both targets are durable. Expired leaves
   fail TLS configuration; signing failures stop startup. Tests cover stored expired/near-expiry leaves,
   failed signing, and crashes before material replacement, between replacements and before journal cleanup.
2. **M2, interrupted writes:** stale `*.new` files are removed only after checking regular-file type,
   effective-user ownership and a single link; symlinks are refused. Tests cover stale material/registry
   temporary files and a symlink. The hub unit limits starts to three per 60 seconds.
3. **L3, signing-key lifetime:** serving uses `ServingTls`, containing only the CA certificate, server
   key pair, node ID and pinned client DER. Enrollment material drops (and zeroizes its fields) before
   binding listeners. The accept loop never holds the CA key or client key.
4. **L4, inbox consumer:** a TODO explicitly assigns draining to #VOBP4T3; capacity remains 128 with 429.
5. **L5, accept loop:** a loopback test exercises the production `TlsAcceptor` loop and HTTP router.
   A pinned client can post to its own route, receives 403 for another node, and an unpinned CA-valid
   client is disconnected without a role or response.
6. **L6, image:** retained the Containerfile, enabled-unit list and hub unit. The unit checks now cover
   role gating, restart limits and key hardening settings. Image build and VM boot are deferred to the
   parent's bench run; they were not executed on this host.
7. **L7, subjects:** new certificates use CA CN `VegetableOS fleet CA`, server CN `veg-hub.local`
   (the existing hub TLS hostname) and client CN equal to the node ID. Subject assertions are tested.
   Existing CA identities are preserved during renewal.

## Compatibility

Existing `FleetTls` fields and `generate`/`server_config` signatures are unchanged.
Added `FleetTls::{serving,needs_renewal,renew_leaves}` and `ServingTls::server_config`.
Existing hub router, authorization and `node_principal` signatures are unchanged;
`serving_principal` and the internal shared accept-loop function are additive.
The material and registry schemas are unchanged; `tls/renewal.json` is a transient recovery journal.

## Validation

Validation ran locally on `db-xps-02` in the requested checkout.

- Targeted Rust tests passed before the full gate.
- `mise run install`: passed after the first full gate found missing JS dependency metadata.
- `mise run check`: passed (Rust/JS formatting, lint, types, tests, builds, dependency policy,
  Markdown links and script tests). Two existing hardware/privileged Rust tests remain ignored.
- `mise run deny`: passed (advisories, bans, licenses and sources).
- Image build and VM boot: not run, as assigned to the parent.

## Round 2 remediation

Opus round 2 (`claude -p ... --model opus`, skills `code-review`, `security-review`, `tdd`) on `4bf4c1c`:
not clean, one Medium (N1) and two Low (N2, N3). It found no defect in the renewal journal at any crash point.

1. **N1, renewal while running:** `serve_nodes` checks `ServingTls::needs_renewal` on a daily timer
   (first tick immediately) and returns an error when a leaf is inside the 30-day window. The hub then
   exits non-zero, `Restart=on-failure` restarts it, and startup renews the leaves from the stored CA.
   Test: `running_hub_exits_with_error_when_renewal_is_due` serves a leaf 61 days old and asserts `Err`.
2. **N2, journal negative cases:** `renewal_journal_that_changes_ca_or_matches_no_pin_is_refused`
   covers a journal with a different CA, a different CA key, and a registry matching neither pin; each
   makes `enroll` fail and leaves `tls/local.json` and `fleet-nodes.json` byte-identical.
3. **N3, CA end of life (known limitation):** leaves are capped at the CA's expiry, so in the CA's last
   30 days (ten years out) the hub refuses to start. CA replacement is a TODO against adoption (#VOBP8T1).
4. **Nits:** `node_principal` is now `#[cfg(test)]`. Transient serialisation buffers holding key bytes
   are not zeroized; accepted, since a process-memory reader already holds the server key.

## Review rounds

- Opus command form: `claude -p "<OPUS template>" --model opus`; skills per the plan's `OPUS(#VOBP4T1; ...)` line: `code-review`, `security-review`, `tdd`; focus: authz matrix, mutual TLS configuration.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T1.round1.opus.txt) | NOT CLEAN (2 medium, 5 low) | node and server certificates expired after 90 days with no renewal; a crash during first enrolment could leave the hub unable to start |
| Opus 2 | [`round2`](VOBP4T1.round2.opus.txt) | NOT CLEAN (1 medium, 2 low) | renewal ran only at hub start, so a long-running hub would silently lose node TLS; no negative tests for the renewal journal |
| Opus 3 | [`round3`](VOBP4T1.round3.opus.txt) | **CLEAN REVIEW** | none; three non-blocking observations (accept errors stop the hub, a loose test assertion, record text out of date) |
| Restack | [`VOBP4-restack-p3t6`](VOBP4-restack-p3t6.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | chain-level review of the restack onto #VOBP3T6; none of its findings name this task |
| Rework | [`VOB-integration-r2`](VOB-integration-r2.opus.txt) | CLEAN REVIEW | chain-level check of the rework; this task's subject unchanged, no finding against it |

**Final verdict: CLEAN REVIEW** (Opus round 3, at `d845df4`). The later restack onto #VOBP3T6 was reviewed only at chain level (`VOBP4-restack-p3t6`, then `VOB-integration-r2`, CLEAN); neither raised a finding against this task.

## Outstanding evidence

- Image build and VM boot of the hub unit and `image/` changes (round 1 L6) were never run by anyone; they need the ProBook dev bench before merge.
- The record's title and Validation section still describe round 1 only, and do not say whether `mise run check` was re-run after the round 2 fixes (round 3 observation 4).
