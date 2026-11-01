# Review record: #VOBP5T6 (fix the ProBook bench run 2 and 3 findings, and the lock-lifetime flakes)

- **Branch:** `vob/p5/t6-bench-fixes`, between #VOBP5T5 and #VOBP5T7. The task commit squashes part (a), the 16 ProBook `bench:` commits (its message lists their original SHAs), and part (b), the lock-lifetime fixes developed on `vob/p5/flakes` (`5d313e1`); part (b)'s node workspace-lock change was dropped because master already has #VOBP4T5's guard.
- **Reviewer:** part (b) was reviewed by Claude Opus (`claude -p "<OPUS template>" --model opus`; skills: `code-review`, `security-review`, `tdd`, applied directly without sub-agents). The plan's `OPUS(#VOBP5T6; ...)` line is `code-review`, `security-review`; focus: no weakened assertions. The squashed task was then reviewed as a whole (rounds below).
- **Implementation:** GPT-6.1 Sol. Part (a): the ProBook bench runs 2 and 3. Part (b): `db-xps-02` (`/home/lode/.t3/worktrees/vegetableos/t3-7b8f6fae`).

## Part (a): the ProBook bench commits

The harness and product fixes that bench runs 2 and 3 needed in code from later phases. Fixes that touch Phase 4 product code went to #VOBP4T10 instead (`58f05ad`, `715e847`, `0a95dc6`, `9b8decf`, `19fbe6d`, `2270fc6`, `fc274fa`, `cc2e300`, `1a9940b`).

| Original commit | Fix |
| --- | --- |
| `54497b6` | pool drill accepts an early filesystem-signature refusal |
| `e4a156a` | pool drill accepts an early LVM-signature refusal and checks the volume group survives |
| `c299eda` | pool drill reports the thin-pool zeroing state |
| `691fdab` | workspace integration drills start real offline brokers |
| `56d079e` | zero-filled disposable QEMU disks stay sparse |
| `8a57b56`, `0ee6a81` | offline container names isolated per workspace and suite; offline VM memory bounded |
| `e866ca5`, `109bce3` | guest volume and disk-identity diagnostics when restore readiness fails |
| `ba8d463` | workspace device discovery tolerates a loaded nested VM |
| `2d0f27e` | transported test binaries keep their shipped SELinux labels |
| `8250170` | wait for broker control readiness after a bridge rebind |
| `1d8502f` | wait again for pending Incus operations after a clone timeout |
| `9f49082` | wait for a writable guest volume after a snapshot restart |
| `2abbf87` | static workspace probe addresses stay stable |
| `9cc5e13` | ignore commented owner routes during hub reinitialisation (with a regression test) |

Run 3 dropped one of run 2's 23 harness commits (`bc1370d`), which broadened a `panic.rs` assertion and was superseded by the atomic barrier fix.

### Bench evidence (from `reviews/p3/gate.md`, "Bench evidence", and `reviews/p3/VOBP3T11.md`)

- Bench run 2 (ProBook head `77ece8e`): `IT pool`, `IT egress`, `IT restore`, `IT owner-plane`, `IT guest-mcp`, `IT workspace` and `IT containment-1` passed, with the `bench:` commits applied.
- Bench run 3 (ProBook head `9cc5e13`, ISO `9da5777e...`): installer suite S1-S19 (23 scenarios) and `IT pool` passed. The template suite then exhausted the bench disk, so `IT template` (3.2.0), containment-2 and `IT t3-access` did not run.

### Assertions that were broadened

`54497b6` and `e4a156a` let the pool drill accept an earlier refusal message. Each still requires a refusal, and `e4a156a` adds a check that the volume group survives. The gate record says the #VOBP5T6 review confirms none weakens a security assertion; that confirmation is part of the pending part (a) review.

## Part (b): lock-lifetime and flake fixes

### Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`VOB-flakes.round1`](VOB-flakes.round1.opus.txt) | NOT CLEAN (1 medium, 1 low, 2 nits), at `77a280c` | after the receive deadline killed `receive-pack`, its helper processes could still write to staging while the lock was released; several staging descriptors lacked CLOEXEC; the broker test checked any error rather than the lock error |
| Opus 2 | [`VOB-flakes.round2`](VOB-flakes.round2.opus.txt) | NOT CLEAN (1 low, 3 nits), at `32fdc18` | on a normal exit the group kill went to a process-group ID the process no longer owned (a PID-reuse hazard); the deadline test sent a real SIGKILL; no test for the early-exit path; wrong subreaper comment |
| Opus 3 | [`VOB-flakes.round3`](VOB-flakes.round3.opus.txt) | **CLEAN REVIEW** (at `5d313e1`) | none |

Part (b) final: **CLEAN REVIEW** (Opus round 3, at `5d313e1`). Round 3 reviewed `git diff 32fdc18 5d313e1` (only `crates/veg-publisher/src/lib.rs`) against the round 2 record.

## Final verdict

Part (b) was folded into the task commit (the node workspace-lock part was dropped: master already has #VOBP4T5's guard). The squashed task was then reviewed as a whole:

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T6.round1.opus.txt) | NOT CLEAN (3 low, 1 nit) | the pool drill no longer reached the conflicting-VG and wipefs refusals; the pool container name included the PID; plan entry and bench report out of date; one flaky recipe test |
| Opus 2 | [`round2`](VOBP5T6.round2.opus.txt) | **CLEAN REVIEW** | all fixed; the drill now matches the exact conflicting-VG message; the recipe test embeds its inputs |

**Final verdict: CLEAN REVIEW** (Opus round 2 on the squashed task; lock fixes CLEAN in `VOB-flakes` round 3). Bench report: [`VOBP5T6.bench.txt`](VOBP5T6.bench.txt).

## Outstanding evidence

- An Opus review of the squashed bench commit (part a), covering especially the three broadened checks above.
- The task commit does not yet contain part (b); it must be folded in and the final tree re-gated.
- Bench run on the exact final Phase 5 tree: `IT template`, containment-2, `IT t3-access` and the other suites that run 3 could not reach. #VOBP5T7 (`IT workspace`, `IT restore`) and #VOBP5T8 (the restore and guest-MCP drills) also still owe bench runs.
- Part (b) needs no Incus, browser or phone evidence. The root-only publisher integration test stays ignored locally.

## Implementation notes for part (b)

Written by the implementer. It is implementation evidence, not review approval.

- **Production bug, not only a flake:** a bare locked `File` does not release `flock` while another descriptor shares the open file description (a concurrent fork). The publisher opened `receive.lock` without CLOEXEC, so unrelated children could keep it, and the receiver then never acquired its repository lock. The same bare-`File` lifetime pattern was fixed in `veg-broker` (lifetime process lock), `veg-hub` (`main.rs`), and `veg-node` (`pool.rs`, `workspace.rs`, `panic.rs`). Each lock now has an explicit-unlock guard and CLOEXEC from the start.
- **Publisher receive-pack:** started in its own process group (`process_group(0)`). On deadline, normal exit or wait error the whole group is killed and reaped (leader first, then adopted helpers) before the repository lock drops. Exit is detected with `waitid(... NOWAIT)` so the group ID stays reserved until the signal. All staging import opens (`stage`, `objects`, fanout and object files) are CLOEXEC, with a test on the real import path.
- **Broker port-reuse test:** the unavailable-upstream test held a port by dropping a server, so another test could take it. It now keeps a bound, non-listening `socket2` socket for the whole case. `socket2` 0.6 was already in `Cargo.lock`. All 30 requests and the models-paused assertions are unchanged.
- **Another observed flake:** `panic::tests::tenant_checkpoint_refuses_every_panic_barrier_before_capture` failed once in repeated runs with a workspace `WouldBlock`; the workspace operation lock had the same bug and is fixed.
- **Reproduction:** controlled schedules failed 3/3 on the unmodified code for both the publisher and the broker; the new deterministic lock regressions failed 3/3 before the guards. No natural failure frequency is claimed.
- **Validation (db-xps-02):** publisher, broker, hub and node suites passed 10 consecutive combined runs after round 1; the publisher suite passed 10 consecutive runs after round 2. `mise run check` and `mise run deny` passed on both final trees. Opus round 3 ran `cargo test -p veg-publisher --locked --offline` once (7 unit and 35 integration tests passed, 1 ignored).
- **Scope:** no credential, route, policy or isolation change. Linux subreaping stays process-wide; cleanup reaps only the private receive group.
