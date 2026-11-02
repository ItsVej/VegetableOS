# Phase 6–8 restack review

Branch: `restack/p6-p8`; base `83db426`; final reviewed HEAD `5fbaec0`.

Order: P6T1 → P6T2 → P6T3 → P6T6 → P7T1 → P7T2 → P7T3 → P7T5 → P8T1 → P8T2 → P8T3.
The task records retain original and restacked reviewed SHAs. No PR is created here.

**Final verdict: CLEAN REVIEW apart from the live runs**. Live hardware/systemd deployment,
bootc/composefs generators, installed adoption/activation, real LAN/passkeys, guest fences,
GARM/runner escape, operator/changeset/chat and signed-release runs remain pending as detailed
in the task records. Hermetic tests do not supply this evidence.

## Resolutions and fixes

Source: `/tmp/vob-restack-notes.md` (chronological; its early BLOCKED entry was resolved).
Independent tests, operator/changeset routes and suite routing were retained in P6T6/P7T1/P7T2/P8T1;
P7T5 retained the publisher test dependency and made ring required for signing. P7T3's automatic
merge retained both guarded skill paths and workflow contracts.

P8T2's CA ownership conflict required a privileged signer: root retains CA/identity keys;
the hub gets only serving credentials and bounded typed mint/sign IPC, peer-UID verification,
closed domains/framing, locked durable issuance journal and 64-mints/hour budget. Root socket
activation supplies LAN:443 without hub bind capabilities. P8T3 uses public identity projection,
node-specific TLS names, fixed command IPC, root bootstrap/activation and fence-before-listen.
Provisioning leaf-key retention is a documented residual risk; secure erasure is not promised.

The initial resolutions and signer reviews found credential delivery/ownership, blocking IPC,
socket ordering, torn-journal accounting, signing validation, control grammar and panic response
issues. Fixes: LoadCredential chat password and service UID checks; spawn_blocking signing outside
the mutex with four permits/32 signatures per second; prepare/mint/revalidate ordering; exact
socket logging/sysinit/shutdown/FreeBind/Wants wiring; fixed non-secret degraded startup;
conservative durable torn-tail charge; closed Sign validation; fence Wants chain; remove activate
from hub grammar; restore GATEWAY_TIMEOUT outcome-unknown on read timeout/kill/empty response.
Round 2 found a High: missing chat credentials prevented hub startup. Added the empty
SetCredential fallback, an exact image assertion and an empty-credential refusal test.
The socket-failure and shared-signing-budget Lows are documented accepted beta risks.
Round 3 confirms the fallback fix and those documented risks; live missing-password startup remains untested.

All 11 replayed commits passed `CARGO_INCREMENTAL=0 cargo check --workspace --all-targets --locked`.
Final implementation gates passed locally on db-xps-02 in this worktree: `CARGO_INCREMENTAL=0 mise run check`,
`CARGO_INCREMENTAL=0 mise run deny`, `CARGO_INCREMENTAL=0 cargo xtask itest multinode --hermetic`,
and `CARGO_INCREMENTAL=0 cargo xtask itest adoption-spoofing --hermetic`.
The source notes record logs under `/tmp/vob-fixes-*`; no live success is claimed.

## Independent rounds

### restack-p6-p8.resolutions.opus.txt

[Raw review](restack-p6-p8.resolutions.opus.txt).

```bash
claude -p "Review the conflict resolutions of a restack in ItsVej/VegetableOS. Apply code-review and security-review directly (no subagents). Context: Phases 6-8 were developed in parallel and restacked linearly onto 83db426 as branch restack/p6-p8. Each original commit was already CLEAN under prior Opus reviews. Your job: verify only that the restack preserved each commit's reviewed intent and introduced no regressions where commits now interact. Inputs: /tmp/vob-restack.rangediff (git range-diff 957ddc2..eefbe08 83db426..restack/p6-p8) and /tmp/vob-restack-notes.md. Scope for THIS review: the changed commits P6T6 (cd60ec5, hub unprivileged + control grammar extended for change-set proposal/apply), P7T1 (0686d5e), P7T2 (60ffe3e), P7T5 (e63eea9), P8T1 (54ccaa3). Do NOT review P8T2/P8T3 (separate review). Check especially that P6T6's closed-grammar extension for P6T2 change sets keeps the passkey requirement node-verified and adds no arbitrary command surface, that image/unit checks keep both privilege and GARM assertions, and that runner network fences remain intact. You may run 'git show', 'git diff', 'git range-diff', and 'CARGO_INCREMENTAL=0 cargo test --workspace --all-features --locked --offline'. Report findings by severity with file:line, or state 'CLEAN REVIEW of the restack resolutions'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git range-diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/restack-p6-p8.resolutions.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Resolutions review: chat password unreadable by veg-hub; fixed with host LoadCredential and ownership checks. The remaining integration concerns are addressed by the parallel signer review and fixes listed above. See the raw review for all severity/detail and reviewer checks.

Verdict line (quoted):

> **Not clean.** The restack resolutions I was asked to check (P6T6, P7T1, P7T2, P7T5, P8T1) keep their reviewed intent. But stacking P6T6 onto P6T3 creates one new problem that nobody resolved, because it never showed up as a textual conflict.

### restack-p8t2-t3.signer.opus.txt

[Raw review](restack-p6-p8.signer.opus.txt).

```bash
claude -p "Act as an independent reviewer for the restacked #VOBP8T2 (f890510) and #VOBP8T3 (95f79b4) in ItsVej/VegetableOS, now on top of #VOBP6T6 (unprivileged hub, cd60ec5). Apply code-review, security-review and tdd directly (no subagents). The originals (c862c52, eefbe08) were CLEAN; the restack implemented a parent design decision recorded under 'Adoption signing boundary' in docs/owner-authorisation.md and docs/adoption.md: fleet CA key and hub identity key stay root-only; veg-hub uses two closed-grammar root control operations over SO_PEERCRED (adoption-mint {node_id} with ^node-[0-9a-f]{58}$, rate limit <=64/hour, root ledger line; adoption-sign {domain,message} only for the exact adoption domain prefixes); join verifier via LoadCredential; 443 via root socket activation bound to the LAN address, listener only when the veg_adoption nft table exists; P8T3's local commands routed through the control grammar. Inputs: git range-diff c862c52^..eefbe08 54ccaa3..95f79b4, git show f890510 95f79b4, /tmp/vob-restack-notes.md. Verify: veg-hub can never load or receive the CA key or identity private key; the grammar is closed (typed, unknown fields refused, only veg-hub uid); sign cannot be used as a generic signing oracle; mint cannot exceed limits or mint malformed IDs; socket activation and nft guard correct; P8T2/T3 semantics preserved (public-view prepare, credential ids, Delivering/Delivered/unknown, Ready from telemetry, concurrent panic with 900 s local budget, safe MCP errors, cached hub address); tests prove the boundary. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --all-features --locked --offline', 'cargo xtask itest multinode --hermetic', 'cargo xtask itest adoption-spoofing --hermetic'. Report findings by severity with file:line, or 'CLEAN REVIEW apart from the live runs'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo xtask itest multinode --hermetic)" "Bash(cargo xtask itest adoption-spoofing --hermetic)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git range-diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/restack-p8t2-t3.signer.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Signer review: journal output could reach socket stdin/stdout, socket dependency cycle, blocking signer under the hub lock, adoption startup taking down the hub, incomplete signed-message validation, redundant activate verb, lost outcome-unknown semantics and torn-tail mint accounting. All were addressed by the fixes above and checked in round 2.

Verdict line (quoted):

> **Verdict: not clean.** The key-custody boundary itself is sound, but the restack's systemd and IPC wiring has two high-severity defects and several medium ones. Most of them only show up on a real boot, which no test exercises.

### restack-p6-p8.round2.opus.txt

[Raw review](restack-p6-p8.round2.opus.txt).

```bash
claude -p "Round 2 confirmation of the Phases 6-8 restack in ItsVej/VegetableOS (branch restack/p6-p8, HEAD 243d7bd). Apply code-review, security-review and tdd directly (no subagents). Round 1 had two reviews: /home/lode/.t3/vob-review-archive/restack-p6-p8.resolutions.opus.txt (Medium: chat password unreadable by the unprivileged hub) and /home/lode/.t3/vob-review-archive/restack-p8t2-t3.signer.opus.txt (H1 hub stdio to socket, H2 socket boot-ordering cycle, M3 root I/O under hub lock, M4 adoption failure takes hub down, M5 boundary untested, L6 activate verb, L7 outcome-unknown mapping, L8 generator isolation and torn journal). Fixes landed in #VOBP6T6 (0d340db), #VOBP8T2 (8767a43) and #VOBP8T3 (243d7bd); see the 'Review fixes' section of /tmp/vob-restack-notes.md. Review: git range-diff 83db426..95f79b4 83db426..243d7bd, plus git show of those three commits where needed. Verify each fix, that the key-custody boundary still holds (veg-hub never gets CA or identity private keys; closed grammar; sign not an oracle; mint limits), and no regressions. You may run 'CARGO_INCREMENTAL=0 cargo test --workspace --all-features --locked --offline'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git range-diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/restack-p6-p8.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Round 2: prior code fixes confirmed; High missing operator-chat password causes hub startup failure. Added empty SetCredential fallback and refusal regression. Two Lows (socket failure can still prevent service exec; LAN callers share signing budget) accepted and documented. Workspace/all-features offline tests passed; no live systemd run.

Verdict line (quoted):

> **Not clean.** One high-severity finding remains. Of the round-1 fixes, M4 (an adoption failure taking the hub down) is only partly closed, and one new low-severity tradeoff came with the fixes. Everything else holds.

### restack-p6-p8.round3.opus.txt

[Raw review](restack-p6-p8.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of the Phases 6-8 restack in ItsVej/VegetableOS (branch restack/p6-p8, HEAD 5fbaec0). Apply code-review and security-review directly. Round 2 (/home/lode/.t3/vob-review-archive/restack-p6-p8.round2.opus.txt) found: High — missing chat password makes LoadCredential fatal and the hub never starts; Low — StandardInput=socket residual; Low — shared signing budget. Review git diff 243d7bd 5fbaec0 (tree delta: SetCredential empty fallback in vegetableos-hub.service, units.sh assertion, a relay test that the empty fallback is refused, residual-risk notes in docs). Also confirm git log 83db426..HEAD has exactly 11 commits with the original #VOBP subjects. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-hub --locked --offline'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/restack-p6-p8.round3.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Round 3: missing-password fallback and fail-closed relay confirmed; accepted socket/signing-budget risks documented accurately. veg-hub offline tests passed (97 passed, 2 ignored). Image boot and missing-password systemd start still pending.

Verdict line (quoted):

> CLEAN REVIEW apart from the live runs.

