# Review record: #VOBP1T21 (close the first Phase 1 gate findings)

- **Branch:** `vob/p1/t21-gate-fixes`, stacked on #VOBP1T20 (PR #14). The commit was kept local and amended until clean.
  It also records the first gate run ([`gate-run1.sol.txt`](gate-run1.sol.txt), [`gate-run1.grok.txt`](gate-run1.grok.txt))
  and moves the gate to #VOBP1T22 with Grok and Fable as its council (founder choice: Sol implemented the phase, so it
  is not an independent gate reviewer).
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`, `tdd`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench; the parent made the plan and docs edits.

## Gate findings and fixes

| Gate finding | Fix |
| --- | --- |
| Sol, blocking (#VOBP1T19): a stick that held a larger image keeps that image's config partition, with its tunnel credential, beyond the end of a new image; rewrite, hub claim and scrub missed it | Before `veg iso personalize --device` writes, every validated previous config extent (from the primary GPT, else a strictly validated backup GPT) is zeroed and checked by `O_DIRECT` read-back, wherever it lies. The scan shows progress and honours Ctrl-C with no writes. `veg iso scrub --full` zeroes and checks the whole device. The docs require `--full` for sticks of unknown history or written by another tool. |
| Sol, should-fix (#VOBP1T19): an interrupted fleet handoff leaves `fleet.pending` or `hub-identity.pending` | First-boot cleanup removes every fleet staging file after an interrupted handoff, without reapplying. |
| Grok, should-fix (#VOBP1T17): the v1 wipe read-back could come from the page cache | The single-machine wipe uses the shared `O_DIRECT` read-back and fails closed on a block device that cannot do it. |
| Opus early-task sign-off, should-fix (#VOBP1T7): the `v*` tag ruleset behind the publish guard was promised but not planned | Added to #VOBP7T3's scope and evidence ([`early-signoff.opus.txt`](early-signoff.opus.txt)). |

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP1T21.round1.opus.txt) | NOT CLEAN (2 should-fix) | old extents inside the new image's range not erased before writing, so an interrupted write kept them; a silent, uninterruptible whole-device scan |
| Opus 2 | [`round2`](VOBP1T21.round2.opus.txt) | NOT CLEAN (1 should-fix) | the S12 check had been loosened to accept a discovery restart at boot; the right fix was in the service |
| Opus 3 | [`round3`](VOBP1T21.round3.opus.txt) | **CLEAN REVIEW** | three optional nits; the docs one is applied |
| Opus 4 | [`round4`](VOBP1T21.round4.opus.txt) | NOT CLEAN (record only) | the mock fix is sound and keeps every assertion; this record understated what changed after `ec0ac25`; nit: the body loop could spin on an early close (now an assertion) |
| Opus 5 | [`round5`](VOBP1T21.round5.opus.txt) | **CLEAN REVIEW** | record accurate; body-loop assertion correct |

## The discovery restart

Two full suite runs failed S12 because the hub's discovery service started before the default route existed (wait-online
is masked on purpose), exited, and was restarted. The #VOBP1T19 run had passed by timing. Instead of loosening the test,
the service now polls the route table once a second while no default LAN route exists or it is ambiguous, advertising
nothing until a single LAN uplink appears. Bridge and loopback uplinks still fail immediately, and the tunnel preflight
still refuses at once without exactly one route. S12 again requires `NRestarts=0`.

## Flaky Cloudflare mock test (found while closing this task)

`every_request_failure_rolls_back_new_and_preexisting_state` (#VOBP1T20) failed about half the time on `lk-db-xps-02`
and passed on the bench. Instrumenting the mock showed a foreign `GET /` with `user-agent: node` from another local
process probing loopback ports. The mock treated every connection as the client under test, so it panicked on the
missing token or on an idle socket. Each mock now serves under a random path prefix, ignores requests outside it and
drops connections that send no request head. The token assertion still applies to every client request. Twelve
isolated runs and four full `veg-cli` runs pass. Test code only.

## Early-task sign-off

[`early-signoff.opus.txt`](early-signoff.opus.txt) reviewed the remediated state of #VOBP1T1–T5 (at `e73306d`) and
#VOBP1T7 (at `646b138`), whose own records end in remediation. Verdict: **CLEAN REVIEW** for #VOBP1T1–T5; #VOBP1T7
clean once the `v*` tag ruleset was planned, which this commit does. Its nits are also applied: `AGENTS.md` now
describes everything `mise run check` runs, and the #VOBP1T6 record points at #VOBP1T22.

## Final evidence

- **ProBook dev bench** (`lk-db-probook-01`, hostname `db-probook-01`) at `ec0ac25`, Docker for all privileged and QEMU
  work: `mise run check`, `mise run deny` (offline, cached advisory database), `cargo xtask image`, `cargo xtask iso`
  and `cargo xtask itest installer` **S1–S12 PASS**, including S12b/c/d/e and `S12-HUB-DISCOVERY-STABLE … NRestarts=0`.
- **Stick reuse proofs on loop devices and in QEMU:** smaller-to-larger with a real SIGINT after copying starts;
  larger-to-smaller; a real hub claim afterwards; normal scrub; `scrub --full`; SIGINT during the scan with zero writes.
  In each case the old config extent reads back as zero with `O_DIRECT` and unrelated bytes are unchanged.
- **After `ec0ac25`** the parent changed one docs sentence, the plan's Changed list, this record, the raw review
  outputs and `crates/veg-cli/src/cloudflare/tests.rs` (test code only: the mock fix above). None of these is in the OS
  image, so the bench evidence covers the image and QEMU paths.
- **On `lk-db-xps-02`:** `mise run check` and `mise run deny` pass at `f50ff56` (fresh advisory database). The twelve
  isolated runs of the flaky test and four full `veg-cli` runs were before the body-loop assertion (at `899b5fe`,
  since amended away); the gate reran the suite at the stack top (see [`gate.md`](gate.md)).

## Final verdict

**CLEAN REVIEW** (Opus round 3 for the remediation; round 5 for the final tree).

## Follow-ups

- The discovery wait is silent: a hub whose route stays ambiguous shows `running` and logs nothing (preflight does
  refuse clearly). Log one line when the wait starts.
- A bridge uplink restarts the service every five seconds indefinitely (fails closed; unchanged).
