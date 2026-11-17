# First-stable simplification — Phase 11

PR [#126](https://github.com/ItsVej/VegetableOS/pull/126).
Branch: `vob/p11/t1-simplify-first-stable`; base: `6ae3200b`.
Validated final implementation commit: `f51746cb` (the following delivery-evidence commit changes documentation only).
Founder contract: decision 79 in `research/council/beta-conclusion.md` and the
Phase 11 contracts at the top of `plans/beta-phased-plan.md`.

## Inputs and integration

- T1: `e6315b3b`, accepted scope and task contracts (Sol).
- T2: source `b667cb64`, integrated as `7eb72894`: native CLI installs and updates (Opus).
- T3: source `778c4aae`, integrated as `51887325`: open defaults, direct owner creation,
  whole-machine defaults and cross-node peer SSH (Opus).
- T4: source `35bc5a1b`, integrated as `b24503f5`: global instructions, simpler T3 setup
  and workspace recovery (Opus).
- T5: integration, runtime retirement, build inputs, truthful remote refusals,
  native maintenance without a task token, repository-owned instruction symlink
  preservation, qualified peer aliases and current owner documentation (Sol).

The integrated change is delivered together because the native installers depend
on open guest networking, the UI depends on the direct owner and recovery APIs,
and retiring publisher/peer-MCP paths depends on ordinary Git and SSH replacing them.
Legacy receiver repositories, runner VMs, snapshots and configuration remain on disk;
no data deletion or deployment is part of this PR. Retired source and recovery
adapters remain compatible, but publisher/Vej executables and GARM runtime assets
are no longer shipped and automatic fleet PR review is archived.

## Validation

Host: db-xps-02 (Linux). Logs are in `/home/lode/.t3/vegetableos-phase11-*.log`.
`mise run check` passed on the final code tree (119.77 s): Rust formatting, Clippy,
workspace tests/build, TS typecheck/tests/build, online cargo-deny advisories and
licences, JS licences, Markdown links and all 120 script tests. The gate was rerun
after correcting stale fixture types, the bundled SQLite advisory, legacy publisher
expectations, the dynamic CLI count and the outer Codex manifest digest.
Narrow checks already passed for runtime retirement, broker tenant tools, retained
publisher data, native launcher profiles, instruction delivery and peer SSH helpers.
A single existing fixture was extended for repository instruction symlinks and
qualified peer names; no new extensive security or compatibility suite was added.

The full gate exposed pre-existing TypeScript test typing errors and
RUSTSEC-2026-0459 in the bundled SQLite dependency. The fixture assertions now
narrow their parsed table type, and rusqlite/libsqlite3-sys are updated to the
patched release family. No advisory exception or licence gate relaxation was added.
The old install-window test was aligned with decision 79's permanent install access.

No installed-node, real VM, browser, ISO/image build or hardware rollback run is
claimed. CLI work included one real upstream Claude install in a disposable home;
other native installers were inspected and checked with existing fixtures.
Peer relaying has local protocol/helper checks; physical cross-node SSH remains
unverified until the merged build is deployed. No live fleet or global host
configuration was changed.

## Independent review

Reviews were read-only, using `code-review` and `ponytail` against the fixed
base `6ae3200b` and the decision-79 contract. Cross-provider review used the
configured T3 `delegate_task` Claude provider rather than a shell CLI; no
`claude -p` command is claimed.

### Standards

A fresh Claude Opus 5.5 session at high effort reviewed
`git diff 6ae3200b...1237d890`, including all five phase commits. Its sole hard
finding was the stale outer Codex recipe digest. Non-blocking documentation drift
was found in workspace-access and skills-instructions. Both were corrected.
Optional observations about retained root-only compatibility dispatch, a legacy
negative-test loop, bulk SSH throughput and certificate reload were not release
blockers and did not justify a new framework.

### Spec

A fresh GPT-6.1 Sol session at high reasoning reviewed the same fixed revision.
It found two requirements incomplete: retained Pi still blocked native maintenance,
and T3 Connect told owners to sign in after the node had stopped the workspace.
Pi now uses the same native bootstrap via the existing npm/Volta toolchain, selects
its user-owned installation, permits normal package maintenance without a model
token and preserves package/extension choices. T3's direct and legacy messages
now explicitly tell owners to start the stopped workspace.

### Recheck and disposition

A fresh Claude Opus 5.5 session at high effort reviewed
`git diff 1237d890..42dd0d23`, independently verifying the fixes. It confirmed
native Pi ownership, package persistence, retained hub credential custody,
image wiring, Codex pins, T3 copy and current docs. Its remaining finding was
Pi's build-time Node fallback under root. The exact requested fallback was restored
and version/help no longer create a profile. Its conditional verdict was:
"Fixing Finding 1 is a one-line change, and it would make this review clean."
That condition is satisfied. The final small correction and focused checks were
performed by the parent, without launching another review for a one-line fix.

Focused checks passed: `python3 templates/ubuntu-26.04/test-pi.py` (5 tests,
including token-free maintenance, package persistence and side-effect-free version),
T3Connect Vitest (4), Codex recipe pin verification, retired publisher refusal and
repeat-start behavior. The final full local gate passed after these corrections.
Only review evidence and plan-status documentation changed after that gate.

Initial axes: Standards 1 hard finding; Spec 2 findings. All are resolved.
Final parent verdict after satisfying the independent Opus recheck: **CLEAN REVIEW**.
Reviewed code revisions above remain distinct from the final implementation and
evidence-only commits. The final implementation applies the exact requested pinned
Node fallback, handles version/help before profile creation, and updates the old
publisher and CLI-count regression expectations. The recorded full gate covers
that final code tree.
