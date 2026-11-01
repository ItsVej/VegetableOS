# Review record: #VOBP5T9 (export every authoritative ledger nightly)

- **Branch:** `vob/p5/t8-ledger-export` (the task was first numbered T8; the commit subject says #VOBP5T9), started from `da709d4`, restacked as `ad7bc08`. Reviewed at `6f09f62` (round 1), `99981fe` (round 2), `02a2cef` (round 3; named only as round 4's diff base) and `c5a4424` (round 4). No PR was opened.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T9; ...)` line, `code-review` and `tdd`). Rounds 1 and 2 say only the `code-review` skill was loaded and the `security-review` and `tdd` criteria were applied directly, without sub-agents. Focus: completeness and trust labels.
- **Implementation:** GPT-6.1 Sol on `db-xps-02` (`/home/lode/.t3/worktrees/vegetableos/t3-a37dc3b8`).

## Decision recorded here

**H2 (round 1): the export is pulled from the hub only.** The documented `scp -o ProxyJump=veg-hub root@NODE...` pull cannot work: the hub jump user's `PermitOpen` lists only workspace VM addresses, and widening it would contradict decision 37 (workspace VMs, never node hosts). The owner pulls only the hub's own export (`scp veg-hub:/var/lib/vegetableos/exports/...`). Non-hub node exports are collected by the hub over node mTLS in #VOBP8T3. The jump policy is not widened.

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T9.round1.opus.txt) | NOT CLEAN (2 high, 3 medium, 4 low) | the sandboxed nightly unit probably could not open WAL ledgers whose writer had exited, so the whole export failed; the documented workstation pull did not work for non-hub nodes; missing-ledger reports lived only in the journal; unit hardening was below the repo baseline; the inventory had no test |
| Opus 2 | [`round2`](VOBP5T9.round2.opus.txt) | "CLEAN REVIEW at High and Medium", with 2 low findings left (no full CLEAN REVIEW) | all nine round 1 findings fixed; one malformed publisher config aborted the whole export; the docs did not say how to recover data a coverage gap left out |
| Opus 3 | [`round3`](VOBP5T9.round3.opus.txt) | NOT CLEAN (2 low, 1 nit) | both round 2 Lows fixed; a config naming a relative ledger path still stopped the whole export; no test passed a gap into `merge`; gap order was not fixed |
| Opus 4 | [`round4`](VOBP5T9.round4.opus.txt) | **CLEAN REVIEW** (at `c5a4424`) | none |

**Final verdict: CLEAN REVIEW** (Opus round 4, at `c5a4424`). Round 4 reviewed `git diff 02a2cef HEAD`, the single commit `c5a4424`, which touches only `crates/veg-node/src/export.rs`.

## Outstanding evidence

- ProBook image and runtime verification of the hardened service: timer enablement, fixed-ledger WAL sidecar creation under the read-only mount namespace, and `DynamicUser` receiver paths. The 0500-directory regression test shows per-source failure isolation but not SQLite's behaviour inside systemd's mount namespace.
- Owner-workstation check of the documented hub-local `scp` pull through Access.
- Known limit, accepted in round 2: receiver ledgers whose writer is stopped at 00:10 cannot be opened under the sandbox and appear as a `missing` coverage entry. Fixing it needs a design change (persistent WAL on the writer side).
- Opus round 4 ran only the six export tests; it did not run `mise run check`, clippy or `cargo fmt --check`. The implementer's gates are below.

## Implementation and remediation log

Written by the implementer. It is implementation evidence, not review approval.

### What was built

- One inventory in `crates/veg-node/src/export.rs`: the node and publication ledger, the broker ledger, the hub-only fleet MCP audit ledger, and receiver ledgers named by the root-owned `/etc/vegetableos/publisher/*.json` configs.
- JSONL keeps the old fields and adds `source_ledger`, ordered by timestamp, source, local ID. A leading coverage header lists each source as present, missing or not applicable for the role. Unreadable sources and bad publisher configs become coverage gaps instead of ending the run.
- A root nightly persistent timer (00:10 UTC) writes yesterday's file into a private directory, with a bounded seven-day backfill that never overwrites an existing file. The unit carries the full hardening baseline and `units.sh` asserts it.
- Fixed sources must be owned by root. `Record` keeps `deny_unknown_fields`; a separate `ExportRecord` carries the provenance field.

### Remediation

- Round 1 (amended to `99981fe`): writable ledger directories for WAL sidecars, coverage header, hardening, injectable inventory with tests, root ownership for fixed paths, strict `Record` restored, trust-label caveat in the docs, backfill.
- Rounds 2 and 3 (to `02a2cef`, then `c5a4424`): publisher config failures (unreadable, unparseable, relative ledger path) become `Missing` gaps; the recovery command for a gap is documented (start the source first, then export manually as root to a new file name); gaps are sorted; a test passes gaps into `merge`.

### Validation (all on `db-xps-02`)

- Round 1 final tree: `mise run check` passed (111.74 s), `mise run deny` passed, `systemd-analyze verify` on the unit and timer passed, the exact seven-day service shell was checked with a stub exporter.
- Opus rounds 1 to 3 ran `cargo test -p veg-node -p veg-common --locked --offline` or `cargo test -p veg-node export`; round 4 ran `cargo test -p veg-node --locked --offline export` (6 tests passed).
- Not run: image build, Incus, SSH transfer, browser or phone.
