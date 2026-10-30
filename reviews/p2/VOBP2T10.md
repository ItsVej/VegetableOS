# Review record: #VOBP2T10 (containment gaps found by the Phase 2 gate)

- **Branch:** `vob/p2/t10-gate-fixes`, stacked on #VOBP2T9 (PR #25). The commit was kept local and amended until clean.
- **Why:** remediation for Phase 2 gate run 1 (an independent Opus session; APPROVE WITH CHANGES, recorded with the gate in
  #VOBP2T11). It found two blocking containment gaps and eight should-fix items.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T10; …)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: fence change, vsock carve-out scope and evidence, no false
  claims.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench (`lk-db-probook-01`); decision 44, the
  invariant 4 text, the plan entries and the round-2/3 wording by the parent (Claude Opus).
- **Founder decision (2026-10-30):** decision 44. Incus's own per-VM vsock channel is the single exception to invariant
  4, with `security.guestapi=false` pinned.

## What it does

- **Link-local frames (blocking 1):** frames to reserved MACs (`01:80:c2:00:00:0X`) reached the node's own addresses
  past the fence: 30 of 42 cases in a guest. The fence adds a bridge `input` drop, an inet `input` drop and an `arp`
  `input`/`output` drop on the workspace taps (`ws-*`, names pinned in the device config before start), all under the
  exact-ruleset check. Afterwards 0 of 42 IP cases and 0 of 12 ARP cases get through, each with a positive control.
- **Guest vsock (blocking 2):** `security.guestapi=false` is pinned in the exact instance-config check. The drill proves
  decision 44's scope: one reachable `incusd` endpoint on CID 2; 401 on guest-API routes and 404 elsewhere without a
  certificate; with the VM's own agent certificate, guarded reads refused (403), only the minimal roots readable
  (including the node's hostname); no other vsock port, CID or instance reachable. The guest's only vsock listener is
  `incus-agent` on 8443, and its SSH generator is masked (template 2.6.0).
- **Should-fix:** the restore harness verifies the binaries it stages and the T8 record is corrected; the vsock
  precondition fails closed; the snapshot tick resumes only VMs a capture froze (a durable marker), leaving operator
  pauses frozen with an alert; restore checks admission and the target's saved policy before stopping the VM; `veg-guest`
  provenance is recorded; the T3 and T6 records and template docs are corrected.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T10.round1.opus.txt) | NOT CLEAN (2 medium, 7 low) | ARP to reserved MACs not fenced; the tick resumed any frozen VM, so a future panic freeze would thaw itself; invariant 4 text and listener wording overclaimed |
| Opus 2 | [`round2`](VOBP2T10.round2.opus.txt) | NOT CLEAN (2 low, nit) | the PR description named the wrong commit; an operator pause inside a capture's freeze window is still undone |
| Opus 3 | [`round3`](VOBP2T10.round3.opus.txt) | NOT CLEAN (1 low) | the PR description's provenance claim missed two comment-only file changes |
| Opus 4 | [`round4`](VOBP2T10.round4.opus.txt) | **CLEAN REVIEW** | none |

## Final evidence

ProBook dev bench, Docker and the disposable dev VM, at `9a8f170`. `cargo-deny` ran `--offline` against the cached
advisory database there; `mise run check` and `mise run deny` also pass on the workstation with a fresh one, at the
final commit. The template download cache was re-downloaded from the pinned URLs and verified against the committed
hashes (the parent had deleted the shared cache by mistake).

- The real `cargo xtask image` and its checks pass; the shipped `veg-node` equals the build-stage binary of that tree.
- `cargo xtask itest` containment-1, workspace and restore pass at `9a8f170`. Template (built twice, identical
  `tools.json`) and worktree passed earlier in this task on unchanged template and worktree code.
- At the head, every node source, drill and suite file matches that run's hashes, except comment-only changes in
  `crates/veg-node/src/snapshot.rs` and `xtask/itest/containment-channels.py`.

## Final verdict

**CLEAN REVIEW** (Opus round 4).

## Follow-ups

- `veg-xps-01`: the B1, ARP and vsock cases join the hardware must-prove list in [`containment-1.md`](containment-1.md).
- #VOBP4T3: the panic freeze must take the workspace lock (noted in the plan).
- Repeat the vsock scope proof after any Incus or template upgrade.
