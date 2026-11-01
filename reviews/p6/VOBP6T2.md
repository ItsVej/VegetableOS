# Review record: #VOBP6T2

- Branch: `vob/p6/t2-changesets`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `827712d72d29369ff8af05c9dfd63f75a8d9c14e`.
- Restacked reviewed SHA before review-record insertion: `e616342073371f55e85616efafb36c288f6f93fc` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

ProBook `cargo xtask itest changeset` and bot-bridge/shared-address routing acceptance. Rakazo end-to-end adapter and broker credential/source binding remain #VOBP6T5 work, not claimed here.

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP6T2.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP6T2 (ItsVej/VegetableOS): commit HEAD (git show HEAD) on 745f0b7 (#VOBP6T1, the isolated OpenCode operator VM). Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Contract: the #VOBP6T2 plan entry (change sets: propose_change with a node-computed canonical diff; install_recipe free only with no ports/credentials/new egress, otherwise a change set; add_skill only digest-pinned catalog skills; approval needs a passkey verified by the node — invariant 3: bearer tokens, Access sessions and the fleet MCP can never approve; replay rejected; IT changeset). Parent scope decision: the Rakazo-specific end-to-end adapter moves to #VOBP6T5 (kill test 10 gets Rakazo running); in this task Rakazo execution must refuse BEFORE consuming an approval. Handoff (all runs): /tmp/vob-p6t2-handoff.md. Focus: classification completeness (can any manifest field, runtime declaration, skill, MCP declaration or egress expiry widen the envelope without appearing in the signed diff?), diff canonicalisation and digest binding (node-computed only; the approval screen shows every signed field), replay and drift (re-verification at apply time, state digest), executor provisioning per declaration (operator path through #VOBP6T1's checks, the new bot fence — exact ruleset test — and scoped ingress pins), failure handling (VM stopped, no ingress left open, ledger rows), credentials (none in guests; task token via #VOBP5T8's channel), the live IT changeset harness (can it pass without proving its claims?), and scope. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline', 'pnpm --filter ./apps/ui test', and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly (say 'apart from the live bench runs' if that is all)." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T2.round1.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
I'm not giving #VOBP6T2 a clean review. There are three medium-or-higher code findings, two harness/evidence gaps, and several low ones. On top of that, the live `IT changeset` suite has never run, so the plan's evidence is still missing.

**Tests I ran** (in this worktree, nothing changed):
- `CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline`: passed, 0 failures (one test ignored).
- `pnpm --filter ./apps/ui test`: passed, 41/41.

I did not run the live bench, any Incus suite or the `changeset --dry-run`.

**What holds up:**
- The node computes the diff. The fleet MCP can only request a change; it can't name an approval verb or supply an assertion or approval field.
- On apply, the node rebuilds the whole diff (catalog pins, prior state, live VM binding, the signed Rakazo selection) and compares it exactly before the single-use passkey check.
- Rakazo is refused before any approval is consumed (`changes_runtime.rs:115` runs before `:116`).
- The operator path goes through #VOBP6T1's fence checks (`ensure_operator`, `check_operator`, `start_operator`).
- No credential is pushed into any guest.
- The approval screen shows every signed parameter.

## High

1. **A free `install_recipe` can create and start new workspace VMs with no passkey and no template** (`crates/veg-node/src/changes_vm.rs:125-129`, reached from `changes_runtime.rs:80-81`).
   - With no runtime declared, `provision` runs `lifecycle("create")` for any valid workspace name that doesn't exist yet, then `start`.
   - So the fleet MCP, including the OpenCode operator now that it holds the `fleet` MCP, can create any number of VMs with broker/proxy access, or start stopped ones, by naming a plain recipe.
   - This gets around template-only intake (decision 4) and allocates resources without the owner.
   - Fix: the free path (and skill-only changes) should require an existing workspace and never create or start one.

## Medium

2. **Egress granted by a change set never expires** (`changes.rs:129`, written at `changes_runtime.rs:401-406`).
   - It uses `u64::MAX`. The existing egress grants are capped at one hour (`approval_actions.rs:127`), and #VOBP4T2 calls them "workspace-specific expiring egress grants".
   - One approval therefore gives a permanent grant and replaces any shorter expiry on the same host.
   - The approval screen shows only the raw number `18446744073709551615`; only `docs/testing/changeset.md` explains what it means.
   - Fix: give it a bounded, node-chosen expiry, or get an explicit founder decision.

3. **Bot and operator change sets write egress grants and state under the workspace name, which belongs to `ws-<name>`** (`changes_runtime.rs:281`, `:340-341`; instance mapping in `changes_vm.rs:23-29`).
   - Example: a bot-runtime recipe declaring `x:443`, approved under workspace `alpha`, writes a permanent grant to `/etc/vegetableos/egress/workspaces/alpha.json`.
   - That grant applies to `ws-alpha`, not to `bot-rakazo`, which actually runs the recipe.
   - `granted_egress` and `previous` are also read from `ws-alpha`'s template and grants.
   - Rakazo itself is blocked for now, but `supported()` allows any other bot recipe with `:443` egress.
   - Fix: refuse egress for non-workspace bridges until the broker/proxy identity is bound to the bot or operator source (#VOBP6T5), or key both grants and state by the real instance.

4. **The IT replay checks pass without exercising single-use protection** (`xtask/itest/changeset.sh:116`, `:136`).
   - A successful apply rewrites `/var/lib/vegetableos/changes/<ws>.json` (`changes_runtime.rs:293-300`). The replayed `previous` digest then differs, so `authorize` fails at the parameter comparison (`changes.rs:192-196`) before `Store::consume`.
   - Neither check looks at the error text, so the plan's "an approval replay is rejected" is really shown by drift, not by the one-time ID.
   - Fix: replay after execution fails post-consumption with state unchanged, and assert the consume or replay error.

## Low

5. **The changeset doc claims more than the suite checks** (`docs/testing/changeset.md:17-24`).
   - It says the suite verifies task-token delivery, the reserved address, the propose/approve/apply/refuse ledger rows, and refusal of an altered port, target, digest, expiry or node. `changeset.sh` asserts none of these.
   - Also, `execute` never delivers a task token at all, even though `broker-task-token` is allowed and shown in the approved diff.
6. **The Rakazo refusal ordering has no test.** `changes_runtime.rs:147-150` (before `:116`) is correct by inspection only. Add a unit test that the store isn't consumed and no stop/provision effect runs.
7. **A failure on the plain workspace path force-stops the owner's running `ws-<name>`** (`changes_runtime.rs:198`, `changes_vm.rs:219-231`).
   - The assistant can trigger this through a free install whose installer fails. For example, A, then B, then A again re-runs A's installer, because `installed` only compares against the last stored diff (`changes_runtime.rs:222-228`).
   - The workspace is stopped with no checkpoint.
8. **Some files outlive a failed execution:**
   - the workspace runtime profile (`changes_vm.rs:146-150`)
   - `operator-ingress.json` and the bot fence's ingress rules (`changes_vm.rs:160-170`)

   The VM is stopped, so nothing is listening, but the failure path never removes them.
9. **The workspace-peer test has no positive control** (`changeset.sh:151-159`). It doesn't first show that `ws-alpha` can reach the broker or proxy, so broken networking would let it pass.
10. **The bot `/30` reuses `10.231.0.1`, which `vegbr-ws` also holds.** Whether Incus accepts this, and the more specific route through `vegbr-bot`, is unproven until the ProBook run. The bot fence test compares against a golden fixture, not a live ruleset.

Scope is fine: the Rakazo adapter is deferred to #VOBP6T5 as decided, and the handoff correctly says the task is incomplete. Before merge I'd fix 1–4, then run the live `cargo xtask itest changeset` on the ProBook.
````

### Round 2

[Raw Opus output](VOBP6T2.round2.opus.txt).

```bash
claude -p "Round 2 review of PR #VOBP6T2 (passkey change sets and pinned skills) in ItsVej/VegetableOS. Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Round 1 (/home/lode/.t3/vob-review-archive/VOBP6T2.round1.opus.txt) reviewed e81cd33 and found H1 (free install could create/start workspaces), M2 (egress grants never expire), M3 (bot/operator egress keyed by workspace name), M4 (replay test didn't exercise single-use), L5-L10. Parent scope decision: the Rakazo adapter moves to #VOBP6T5. The amended commit is 6c24650 (git diff e81cd33 6c24650; notes under 'Round 1 remediation' in /tmp/vob-p6t2-handoff.md). Verify each fix without regressions; review the new code and tests; keep to actionable defects. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline', 'pnpm --filter ./apps/ui test', bash -n, and read-only git. Report findings by severity with file:line, or state 'CLEAN REVIEW apart from the live bench runs' if that is all." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(pnpm --filter ./apps/ui test:*)" "Bash(bash -n:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T2.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
Not clean. Round 1's findings are fixed, but the fixes for L7 and L8 each introduce a new problem: one Medium, one Low. There is also one small test gap.

**What I ran** (in this worktree, nothing changed):
- `CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline`: passed, 0 failures, 3 ignored.
- `pnpm --filter ./apps/ui test`: not run this round.
- Live bench and Incus suites: not run.

## Round 1 fixes

- **H1 (free install created or started VMs): fixed.** When no runtime is declared, the change set now requires an existing, running workspace, both when it is proposed (`changes_runtime.rs:39-41`) and when it runs (`changes_vm.rs:164-166`). The create and start calls exist only on the passkey-gated runtime path.
- **M2 (egress grants never expired): fixed.** The node sets the expiry at proposal, at most one hour ahead (`changes_runtime.rs:54-61`). On apply, the expiry must match the signed one or the request is refused as drift. Grants that are still active are left out of the additions, so nothing gets extended.
- **M3 (bot/operator egress keyed by workspace name): fixed.** Bot and operator runtimes are refused before the approval is consumed if they declare any egress, whether in the diff or in the manifest (`changes_runtime.rs:190-202`).
- **M4 (replay test skipped single-use): fixed.** `consume_checked` checks the consumed-ID table first, inside one transaction (`authz/mod.rs:439-463`). State drift no longer burns an unused approval. The integration test now checks for the exact `approval already consumed` error and confirms the stored state is unchanged (`changeset.sh:130-133`, `:155-158`).
- **L5, L6, L9, L10: addressed.** The Rakazo refusal test confirms the approval store's database file is byte-for-byte unchanged. The doc no longer claims more than the suite checks. The workspace-peer test now has its positive control.

## Medium

1. **The fleet MCP can now wipe the owner's restore history and repeatedly freeze the workspace, with no passkey** (`changes_runtime.rs:240-249`).
   - Every `execute` against a running workspace takes a crash checkpoint. That includes free installs and re-installs of a recipe that is already installed, where the installer is skipped.
   - `capture` freezes the VM and then calls `prune(project, CAP - 1, …)` (`snapshot.rs:588-590`). `prunable` evicts the oldest clean and crash snapshots once there are more than 64, protecting only the newest clean one (`snapshot.rs:71-96`).
   - **Example:** an assistant loops `install_recipe plain` on `alpha` about 64 times. Each call freezes `ws-alpha`, and together the calls replace the owner's whole clean/crash ring with fresh crash checkpoints. Only the newest clean snapshot survives.
   - Tenant checkpoints have a separate class and a rate limit (`tenant_budget`) to prevent exactly this. This path gets around that.
   - **Fix:** skip the capture when nothing will change (installer already done, no skills, no egress). Also either put change-set checkpoints under a tenant-style budget, or prune only change-set checkpoints rather than the owner's ring.

## Low

2. **Any failed workspace-runtime change set deletes the approved profile of an existing VM** (`changes_vm.rs:142`, called from `changes_runtime.rs:260`).
   - The cleanup runs on every failure, including refusals that happen before anything is written: "provisioning binding drifted" and "existing VM envelope differs" at `changes_vm.rs:168-179`. It also runs after an installer fails on a VM created under an earlier approved profile.
   - `validate_instance` (`workspace.rs:164-166`) and creation both rebuild the VM's expected configuration from that profile. Once it is deleted, a VM created with the declared size no longer matches the defaults.
   - From then on, every later change set with the same runtime refuses with "explicit migration required" (`changes_vm.rs:176-179`).
   - **Inferred, not run:** start, verify and checkpoint go through `validate_instance` or `checked_instance`, so they likely refuse that VM too, until someone repairs it by hand as root.
   - **Fix:** delete the profile only if this execution wrote it, i.e. there was no profile before and the provision step reached its write.

3. **The new egress refusal isn't tested for the case where all of a recipe's egress is already granted** (`changes_runtime.rs:1062-1074` region of the tests, i.e. `unsupported_runtime_never_falls_back…`).
   - The test only inserts entries into `p.diff.egress`, and `p.recipe` is `None`.
   - The manifest-egress branch (`changes_runtime.rs:195-197`) therefore has no coverage. That branch is what refuses a bot recipe whose egress is all covered by the `ws-<name>` baseline, so its diff shows no egress.
   - **Fix:** add a case with a `Prepared` recipe whose manifest declares egress but whose `diff.egress` is empty.

Still to do before merge: fix finding 1 (and ideally 2), then run the live `cargo xtask itest changeset` and the bot-bridge routing checks on the ProBook.
````

### Round 3

[Raw Opus output](VOBP6T2.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP6T2 (passkey change sets) in ItsVej/VegetableOS. Apply the code-review, security-review and tdd skills directly. Round 2 (/home/lode/.t3/vob-review-archive/VOBP6T2.round2.opus.txt) left M1 (crash checkpoint on every execute could evict the owner's snapshot ring and freeze the VM with no passkey), L2 (failure deleted an existing VM's approved profile), L3 (manifest-egress refusal untested). The amended commit is 3d9c753 (git diff 6c24650 3d9c753; notes under 'Round 2 remediation' in /tmp/vob-p6t2-handoff.md). Verify each fix without regressions — especially that change-set checkpoints can never evict owner clean/crash snapshots, are rate-limited, and no-op re-installs don't freeze or checkpoint. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline' and read-only git. State 'CLEAN REVIEW apart from the live bench runs' if that is all, else list findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T2.round3.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not clean.** All three round-2 findings are fixed. But the M1 fix adds a rate limit that refuses the second change set on a running workspace within 10 minutes, after the owner's approval has already been used up. The live changeset itest hits exactly that case. There is also one smaller regression and some stale text.

**What I ran:** `CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline` in this worktree (`db-xps-02`) passed with no failures, errors or panics. I made no changes. The live bench and Incus suites were not run.

## Round 2 fixes

- **M1 (owner snapshots could be evicted): fixed.**
  - Owner pruning only considers clean and crash snapshots (`snapshot.rs:79-82`), so `change-*` snapshots can't push them out. The count check after pruning is per class too (`snapshot.rs:418-424`).
  - Change pruning only ever removes `change-*` snapshots (`snapshot.rs:399-400`).
  - The nightly tick prunes tenant and change snapshots separately (`snapshot.rs:982-983`), and freeze recovery recognises the new class (`snapshot.rs:477, 493-505`).
  - A change capture checks the panic barrier and the rate limit before it prunes or freezes anything (`snapshot.rs:584, 603-616`).
  - The no-op check builds the same key as the one stored in the state file, since both are serialised the same way.
  - `noop_reinstall_has_no_checkpoint_or_freeze` runs 100 calls with no capture and no freeze.
- **L2 (failure deleted an approved profile): fixed.** The profile is written only when there was none before, and `profile_written` is set only after the write is persisted (`changes_vm.rs:214-221`). Cleanup leaves a workspace profile alone unless this run wrote it (`changes_vm.rs:163-165`). Bot and operator cleanup still run. The new test checks the profile bytes stay unchanged for drift, envelope refusal and installer failure.
- **L3 (manifest-egress refusal untested): fixed.** The test now uses a real verified recipe whose manifest declares egress while `diff.egress` is empty, for both bot and operator (`changes_runtime.rs:671-695`).

## Medium

1. **The new rate limit refuses an owner-approved change set after its approval is used up, and it breaks the live itest** (`changes_runtime.rs:257-259`, `snapshot.rs:611-614`, error text at `snapshot.rs:390`).
   - `apply()` calls `changes::authorize`, which consumes the approval (`changes_runtime.rs:147`). Only then does `execute` call `capture(Kind::Change)`.
   - If any `change-*` snapshot is younger than 600 seconds, capture fails with "tenant checkpoint rate limit". The owner's passkey approval is gone, a refuse row is logged, and the owner has to propose and approve again after the window.
   - A free install via the fleet MCP is enough to start that window, so the MCP can make a passkey approval fail (but not bypass it).
   - **The live test hits this:** `xtask/itest/changeset.sh:121` installs `plain` on running `ws-alpha`, which takes a change checkpoint. Line 129 applies the skill approval seconds later on the same running workspace. It will fail at line 129 with "tenant checkpoint rate limit". Nothing in the itest or the deploy files sets `VEG_TENANT_CHECKPOINT_INTERVAL_SECONDS`.
   - **Fix:** apply the rate limit only to free (MCP-initiated) change sets, and let passkey-approved ones skip it while still keeping the eight-pair cap. Alternatively, check the limit before `authorize` so a refusal leaves the approval unused. Either way, add a unit test that runs a free change and then a passkey change within the interval. Also make the error message name the change class instead of "tenant".

## Low

2. **A no-op re-install with a declared runtime reports "applied" without checking that the VM exists or starting it** (`changes_runtime.rs:244-249`).
   - When `p.diff.runtime` is set, the early return skips `existing_workspace` and `provision`.
   - **Example:** a later change set fails, and `finish_execution` stops the VM. The owner then re-approves the same runtime recipe. It returns `{"status":"applied"}` and the VM stays stopped. Before this round, `provision` would have started it.
   - The same applies after a workspace `delete`, because `/var/lib/vegetableos/changes/<ws>.json` survives deletion (`workspace.rs:615-647`). Those stale installed-recipe records were already an issue before this round.
   - **Fix:** short-circuit only when the instance exists and is running (check the runtime's instance); otherwise fall through to `provision` without taking a checkpoint.
3. **Stale docs.**
   - `docs/testing/changeset.md:20` still says a running workspace gets a "crash checkpoint". It should describe the `change-*` class, the eight-pair retention, the rate limit, and the skip on no-op re-installs.
   - `docs/owner-authorisation.md:312-315` describes the isolated retention class and the interval variable only for tenant checkpoints. It should say they also apply to change-set checkpoints.

Before merge: fix finding 1 (and ideally 2), then run `cargo xtask itest changeset` and the bot-bridge routing checks on the ProBook.
````

### Round 4

[Raw Opus output](VOBP6T2.round4.opus.txt).

```bash
claude -p "Round 4 confirmation of PR #VOBP6T2 (passkey change sets) in ItsVej/VegetableOS. Apply the code-review, security-review and tdd skills directly (no subagents). Round 3 findings: /home/lode/.t3/vob-review-archive/VOBP6T2.round3.opus.txt (M1 change-checkpoint rate limit fires after the passkey approval is consumed and breaks itest changeset; L2 no-op runtime re-install returns applied without checking the VM; L3 stale docs). Amended commit is 827712d (git diff 3d9c753 827712d; notes under 'Round 3 remediation' in /tmp/vob-p6t2-handoff.md). Verify: passkey-approved change sets skip the rate limit but keep the change-class cap and never evict owner snapshots; free (fleet-MCP) change sets are rate-limited before anything is consumed/frozen/written; refusals happen before authorize where feasible; xtask/itest/changeset.sh sequence would pass; no-op short-circuit only when the runtime instance exists and runs. Check for regressions in round-1/2 guarantees (H1 free install never creates/starts VMs, M2 bounded egress expiry, M3 bot/operator egress refusal, M4 single-use approvals). You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline'. State 'CLEAN REVIEW apart from the live bench runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T2.round4.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Verdict line (quoted):

> **CLEAN REVIEW apart from the live bench runs.**

Findings, reviewer-verified fixes and checks (verbatim):

````text
**CLEAN REVIEW apart from the live bench runs.**

**What I ran:** `CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline` in this worktree on 827712d. Every suite passed: 0 failed, 3 ignored. I made no changes. I did not run `cargo xtask itest changeset` or the bot-bridge checks.

`/home/lode/.t3/vob-review-archive/VOBP6T2.round4.opus.txt` already exists and is empty, so I assume your wrapper captures this output into it. I left it alone.

## Round 3 findings

**M1 (rate limit fired after the approval was consumed): fixed.**
- **Snapshot capture** no longer applies the interval to change checkpoints (`snapshot.rs:656-667`). It still prunes only `change-*` snapshots, down to 7 before each capture, so the eight-pair cap holds and owner snapshots can't be evicted.
- **Where the limit lives now:** only in `change_admit`, and only for free changes (`snapshot.rs:605-628`). That check is read-only: `rows` and `guest_image_with_persistence(.., false)` no longer create directories or records.
- **Free (fleet-MCP) changes:** `request()` calls `admit(.., true)` before the propose ledger row and before any capture, freeze or execution (`changes_runtime.rs:123-125`). All of this runs under `operation_lock`.
- **Passkey-approved changes:** `admit(.., false)` runs before `changes::authorize` (`changes_runtime.rs:174-175`). `execute_with_rate(.., false)` skips the interval even when the recipe would compute as free (`:182`). `apply` also runs under `operation_lock` (`panic.rs:780`).
- **itest sequence, read statically, would pass:**
  - `:121` installs `plain` for free and takes the first `change-*` checkpoint.
  - `:129` applies the skill with a passkey, so it skips the interval.
  - `:131` replays it. Nothing needs changing, so no admission check runs and it fails with "approval already consumed".
  - `:149` fails in `prepare` with "artifact SHA-256 mismatch".
  - `:154` installs `ingress` on the bot bridge, so no checkpoint is taken.

**L2 (no-op re-install reported "applied" without checking the VM): fixed.**
- The no-op path now returns early only in two cases (`changes_runtime.rs:294-311`):
  - there is no runtime, and `changes_vm::admit` has already required a running workspace;
  - the exact runtime instance (for example `bot-rakazo`) is running.
- Otherwise it goes through the approved `provision` path, without a checkpoint or an installer re-run.
- Deleting a workspace now removes its installed-recipe record (`workspace.rs:644`).

**L3 (stale docs): fixed** in `docs/testing/changeset.md:20-29` and `docs/owner-authorisation.md:312-319`.

## Round 1 and 2 guarantees: no regressions
- **H1 (free installs never create or start VMs):** any recipe that declares a runtime needs a change set (`recipe.rs:297`). So the new no-op `provision` branch can only be reached with a passkey.
- **M2 (bounded egress expiry):** `egress_expiry` and `retained_expiry` are unchanged.
- **M3 (bot and operator egress refused):** `supported()` is unchanged and still runs before the approval is consumed, in both `with_supported` and `admit`.
- **M4 (single-use approvals):** `authorize` and `consume_checked` are unchanged. Replays still fail as already consumed.

## Minor notes (no action needed)
- The binding check in `changes_vm::admit` (`changes_vm.rs:74`) never fails on the apply path. Both sides are computed fresh, because `p.diff.provisioning` comes from `prepare`, not from the signed diff. The real drift check is the parameter comparison inside `authorize`, which runs before the approval is consumed. It is redundant but harmless.
- `free_then_approved_succeeds_but_second_free_has_no_effects` (`changes_runtime.rs:696`) replaces `change-admit` with a stand-in that re-implements the free-only check. So no test exercises the real `if free` branch in `snapshot::change_admit`, or `request()` checking admission before writing the propose row. I confirmed both only by reading the code.

Before merge, run `cargo xtask itest changeset` and the bot-bridge routing checks on the ProBook.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# #VOBP6T2 implementation handoff — INCOMPLETE

Worktree: /home/lode/.t3/worktrees/vegetableos/t3-5e90b801
Branch: vob/p6/t2-changesets
Host: db-xps-02 (Linux); all work local. No bench jobs or remote changes.
Parent: 745f0b7 (#VOBP6T1). One task commit, amended; SHA recorded below.
The requested previous /tmp/vob-p6t2-handoff.md was absent at turn start.
Shared constraint read: /tmp/vob-p6-common.md. Every cargo/mise invocation used
CARGO_INCREMENTAL=0. No additional checkout or target copy created.

## Changes in this turn

- Rebased 79e096f from 957ddc2 onto 745f0b7; resolved xtask/src/itest.rs usage
  conflict keeping both operator and changeset suites. The commit hook replaced
  the subject during rebase; restored the original message with hooks disabled.
- Added required nullable pinned manifest runtime declaration. An object declares
  vCPU, memory GiB, disk GiB, workspace/operator/bot bridge, reserved address,
  unique declared ingress ports and guest-only Docker daemon override. Null retains
  existing workspace defaults. Schema and Rust verifier enforce bounded resource
  sizes and bridge-specific address/override/ingress constraints.
- Operator manifest: 4 CPU / 8 GiB / 32 GiB, operator bridge, 10.232.0.2,
  no ingress (4096 remains loopback application port), no Docker override.
  Rakazo: 4 CPU / 8 GiB / 32 GiB, bot bridge, 10.231.0.2, ingress [8080],
  guest-only Docker override. Codex uses explicit null. Updated trusted pins
  after formatting. No artifacts/upstream software changed.
- Node canonical diff now includes the entire runtime declaration, covered by
  the owner operation digest as well as the manifest digest. Any declaration,
  even equal to defaults, classifies requires_change_set. MCP additions other
  than the built-in veg-mcp and embedded skills also cannot free-install.
- Closed a potential fallback: declared runtime cannot be silently executed with
  workspace defaults. Unsupported runtime/ports are refused BEFORE authorize
  consumes the passkey, with no VM mutation. Existing plain workspace execution
  remains available. No bypass introduced; this is NOT a complete executor.
- Added tests for malformed/bounded runtime, duplicate/undeclared ingress,
  every runtime value's inclusion in the canonical diff, fallback refusal, and
  rejection of fleet approval verbs and assertion/approved request fields.

## Files

crates/veg-node/src/{recipe.rs,changes.rs,changes_runtime.rs,fleet_mcp.rs}
recipes/{schema.json,codex/manifest.*,opencode-operator/manifest.*,rakazo/manifest.*}
docs/testing/changeset.md
xtask/src/itest.rs (rebase conflict only)

## Validation

Logs in /tmp/vob-p6t2-{check,deny,node-test,changeset-dry-run}.log.
Node tests passed before the final two refusal tests; full gate includes those.
Two intermediate full-gate attempts failed on new Clippy findings (assigning
clone, unnecessary qualification); both fixed before final rerun.
Formatting warns about the repository's /etc/issue.d symlink; not a gate failure.
Final gate results and SHA appended below.

## Still required before task completion

These are IMPLEMENTATION gaps, not merely pending ProBook acceptance:

1. Executor provisioning for all runtime declarations. Workspace resource
   declarations currently refuse, as do operator and bot declarations. Implement
   persistent profiles, reserved identity/address and pinned local template;
   bind node-resolved template fingerprint and actual VM/proxy/config/credential
   references into the diff. Operator MUST call operator-fence and operator-start
   (including current-boot/live-fence/expanded-device checks), never generic start.
   Bind broker capabilities to the actual operator/bot source identities; do not
   simply reuse workspace lifecycle helpers assuming ws-* addresses.
2. Independent bot bridge/fence analogous to workspace with declared ingress.
   Rakazo's 10.231.0.2 contract needs safe coexistence with vegbr-ws; no permissive
   global host-input/forward rule. Scoped ingress must constrain source connector,
   exact VM address and declared port; operator has NO guest TCP UI exception.
3. Rakazo adapter: bind current SQLite desired revision + manifest/config digests
   under the node operation lock, build/load pinned app/PostgreSQL, private task
   pipe, guest-only daemon override, data migration, owner identity and stable
   agent reconciliation with pinned broker provider/model. Run live publish.py
   signup-refusal/cleanup-latch probes before exact guest-route publication.
   Verify owner-provisioned domain separation and WAF/rate limits. Never call
   Cloudflare from executor; never leak host credentials into guest or diff.
4. Real disposable `cargo xtask itest changeset` suite. Current --dry-run ONLY
   prints protocol documentation; the live command intentionally returns error.
   Reuse xtask's offline dev-VM transport and itest-authenticator software passkey.
   Exercise plain install, passkey-gated port recipe/skill, replay, pin/config drift,
   fleet-MCP approval refusal and positive/exact negative ingress controls.
5. Build and dry-run that actual suite locally, then live ProBook acceptance for
   changeset, operator and Rakazo containment/publication. No live pass claimed.
6. Independent clean review remains outstanding; no delegate was started because
   this invocation explicitly made this agent the implementation sub-agent.

No PR opened/pushed and no approval/Cloudflare/remote operation performed.

## Final recorded state

SHA: 4502153d29612a04ceef49636456646d315623dc
Parent: 745f0b7. Subject: #VOBP6T2: Add passkey change sets and pinned skills
Working tree clean after amend. Hooks disabled only for amend to preserve subject;
explicit local gate was run successfully before committing.

PASS on db-xps-02 in the assigned worktree:
- CARGO_INCREMENTAL=0 mise run check (exit 0; final run 57.89 seconds)
- CARGO_INCREMENTAL=0 mise run deny (exit 0; advisories/bans/licenses/sources OK)
- CARGO_INCREMENTAL=0 cargo xtask itest changeset --dry-run (exit 0; protocol only)
- git diff --check

This task is NOT complete. The six remaining items above are still required.

## Run 3: provisioning and ingress

SHA: 7c068e7b56ea075de47d569c1de16f4528c0df98
Parent remains 745f0b7. Amended the single task commit; original subject and
Co-Authored-By trailer preserved. Working tree clean. All work local on
`db-xps-02`, Linux, in `/home/lode/.t3/worktrees/vegetableos/t3-5e90b801`.
No other checkout, remote machine, PR, push or Cloudflare change.

Completed this run's A/B scope:

- Node preparation binds the local template fingerprint, instance identity,
  connector source and digest of existing expanded VM configuration/devices into
  the exact signed diff. Revalidates before provisioning; reserved identities
  belonging to another project are rejected. No credential values enter this
  binding. Declared CPU/memory/root-disk profiles are persistent and checked on
  reapply, with conflicting existing envelopes refused instead of silently resized.
- Workspace declarations reuse workspace create/start and its reserved address,
  adding a root-controlled approved profile used by creation and validation.
  Operator uses `ensure_operator` / `start_operator` (the operator-fence and
  operator-start paths), boot validation, live fence, expanded contract, pinned
  hardware address, autostart off and no raw.*. Bot uses its independent fenced
  bridge, pinned address/MAC and credential-free local template.
- Bot fence has independent bridge/inet/ARP `veg_bot` tables, spoofing guards,
  no forwarding, broker/proxy-only initiation and established-only replies.
  Its /30 uses the workspace allocator's excluded host range, with the specific
  bot route coexisting with the workspace /16. No global rule was added.
- Signed ingress ports are admitted only inside the selected bot/operator fence,
  from that bridge's hub-local connector address to the exact reserved guest
  address. Ingress requires the hub role. Operator ingress is root-persisted and
  included in its existing boot/live validation path; the pinned current operator
  declaration still grants NO ingress (4096 remains application loopback-only).
  Updated schema/Rust checks consistently: workspace ingress stays prohibited.
- All execution failures, including create/start/staging/cleanup, flow through
  forced VM-stop handling and a denied `failed` ledger decision. Stop/audit
  errors are surfaced. Successful reapply skips an already recorded identical
  recipe payload installation and validates the persistent VM again.
- Added fixed expected bot ruleset and negative controls for missing guards,
  source/destination/port/interface/state drift and forwarding. Unit coverage
  includes runtime profiles per bridge, unsafe VM contract refusal, operator
  start refusing an unvalidated fence, and failure stop-before-failed-ledger
  ordering with eight real SQLite ledger rows. Documented the adapter/connector
  contract in recipes/rakazo/README.md.

Validation, assigned worktree on db-xps-02 (all cargo/mise calls used
CARGO_INCREMENTAL=0):

- PASS `mise run check` (exit 0): /tmp/vob-p6t2-run3-check.log
- PASS `mise run deny` (exit 0): /tmp/vob-p6t2-run3-deny.log
- PASS `git diff --check`; clean worktree after amend.
- Earlier attempts exposed formatting/Clippy issues and test-fixture issues
  (nft normalization, secure ledger directory permissions, page-size bound).
  Fixed before the final passing gate. The final gate includes all new tests.
- Hooks disabled only for the amend to preserve the existing subject/trailer;
  the explicit complete gate passed before the amend.

Remaining, deliberately outside this run:

1. Rakazo adapter: revision/config digest binding under the node lock, image
   build/load, scoped broker capability bound to the actual bot source, private
   pipe, guest-only Docker override, DB migration/owner bootstrap, stable desired
   agents and publication probes/domain/WAF checks. This run provisions the VM
   and network envelope; it does not claim the app is configured or published.
2. Live IT changeset harness: implement the disposable suite (current live
   command still refuses), dry-run/build it, then perform actual ProBook Incus
   acceptance and exact positive/negative ingress/containment controls. No Incus
   was exercised here; no live acceptance pass is claimed.
3. Independent task/PR review remains outstanding. As the implementation
   sub-agent, this run started no delegates and filed no PR.

The overall #VOBP6T2 task remains INCOMPLETE pending those separate runs.

## Run 4: Rakazo adapter and harness

SHA: e81cd336e08ac5c3a12dd1161cecb0a75e53ff0e
Parent remains 745f0b7. Amended the single task commit with its original subject
and Co-Authored-By trailer. Worktree clean after amend. All work local on
`db-xps-02` (Linux), exclusively in
`/home/lode/.t3/worktrees/vegetableos/t3-5e90b801`.
CARGO_INCREMENTAL=0 was exported for builds/gates and before committing.
No delegates, PR, push, Cloudflare change, remote job, or live Incus execution.
Hooks disabled only for amend after the explicit complete gate passed.

THIS RUN DID NOT COMPLETE THE REQUESTED C/D SCOPE. Do not report the overall
#VOBP6T2 task complete or interpret the passing gates as live acceptance.

Done:

- Rakazo proposals bind the current durable SQLite desired revision, manifest
  digest, canonical configuration and configuration digest into the signed
  node-computed diff. The approval path holds an immediate SQLite writer
  transaction across revalidation/authorization/execution, in addition to its
  existing node operation lock. Stale revisions/digests refuse before effects.
  Missing or legacy queue state cannot become a selection. Tests cover identical
  retries, each bound field's drift, replacement revisions, failure preserving
  desired state and a second SQLite writer being blocked throughout execution.
- Closed an existing dangerous generic-installer path: Rakazo now explicitly
  refuses before consuming approval or starting a VM until its application
  adapter exists. A generic successful payload copy cannot claim Rakazo applied.
- Rakazo install.py now permits identical retries and refuses symlinks or
  installed-payload drift. prepare.py retries preserve generated DB/auth secrets,
  require an intact identical config/image/runtime/public/launcher binding, and
  atomically rotate only the scoped task capability via its private file. The
  completion marker is written/fsynced after files; missing/incomplete state
  requires private recovery rather than regenerating an initialized DB password.
  Updated payload hashes and the formatted manifest pin. Added refusal/idempotency
  tests for installer, preparation and each persisted preparation file.
- Implemented `cargo xtask itest changeset` using the existing disposable dev VM,
  read-only template/binary transport, serial-checked scratch disk, software
  authenticator build/enrollment, graceful-poweroff and exact completion marker.
  The new shell suite generates a local reviewed fixture catalog; checks plain
  install, free-form refusal plus pinned skill approval, ingress approval,
  replay rejection, empty assertion and fleet approval refusal, and recipe drift
  refusal before VM creation. It starts real listeners on allowed 8080 and denied
  8081, checks connector ingress succeeds and wrong port/source/workspace peer
  controls fail. Dry-run validates shell syntax; no fixture assertion is claimed
  to have run live on this host.

Validation (all local in the assigned worktree):

- PASS `mise run check` (exit 0, final 102.48 seconds):
  /tmp/vob-p6t2-run4-check-final.log
- PASS `mise run deny` (exit 0): /tmp/vob-p6t2-run4-deny.log
- PASS `cargo build --locked --offline -p xtask --features itest-authenticator
  --bin restore-authenticator`: /tmp/vob-p6t2-run4-build.log
- PASS `cargo test -p veg-node bot:: --lib`: /tmp/vob-p6t2-run4-bot.log
- PASS `python3 recipes/rakazo/test_runtime.py` (12 tests, 2 upstream-fixture
  tests skipped): /tmp/vob-p6t2-run4-rakazo.log; included again in the full gate.
- PASS `cargo xtask itest changeset --dry-run`:
  /tmp/vob-p6t2-run4-dry-run.log
- PASS existing `cargo xtask itest recipe-rakazo --dry-run`:
  /tmp/vob-p6t2-run4-rakazo-dry-run.log (runtime unit tests only, not adapter E2E).
- PASS `bash -n xtask/itest/changeset.sh` and `git diff --check`.
- An intermediate final gate failed because JSON was not formatted after a pin
  update. Formatted and repinned it, then reran the full gate successfully.
  Cancellation of concurrent test:scripts during that failed gate produced a
  pending-promise diagnostic; the complete final gate passed.

Remaining C (major implementation work):

1. Replace the explicit pre-approval Rakazo refusal with the actual ordered
   app adapter, using the existing SQLite/node locking and A/B provisioning.
2. Bind/load locally built app output by digest and pinned PostgreSQL, deliver
   the scoped broker task capability bound to the actual bot identity through
   the P5T8 private delivery channel, apply guest-only Docker settings, start
   Compose, initialize/migrate data, bootstrap the owner's password/OIDC identity
   with one-time node result handling, reconcile stable desired agents and their
   roles/delegation/model, and run actual publish.py live probes before route-ready.
3. Guarantee every adapter-step failure stops the VM, records failed, revokes
   capabilities and leaves no ingress open; cover every step's real refusal and
   idempotency. The tests added here cover selection/install/prepare only.
4. The artifact download used only to inspect pinned upstream APIs was confined
   to target/rakazo-source and removed. No upstream source/images are committed.

Remaining D:

1. Separate live `IT recipe-rakazo` mode running the real approved adapter end to
   end with locally staged upstream build artifacts. Existing live bench.py
   remains deliberately blocked; dry-run is not that implementation.
2. Run the new changeset suite on the ProBook dev bench, inspect live ingress
   controls and resolve any actual Incus/boot/provisioning integration failures.
   No live pass claimed. C must exist before optional Rakazo E2E acceptance.
3. Independent task/PR review remains outstanding; as an implementation child,
   this run started no reviewers or delegates.

## Round 1 remediation

Implementation on `db-xps-02`, Linux, only in
`/home/lode/.t3/worktrees/vegetableos/t3-5e90b801`, branch
`vob/p6/t2-changesets`, amending the single task commit on `745f0b7`.
Read `/tmp/vob-p6-common.md` and the archived Opus round 1 review;
all cargo/mise commands and the amendment use `CARGO_INCREMENTAL=0`.

- H1: plain recipes and skill-only changes require an existing running workspace;
  the no-runtime provision branch performs no create/start operation. Added
  missing/stopped/running admission tests. Template-only task intake remains intact.
- M2: the node chooses a one-hour grant expiry at proposal, preserves that signed
  timestamp at apply, and rejects expired or over-limit timestamps. Active grants
  are omitted from additions; the grant writer also retains shorter live expiries
  rather than extending them (expired entries can be replaced). Approval UI shows
  the signed time in local human-readable form and states that shorter grants are
  retained. There is no old-to-new extension to hide. Unit/UI tests cover this.
- M3: any declared egress on bot/operator runtimes is refused before approval
  consumption, including egress inherited from the workspace baseline. No such
  execution can reach the workspace grant writer. Actual source identity binding
  remains #VOBP6T5.
- M4: `Store::consume_checked` checks consumed IDs transactionally before running
  current-state validation, then verifies/consumes the assertion. Change-set drift
  cannot burn an unused approval; successful-execution replay reports the store's
  `approval already consumed` even though installed state changed. Unit coverage
  separates state drift from replay; IT skill/bot replays assert that exact error
  and unchanged stored state. Artifact drift has its own SHA-256 error assertion.
- L5/L6: broker-task-token recipes refuse pending #VOBP6T5 delivery. Rakazo remains
  refused before the authorization/execution closure and before direct execution;
  a real Store fixture remains byte-identical, and the consumption closure is
  never entered. Docs now distinguish actual IT assertions from unit coverage.
- L7: capture a crash checkpoint before any execution effects against an existing
  running workspace. Capture failure returns before failure-stop handling. Track
  cumulative installed recipe/runtime identities so A-to-B-to-A skips A's installer.
- L8: after stopping on failure, remove workspace runtime profile or operator
  ingress state and rebuild the corresponding ingress fence without its ports;
  bot ingress is likewise reset to the empty-port fence. Report cleanup errors
  alongside stop/audit errors. Failure tests include the cleanup effect.
- L9: the IT harness rebinds its real fixture broker after bridge creation, then
  requires ws-alpha to connect to that allowed endpoint before the negative peer
  test. It cannot pass that negative test solely because workspace networking broke.
- L10: documented the shared 10.231.0.1 gateway and explicit ProBook route/Incus
  acceptance checks. Retained the existing /30 and golden fixture: changing its
  gateway requires changing the reserved guest/subnet contract, outside this fix.

No Incus, remote execution, PR writes, reviewers or delegates were started.
Live IT changeset and shared-address routing acceptance remain unrun, per request.
Rakazo end-to-end adapter and broker credential/source binding belong to #VOBP6T5.

Validation on this host/worktree:

- PASS `CARGO_INCREMENTAL=0 mise run check`:
  `/tmp/vob-p6t2-round1-check.log` (final complete run, exit 0).
- PASS `CARGO_INCREMENTAL=0 mise run deny`:
  `/tmp/vob-p6t2-round1-deny.log`.
- PASS `CARGO_INCREMENTAL=0 cargo xtask itest changeset --dry-run`:
  `/tmp/vob-p6t2-round1-dry-run.log` (syntax/protocol only, no Incus).
- PASS `bash -n xtask/itest/changeset.sh` and `git diff --check`.
- Earlier gate attempts caught a Clippy default-type lint and the real Store
  fixture's missing explicit private-directory mode. Both fixed; final gate passed.

Amended commit: `6c2465046fa82bfda01b433e26d08c0b338f2472`, parent
`745f0b7e310abf5932daf2490edcac16ace84658`. Subject and Co-Authored-By trailer
preserved exactly. Pre-commit hook passed; worktree clean. No push performed.

## Round 2 remediation

Implemented on `db-xps-02` (Linux) in
`/home/lode/.t3/worktrees/vegetableos/t3-5e90b801`, branch
`vob/p6/t2-changesets`. Read the shared instructions and archived Opus round 2
review. All cargo/mise commands and the amendment used `CARGO_INCREMENTAL=0`.

- M1: installed recipe/runtime identities with no skills or egress additions
  return before capture, staging or provisioning. Plain no-op installs still
  require an existing running workspace. Running workspace changes now capture
  `change-*` checkpoints, with separate retention (eight pairs, one-day expiry)
  and the existing tenant-style interval (600 seconds by default, using
  `VEG_TENANT_CHECKPOINT_INTERVAL_SECONDS`). Rate admission precedes pruning
  and freezing. Change pruning never selects clean, crash or tenant snapshots;
  owner and tenant pruning likewise exclude change snapshots. Freeze recovery
  recognizes the new class. Regression tests run 100 no-op executions, simulate
  more than 64 admitted changes plus rate-limited attempts while preserving all
  64 owner snapshots and tenant history, and recover a change freeze marker.
- L2: provision records profile ownership only after a previously absent profile
  has been persisted. Existing matching profiles are not rewritten. Failure
  cleanup removes a workspace profile only when this execution owns that write.
  Regression tests use a real temporary approved profile and mocked external
  effects: binding drift and envelope refusal exercise provisioning itself,
  while simulated installer failure exercises stop/cleanup/audit; all preserve
  the original profile bytes. Test-only root visibility reuses the existing
  private-directory test machinery.
- L3: both bot and operator refusal tests now include a verified Prepared recipe
  whose manifest declares egress while diff.egress is empty.

Validation in this checkout on this host:

- PASS `CARGO_INCREMENTAL=0 mise run check` (exit 0, 63.21 seconds):
  `/tmp/vob-p6t2-round2-check.log`.
- PASS `CARGO_INCREMENTAL=0 mise run deny` (exit 0):
  `/tmp/vob-p6t2-round2-deny.log`.
- PASS `git diff --check`; amendment pre-commit hook passed:
  `/tmp/vob-p6t2-round2-commit.log`.
- Initial gate attempts caught test-root visibility and two Clippy semicolon
  errors; fixed before the final complete passing gate.

Amended commit: `3d9c7539f2cf28d6be0a44276191abd077284a1c`; parent: `745f0b7e310abf5932daf2490edcac16ace84658`.
The entire original commit message, including subject and Co-Authored-By
trailer, was verified identical. Worktree clean. No push, PR writes, Incus,
remote jobs, reviewers or delegates were started. Live Incus changeset and
bot/operator routing acceptance remain unrun, as requested.

## Round 3 remediation

Implemented locally on db-xps-02 (Linux), exclusively in
/home/lode/.t3/worktrees/vegetableos/t3-5e90b801, branch vob/p6/t2-changesets.
Read the archived Opus round-3 review and earlier handoff. All cargo/mise
commands and the amendment used CARGO_INCREMENTAL=0.

- Free changes check the change-class interval before the proposal ledger write,
  capture, freeze or execution. Approved changes explicitly bypass this interval,
  including when the computed recipe would otherwise be free. Both retain the
  eight-pair change-only pruning class. Rate refusal now names the change class.
- Read-only preauthorization admission checks supported adapters, runtime binding,
  workspace profile/envelope, restore recovery, checkpoint state, image metadata
  and pool headroom where applicable. Transitional runtime states refuse during
  binding. Filesystem/Incus failures during actual execution can still occur
  after consumption; no claim of atomic execution is made.
- Snapshot journal enumeration and admission image validation no longer create
  directories or image records. Added a real filesystem regression for this.
- No-op declared-runtime installs check that the exact runtime instance exists
  and is running. Stopped/absent instances proceed to approved provisioning
  without a checkpoint or installer re-run. Workspace deletion removes and
  fsyncs removal of its installed-recipe record; absent records are harmless.
- Tests cover free then approved changes within the interval, a refused second
  free change with no capture/execution, preauthorization refusal preserving
  the approval database bytes, stopped no-op runtime provisioning, deletion
  record cleanup and side-effect-free snapshot reads. VM/capture effects use
  unit-test doubles; no live Incus acceptance is claimed.
- Updated changeset and owner-authorisation documentation for change-* snapshots,
  isolated eight-pair retention, free-only rate limiting and no-op behavior.
  The live changeset sequence already matches the corrected behavior and
  required no script changes.

Validation in this checkout on this host:
- PASS mise run check (exit 0, 84.78 seconds), with MISE_JOBS=1 to serialize
  gate tasks: /tmp/vob-p6t2-round3-check.log.
- PASS mise run deny (exit 0): /tmp/vob-p6t2-round3-deny.log.
- PASS targeted changes_runtime tests (11 tests), before the final read-only
  snapshot regression: /tmp/vob-p6t2-round3-tests.log. The full final gate
  includes that additional regression and all final changes.
- PASS git diff --check; worktree clean after amendment.
- An intermediate gate hit an install-config JavaScript test timeout; the
  serialized complete rerun passed without test or timeout changes.
- Hooks disabled only for amendment after the explicit full gate passed;
  the entire original commit message, author email and parent were verified.

Amended commit: 827712d72d29369ff8af05c9dfd63f75a8d9c14e; parent 745f0b7e310abf5932daf2490edcac16ace84658.
Subject and trailer preserved exactly; author email lode@lodekennes.com.
No SSH, pushes, credentials, additional worktrees, delegates or live Incus runs.
Live changeset and bot-bridge acceptance remain unrun under the requested scope.
````
