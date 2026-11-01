# #VOBP4T9 review record

- Branch: `vob/p4/t9-t3-access-r3`; reviewed commit: `18c7c93` (parent `f474328`).
- PR: none; this implementation checkout does not push or open PRs.
- Round 1 independent review was supplied in `/tmp/vob-p4t9-fix1.md`.
  Verdict: **"Not a clean review."** Two High, three Medium and four Low findings.
- Reviewer invocation/model details were not supplied. No new independent review
  was run by this implementation sub-agent; the parent owns re-review and the
  required Opus command/skills evidence. This is not a clean-review claim.

## Round 1 remediation

- **H1:** compare `AllowUsers` entries individually and reject missing, extra or
  combined entries. Scalar options also reject duplicate effective lines.
  Regression fixtures are complete local OpenSSH 10.6p1 `sshd -T` captures using
  generated root/jump configuration, two PermitOpen destinations, a temporary
  synthetic Ed25519 host key and no daemon. Only the temporary HostKey path was
  normalized to `/fixture/hostkey`; key material is absent. Mutation tests run
  the Rust validator against these captures.
- **H2:** replace both negated pipelines with explicit `if ...; then exit 1; fi`.
  Capture sshd/nft output first so producer failures remain fatal under errexit.
  Split PermitOpen into individual fields and use `grep -Fx`; nft matches the
  complete quoted address, preventing prefix matches.
- **M1:** retain reservation files permanently, including deleted workspaces;
  filter the shared jump/nft destination list through existing Incus instances.
  Collision/delete/restart coverage checks the same probed address and one
  reservation for the restarted workspace. Instance lookup errors propagate.
- **M2:** routine sync stages the jump include and a temporary main config,
  restores labels, checks `sshd -t -f` plus effective root/jump policy and the
  service invocation, atomically swaps the include and reloads. It never stops
  sshd. Before swapping, preserve the last good inode/SELinux label; on reload
  failure atomically restore it and reload, reporting rollback failures.
  Injected staging, restorecon, syntax, policy, service and reload failures test
  preservation and absence of stop/start commands. Routine refresh changes only
  destinations; bootstrap remains responsible for account/key setup and rotation.
  Owner-key parsing now skips blank/comment lines and still rejects invalid keys.
- **M3:** both `no_proxy` and `NO_PROXY` include `10.231.0.1`; template environment
  tests cover both variables in the generated login environment.
- **L1:** create and update `veg-jump` with `/usr/sbin/nologin`.
- **L2:** SSH nft rules still need a kernel capture on the ProBook dev bench.
  Existing fixture bridge priorities were hand-edited, not captured. Validate
  singleton/set normalization and established bridge replies with both
  `br_netfilter` and `nf_conntrack_bridge` loaded. The runbook records this debt.
- **L3:** the Incus suite explicitly rejects guest connections to `10.231.0.1:22`.
- **L4:** runbook states the bundled Claude/Cursor SDK providers remain
  unconfigured and their service hosts are never approved for egress.

## Validation

Validation results are recorded below after the final local gate. Incus tests
and desktop/Access launch/reconnect remain unrun here and require the ProBook
bench and owner workstation. No host configuration, remote machine, credential,
push, PR or GitHub write is part of remediation.

Final local checks on `db-xps-02`, in this worktree:

- `mise run check`: PASS (exit 0), `/tmp/vob-p4t9-check-pass-r3.log`.
- `mise run deny`: PASS (exit 0), `/tmp/vob-p4t9-deny-r3.log`.
- `cargo test -p veg-node -p veg-cli --locked`: PASS (exit 0),
  `/tmp/vob-p4t9-targeted-pass-r3.log`: CLI 79 passed / 2 existing ignored;
  node library 4 passed, binary 60 passed, integration 2 passed; doc tests passed.
- `python3 -m unittest discover -s templates/ubuntu-26.04 -p test_cache.py`:
  PASS (23 tests), `/tmp/vob-p4t9-template-r3.log`.
- `bash -n xtask/itest/t3-access.sh`: PASS.
- `python3 /tmp/vob-p4t9-sshd-check-r3.py`: PASS: real staged `sshd -t -f`
  plus both full `sshd -T -f ... -C user=...` captures matching the fixtures;
  `/tmp/vob-p4t9-sshd-r3.log`. No daemon or host configuration changes.

Earlier development runs caught the obsolete synthetic combined-AllowUsers test,
its historical root-login spelling assumption, and three Clippy findings. All
were corrected before the final passing gate. Independent re-review remains due.

## Restack

Restacked reviewed `b36d1ec` (base `f474328`, parent-reported clean Opus
round 2) onto Phase 4 stack top `776d18e` on `db-xps-02`, in
`/home/lode/.t3/worktrees/vegetableos/t3-4d927b75`. The earlier review and
validation above describe the original implementation, not a new review of
this combined tree. No new independent review was run by this sub-agent.

Conflict resolutions:

- `crates/veg-node/src/init/tests.rs`: retained the T6 installed tunnel/firstboot
  renderer equality and owner-ingress preservation test, alongside T9's full
  OpenSSH capture and exact AllowUsers/scalar mutation test. The auto-merged
  init retains the single combined fleet tunnel renderer, jump account,
  `AllowUsers root veg-jump`, generated include and both effective-policy checks.
- `crates/veg-node/src/workspace.rs`: retained T3's shared lifecycle lock,
  panic guards and test UID handling, plus T9's read-only address lookup,
  permanent reservation tombstones, guest provisioning, SSH destination refresh
  and sshd sync. Create/start now refresh the jump policy before net validation;
  panic and snapshot guards run before any sync. T5 tenant integration remains
  intact in its shared node/lifecycle paths.
- `templates/ubuntu-26.04/test-input.py`: retained owner-plane, guest-MCP,
  restore, containment and egress inputs; added T3 access and its credential
  scanner, sharing the egress proxy inputs.
- `xtask/src/devvm.rs`: retained every existing suite's image preparation,
  binary build, transport, completion marker and flag, adding T3 access's
  setup/egress/access composition and marker.
- `xtask/src/itest.rs`: retained all dispatch and usage entries, adding T3 access.

The SSH nft exception, exact-policy validator, broker/proxy rules, tenant
endpoint and collision filtering are unchanged from the reviewed T9 code.
Panic previously dropped guest-originating input/forward traffic but lacked
an output chain for host-initiated SSH. The panic rules now drop both
interfaces in both directions, including host output, at priority -400 in
bridge and inet; no address, port or established-state exception bypasses it.
A unit test checks these unconditional drops, covering all SSH destination
sets. The owner-plane bench suite additionally checks the output fence and
that passkey thaw removes both panic tables; existing thaw rollback/epoch
and start/resume barrier tests remain. Thaw removes the whole panic table,
restoring the unchanged workspace policy including SSH.

A new CLI regression test passes the actual Cloudflare setup SSH renderer's
output into the workspace alias parser and verifies the same `veg-hub-<UUID>`
alias. Workspace stanzas still use `ProxyJump veg-jump@<that alias>` and the
node's actual reserved address, with agent forwarding disabled.

Validation is local to this checkout. The first full gate caught two Clippy
`format_push_string` errors in the new panic generator; these were corrected
with `writeln!` before the final run. An intermediate gate also lost a node test executable
while overlapping Cargo commands were active; the final default-parallel gate
was rerun without external Cargo commands alongside it. That run caught the
containment observer mismatch: T9 moves bridge policy to -150 for conntrack,
so `xtask/itest/containment.py` now brackets it at -160/-140, with its
synthetic production and late-drop red checks at -150/-130. The existing
false-pass self-test checks these priorities against the actual nft fixture.
Live Incus/nft kernel capture (including
bridge conntrack), owner workstation T3 launch/reconnect and browser/phone
Access/passkey validation remain bench/manual work. No SSH, host configuration,
credentials, pushes, PRs or GitHub writes were performed.

Final restack validation (all exit 0):

- `mise run check` (default parallel): PASS,
  `/tmp/vob-p4t9-restack-check-final-pass.log`.
- `mise run deny`: PASS, `/tmp/vob-p4t9-restack-deny.log`.
- `cargo test -p veg-node -p veg-cli -p veg-hub --locked`: PASS,
  `/tmp/vob-p4t9-restack-targeted-pass.log`; CLI 81 passed / 2 existing ignored,
  hub 20 passed, node library 4 / binary 91 / integration 2 passed; docs passed.
- `python3 -m unittest discover -s templates/ubuntu-26.04 -p test_cache.py`:
  PASS (23 tests), `/tmp/vob-p4t9-restack-template.log`.
- `bash -n xtask/itest/owner-plane.sh xtask/itest/t3-access.sh`: PASS.
- `python3 xtask/itest/containment.py self-test`: PASS,
  `/tmp/vob-p4t9-restack-containment.log` (also exercised in the final full gate).

The full gate reports the existing image symlink warning from Biome; it exits
successfully. Incus suites and real Access/T3 desktop checks were not run here.

## Review rounds

- Opus command form: `claude -p "<OPUS template>" --model opus`; skills per the plan's `OPUS(#VOBP4T9; ...)` line: `code-review`, `security-review`; focus: invariant 2 and 4 compliance, jump-host scoping.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T9.round1.opus.txt) | NOT CLEAN (2 high, 3 medium, 4 low) | the `AllowUsers root veg-jump` policy check would likely fail and stop the hub's sshd; delete-refresh itest checks could never fail; deleting a reservation broke address allocation; `sync()` left sshd stopped on error; the broker was not in `no_proxy` |
| Opus 2 | [`round2`](VOBP4T9.round2.opus.txt) | **CLEAN REVIEW** | none blocking; four optional Lows (reservations block recreating a name after a template bump, a leftover backup file blocks later syncs, a no-op test line, `ssh-config` prints a deleted address) |
| Restack | [`restack`](VOBP4T9.restack.opus.txt) | **CLEAN REVIEW** (restacked `bf9258a` on `776d18e`) | none actionable; five conflict resolutions and the panic SSH fence checked; nits only |
| Restack onto #VOBP3T6 | [`VOBP4-restack-p3t6`](VOBP4-restack-p3t6.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | high: the `t3-access` suite failed on every run because the new `egress.sh` cleanup removes `10.9.0.1`; medium: the 3.2.0 bump sat in this task and belongs in #VOBP4T5 |
| Rework | [`VOB-integration-r2`](VOB-integration-r2.opus.txt) | CLEAN REVIEW | `t3-access.sh` now adds and removes `10.9.0.1/32` around the probe (commit `5aad6da`); the bump left this task; no version change here |

**Earlier verdict** (before the confirmation review: restack review CLEAN at `bf9258a`, which followed round 2's CLEAN REVIEW). The later fixes from the restack onto #VOBP3T6 (the `t3-access.sh` `10.9.0.1` handling, and removing the 3.2.0 bump from this task) were covered only by `VOB-integration-r2` (CLEAN). That review read the diffs and ran `cargo test -p xtask -p veg-node`; it did not run the `t3-access` bench suite.

## Outstanding evidence

- ProBook `cargo xtask itest t3-access` after rebuilding the template and media: real nft normalisation, bridge conntrack with both `br_netfilter` and `nf_conntrack_bridge` loaded, the SELinux label on the swapped jump include, reload behaviour, and the alternate-source check on the reworked base (now with a guest return route and an in-guest capture; see below). The nft fixture bridge priorities were hand-edited, not captured, so a kernel capture is owed.
- ProBook owner-plane run showing real nft loading of the bridge `output` hook.
- Owner's desktop T3 session through Access: launch and reconnect, host-key check, models reached only through the broker, guest credential scans.
- Fresh 3.2.0 template build and bench runs of containment-2, guest-mcp, owner-plane, egress and t3-access (`VOBP4-restack-p3t6`).

## Remediation after the Phase 4 confirmation review

The confirmation review ([`VOBP4-confirm`](VOBP4-confirm.opus.txt), round 4 for this task) found that the revived
`10.9.0.1` alternate-source probe could not fail: the workspace has no route back to `10.9.0.1`, so the handshake would
time out even if the host's SSH admission rule stopped matching on source, and the input rule could mask a broken output
rule. `xtask/itest/t3-access.sh` now adds a guest return route `10.9.0.1/32 via 10.231.0.1` for the probe and removes it
afterwards, and runs an in-guest `AF_PACKET` capture that must count zero IPv4 packets from `10.9.0.1`
(`T3-ACCESS-ALTERNATE-SOURCE PASS`). The suite runs on the ProBook bench.

Round 5 ([`VOBP4-confirm.round5`](VOBP4-confirm.round5.opus.txt)): **VOBP4T9: CLEAN REVIEW** (nits only). Its nit is
also addressed: the capture now counts frames from the permitted `10.231.0.1` probe as a positive control that must be
above zero, and writes a marker if its 300-second deadline ends it before the probe finishes, which fails the suite.

**Final verdict: CLEAN REVIEW** (round 5, at `7546c99`; the later change adds only the positive control and the
deadline marker to the test).

After round 5 the capture's positive control was narrowed twice: first to TCP from `10.231.0.1` (a Phase 4 gate Low),
then, after #VOBP4T10's Opus round 1 found the first version checked the source port and could never pass, to TCP SYNs
from `10.231.0.1` to guest port 22. #VOBP4T10's Opus round 2 ([`VOBP4T10.round2`](VOBP4T10.round2.opus.txt)) confirmed
it: **VOBP4T9: CLEAN REVIEW**.
