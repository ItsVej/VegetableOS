# Review record: #VOBP6T6

- Branch: `vob/p6/t6-hub-privilege`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `7ee3f74689bd944f9501b054e331b54eac662a83`.
- Restacked reviewed SHA before review-record insertion: `97caa6575e332f995400d0a2e92653c9b7155adc` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

ProBook image built with these fixes: real bootc/composefs boot-time generator and publisher mounts after reboot; idle-hub export with fleet-MCP ledger coverage and no root-owned WAL/SHM; owner-plane VM suite; image units.sh; root-only generator test.

Integration changes and their independent review: `reviews/p8/restack-p6-p8.md` (added by P8T3).

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP6T6.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP6T6 (ItsVej/VegetableOS): commit HEAD (git show HEAD) on 957ddc2. Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Contract: the #VOBP6T6 plan entry and the Phase 4 gate finding H2 (reviews/p4/gate.md; residual risk in docs/owner-authorisation.md): veg-hub runs as its own system user with no write access to the owner authorization store; sign-in uses a read-only copy of the pinned owner credential (root-published) with its own counter store; node control through a root socket-activated veg-node control service with a closed fixed grammar authenticated by peer credentials, replacing systemd-run; thaw resumes nothing before the passkey operation is consumed. Handoff: /tmp/vob-p6t6-handoff.md. Focus: can the hub user still reach any privileged path (other writable dirs, systemd D-Bus, sudo/polkit, setuid helpers, the node control socket's grammar breadth — compare it to every hub route in crates/veg-hub/src/api), peer-credential checks (SO_PEERCRED uid/pid races, socket permissions), counter-store integrity (sign-count rollback attacks since the hub now owns counters), pin-copy freshness on rotation, SELinux labels/units, the thaw ordering test, and regressions in the owner plane. You may run 'cargo test --workspace --locked --offline' and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly." --model opus --allowedTools "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T6.round1.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP6T6 (ItsVej/VegetableOS): commit HEAD (git show HEAD) on 957ddc2. Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Contract: the #VOBP6T6 plan entry and the Phase 4 gate finding H2 (reviews/p4/gate.md; residual risk in docs/owner-authorisation.md): veg-hub runs as its own system user with no write access to the owner authorization store; sign-in uses a read-only copy of the pinned owner credential (root-published) with its own counter store; node control through a root socket-activated veg-node control service with a closed fixed grammar authenticated by peer credentials, replacing systemd-run; thaw resumes nothing before the passkey operation is consumed. Handoff: /tmp/vob-p6t6-handoff.md. Focus: can the hub user still reach any privileged path (other writable dirs, systemd D-Bus, sudo/polkit, setuid helpers, the node control socket's grammar breadth — compare it to every hub route in crates/veg-hub/src/api), peer-credential checks (SO_PEERCRED uid/pid races, socket permissions), counter-store integrity (sign-count rollback since the hub now owns counters), pin-copy freshness on rotation, SELinux labels/units, the thaw ordering test, and regressions in the owner plane. You may run 'cargo test --workspace --locked --offline' and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly." --model opus --allowedTools "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T6.round1.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# #VOBP6T6 review (99f0d4e on 957ddc2): not clean, changes required

I found no way back to the privileged path. The new root control service breaks owner-plane egress and publish approvals on the hub's own node, though. One of them uses up the passkey operation before it fails.

The handoff file `/tmp/vob-p6t6-handoff.md` does not exist, so I reviewed against the plan entry, `reviews/p4/gate.md` H2/L3 and `docs/owner-authorisation.md`.

`cargo test --workspace --locked --offline` passes in this worktree: every suite ok, 0 failed, 3 ignored. I did not run the image build, `units.sh` or `IT owner-plane`.

## High

**H1. Egress and publish approvals through the new control service fail on the hub's node.** `vegetableos-node-control@.service:14,16` sets `ProtectSystem=strict` and only makes `/var/lib/vegetableos /run/vegetableos /run/incus /run/lock/lvm /run/lvm` writable. The old `systemd-run` path had no such sandbox, and `apply` sends both kinds to `approve::relay`:
- **Egress:** `approval_actions.rs:81-101` consumes the passkey operation in `finish()`. It then `create_dir_all`s and `chmod`s `/etc/vegetableos/egress/workspaces`, which now fails with a read-only filesystem error (EROFS). The approval is spent, no grant is written and no ledger approval is recorded.
- **Publish:** `veg-publisher/src/lib.rs:505-511` opens `receive.lock` write-only in `staging`, which is `/var/lib/vegetableos-publisher-<ws>/` (in `/var/lib/private`, so read-only), and fails before consume. Past that, `lib.rs:165` creates git's HOME with `tempfile::tempdir()` in `/tmp`, which is also read-only because `strict` is set without `PrivateTmp=`.
- **Why it was missed:** the itest's `api()` shim (`xtask/itest/owner-plane.sh:1064-1081`) only covers template edits, panic and thaw. Nothing exercises egress or publish through the socket.
- **Fix:**
  - Add `ReadWritePaths=` for `/etc/vegetableos/egress` and the publisher staging directories, plus `PrivateTmp=yes` or a set `TMPDIR`.
  - Add a bench step that applies one egress approval and one publish approval through the socket.
  - Consider moving the egress filesystem preparation to before `finish()`, so this kind of failure cannot spend an approval.

## Medium

**M1. The hub cannot start while a passkey registration is pending.** `privilege.rs:57-64` runs `veg-node approve sync-owner` whenever `authorization/owner.sqlite3` exists. `sync_owner` (`approve.rs:273-280`) fails on a store that has no pin.
- The file exists without a pin as soon as `register-start` runs, and also after any earlier `store()` open, such as a guest's egress `--prepare` before the owner has registered.
- The hub unit has `Requires=vegetableos-hub-prepare.service`, so a reboot or crash between `register-start` and `register-finish` leaves the hub down. Registration then can't be finished either, because it needs the hub's own page (`apps/ui/src/components/authentication.tsx:49`).
- **Fix:** treat "no pin" as success, and remove any stale `owner.json`. Add a test for it.

**M2. The nightly ledger export no longer covers the fleet-MCP audit ledger.** `docs/operations/ledger.md` now names `/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite`. The code still lists `/var/lib/vegetableos/fleet-mcp/ledger.sqlite` in `crates/veg-node/src/export.rs:22`, so the hub will report it as missing every night.
- Fixing only the path is not enough: `export.rs:145` runs `safe_path` on the fixed sources and aborts the whole export when an ancestor is not root-owned. `source_owner` (`export.rs:191`) also forces root ownership (0:0) on fixed sources, but this directory is owned by `veg-hub`.
- The export runs as root and opens a SQLite file the hub user controls, so the fix needs a deliberate owner rule and must not follow symlinks.

## Low

- **L1. The owner's email and Access team/audience are now world-readable.** `privilege.rs:45-49` publishes `owner-access.json` and `fleet-mcp.json` as 0644 in a 0755 directory, whatever mode the source had. Mode 0640 with group `veg-hub` would be enough.
- **L2. The image check leaves an empty directory in the image's `/var`.** `units.sh:176-180` creates `/var/lib/vegetableos/authorization`. The probe proves the parent directory's mode 0700, not the hub's sandbox. That is the real protection, but the record should say what it tests.
- **L3. Test gaps:**
  - `control.rs` `closed_grammar` has no positive cases for `apply` (each allowed kind), `prepare-clear-pause`, `fleet start_task/stop_task/checkpoint` or `ledger_query`, so a grammar that is too tight would go unnoticed.
  - The itest dropped the `/owner/status` readiness probe. The hub's HTTP-to-socket relay (`api/mod.rs:152-198`) is never exercised end to end, only `systemctl start`.

## Info

- **Stack position:** the plan says this PR's parent is `vob/p6/t5-killtest10`, but the commit sits on `957ddc2` (#VOBP5T10). Restack it before filing.
- **Owner rotation won't refresh the copy:** `registration_finish(…, Some(rotation))` has no production caller yet. When Phase 8 wires up rotation, it must also call `sync_owner`, or sign-in keeps the old key until the hub restarts. I'd write that into the #VOBP8T2 plan entry.

## Areas that held up

- **Privileged paths from the hub user:**
  - D-Bus and `/run/systemd/private` are inaccessible inside the unit.
  - With `NoNewPrivileges`, setuid helpers and sudo don't help.
  - The user has no supplementary groups (no `incus-admin`).
  - The tenant socket and broker control socket are root-only.
  - The only writable path is `/var/lib/vegetableos-hub`, and the hub can't write `/var/lib/vegetableos-hub-public`.
  - The TLS server key arrives only through `LoadCredential`, from a root-owned 0600 file. The fleet CA private key is not passed.
- **Control grammar:** it matches the hub's routes (`api/mod.rs:229-335`) and the node's fleet-MCP verbs (`fleet_mcp.rs:17-60`) exactly. `apply` admits only today's operation kinds and has no rotate-owner or approve verb.
- **Peer credentials:** the check is UID-only, so PID races don't matter, and root is refused. The socket is 0600 and owned by `veg-hub`. The hub could `chmod` it open, but the UID check still holds. It cannot unlink the socket because `/run/vegetableos` is root-owned 0755.
- **Counters:** sign-in counters are separate from the node's. Rollback by a compromised hub gains nothing, since the hub already verifies sign-in. A rotated pin replaces the sign-in pin, and node counters and replay state are never touched.
- **Thaw ordering:** `thaw_consumption_failure_resumes_nothing` (`panic.rs:1120`) guards the actual effect hooks (`unfreeze`, `unfence`, `panic_clear`, `remove-marker`), and the panic marker and fallback survive a failed consume. Everything that runs before consume (`recover_for_thaw`, `allow_start`, `panic_status`) only checks or recovers state and resumes nothing, which satisfies gate L3.
````

### Round 2

[Raw Opus output](VOBP6T6.round2.opus.txt).

```bash
claude -p "Round 2 review of PR #VOBP6T6 (run the hub unprivileged) in ItsVej/VegetableOS. Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Round 1 (/home/lode/.t3/vob-review-archive/VOBP6T6.round1.opus.txt) reviewed 99f0d4e and found H1 (control-service sandbox broke egress/publish approvals, egress after consuming the passkey op), M1 (hub cannot start during a pending registration), M2 (ledger export lost the fleet-MCP audit ledger), L1-L3, and an info note for #VOBP8T2. The amended commit is d1f89cd (git diff 99f0d4e d1f89cd; remediation in /tmp/vob-p6t6-handoff.md). Verify each fix without regressions; check that the widened ReadWritePaths are exactly what egress/publish need and don't reopen a privilege path, that environment failures can no longer spend an approval, the export's owner rule for the veg-hub-owned ledger (no symlink following, ancestors checked, read-only), and the grammar positive tests. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline' and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T6.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Round 2 of #VOBP6T6 (d1f89cd on 957ddc2): not clean, changes required.**

All six round-1 fixes hold up. The ledger export fix (M2), though, opens a new High: the nightly export will break the hub's fleet-MCP audit ledger. The new systemd generator adds a Medium that can stop every hub→node control call, panic and thaw included.

`CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline` passes in this worktree on db-xps-02: 0 failed, the only ignored tests are the manual ones plus the bench-only `bench_http_socket_relay`. I did not run the image build, `units.sh` or the owner-plane VM suite. The High finding is reasoned from SQLite and systemd behaviour, not reproduced: running a local SQLite probe needed approval, so I didn't run it.

## High

**H1. The nightly export leaves root-owned SQLite sidecar files in the hub's fleet-MCP directory, and after that the hub can't open its audit ledger.**
- **Where:** `vegetableos-ledger-export.service:25-26`, `export.rs:471,524`.
- **Why it happens:** the export unit makes `/var/lib/vegetableos-hub/fleet-mcp` writable, and the unit's own comment says why: SQLite creates `-wal`/`-shm` files even for read-only connections. The hub opens this ledger only for the length of each call (`fleet_mcp/mod.rs:221`), so at 03:00 the sidecars usually don't exist and the export creates them.
- **Who ends up owning them:** the export runs as root without `CAP_CHOWN`. SQLite's own fchown to the database owner either fails quietly or isn't compiled in, so the files end up root:root 0600. A read-only connection can't checkpoint, so it never deletes them.
- **Effect:** the hub's next `Ledger::open_owned` fails the sidecar ownership check (`ledger/mod.rs:111-115`), and SQLite as `veg-hub` couldn't open them anyway. Every fleet-MCP call is then refused from the first night on. Later exports see the same bad owner and report that source as a gap.
- **Not caught because:** `hub_ledger_read_only_owner_and_symlink_checks` runs writer and reader as the same UID.
- **Fix:** read the hub ledger as `veg-hub`, for example in a separate `User=veg-hub` step whose output root merges. Don't rely on `CAP_CHOWN`. Add a bench step: start with an idle hub, run the export, and check that a fleet-MCP call still succeeds and no root-owned sidecar remains.

## Medium

**M1. One missing write path in the generated drop-in stops the whole control service from starting.**
- **Where:** `control.rs:388`.
- **Problem:** the generated `ReadWritePaths=` lines have no `-` prefix. If a listed path is gone when an instance starts, systemd can't set up the mount namespace (exit 226/NAMESPACE). Every `vegetableos-node-control@` instance then fails, so all hub→node calls stop, including panic and thaw.
- **How a path goes missing:**
  - A workspace's publisher state is removed without a daemon-reload.
  - The publication parent didn't exist at generation time: `safe_path` accepts paths that don't exist (`init.rs:234`), so `control.rs:361` can emit a nonexistent path directly.
  - The receiver can trigger it itself (see L1).
- **Fix:**
  - Emit `ReadWritePaths=-<path>`. This is safe: a missing publication repository fails `publication_repository` and a missing staging directory fails `receive_lock`, both before the passkey operation is consumed.
  - Have the generator require that both paths exist as directories.
  - Add a test with a stale path.

## Low

- **L1. The generator follows symlinks the receiver controls** (`control.rs:356`). `canonicalize(config.staging)` follows the last path component, for example `staging.git`. That component lives in the publisher's DynamicUser directory, which handles guest pushes. A compromised receiver can point it anywhere under `/var/lib` and so widen the root service's write mounts, e.g. to `/var/lib/vegetableos-hub-public` or `/var/lib/incus`. Pointing it at a missing path makes the generator fail, or triggers M1. That gives no write primitive by itself, but it is a hole in the sandbox.
  - **Fix:** resolve only the systemd-made `/var/lib/vegetableos-publisher-<ws>` symlink. Then `lstat` the last component and require a real directory under `/var/lib/private/vegetableos-publisher-<ws>/`.
- **L2. The egress write path is wider than needed** (`vegetableos-node-control@.service:17`). Egress only writes `/etc/vegetableos/egress/workspaces`. Making all of `/etc/vegetableos/egress` writable also exposes the base template policies the guard enforces (`guard.py:127`).
  - **Fix:** create `workspaces/` with tmpfiles and grant only that directory.
- **L3. Two narrow cases can still use up an approval:**
  - In egress, `record_approval` runs after `finish()` and before `persist` (`approval_actions.rs:95-97`), so a ledger append failure consumes the operation without writing a grant. The order is unchanged from before.
  - In publish, if a config's `publish_repo` changes without a daemon-reload while staging stays writable, the scratch directory is created after `authorize()` and fails with a read-only filesystem error (`veg-publisher/src/lib.rs:304`).

  Neither blocks merging; state both in the PR text.

## Info

- **Boot-time generator:** the bench only runs it at a daemon-reload after boot. At boot it needs `/var` mounted when generators run. Confirm that on a real bootc/composefs boot on the ProBook, otherwise publish is disabled after every reboot. It does fail closed.
- **Sidecar race:** sidecars are opened by name in a directory the hub owns. A compromised hub could swap `fleet-mcp` for a symlink after the checks. The worst result is a bad or missing entry for that one source in the export.
- **Stack position:** still not restacked onto `vob/p6/t5-killtest10`.

## Verified fixed, no regressions found

- **Round-1 H1 (egress/publish sandbox):** the egress directory, lock, read-modify, temp file and fsync all happen before `finish()`. `egress_environment_failure_does_not_consume` covers a missing directory, a file in the directory's place, a corrupt grant file, and a failed consume that leaves no grant. Publish's lock happens before consume, and git's HOME now uses `PrivateTmp=yes`. The bench applies one real egress approval and one real publish approval through the socket.
- **Round-1 M1 (hub start during pending registration):** `sync_owner_in` treats "no pin" as success, removes the stale `owner.json` and fsyncs. Covered by `pending_registration_removes_stale_public_pin`.
- **Round-1 M2 (owner rule):** only `FIXED_SOURCES[2]` resolves to `veg-hub`; the other fixed sources stay 0:0. Every ancestor must be a non-symlink directory owned by that owner or root, with no group/other write. The open is read-only with `SQLITE_OPEN_NOFOLLOW`. Tests cover the explicit owner, a wrong owner, and a symlinked directory and file. The owner rule itself is correct; H1 above is about what the read leaves behind.
- **Round-1 L1 (world-readable copies):** now 0640 root:veg-hub, which still passes the hub's `uid==0 && !(mode & 022)` checks (`main.rs:227`, `fleet_mcp/mod.rs:68`).
- **Round-1 L2 (image check):** the probe now cleans up the directories it creates.
- **Round-1 L3 (grammar tests):** positive cases for all six `apply` kinds, `prepare-clear-pause`, and `fleet start_task`/`stop_task`/`checkpoint`/`ledger_query`. The `/owner/status` fail-closed probe and the test-only HTTP→socket relay are restored. The test session exists only in the test binary.
- **Info item:** the #VOBP8T2 plan entry now says owner rotation must call `sync_owner`.
````

### Round 3

[Raw Opus output](VOBP6T6.round3.opus.txt).

```bash
claude -p "Round 3 review of PR #VOBP6T6 (run the hub unprivileged) in ItsVej/VegetableOS. Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Round 2 (/home/lode/.t3/vob-review-archive/VOBP6T6.round2.opus.txt) found H1 (root export leaves root-owned sidecars in the hub's fleet-MCP ledger dir), M1 (ReadWritePaths without '-' could stop all control instances), L1 (receiver-controlled symlinks widen write mounts), L2 (egress write path too wide), L3 (two narrow approval-spending cases; documented). The amended commit is e66ed00 (git diff d1f89cd e66ed00; notes under 'Round 2 remediation' in /tmp/vob-p6t6-handoff.md). Verify each fix without regressions and review the new code; keep to actionable defects. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline' and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly (say 'apart from the bench runs' if only ProBook evidence remains)." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T6.round3.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **Verdict: changes required.** Fix the L1 race and N2 first, then N1.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Round 3 of #VOBP6T6 (e66ed00): not a clean review.** The H1, M1 and L2 fixes work, and L3 is documented. The L1 fix can be bypassed by a race, so L1 is still open, and two new Low findings came up. Nothing is High or Medium.

`CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline` passes on db-xps-02 in this worktree: 0 failed, and the only ignored tests are the manual or bench-only ones. I did not run the image build, `units.sh` or the owner-plane VM suite. The findings below come from reading the code and from how systemd and the kernel behave; I did not reproduce them.

## Low

**L1 is still open: a race defeats the generator's checks** (`crates/veg-node/src/control.rs:88-90`)
- **Problem:** the generator checks `staging.git` with `lstat`, then emits that same path. That path is the receiver-owned child, and it lives inside the publisher's own state directory, so the receiver can rename it or replace it with a symlink at any time after the generator runs.
- **Why it matters:** the control socket uses `Accept=yes`, so systemd builds a fresh mount namespace for every connection. The self-bind behind `ReadWritePaths=` follows symlinks (`mount(2)` does). A compromised receiver can therefore still point the root service's write mount at `/var/lib/incus`, `/var/lib/vegetableos-hub-public` and similar paths. That is the original L1, now reachable with a race.
- **Fix:** emit the state directory `/var/lib/private/vegetableos-publisher-<ws>` instead. Its parent, `/var/lib/private`, is root-owned 0700, so the receiver can't replace it. Keep the `lstat` checks, and add a test that the emitted path is the state directory, not the repository inside it.

**N1. One bad workspace turns publish off for every workspace** (`control.rs:33`, `control.rs:39`)
- **Problem:** `publisher_staging` and `real_directory` errors end the whole generator with `?`, so `publisher.conf` is never written.
- **Effect:** a compromised receiver in workspace A can delete its `staging.git` or turn it into a symlink. After the next boot or daemon-reload, owner-approved publishes for workspace B fail too. It fails closed, and panic and thaw are unaffected.
- **Fix:** skip that workspace's paths and log it, instead of failing the whole drop-in. Add a test with one good config and one bad one.

**N2. The bench passes even if the hub-ledger export never actually reads the ledger** (`xtask/itest/owner-plane.sh:140-147`, `export.rs:313-325`)
- **Problem:** if reading a source fails, the export records it as `Missing` in its coverage list and the unit still succeeds. The new `setpriv` path (`export.rs:110-135`) never runs in the cargo tests, and the owner-plane bench is the only place it runs.
- **How it slips through:** suppose `setpriv` is blocked inside the hardened unit (system-call filter, capability set, or a missing binary in the VM). Then no sidecar files get created, both fleet-MCP probes pass, and the Python sidecar check passes with nothing to check. Meanwhile every nightly export quietly leaves out the fleet-MCP audit ledger.
- **Fix:** after `systemctl start vegetableos-ledger-export.service`, assert that the coverage line marks the hub ledger as `present`. For example: `head -1` of each `/var/lib/vegetableos/exports/*.jsonl` piped to `jq -e '.coverage[] | select(.source_ledger=="/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite") | .status=="present"'`.

## Notes for the ProBook bench (not defects)
- **Egress directory:** `ReadWritePaths=/etc/vegetableos/egress/workspaces` has no `-` prefix, and only the image's tmpfiles creates that directory. On real nodes, tmpfiles runs before `sockets.target`, so that's fine. But if the owner-plane VM boots an image built before e66ed00, every control instance fails with 226/NAMESPACE at `owner-plane.sh:192`. Build the image from this commit first.
- **Still required on the bench:** a boot-time generator run on a real bootc/composefs boot, an export from an idle hub, the owner-plane suite and `units.sh`. All of this is still outstanding from round 2.

## Fixes verified
- **H1 (root-owned sidecars):** the hub ledger is now read by a child process running as `veg-hub`, started through `setpriv` with supplementary groups cleared. The child checks it really is `veg-hub` and not root before SQLite opens anything. It only adds `CAP_SETUID` and `CAP_SETGID`; the `@setuid` calls are inside `@system-service`, and `NoNewPrivileges` doesn't block dropping privileges. The JSON the child returns is no more trusted than the ledger contents were before. `setpriv` is already used in the image (`units.sh:94`).
- **M1 (missing write path):** `ReadWritePaths=-` is emitted, and a test covers a stale path.
- **L2 (egress write path):** only `workspaces/` is writable now. `apply_grant`'s `create_dir_all` and `set_permissions` still work on the bind-mounted directory, and the base template policies are read-only.
- **L3 (approvals that can still be used up):** both narrow cases are written into the PR text, and the reasoning for keeping the current order is sound.

**Verdict: changes required.** Fix the L1 race and N2 first, then N1.
````

### Round 4

[Raw Opus output](VOBP6T6.round4.opus.txt).

```bash
claude -p "Round 4 confirmation of PR #VOBP6T6 (run the hub unprivileged) in ItsVej/VegetableOS. Apply the code-review and security-review skills directly. Round 3 (/home/lode/.t3/vob-review-archive/VOBP6T6.round3.opus.txt) left L1 (generator emitted the receiver-owned staging.git path, raceable to a symlink), N1 (one bad workspace aborted the whole generator), N2 (bench could pass without the hub ledger being read). The amended commit is 7ee3f74 (git diff e66ed00 7ee3f74). Verify each fix without regressions. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline' and read-only git. State 'CLEAN REVIEW apart from the bench runs' if only ProBook evidence remains, else list findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T6.round4.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **CLEAN REVIEW apart from the bench runs.**

Findings, reviewer-verified fixes and checks (verbatim):

````text
**CLEAN REVIEW apart from the bench runs.**

## What ran
- `CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline` on `db-xps-02`, in this worktree at 7ee3f74. It exited 0 with no failures.
- I couldn't run `cargo fmt --check` because it needed approval. I checked the one suspicious change by hand: `publisher_staging` at `control.rs:275-278` has to wrap, because its arguments go past rustfmt's 60-character limit for call arguments. So it looks correctly formatted, but I didn't run the tool.

## Round 3 fixes
- **L1 (fixed):** `publisher_staging` (`crates/veg-node/src/control.rs:111-112`) now returns `/var/lib/private/vegetableos-publisher-<ws>` instead of the `staging.git` inside it.
  - That directory's parent, `/var/lib/private`, is root-only, so the receiver can't rename it or replace it with a symlink.
  - The receiver can still put symlinks inside it. But the self-bind is on the directory itself, so a symlink to something like `/var/lib/incus` lands on a path that stays read-only under `ProtectSystem=strict`.
  - The `lstat` checks on the private directory, the state directory and `staging.git` are still there. Both alias forms are still checked (root-owned symlink, exact target).
  - The test now asserts the state directory comes back, both directly and through the alias (`control.rs:275-283`). It no longer expects the repository path.
  - No regression: everything in that directory already belongs to the receiver, so the control service gets no write access the receiver didn't already have.
- **N1 (fixed):** each config is handled on its own in `publisher_config_paths` (`control.rs:54-72`), which also checks its path syntax. A bad config is logged and skipped (`control.rs:38-43`), and the drop-in is still written for the other workspaces.
  - Whole-run failures are now limited to the generator not running as root, an unsafe config directory, and `read_dir` I/O errors. All three are fleet-wide conditions, not something one receiver can trigger.
- **N2 (fixed):** `owner-plane.sh:142-144` checks every export the unit writes (one per day, 7 days) for a coverage header saying `/var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite` is `"present"`.
  - The header is always the first line (`export.rs:154`), and the `snake_case` serde naming makes the status `present`.
  - The check fails closed. If the hub ledger can't be read, it shows up as `missing`. If the glob matches nothing, `head` gets a literal path and fails, and `jq -e` with no input exits non-zero. The script uses `set -Eeuo pipefail`.

## Non-blocking note
`generator_skips_bad_workspace_config` (`control.rs:302-306`) runs only as root, so in the normal non-root gate it returns early and counts as a pass. The skip logic itself is a plain `match`/`eprintln`, so the risk is low. Running that test as root on the ProBook would close the gap.

## Still needed on the ProBook (from round 3)
- Build the image from 7ee3f74 first. An older image fails every control instance with 226/NAMESPACE, because the egress `ReadWritePaths` directory is missing.
- Run the generator during a real bootc/composefs boot.
- Export from an idle hub, which now includes the N2 coverage check.
- Run the owner-plane suite and `units.sh`.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# VOBP6T6 implementation handoff

Host: db-xps-02 (Linux). Worktree: /home/lode/.t3/worktrees/vegetableos/t3-082e981c.
Branch: vob/p6/t6-hub-privilege. Original head: 99f0d4e5365b67b781d2979bd963afa01262b411.
Amended head: d1f89cd86a53994d8abb51f03d2881ecea93fb77. Working tree is clean.
All Cargo/mise commands used CARGO_INCREMENTAL=0. No remote work, PR, push, or other checkout changes.

## Design

The hub serves as the static veg-hub user with no capabilities or Incus group membership.
Root startup prepares public identity/configuration and the hub leaf credential; the serving process receives only
that leaf through systemd LoadCredential. Node authorization counters, private enrollment keys and policy remain
root-owned. The hub keeps its own sign-in counters and audit/monitoring databases in vegetableos-hub.
PID 1 accepts the root control socket; SO_PEERCRED admits only veg-hub, and a closed grammar exposes existing
node operations. The node reconstructs approvals from host state and verifies passkeys. The socket cannot run
arbitrary programs or systemd units. Thaw consumption precedes any resume/unfence/marker removal.

## Files

- crates/veg-common/src/authz/{mod.rs,tests.rs}: separate public owner pin/sign-in state and tests.
- crates/veg-hub/src/{main.rs,privilege.rs,owner.rs,api/mod.rs,fleet_mcp/mod.rs}: unprivileged serving,
  root preparation, isolated state and socket relay. api/mod.rs also has a cfg(test)-only ignored bench HTTP relay test.
- crates/veg-node/src/{main.rs,control.rs,approve.rs,panic.rs,approval_actions.rs,export.rs}: fixed control
  endpoint, public owner metadata, consumption ordering, egress preflight and audit export owner policy.
- image/rootfs/usr/lib/systemd/system/vegetableos-{hub,hub-prepare,node-control@,node-control.socket,ledger-export}*:
  privilege split, sandbox mounts and export mounts; sysusers/tmpfiles and image/Containerfile provision state/user.
- image/rootfs/usr/lib/systemd/system-generators/vegetableos-node-control: exact publisher write-mount generator.
- image/checks/units.sh: static settings and DAC probe (not a running-unit sandbox test).
- templates/ubuntu-26.04/test-input.py, xtask/src/devvm.rs, xtask/itest/{owner-plane.sh,authenticator.rs}, xtask/Cargo.toml,
  Cargo.lock: transport current units/generator and synthetic host-only approval fixtures.
- docs/owner-authorisation.md, docs/operations/ledger.md, docs/runbooks/{fleet-mcp,web-push}.md:
  privilege boundary, paths, and publisher provisioning daemon-reload requirement.
- plans/beta-phased-plan.md: Phase 8 rotation must call sync_owner.

## Tests

Regression tests cover pending registration with stale/missing public owner pin; every apply kind and requested
positive fleet/clear-pause grammar; exact generator paths and unit-syntax injection rejection; explicit hub ledger
owner, read-only database preservation and symlink rejection; egress preparation failures before consumption and
failed consumption leaving no grant. Existing peer credential, replay, node approval relay and thaw ordering tests
remain in the workspace gate.

`cargo test -p xtask --features itest-authenticator --locked` passed (including the software authenticator).
`bash -n xtask/itest/owner-plane.sh`, `sh -n image/checks/units.sh
image/rootfs/usr/lib/systemd/system-generators/vegetableos-node-control`, and `git diff --check` passed.

The VM owner-plane fixture now starts the actual generator at daemon-reload, applies a real signed egress approval
through the control socket, and sends a real signed publish approval through the same socket. Publication must
reach the exact `installation token exchange failed` error in this NIC-less VM, after receive.lock, Git private HOME,
import scratch, and approval consumption; the fixture verifies consumption. It does not push or contact an actual
GitHub service successfully. All keys and tokens in this fixture are synthetic and remain on the disposable host.
The production /owner/status readiness probe verifies HTTP is serving the expected fail-closed 503 without Access config.
A separate cfg(test)-only hub test executable then serves the real API router with the existing synthetic session
fixture as veg-hub. Its ignored bench_http_socket_relay test sends HTTP requests to /owner/status and the node
/templates endpoint; the latter crosses api::node into the actual socket-activated root service. No test auth path
is compiled into the production hub binary. xtask builds/transports that test executable for this bench suite.

## Gate

`mise run check`: PASS on final contents (91.91 s), including fmt/lint/typecheck/workspace Rust and JS tests/build/deny/licences/links/script tests.
`mise run deny`: PASS on final contents, advisories/bans/licenses/sources all OK. Existing duplicate/unmatched-license warnings only.
Logs: /tmp/vob-p6t6-check.log, /tmp/vob-p6t6-check-latest.log, /tmp/vob-p6t6-deny-final.log,
/tmp/vob-p6t6-auth-test-final.log, /tmp/vob-p6t6-http-test-build.log. Initial failed attempts were fixed (positive grammar fixture ID array and Clippy string
append); one cancelled script test was a consequence of gate cancellation, not a retained failure.

Image build, build-container units.sh execution and the actual owner-plane VM suite were not run on db-xps-02.
Those need the ProBook dev bench; this task explicitly restricted work to this local worktree.

## Round 1 remediation

- H1: control service gets /etc/vegetableos/egress and PrivateTmp=yes. A root-only systemd generator derives
  exact staging and publication-parent mounts from root-owned publisher configs, resolves DynamicUser symlinks,
  rejects unit-syntax injection, and avoids granting write access to all of /var/lib/private. Provisioning must run
  daemon-reload after changing publisher configs (documented). Egress creates/chmods/locks/validates paths and
  stages/fsyncs the complete replacement before finish()/consume. Preparation and failed consumption tests added.
  Like any consume-then-effect operation, a later device loss or atomic-rename failure remains possible; preparation
  errors, including EROFS during staging, never consume. Bench socket fixture added as described above.
- M1: no owner pin is a successful sync; remove and fsync away stale owner.json. Pending registration test added.
- M2: fixed fleet-MCP ledger path is vegetableos-hub/fleet-mcp/ledger.sqlite. Only that fixed source resolves the
  expected veg-hub UID/GID; other fixed sources remain root:root. Ledger opening still checks every ancestor,
  private parent/file/sidecar modes and owner, and uses read-only SQLite with SQLITE_OPEN_NOFOLLOW. Export unit's
  optional WAL-sidecar mount follows the new path. Tests cover the explicit owner, wrong owner and symlinks.
- L1: owner-access.json and fleet-mcp.json copies are 0640 root:veg-hub.
- L2: image comment explicitly describes the root-owned 0700 parent DAC probe; remove probe-created authorization
  directory and parent if absent before the probe, leaving no new /var directories.
- L3: positive grammar cases added. HTTP /owner/status readiness restored as a fail-closed probe. Scope:
  the production Access/JWKS flow is not exercised by the NIC-less fixture. The cfg(test)-only harness uses the
  existing synthetic session and tests HTTP-to-socket-to-node as the real hub UID; production has no auth bypass.
- Info: #VOBP8T2 now requires sync_owner after owner rotation.

The ignored HTTP bench test compiled and is intentionally skipped by the local gate; the owner-plane VM runner invokes it explicitly.

No new independent review was started: this is the implementation sub-agent; round 2 belongs to the parent.
The existing subject and Co-Authored-By trailer are preserved on amend. Stack restacking was not requested
for this remediation and remains the parent's responsibility before filing.

## Round 2 remediation

Work stayed in /home/lode/.t3/worktrees/vegetableos/t3-082e981c on db-xps-02;
starting head d1f89cd. All Cargo/mise invocations set CARGO_INCREMENTAL=0.

- H1: the root export launches `setpriv --reuid=<veg-hub> --regid=<veg-hub> --clear-groups`
  for a fixed-path `veg-node ledger hub-read DAY` helper. The helper requires the hub UID/GID;
  SQLite opens the hub ledger only after the drop. Root merges the returned records. Added only
  CAP_SETUID/CAP_SETGID to the export unit and its static check; no CAP_CHOWN dependency.
- M1: generated mounts use `ReadWritePaths=-...`; both staging and publication parent must exist
  as real directories at generation. Tests cover nonexistent/stale directories and optional mount syntax.
- L1: no canonicalize on receiver state. Accept only a direct repository child of its workspace's
  private state directory, or the root-owned systemd alias with the exact absolute/relative private
  target. lstat private state and the repository; reject receiver repository symlinks and forged aliases.
  Tests cover real state, missing state, malicious repository and alias symlinks.
- L2: the control unit can write only /etc/vegetableos/egress/workspaces; tmpfiles creates it.
- L3: retained the existing ordering. A transaction spanning the authorization DB, audit ledger and
  policy file is beyond this remediation; moving audit after persistence would instead allow an
  unaudited grant. Include BOTH narrow cases in the PR text below.

### PR text: remaining narrow failure cases

An egress audit-ledger append failure after finish()/consume() but before policy persistence can
consume an approval without writing its grant. Separately, changing a publisher config's publish_repo
without daemon-reload, while its staging mount remains writable, can consume an approval before
creation of the import scratch directory fails with EROFS. Provisioning must daemon-reload on config
changes. These remain in addition to post-preflight device-loss/rename failures already documented.

### Validation and bench handoff

- Local SQLite probe: writer UID 1000, supervisor root, reader dropped through setpriv to UID/GID 1000
  with supplementary groups cleared and CAP_CHOWN removed from the bounding set. Closed writer's
  WAL sidecars were initially absent; the read created only writer-owned sidecars. Reopening the writer
  and appending succeeded; no root-owned sidecar remained. Temporary files were removed.
- Owner-plane fixture now transports the actual export service and invokes a cfg(test)-only fleet-MCP
  status call as veg-hub before/after starting the root nightly export unit. It checks successful calls,
  no audit failure and no root-owned WAL/SHM files. This uses the production fleet RPC/audit code with
  a synthetic session and relay, not production Access or remote nodes. Test remains ignored in the
  local gate and must run in the disposable VM.
- ProBook bench REQUIRED: boot a real bootc/composefs image; confirm /var is mounted when boot-time
  generators run and generated publisher mounts exist after reboot (not only daemon-reload). Idle
  the hub, run the export, verify fleet MCP still succeeds and no root-owned sidecar remains. Run the
  owner-plane VM suite and image checks. These were not run on db-xps-02; no remote jobs were started.
- No new review/delegation, PR, push, restack, or other checkout changes. Parent owns independent
  Opus re-review and stack integration. Existing subject and Co-Authored-By trailer preserved.

Final local validation on db-xps-02: `CARGO_INCREMENTAL=0 mise run check` PASS
(/tmp/vob-p6t6-r2-check-final.log); `CARGO_INCREMENTAL=0 mise run deny` PASS
(/tmp/vob-p6t6-r2-deny-final.log). The full gate compiles both ignored bench tests.
The targeted generator directory/symlink regression also PASSed as root, including
acceptance of the genuine systemd-style root-owned alias. `bash -n` owner-plane,
`sh -n` units/generator, and `git diff --check` PASS. An initial check caught a
Clippy use-declaration placement error; it was fixed before the final passing gate.

Round 2 amended head: e66ed00dfe38e51c062a675e1ea17d862e0d2e0a.
Subject and Co-Authored-By trailer unchanged; working tree clean after amend.

## Round 3 remediation

Work stayed in /home/lode/.t3/worktrees/vegetableos/t3-082e981c on db-xps-02,
starting at e66ed00. All Cargo/mise commands and the amend export CARGO_INCREMENTAL=0.

- L1: retain lstat checks on private/, workspace state and staging repository, but emit the
  workspace state directory in ReadWritePaths. Its entry is protected by root-only /var/lib/private;
  replacing a receiver-owned staging child cannot redirect the service's write mount.
  Directory/alias tests now require the state directory; generated output excludes staging.git.
- N1: config loading, path checks and unit-syntax checks complete per workspace before adding
  either path. A bad config is logged and skipped; valid workspaces still get their mounts.
  Added a real generator regression with one good and one bad root-owned config.
- N2: after starting the actual export unit, each export's first JSONL line must have a coverage
  entry for /var/lib/vegetableos-hub/fleet-mcp/ledger.sqlite with status present (jq any).
  Absent exports, missing coverage and a blocked setpriv reader now fail the bench.

Validation: all six control tests PASS as root, including mixed config generation and genuine
root-owned alias acceptance. bash -n xtask/itest/owner-plane.sh and git diff --check PASS.
Standalone mise run deny PASS (/tmp/vob-p6t6-r3-deny.log). Initial full gate caught a Clippy
semicolon requirement in the logging branch; corrected before the final gate.

Bench list: BUILD THE IMAGE FROM THIS AMENDED COMMIT before running the owner-plane VM suite.
The image's tmpfiles creates /etc/vegetableos/egress/workspaces, required by the control unit's
namespace. Also still required: real bootc/composefs boot-time generator validation, idle-hub
export and fleet-MCP/sidecar checks, owner-plane VM suite, and image units.sh. None ran here;
no remote jobs, PRs, pushes, restacks or review delegates were started. Parent owns re-review.

Final `CARGO_INCREMENTAL=0 mise run check`: PASS (/tmp/vob-p6t6-r3-check-final.log).
Final `CARGO_INCREMENTAL=0 mise run deny`: PASS (/tmp/vob-p6t6-r3-deny.log).

Round 3 amended head: 7ee3f74689bd944f9501b054e331b54eac662a83. Subject and Co-Authored-By trailer preserved; working tree clean.
````
