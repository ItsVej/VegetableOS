# VegetableOS beta: phased implementation plan

Plan reference: VOB

## Current first-stable direction (2026-11-17)

Founder [decision 79](../research/council/beta-conclusion.md) supersedes conflicting scope and acceptance requirements below. The phase history remains as implementation evidence, not an obligation to ship every historical feature. Phase 11 implements this direction; live deployment remains a separate owner action.

Implement in this order, reusing existing paths and deleting replaced machinery:

1. Make retained CLIs ordinary workspace installs with working native updates. Remove updater blocks and competing binary ownership; do not add a VegetableOS agent updater. Separate system-disk replacement from routine CLI maintenance and preserve useful error reasons.
2. Make Global instructions easy to find and edit, with workspace additions, preserved repository files and truthful delivery status. Complete basic skill add/update/remove without a new configuration framework.
3. Default creation to whole-machine allocation. Open internet, LAN and peer SSH by default, including reachable cross-node workspaces. Replace tenant peer execution with SSH; remove hostname approvals and expiring install windows. Keep basic owner authentication and host/control separation.
4. Consolidate T3 setup/reconnect and workspace recovery. Remove superseded installation instructions and misleading success states.
5. Retire publisher flows without losing retained repositories or data. Defer GARM/CI, Vej, general catalog/custom MCP UX and browser installation from the release contract. Keep joining, shared subscriptions, VMs, resource headroom, checkpoints and signed system updates.
6. Smoke-check the actual owner workflow: install and native CLI update; create with whole-machine/open defaults; SSH between workspaces; save global and workspace instructions; connect T3 and do real work; restart and recover a checkpoint. Use narrow existing checks for touched code. Do not build an extensive test or security program to complete this simplification.

No live node has been changed by recording this direction. Preserve existing workspaces and credentials during implementation. This scope update does not publish the repository or deploy a release.

### Phase 11 execution contracts

Baseline: `6ae3200b` on `origin/master`. Plan reference remains `VOB`. Parent integration owns delivery on `vob/p11/t1-simplify-first-stable`, targeting `master`. Three isolated implementation checkouts may run concurrently; only the integrator edits image assembly, shared plan/review records and lockfiles. No live deployment is part of this change.

- [x] #VOBP11T1 Record the accepted first-stable contract.
  - Owner/write scope: integrator; AGENTS.md and these two planning/decision documents.
  - Inputs/depends on: founder decision 79; none.
  - Output: committed scope for every implementation checkout.
  - Acceptance/evidence: Markdown links and diff checks; integration review record.
  - Conflicts/resources: exclusive planning ownership.
  - Delivery: integration branch; commit `#VOBP11T1: Record the first-stable simplification contract`.
- [x] #VOBP11T2 Use normal workspace CLI installs and native updates.
  - Owner/write scope: CLI implementer; workspace CLI installers/launchers, template tool installation and provisioning, associated existing checks and CLI maintenance docs. Image assembly changes are handed to integrator.
  - Inputs/depends on: T1 committed contract.
  - Output: independently committed implementation; existing-workspace migration preserves working installs and uses native writable installation locations; centralized provider credentials remain on the hub.
  - Acceptance/evidence: retained launchers allow normal updates, startup does not reinstall optional clients, targeted existing checks; integration review record.
  - Conflicts/resources: separate checkout; coordinate shared workspace lifecycle edits with T3 through integration.
  - Delivery: isolated commit returned to integrator; commit `#VOBP11T2: Use native workspace CLI installation and updates`.
- [x] #VOBP11T3 Open workspace networking and enable peer SSH by default.
  - Owner/write scope: networking implementer; Rust network/SSH/creation defaults, guest SSH setup, associated existing checks and networking docs. UI and image assembly changes are handed to integrator.
  - Inputs/depends on: T1 committed contract.
  - Output: independently committed implementation; internet/LAN/peer SSH defaults, cross-node reachable peer transport, routine owner-session setup and whole-machine backend default; preserve host/control separation and existing data.
  - Acceptance/evidence: narrow network/default/SSH checks and compile checks; integration review record. No new exhaustive security suite.
  - Conflicts/resources: separate checkout; shared workspace lifecycle edits resolved by integrator.
  - Delivery: isolated commit returned to integrator; commit `#VOBP11T3: Open workspace access and default to whole-machine allocation`.
- [x] #VOBP11T4 Simplify owner setup, instructions and recovery.
  - Owner/write scope: UI implementer; apps/ui, guest instruction delivery, owner instruction API, associated existing checks and owner workflow docs. Network backend and installer changes are handed to integrator.
  - Inputs/depends on: T1 committed contract.
  - Output: independently committed implementation; global instructions and skill management, default whole-machine/open creation UI, one T3 setup flow, truthful errors/status, recovery access, retired publisher/catalog/custom-MCP/Vej/GARM product surfaces.
  - Acceptance/evidence: existing UI typecheck/build and focused checks; integration review record.
  - Conflicts/resources: separate checkout; coordinate network API and CLI status contracts at integration.
  - Delivery: isolated commit returned to integrator; commit `#VOBP11T4: Simplify workspace setup instructions and recovery`.
- [x] #VOBP11T5 Integrate and validate the reduced runtime for merge.
  - Owner/write scope: integrator; image/services, deferred subsystem entrypoints, shared assembly, migration compatibility, review record and conflict resolution.
  - Inputs/depends on: accepted T2, T3 and T4 commits.
  - Output: one coherent PR on master; record all input commits and reviewed code SHA in reviews/p11.
  - Acceptance/evidence: existing local gate, bounded available smoke checks, independent Opus review with findings fixed, GitHub merge requirements satisfied; disclose unavailable live hardware checks.
  - Conflicts/resources: sole integration writer; serialize resource-heavy checks on this host.
  - Delivery: integration PR, all task commits retained; commit `#VOBP11T5: Integrate the simplified first-stable runtime`.

- [x] #VOBP11T6 Record the assigned GitHub delivery evidence.
  - Owner/write scope: integrator; Phase 11 plan status and review record only.
  - Inputs/depends on: T5 validated implementation and assigned PR #126.
  - Output: exact PR, implementation revision and review dispositions in reviews/p11/first-stable.md.
  - Acceptance/evidence: Markdown links and diff checks; implementation tree unchanged.
  - Conflicts/resources: sole documentation writer; no runtime or deployment action.
  - Delivery: same integration PR; commit `#VOBP11T6: Record final review and PR evidence`.

- [x] #VOBP11T7 Bound optional startup installs and refresh peer SSH certificates.
  - Owner/write scope: integrator; workspace CLI startup, peer SSH service, related documentation and review evidence.
  - Inputs/depends on: merged T6 and two fresh Sol reviews.
  - Output: one shared optional-install deadline that leaves core startup time; the relay reloads renewed certificates through a daily systemd restart.
  - Acceptance/evidence: narrow existing checks, the required local gate and independent Opus review; no live deployment or extensive new test suite.
  - Delivery: follow-up PR on master; commit `#VOBP11T7: Bound CLI startup installs and refresh peer SSH certificates`.

Dependency edges: T1 -> T2, T1 -> T3, T1 -> T4; T2/T3/T4 -> T5; T5 -> T6; T6 -> T7. T2, T3 and T4 were implemented independently after T1 and accepted at integration. The existing local gate passed; all initial independent review findings are resolved. The graph is acyclic; their outputs cover the retained CLI, access and owner-workflow outcomes. Failed inputs block T5; unrelated implementations may finish. Existing repositories, snapshots and credentials must be retained during feature retirement; no reset or destructive cleanup is a retry strategy.

## Objective

Build the 10-week, founder-dogfooded VegetableOS beta defined in [`research/council/beta-conclusion.md`](../research/council/beta-conclusion.md). That document is the final v7.1, approved by the council. The beta is a fleet of spare machines owned by the founder. The machines are:

- **`veg-xps-01`**: the hub and first node;
- **`veg-probook-01`**: the second node, from phase 8.

Agents run on these machines in Incus VMs and never hold credentials. The founder runs the fleet from one passkey-protected PWA and one fleet MCP. The fleet runs:

- Codex coding workspaces;
- an always-on Rakazo bot;
- an OpenCode-based operator assistant;
- GitHub Actions runners managed by GARM;
- shadow scoring and attention routing by Vej Pea.

## Scope

**In:** everything in beta-conclusion §2 rows 1–29, the §5 milestones, the §6 exit criteria and the §7 kill tests. That covers the following areas.

| Area | What is built |
|---|---|
| Rust daemons | `veg-node`, `veg-broker`, `veg-publisher`, `veg-hub`, the `veg` CLI |
| UI | React, Vite and TanStack static PWA |
| Image | Fedora bootc image and the generic ISO |
| Workspaces | Incus with LVM-thin storage; snapshots and restore |
| Egress | nftables plus smokescreen |
| Models | CLIProxyAPI with the ChatGPT subscription only (decision 47) |
| Publishing | Host git publisher |
| Owner plane | WebAuthn owner plane |
| Remote access | Cloudflare Tunnel plus Access, including the bypass exception for Rakazo |
| Agent interfaces | Fleet MCP and in-guest MCP |
| Catalog | Recipe catalog: Codex and Rakazo |
| Assistant | Operator VM running OpenCode Server |
| CI | GARM runners with OpenCode PR reviews |
| Adoption | Pairing-secret adoption |
| Monitoring | Built-in resource monitoring and Web Push |
| Vej | Shadow scoring and attention routing |
| Evidence | Drills and the exit evidence pack |

**Out:** everything in beta-conclusion §4. That includes:

- Kubernetes and GPU support;
- Claude in the fleet;
- OpenClaw and Hermes;
- TPM and Secure Boot;
- adoption across networks;
- the garden vocabulary in code or APIs;
- public repos.

## Acceptance criteria

- Every item in beta-conclusion §6 holds, and has evidence linked in `reviews/exit/evidence.md` (task #VOBP10T2).
- Every kill test in beta-conclusion §7 is evaluated at its checkpoint, and the outcome is recorded.
- Every PR in every phase has a recorded `CLEAN REVIEW` from Opus. Every phase has an approved independent council gate.

## Assumptions and risks

### Prerequisites (founder actions, not tasks)

- **P0. Remote and target branch (done).** `origin` is `git@github.com:ItsVej/VegetableOS.git`, and the **target branch is `master`**, by founder instruction. #VOBP1T1 and #VOBP1T2 landed directly on `master` as the monorepo bootstrap. Every later stack targets `master`.
- **P0. CI budget.** The GitHub Actions free tier applies, so `mise run check` locally is the default gate. CI is opt-in: a non-draft PR with the `ci` label, or manual dispatch. Each phase gate applies the `ci` label **once**, on the integrated stack. Image and ISO builds run on the ProBook through Docker. From Phase 7, CI runs on the fleet's own GARM runners.
- **P0. Hardware.** Two external SSDs, about 1 TB each, USB 3.2 or USB4. A USB-Ethernet adapter if needed. DHCP reservations for `veg-xps-01` and `veg-probook-01`.
- **P0. Domains and accounts:**
  - a personal fleet domain on Cloudflare: `vegos.lodekennes.com` for the UI and `vegos-ssh.lodekennes.com` for SSH (decision 38);
  - a newly registered guest domain on the same Cloudflare account;
  - a hardware key on the Cloudflare account;
  - a GitHub App on the ItsVej org;
  - hosted Vej Pea access.
- **P0. Dev bench.** The ProBook (`192.168.1.222`) runs QEMU, OVMF and swtpm **inside a Docker container**, with `/dev/kvm` passed through, so no host packages are installed. Docker also runs image builds and `bootc-image-builder`. The founder updates the fleet registry so that the `veg-*` identities are marked "skip apply / no offload".

### Risks

| Risk | Mitigation |
|---|---|
| Host enablement eats the schedule | Kill test 1 at #VOBP4T7; fallback to Ubuntu `.deb` |
| OpenAI terms forbid ChatGPT proxying (likely, per Grok R9) | Terms checked in #VOBP3T3; the founder accepts the risk with no metered fallback (decision 47); Sign in with ChatGPT is the recorded alternative |
| Rakazo is immature | Kill test 10 at #VOBP6T5; OpenClaw fallback |
| OpenCode Server API ("v2") is unconfirmed | Verified in #VOBP6T1; kill test 7 at #VOBP7T4 |
| GARM's Incus provider | Kill test 8 at #VOBP7T4 |
| Nested-KVM performance on the ProBook | Integration tests are kept small; real-disk tests run on `veg-xps-01` |

### Process assumptions

- **Review skills.** Installed and applicable: `code-review`, `security-review`, `tdd`, `ui-ux-pro-max` and `design:accessibility-review`. No Rust- or React-specific review skills are installed. If any are installed before a PR is reviewed, add them to that PR's skill list.
- **Implementers and reviewers.** Implementers are coding agents (Sol by default, per the model policy). Phase gates are reviewed by council members who did not author that phase. Opus co-authors the commits and Sol implements them, so the Phase 1 gate is **Grok and Fable** (founder choice, 2026-10-29). From Phase 2 every gate is a **fresh, read-only Opus session** that wrote no code in the phase (founder choice, 2026-10-29: "Sol implements, Opus reviews"); the gate record states that Opus also co-authored the commits and ran the per-PR reviews. Per-PR Opus reviews remain, as the plan requires.

## Conventions used by every task

### Repository layout

These paths are created in Phase 1.

| Path | Contents |
|---|---|
| `Cargo.toml` | Workspace root |
| `crates/veg-common/` | Types, config, ledger, crypto |
| `crates/veg-node/` | Node agent: Incus, LVM, nftables, snapshots, adoption, metrics |
| `crates/veg-broker/` | Model broker, spend and quotas, egress coordination |
| `crates/veg-publisher/` | Host git remote and GitHub publisher |
| `crates/veg-hub/` | Hub API, fleet MCP, relays, push, rollups |
| `crates/veg-cli/` | The `veg` CLI |
| `xtask/` | Build, devvm and itest commands |
| `apps/ui/` | React, Vite and TanStack PWA (pnpm) |
| `image/` | Containerfile, kickstart, systemd units, quadlets |
| `templates/ubuntu-26.04/` | Guest VM template |
| `recipes/` | Catalog recipes |
| `deploy/` | cloudflared, GARM and OpenCode configs |
| `docs/` | Documentation |
| `reviews/` | Durable review records: `reviews/p<n>/<task>.md` and `reviews/p<n>/gate.md` |

### Checks

The following commands are named in task evidence. They are created in #VOBP1T2 and grown by later tasks.

| Name | Command | Notes |
|---|---|---|
| `RUST` | `mise run check` (Rust and TS fmt, lint, typecheck, test, build) | |
| `UI` | `mise run check` (same gate; split for readability) | |
| `IMG` | `docker build -f image/Containerfile -t veg:dev . && docker run --rm veg:dev bootc container lint` | Runs locally on the ProBook bench, not in GitHub Actions |
| `IT <suite>` | `cargo xtask itest <suite>` | Runs against the ProBook dev VM unless the task says `veg-xps-01` |

### Branches and PRs

- **Branch names:** `vob/p<n>/t<m>-<slug>`.
- **PR description:** every PR uses the six-section template from the build-phased-plan skill: What this PR does, Scope, Stack position, Technical flow (Mermaid), Verification, Risks and review notes.
- **Per-task description content:** each task below supplies that PR's content in these fields:
  - **What**: the change;
  - **Changed** and **Not changed**: the scope;
  - **Risks**: risks and review notes;
  - **Mermaid**: the technical-flow diagram.
- **Stack position:** comes from the phase's `PR order` line.
- **Verification:** the task's **Evidence** line plus the actual command output.

### Opus review command

`OPUS(<task>; <skills>; <focus>)` is shorthand for this exact command:

```sh
claude -p "Act as an independent technical reviewer for PR <task> in ItsVej/VegetableOS. Load and apply AGENTS.md, research/council/beta-conclusion.md and these review skills: <skills>. Inspect only the PR diff, its parent stack diff, the PR description, and the cited verification evidence. Review focus: <focus>. Check correctness, regressions, scope control, test adequacy, security/performance implications, and compliance with the stated contract. Report findings by severity with concrete file/line references. If there are no actionable findings, state CLEAN REVIEW explicitly." --model opus
```

Rules for every Opus review:

- Record the command, skills, output, findings and resolutions, rerun checks, commit SHA, PR number and final `CLEAN REVIEW` verdict in `reviews/p<n>/<task>.md` on the same branch.
- Resolve every finding, rerun the affected checks, update the PR description, and rerun the same review until it reports `CLEAN REVIEW`.

---

## Phase 1: Foundation, image pipeline, dev bench, hub host boots (week 1)

**Completion criteria:**
- The generic ISO builds in CI.
- The dev VM boots on the ProBook.
- Installed nodes boot with systemd-boot on bootc's composefs backend (#VOBP1T11), or kill test 11 has
  fired and the fallback is recorded.
- The S7 upgrade/rollback drill passes in QEMU, and the slim-boot targets of #VOBP1T12 are measured and met.
- SSH logins show the overview, and the operator kit is present (#VOBP1T13).
- A personalised v1 ISO (`veg iso personalize` + `vegos.toml`) installs and configures one node headlessly, including
  an opt-in internal-disk install by rule, and wipes its config partition afterwards (#VOBP1T16–#VOBP1T18); a v2 fleet
  stick erases only its hub block and keeps the fleet profile (#VOBP1T19).
- One personalised stick installs several machines: the first becomes the hub after erasing the hub block from the
  stick, the rest install as nodes, and `veg cloudflare setup` produced the hub block without hand-copied values
  (#VOBP1T19, #VOBP1T20).
- `veg-xps-01` boots headless from its SSD and is reachable over `cloudflared access ssh`.
- A `bootc rollback` drill has been recorded on `veg-xps-01`.
- Every PR has a clean Opus review, and the council gate has approved the phase.

Stack: `vob-p1-foundation`  
Base: `master` after the bootstrap commits #VOBP1T1–#VOBP1T6  
PR order: (`#VOBP1T1`–`#VOBP1T6` on `master` directly) -> `vob/p1/t7-bootc-image` -> `vob/p1/t8-image-hardening` -> `vob/p1/t9-generic-iso` -> `vob/p1/t10-kernel-eval` -> `vob/p1/t11-systemd-boot` -> `vob/p1/t12-slim-boot` -> `vob/p1/t13-ssh-overview` -> `vob/p1/t14-devvm` -> `vob/p1/t15-hub-host` -> `vob/p1/t16-config-media` -> `vob/p1/t17-headless-install` -> `vob/p1/t18-itest-personalised` -> `vob/p1/t19-fleet-media` -> `vob/p1/t20-cloudflare-setup` -> `vob/p1/t21-gate-fixes` -> `vob/p1/t22-gate`

- [ ] #VOBP1T1 Commit the research corpus, the council-approved beta plan and this phased plan, and add `AGENTS.md` (contributor and agent guidance) and `reviews/README.md` (review-record format).
  - Evidence:
    - `research/`, `plans/`, `AGENTS.md` and `reviews/README.md` are present.
    - Markdown links resolve (`lychee --offline research plans AGENTS.md` or equivalent).
  - PR: delivered directly on `master` (founder instruction).
    - **What:** adds the decision record so every later PR can cite it.
    - **Changed:** `research/**`, `plans/beta-phased-plan.md`, `AGENTS.md`, `reviews/README.md`.
    - **Not changed:** no code.
    - **Risks:** none at runtime. Reviewers should check that AGENTS.md encodes the invariants: no credentials in guests, model never the boundary, lexicon UI-only.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        R[research/ landscape+angles+bots] --> C[council/beta-conclusion v7.1]
        C --> P[plans/beta-phased-plan]
        C --> A[AGENTS.md invariants]
        A --> RV[reviews/ record format]
      ```
  - Opus review: OPUS(#VOBP1T1; `code-review`; AGENTS.md matches beta-conclusion invariants and the decisions in §8).
  - Commit: `#VOBP1T1: Add research corpus, beta plan and agent guidance`

- [ ] #VOBP1T2 Create the Rust workspace (`crates/veg-common`, `veg-node`, `veg-broker`, `veg-publisher`, `veg-hub`, `veg-cli`, `xtask`), the `apps/ui/` skeleton (Vite, React, TanStack Router and Query, Tailwind; shadcn/ui is deferred to #VOBP4T4), the Apache-2.0 `LICENSE`, the `cargo-deny` licence policy, and `.github/workflows/ci.yml` running `RUST` and `UI` on GitHub-hosted runners.
  - Evidence:
    - `RUST` passes.
    - `UI` passes.
    - `cargo deny check licenses` passes.
    - The CI workflow is green on the PR.
  - PR: parent `vob/p1/t1-research`.
    - **What:** buildable empty crates and UI, plus licence gating.
    - **Changed:** `Cargo.toml`, `crates/*`, `xtask/`, `apps/ui/`, `LICENSE`, `deny.toml`, `.github/workflows/ci.yml`.
    - **Not changed:** no runtime behaviour.
    - **Risks:** workflow permissions are set to `contents: read`, and CI triggers are limited to PRs and `master`, per row 11.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        PR[pull_request] --> CI[ci.yml contents:read]
        CI --> R[cargo fmt/clippy/test + deny]
        CI --> U[pnpm lint/typecheck/test/build]
      ```
  - Opus review: OPUS(#VOBP1T2; `code-review`, `security-review`; CI permissions and triggers; licence policy blocks non-Apache-compatible dependencies).
  - Commit: `#VOBP1T2: Scaffold Rust workspace, UI and CI`

- [ ] #VOBP1T3 Remediate the Opus findings on #VOBP1T1 and #VOBP1T2 (delivered directly on `master`):
  - `deny.toml` gets `allow-wildcard-paths`;
  - `mise run check` includes `cargo-deny` (pinned through mise) and a JS licence check (`scripts/check-js-licenses.mjs`);
  - CI is label-gated on any base, and unrelated labels don't trigger it;
  - clippy allows `unwrap` and `expect` in tests;
  - `Home` moves out of the route file;
  - AGENTS.md gains the beta scope decisions and accurate wording on the CI token, egress and Docker;
  - the research README, README licence note, beta-conclusion row 29 and plan text are corrected.
  - Evidence:
    - `mise run check` passes locally, including `cargo-deny` and the JS licence check.
    - One `workflow_dispatch` CI run on `master` is green; this is the single CI spend for the bootstrap.
  - PR: delivered directly on `master` after #VOBP1T2 (founder instruction for the bootstrap).
    - **What:** closes the review findings so the foundation is clean.
    - **Changed:** `deny.toml`, `clippy.toml`, `mise.toml`, `scripts/check-js-licenses.mjs`, `.github/workflows/ci.yml`, `apps/ui/src/{components,routes}`, `AGENTS.md`, `README.md`, `research/README.md`, `research/council/beta-conclusion.md`, `plans/beta-phased-plan.md`, `reviews/p1/*`.
    - **Not changed:** runtime behaviour.
    - **Risks:** the MPL-2.0 and Unlicense allowances in the JS licence list (build-time `lightningcss`, and `isbot`).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        F[Opus findings T1/T2] --> X[remediation commit]
        X --> C[mise run check: fmt, lint, types, test, build, deny, js licences]
        C --> D[one dispatch CI run]
        D --> R[Opus rerun: CLEAN REVIEW]
      ```
  - Opus review: OPUS(#VOBP1T3; `code-review`, `security-review`; every finding in `reviews/p1/VOBP1T1.md` and `reviews/p1/VOBP1T2.md` is resolved or explicitly deferred; no new issues).
  - Commit: `#VOBP1T3: Remediate bootstrap review findings`

- [ ] #VOBP1T4 Remediate the Opus re-review findings on #VOBP1T3:
  - CI concurrency moves to the job, so skipped label runs cannot cancel a real run;
  - `reviews/p1/VOBP1T3.md` gets the resolution table and evidence, including dispatch run 40496036712, which was green;
  - a Markdown link check (`scripts/check-md-links.mjs`) is added to `mise run check`;
  - the JS licence check gets an SPDX parser that fails closed, with tests, and an allow-list narrowed to the lockfile and documented;
  - shadcn/ui is recorded in the #VOBP4T4 scope;
  - the LAN address is removed from AGENTS.md, and the dev-bench versus `veg-probook-01` wording is clarified.
  - Evidence: `mise run check` passes, including `links` and the licence parser tests.
  - PR: delivered directly on `master` after #VOBP1T3.
    - **What:** closes the round-2 bootstrap findings.
    - **Changed:** `.github/workflows/ci.yml`, `mise.toml`, `scripts/*`, `AGENTS.md`, `plans/beta-phased-plan.md`, `reviews/p1/*`.
    - **Not changed:** runtime code.
    - **Risks:** whether the licence-parser grammar is complete; it fails closed on `WITH` and unknown syntax.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        L[label event] --> J{job if: ci label?}
        J -->|no| S[skipped, no concurrency group]
        J -->|yes| C[job concurrency group, cancel-in-progress]
        C --> M[mise run check incl. links + SPDX licences]
      ```
  - Opus review: OPUS(#VOBP1T4; `code-review`, `security-review`; round-2 findings in `reviews/p1/VOBP1T3.opus.txt` are resolved; licence-parser correctness).
  - Commit: `#VOBP1T4: Remediate bootstrap re-review findings`

- [ ] #VOBP1T5 Remediate the Opus findings on #VOBP1T4:
  - write `reviews/p1/VOBP1T4.md`, which was a dead link that made the committed gate red;
  - the link checker reads tracked and untracked files (this proved insufficient; true parity with the index came in #VOBP1T6);
  - it also handles link titles, angle-bracket targets and reference definitions, skips fenced code, and documents its limits;
  - the JS licence logic moves to `scripts/lib/licenses.mjs`, and the CLI always runs, so it can no longer skip itself on paths with spaces or symlinks.
  - Evidence: `mise run check` passes with all changes staged.
  - PR: delivered directly on `master` after #VOBP1T4.
    - **What:** a gate that matches the committed tree.
    - **Changed:** `scripts/**`, `reviews/p1/*`, `plans/beta-phased-plan.md`.
    - **Not changed:** runtime code.
    - **Risks:** the link-checker regex coverage; its limits are documented.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        G[git ls-files cached+others] --> L[link checker]
        LIB[lib/licenses.mjs] --> CLI[check-js-licenses CLI always runs]
        L & CLI --> C[mise run check green at tip]
      ```
  - Opus review: OPUS(#VOBP1T5; `code-review`, `security-review`; round-3 findings in `reviews/p1/VOBP1T4.opus.txt` are resolved; the gate is green at the tip).
  - Commit: `#VOBP1T5: Make bootstrap gate match the committed tree`

- [ ] #VOBP1T6 Remediate the Opus findings on #VOBP1T5:
  - the link gate reads Markdown from the git index and resolves targets against tracked paths, which gives true parity with the committed tree;
  - `scripts/lib/md-links.mjs` handles fences at any indentation, every title form, angle-bracket targets and reference definitions, and skips footnotes and code spans;
  - `scripts/md-links.test.mjs` adds tests;
  - the licence CLI fails closed on an empty report;
  - the records are corrected.
  - Evidence: `mise run check` passes, including the `test:scripts` and `links` tasks.
  - PR: delivered directly on `master` after #VOBP1T5. Kept local and amended until Opus reports clean.
    - **What:** a link gate that equals the committed tree.
    - **Changed:** `scripts/**`, `mise.toml`, `reviews/p1/*`, `plans/beta-phased-plan.md`.
    - **Not changed:** runtime code.
    - **Risks:** the link regex limits, which are documented.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        IDX[git index] -->|git show :file| SRC[markdown sources]
        IDX -->|ls-files --cached| SET[tracked paths + parent dirs]
        SRC --> EX[lib/md-links localTargets] --> CMP{target in SET?}
        SET --> CMP
      ```
  - Opus review: OPUS(#VOBP1T6; `code-review`, `security-review`; round-4 findings in `reviews/p1/VOBP1T5.opus.txt` are resolved, with tests; parity with the committed tree).
  - Commit: `#VOBP1T6: Check Markdown links against the git index`

- [ ] #VOBP1T7 Add `image/Containerfile`: `quay.io/fedora/fedora-bootc` pinned by digest, with incus, lvm2, nftables, cloudflared, smokescreen, podman and systemd units. Add `cargo xtask image`, which builds the image locally with Docker on the ProBook bench, and `.github/workflows/image.yml`, which builds and pushes to ghcr **only on tags or manual dispatch** to stay within the CI budget.
  - Evidence:
    - `IMG` passes, including `bootc container lint`.
    - The image workflow triggers only on tags and `workflow_dispatch`.
  - PR: bottom of `vob-p1-foundation`, targeting `master`.
    - **What:** the OS image definition.
    - **Changed:** `image/Containerfile`, `image/systemd/*`, `.github/workflows/image.yml`.
    - **Not changed:** no `veg` daemons in the image yet.
    - **Risks:**
      - The digest must be pinned.
      - Out-of-tree kernel modules are forbidden.
      - The publish workflow must not run on `agent/**` (row 11).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        B[fedora-bootc@digest] --> CF[image/Containerfile]
        CF --> L[bootc container lint]
        L -->|tags/dispatch only| G[ghcr.io/itsvej/vegetableos]
      ```
  - Opus review: OPUS(#VOBP1T7; `code-review`, `security-review`; base pinned, no kmods, publish triggers and permissions).
  - Commit: `#VOBP1T7: Add bootc image and publish workflow`

- [ ] #VOBP1T8 Harden the image (remediating the Opus review of #VOBP1T7, PR #1):
  - mask the bootc auto-update timer and service;
  - add a build-time unit check that diffs the enabled set against `image/checks/enabled-units.txt`;
  - restrict the publish workflow to `master` and `v*` refs;
  - commit the cloudflared repo file (with `includepkgs=cloudflared`) and the Cloudflare packaging key, and document the fingerprint;
  - add a `.dockerignore`, run xtask from the workspace root, and narrow the `/run` cleanup;
  - add tag-parsing tests.
  - Evidence:
    - `mise run check` passes.
    - `cargo xtask image` on the ProBook passes the unit check and `bootc container lint --fatal-warnings`.
  - PR: parent `vob/p1/t7-bootc-image` (PR #1).
    - **What:** no automatic updates, a guarded publish, and pinned package trust.
    - **Changed:** `image/**`, `.dockerignore`, `.github/workflows/image.yml`, `xtask/src/image.rs`, `plans/beta-phased-plan.md`, `reviews/p1/VOBP1T7*`, `reviews/p1/VOBP1T8*`.
    - **Not changed:** the ISO (T9).
    - **Risks:** the enabled-units list must be updated in a reviewed diff whenever the Fedora base changes its presets; the Cloudflare key is trust-on-first-use.
    - **Mermaid:**
      ```mermaid
      flowchart TD
        K[committed key + repo includepkgs=cloudflared] --> D[dnf install]
        D --> M[mask bootc-fetch-apply-updates]
        M --> U{units.sh: masked? incus disabled? enabled set == list?}
        U -->|no| F[build fails]
        U -->|yes| L[bootc lint --fatal-warnings]
        G{ref is master or v*?} -->|yes| P[publish to ghcr]
        G -->|no| S[job skipped]
      ```
  - Opus review: OPUS(#VOBP1T8; `code-review`, `security-review`; every T7 finding is resolved; units.sh, includepkgs and workflow guard are correct).
  - Commit: `#VOBP1T8: Harden image updates, publish guard and package trust`

- [ ] #VOBP1T9 Build the **generic live ISO**. **Founder decision (2026-10-27): tiny Rust installer; no Anaconda, no Python in the installer path.**
  - **Install flow:** boot VegetableOS itself as a live system, then run `veg-install`. It selects exactly one **blank** disk (no partition table, no filesystem signature, no partitions) and installs the embedded OCI **directory** layout with `bootc install to-disk --wipe --source-imgref oci:...`.
  - **Choosing a disk that holds data:** only possible by naming it with `veg.disk=<serial>`.
  - **Failure handling:** every error keeps its diagnostic on screen and on the serial console, then powers off. There is no fallback disk.
  - **After success:** the installer powers off and asks for the medium to be removed.
  - **Build:** `cargo xtask iso` builds through privileged, digest-pinned Fedora 44 Docker on the ProBook bench: exported rootfs, squashfs, image-kernel dracut with dmsquash-live, image GRUB EFI, mtools FAT image, xorriso hybrid ISO with a GPT-appended ESP for USB boot. No host package/config changes and no build-time loop devices. CI builds the ISO only on manual dispatch.
  - Evidence:
    - `mise run check`, including the original 18 selector cases plus fixtures for disks holding data, the USB stick layout, an empty GPT and a whole-disk signature.
    - `cargo xtask iso` produces the ISO; record size and SHA-256 plus the `sfdisk` GPT layout.
    - QEMU suite, 6 GiB VMs:
      - S1: two blank disks abort, with zero bytes written;
      - S2: data disk + blank disk installs to the blank disk, and the data disk is byte-identical;
      - S3: a data-only disk aborts with the `veg.disk` hint;
      - S4: `veg.disk` installs to the named data disk;
      - S5: the ISO as a USB stick on xHCI through firmware + GRUB installs and powers off;
      - S6: the installed disk boots to login.
  - PR: parent `vob/p1/t8-image-hardening`.
    - **What:** the one secret-free live install medium.
    - **Changed:** `crates/veg-install`, image builder/service, Docker context allow-list, `xtask/src/iso.rs`, image workflow and documentation.
    - **Not changed:** adoption logic (phase 8), enabled-unit set, host packages/configuration, Secure Boot.
    - **Risks:** a wrong disk wipe. Automatic mode only takes a blank disk; a serial never bypasses safety checks; the device is re-probed and passed by-id; every error powers off without fallback.
    - **Mermaid:**
      ```mermaid
      flowchart TD
        I[generic live ISO, CD or USB] --> R[veg-install]
        R --> S{exactly one blank disk, or veg.disk serial match?}
        S -->|no or error| P[diagnostic on screen + serial, then poweroff]
        S -->|yes| V[re-probe, re-select, by-id path]
        V --> B[bootc install from OCI layout on the ISO]
        B -->|error| P
        B -->|success| F[poweroff: remove the medium]
      ```
  - Opus review: OPUS(#VOBP1T9; `code-review`, `security-review`, `tdd`; disk-wipe safety, hybrid USB boot, test coverage).
  - Commit: `#VOBP1T9: Build generic live installer ISO without Anaconda`

- [ ] #VOBP1T10 **Evaluate the CachyOS server kernel and keep Fedora's** (founder decision 29, reversed on measured evidence).
  - **Evaluation:** build the image with `kernel-cachyos-server` 7.3.0-4 from the `bieszczaders/kernel-cachyos` COPR (key, version and RPM header digests pinned), run the QEMU suite, and benchmark it against Fedora's 7.2.12 kernel on installed images. Result: crypto, block I/O and boot time at parity; starting ordinary programs (`head`, `mkdir`, `dd`) about 2.5x slower, even after disabling CachyOS's `sched_poc_selector` (which alone made fork+exec ~2.4x slower). The founder reverted to Fedora's kernel on 2026-10-27, so none of the kernel swap ships; the record keeps the measurements and the bisection.
  - **cloudflared pin repair:** #VOBP1T8's `2026.10.4-1` pin stopped resolving when 2026.10.5 shipped, because pkg.cloudflare.com serves only the latest build. The image now fetches the GitHub release RPM with `ADD --checksum` (sha256-pinned) from a separate build stage, and its header and payload digests are checked against Cloudflare's signed RPM; the repo file is removed.
  - **Docs:** this PR also records decisions 29–33 in beta-conclusion §8 (29 as reversed) and adds the agent toolkit spec (`plans/agent-toolkit.md`).
  - Evidence:
    - `cargo xtask image` passes the unit and SELinux checks and the fatal lint, on Fedora's kernel.
    - The ISO is rebuilt, and the QEMU suite S1–S6 passes.
    - The CachyOS benchmark and bisection, recorded in `reviews/p1/VOBP1T10.md`.
  - PR: parent `vob/p1/t9-generic-iso`.
    - **What:** a measured answer on the kernel, the cloudflared pin repair, and the decision and plan records.
    - **Changed:** `image/Containerfile`, `image/repos/cloudflared.repo` (removed), `image/README.md`, `AGENTS.md`, `research/council/beta-conclusion.md`, `plans/beta-phased-plan.md`, `plans/agent-toolkit.md`, `reviews/p1/VOBP1T10*`.
    - **Not changed:** the kernel (Fedora's, from the pinned base), the bootloader (T11).
    - **Risks:** GitHub release assets can be replaced (the build then fails on the checksum rather than installing something else); the provenance check must be repeated on every cloudflared bump.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        GH[GitHub release RPM] -->|ADD --checksum sha256| ST[scratch stage]
        SIG[pkg.cloudflare.com signed RPM] -.->|header + payload digest match, clean keyring| ST
        ST -->|bind mount| D[dnf install in the bootc image]
        D --> L[units, selinux, bootc lint]
      ```
  - Opus review: OPUS(#VOBP1T10; `code-review`, `security-review`; cloudflared provenance, revert completeness, decision records).
  - Commit: `#VOBP1T10: Evaluate the CachyOS kernel and keep Fedora's`
- [ ] #VOBP1T11 Boot with **systemd-boot everywhere** (founder decision 31).
  - **Live ISO:** boots systemd-boot, so the GRUB config and GRUB EFI binary are removed.
  - **Installed nodes:** use bootc's **composefs backend**. The image ships `/usr/lib/composefs/setup-root-conf.toml` and no ostree `prepare-root.conf`, includes systemd-boot (`bootctl`), and `veg-install` installs systemd-boot entries on the ESP.
  - **Unit list:** the reviewed enabled-unit list changes (bootupd/GRUB units out, systemd-boot in) in a reviewed diff.
  - **Pre-registered fallback (kill test 11):** if install, upgrade or rollback fails on composefs, installed nodes return to ostree + GRUB. The ISO keeps systemd-boot either way.
  - Evidence:
    - The QEMU suite passes S1–S6 on systemd-boot.
    - **S7, the upgrade/rollback drill:**
      1. Install image A.
      2. `bootc switch` to image B and reboot; `bootc status` shows B booted.
      3. `bootc rollback` and reboot; A is booted again.
    - The serial logs show systemd-boot, with no GRUB.
  - PR: parent `vob/p1/t10-kernel-eval`.
    - **What:** a single, simple UEFI boot path, ready for UKIs, Secure Boot and sealed images later.
    - **Changed:** `image/Containerfile`, `image/rootfs/usr/lib/composefs/**`, `image/rootfs/usr/lib/systemd/system-preset/40-vegetableos.preset`, `image/checks/*`, `image/build-live-iso.sh`, `crates/veg-install/src/main.rs`, `image/README.md`, `plans/beta-phased-plan.md` (#VOBP1T12, #VOBP1T14 and #VOBP1T15 handoffs), `reviews/p1/VOBP1T11*`.
    - **Not changed:** no Secure Boot signing or sealed UKIs yet.
    - **Risks:**
      - the composefs backend is newer than ostree;
      - no automatic boot counting or rollback on boot failure (documented upstream limitation);
      - only the first ESP is used.
    - **Mermaid:**
      ```mermaid
      flowchart TD
        ISO[live ISO: systemd-boot] --> VI[veg-install]
        VI --> BI[bootc install to-disk, composefs backend]
        BI --> SB[systemd-boot BLS entries on ESP]
        SB --> N[node boots composefs deployment]
        N --> U[bootc switch B -> reboot]
        U --> R[bootc rollback -> reboot -> A]
      ```
  - Opus review: OPUS(#VOBP1T11; `code-review`, `security-review`, `tdd`; composefs install correctness, upgrade/rollback evidence, fallback readiness).
  - Commit: `#VOBP1T11: Boot with systemd-boot and the composefs backend`
- [ ] #VOBP1T12 Make the host image and ISO **slim and fast-booting** for headless agent hosts (founder request).
  - **Packages:**
    - `install_weak_deps=False` and `tsflags=nodocs`;
    - remove host-irrelevant base packages (`sssd`, `systemd-homed`, `udisks2`, Plymouth and others found by audit);
    - mask `NetworkManager-wait-online`.
  - **ISO:** zstd-compress the OCI payload blobs, and tune squashfs compression.
  - **Layers:** flatten or rechunk the image so the base layer's original initramfs (replaced by #VOBP1T11's regenerated one) and files removed in later layers stop shipping; #VOBP1T11 left the ISO at 2,892,953,600 bytes against 2,646,777,856 at #VOBP1T10.
  - **Units:** the reviewed enabled-unit list shrinks in a reviewed diff.
  - **Targets are measured, not assumed:** record before and after.
  - Evidence:
    - ISO size before/after (target well under 2 GiB).
    - `systemd-analyze` and `systemd-analyze blame` boot-to-login in the same QEMU profile before/after.
    - Image size before/after.
    - The QEMU suite still passes.
  - PR: parent `vob/p1/t11-systemd-boot`.
    - **What:** a headless appliance that boots fast.
    - **Changed:** `image/Containerfile`, `image/rechunk.sh`, `image/verify-rechunk.sh`, `image/checks/*`, `image/rootfs/usr/lib/dracut/dracut.conf.d/60-vegetableos.conf`, `image/rootfs/usr/lib/systemd/system-preset/40-vegetableos.preset`, `image/build-live-iso.sh`, `xtask/src/image.rs`, `.github/workflows/image.yml` (rechunk before publish), `image/README.md`, `plans/beta-phased-plan.md` (this Changed list and the #VOBP1T14 capability handoff), `reviews/p1/VOBP1T12*`.
    - **Not changed:** the agent toolkit, which lives in workspace VMs (phase 2).
    - **Risks:** removing a package something depends on. Any removal that fails the suite is restored.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[audit installed + enabled] --> R[remove/mask host-irrelevant]
        R --> M[measure: ISO size, image size, boot time]
        M --> S[suite still green]
      ```
  - Opus review: OPUS(#VOBP1T12; `code-review`, `security-review`; removals are safe, measurements honest).
  - Commit: `#VOBP1T12: Slim the host image and ISO for fast headless boot`
- [ ] #VOBP1T13 Add the **SSH overview** and the **operator kit** (founder requests).
  - **Overview:** interactive SSH logins (`SSH_TTY` set and stdout a TTY) show a `fastfetch` overview with the Vej pod logo, rendered at build time from the committed brand SVG with `chafa`. Agents and scripts never see it. Sections:
    - Hardware: board, CPU, GPU, memory, disks and VM pool usage;
    - Software: VegetableOS version and image digest, kernel, deployment state, shell;
    - Fleet: node role;
    - Age / Uptime / Update: install age, uptime, “Image built” (image build time instead of last image update; no honest applied time is available), staged update awaiting a passkey.
  - **Facts source:** root-only facts (`bootc status`) come from a small boot-time facts service that writes a world-readable file.
  - **Operator kit:** `tmux btop jq ripgrep fd-find bat eza fish fastfetch` from the Fedora 44 repositories (all present, checked 2026-10-27). Starship is not packaged in Fedora 44, so it comes from its upstream GitHub release, pinned by version and SHA-256 like smokescreen.
  - Evidence:
    - A QEMU SSH session shows the overview, captured as text.
    - A non-interactive `ssh host true` prints nothing extra.
    - Image size delta for the kit.
  - PR: parent `vob/p1/t12-slim-boot`.
    - **What:** a clear at-a-glance machine overview for the owner.
    - **Changed:** `image/Containerfile`, `image/brand/**`, `image/rootfs/etc/{profile.d,fish/conf.d}/vegetableos-overview.*`, `image/rootfs/usr/libexec/vegetableos-*`, `image/rootfs/usr/share/{vegetableos,licenses/starship}/**`, `image/rootfs/usr/lib/systemd/system/vegetableos-facts.{service,timer}`, `image/rootfs/usr/lib/systemd/system-preset/40-vegetableos.preset`, `image/checks/{boot.sh,overview.sh,enabled-units.txt}`, `image/rechunk.sh` (version annotation), `image/build-live-iso.sh` (`docker-archive` → `oci-archive` and version assertion), `image/verify-rechunk.sh`, `image/README.md`, `plans/beta-phased-plan.md` (this Changed list and Overview deviation), `reviews/p1/VOBP1T13*`.
    - **Not changed:** the workspace toolkit.
    - **Risks:**
      - leaking sensitive facts into a world-readable file (only non-secret facts);
      - login slowdown (target < 150 ms).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        F[vegetableos-facts.service at boot] --> J[/run/vegetableos/facts.json]
        L[interactive SSH login] --> P[profile.d: SSH_TTY + tty?]
        P -->|yes| FF[fastfetch + Vej pod logo + facts]
        P -->|no| N[nothing]
      ```
  - Opus review: OPUS(#VOBP1T13; `code-review`, `security-review`, `ui-ux-pro-max`; information exposure, interactive-only gating, readability).
  - Commit: `#VOBP1T13: Add SSH overview with Vej logo and operator kit`
- [ ] #VOBP1T14 Commit the #VOBP1T9 QEMU installer suite (S1–S6 plus the T11 upgrade/rollback drill) as `cargo xtask itest installer`, and add `cargo xtask devvm`, which boots the ISO in QEMU/KVM **inside a Docker container** with `/dev/kvm` passed through, on the ProBook bench at `192.168.1.222`. It uses UEFI with OVMF, nested KVM, a bridged NIC and about 11 GiB of RAM, and stores VM disks under `~/Projects/_agent-work/vegetableos/`. Add `docs/dev-bench.md` and the skeleton for `cargo xtask itest`. Also resolve the four deferred #VOBP1T9 nits: escape control characters in on-screen serials, add a fixture test for the `candidates()` table, fix the screen fallback wording, and remove a duplicate comment.
  - **Implementation deviations:** xtask runs locally on the bench, not over SSH. QEMU uses user-mode networking with SSH forwarded to `127.0.0.1:2222` on the bench instead of a bridged NIC; a bridge needs owner-approved host network changes, which this task does not make. Nested KVM is inspected read-only and was found enabled (`kvm_intel nested=Y`); no module or host settings are changed.
  - Evidence:
    - `cargo xtask devvm up` boots the dev VM.
    - `IT smoke` reports the VM reachable and `/dev/kvm` present inside it.
    - `IT installer` passes S1–S7 from a clean checkout, including #VOBP1T11's checks: the CD-ROM firmware boot with the El Torito boundary validator (`validate-iso.py`), distinct A/B `bootDigest`s, BLS entry counts, `systemd-boot-update.service` results, and nothing staged after rollback.
    - Installed nodes keep RPM file capabilities: `rpm -Va` on the installed system shows no `P` mismatch (#VOBP1T12 found `newuidmap`, `newgidmap`, `arping` and `clockdiff` without them, already in #VOBP1T11's image).
    - `cargo test -p veg-install` passes, including the new `candidates()` fixture test and the control-character escaping test.
  - PR: parent `vob/p1/t13-ssh-overview`.
    - **What:** a reproducible integration bench, the committed installer suite, and the deferred #VOBP1T9 nits.
    - **Changed:** `xtask/src/{main.rs,devvm.rs,itest.rs}`, `xtask/src/itest/installer.rs`, `xtask/itest/installer/**` (suite scripts, validators and pinned container), `crates/veg-install/src/{lib.rs,main.rs,tests.rs}`, `crates/veg-install/fixtures/*` (new candidates fixtures), `image/checks/caps.sh`, `image/build-live-iso.sh`, `image/Containerfile`, `image/verify-rechunk.sh`, `image/README.md`, `docs/dev-bench.md`, `plans/beta-phased-plan.md` (this entry and deviations), `reviews/p1/VOBP1T14*` (review records maintained by the parent).
    - **Not changed:** no host package installs; QEMU runs in a container.
    - **Risks:** the bench must not touch anything outside `_agent-work`.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        X[cargo xtask devvm on bench] --> D[local Docker]
        D --> Q[QEMU+OVMF nested KVM]
        Q --> V[VegetableOS dev VM]
        T[cargo xtask itest smoke on bench] -->|SSH 127.0.0.1:2222| V
        I[cargo xtask itest installer on bench] -->|S1–S7 in Docker and QEMU| ISO[generic ISO]
      ```
  - Opus review: OPUS(#VOBP1T14; `code-review`, `tdd`, `security-review`; bench isolation, test harness design, installer suite fidelity, on-screen escaping).
  - Commit: `#VOBP1T14: Add dev VM bench and committed installer itest`

- [ ] #VOBP1T15 Add the hub-host bootstrap. `veg-node init --hub` sets the hostname `veg-xps-01` and writes `deploy/cloudflared/fleet.yml` to publish SSH behind Access. Add `docs/runbooks/rollback.md`.
  - Evidence:
    - `veg-xps-01` boots headless from its SSD.
    - `cloudflared access ssh` works from the workstation.
    - A `bootc upgrade` followed by `bootc rollback` has been recorded in `reviews/p1/rollback-drill.md`.
    - The internal CachyOS disk is untouched; `lsblk` evidence shows this.
    - The SSD boots through the firmware's removable-media fallback path (`EFI/BOOT/BOOTX64.EFI`; bootc registers no EFI boot variable), confirmed on `veg-xps-01`'s firmware across a power cycle and after a `bootc switch`.
    - systemd-boot's `editor no` is set in the ESP's `loader/loader.conf` and survives a `bootc switch`; pressing `e` at the menu is refused (#VOBP1T11 handoff).
  - PR: parent `vob/p1/t14-devvm`.
    - **What:** the first real node and remote SSH.
    - **Changed:** `.dockerignore`, `crates/veg-node/src/{main.rs,init.rs,init/tests.rs}`, `deploy/cloudflared/{fleet.yml,vegetableos-cloudflared.service}`, `docs/runbooks/{hub-bootstrap.md,rollback.md}`, `docs/dev-bench.md`, `image/{Containerfile,README.md,checks/boot.sh,checks/overview.sh}`, `image/rootfs/usr/libexec/{vegetableos-facts,vegetableos-overview-facts}`, `image/rootfs/usr/share/vegetableos/fastfetch/config.jsonc`, `xtask/src/itest.rs`, `xtask/src/itest/installer.rs`, `xtask/itest/installer/{credentials.sh,suite.sh,suite-s8.sh,hub-init.sh,inspect.sh,drill.sh,validate-s7.py}`, `plans/beta-phased-plan.md` (this task's Changed list and deviations/additions), `reviews/p1/VOBP1T15*`.
    - **Deviations/additions:** bootstrap root access uses a one-time `systemd.debug_shell` edit at the physical console, removed by reboot. The owner copies the exact rendered config to `ACCESS-POLICY-VERIFIED` after verifying the Access policy; the acknowledgement covers the tunnel UUID, SSH hostname, Access team and AUD. The SSH ingress requires origin-side Access JWT validation. `docs/runbooks/hub-bootstrap.md` records the console/bootstrap and hardware procedure, including failure recording if Access SSH fails with origin validation enabled. An sshd `ExecStart` drop-in pins the executable and config path; later conflicting overrides fail closed. The overview caches the non-secret ESP editor setting and warns only when a hub's value is not `no`.
    - **Not changed:** no UI or MCP exposure yet.
    - **Risks:**
      - The Access policy must require the owner's identity.
      - Nothing is published without Access.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        WS[workstation] -->|cloudflared access ssh| CF[Cloudflare Access]
        CF --> T[cloudflared on veg-xps-01]
        T --> S[sshd owner key only]
      ```
  - Opus review: OPUS(#VOBP1T15; `code-review`, `security-review`; Access policy, SSH hardening, hostname and identity).
  - Commit: `#VOBP1T15: Bootstrap veg-xps-01 hub host with Access SSH`

- [ ] #VOBP1T16 Add the **personalised install config** (founder decisions 34 and 35): the `vegos.toml` schema, an empty
  reserved config partition in the generic ISO, and `veg iso personalize`.
  - **Schema** (`veg-common::install_config`, versioned, strict: unknown keys rejected): machine `hostname` and `role`
    (`hub` or `node`); owner SSH **public** keys (one or more; optionally recorded with the GitHub username they came
    from); install target (`blank`, `serial = "…"`, or `rule` with `wipe = true`, see
    #VOBP1T17); network (Ethernet default, optional Wi-Fi SSID and passphrase); Cloudflare (tunnel ID, tunnel credentials,
    SSH hostname, Access team and AUD, as #VOBP1T15 requires); hub address and single-use pairing secret for later nodes.
    Secrets are typed fields that never implement `Debug`/`Display` in clear.
  - **ISO:** the generic ISO gains a small FAT partition labelled `VEGCONFIG` at a GPT-declared range fixed within each generic ISO,
    containing only a secret-free README by default, so a personalised ISO differs from the generic one only inside that partition.
  - **Setup wizard:** `veg iso personalize` with no `--config` is a guided, polished terminal wizard (founder request): it
    explains each step in plain language, offers safe defaults, validates as you type, and ends with a readable summary
    and an explicit confirmation before writing. Steps: role and name; owner SSH keys — pick by **GitHub username**
    (fetches `https://github.com/<user>.keys` on this machine and shows each key's type, fingerprint and comment to
    choose from), a local `~/.ssh/*.pub` file, or paste; install target (blank disk, serial, or an internal-disk rule with
    a clear wipe warning); network (Ethernet, or Wi-Fi); Cloudflare for a hub (tunnel credentials file, SSH hostname
    defaulting to `vegos-ssh.lodekennes.com`-style names, Access team and AUD, with where to find each); output path.
    It can save the answers as `vegos.toml` for reuse. Non-interactive use stays available:
    `veg iso personalize --iso <generic> --config vegos.toml --out <personal>`; `veg iso inspect` shows a redacted summary.
    Both validate the config, write the partition without root or loop devices, and verify the result.
  - **Docs:** this PR records decisions 34–38 in beta-conclusion §8 and adds `docs/personalised-install.md`
    (owner-facing: what goes on the stick, treat it as a key until install, how to revoke the tunnel credential).
  - Evidence:
    - `cargo test` covers schema validation (unknown keys, bad keys, both-or-neither Cloudflare fields, redaction).
    - Personalising the generic ISO changes bytes only inside `VEGCONFIG` (diff of the two ISOs outside it is empty).
    - A recorded wizard session (terminal capture) covering every step, including the GitHub-username key picker against
      a local fixture server, a validation error and recovery, and the final summary; a UX review of it passes.
    - The generic ISO still passes S1–S8; a personalised ISO still boots as installer media.
  - PR: parent `vob/p1/t15-hub-host`.
    - **What:** one generic ISO plus a per-machine config, instead of per-machine builds.
    - **Changed:** `.dockerignore`, `.gitignore`, `Cargo.lock`, `deny.toml`, `crates/veg-common/{Cargo.toml,src/lib.rs,src/validation.rs,src/install_config.rs,src/install_config/tests.rs,tests/fixtures/vegos.toml,tests/fixtures/vegos-fat16.sha256}`, `crates/veg-cli/{Cargo.toml,src/main.rs,src/fat.rs,src/iso.rs,src/iso/github.rs,src/iso/wizard.rs,src/iso/tests.rs}`, `crates/veg-node/src/{init.rs,init/tests.rs}`, `image/{Containerfile,build-live-iso.sh,README.md}`, `xtask/itest/installer/{validate-iso.py,hub-init.sh,suite-s8.sh}`, `scripts/{record-config-wizard.py,verify-personal-iso.py}`, `docs/{personalised-install.md,licenses/webpki-roots.txt,runbooks/hub-bootstrap.md}`, `research/council/beta-conclusion.md`, `plans/beta-phased-plan.md`, `reviews/p1/VOBP1T16*`.
    - **Deviations/additions:** the config partition offset is fixed within each generic ISO and discovered from its checksummed GPT, rather than hard-coded across releases with varying OS/ESP payload sizes. The image builder keeps the full Cargo workspace graph so `--locked` works as shared dependencies grow; it still compiles and ships only the installer and node binaries. Mozilla TLS root data uses CDLA-Permissive-2.0; its permissive licence text ships in the repo and `veg --licenses`. The node bootstrap accepts repeated owner-key files and multiple lines, using shared validation; S8 authenticates both fixture keys across all three boots.
    - **Not changed:** installer behaviour (#VOBP1T17); the web page (#VOBP4T8).
    - **Risks:** secrets on removable media (decision 34 safeguards); partition offset must stay stable across releases.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        G[generic ISO + empty VEGCONFIG] --> P[veg iso personalize]
        T[vegos.toml] --> P
        P --> I[personal ISO: only VEGCONFIG differs]
      ```
  - Opus review: OPUS(#VOBP1T16; `code-review`, `security-review`, `tdd`, `ui-ux-pro-max`; schema strictness, secret handling and redaction, byte-exact personalisation, wizard clarity).
  - Commit: `#VOBP1T16: Add personalised install config and ISO personaliser`

- [ ] #VOBP1T17 **Install and configure headlessly** from `vegos.toml` (founder decision 36).
  - **Locate config:** read VEGCONFIG through the GPT on the whole boot device (as the personaliser's `locate()` does),
    rather than by filesystem label, so optical and virtual-CD boots work without kernel partition devices.
  - **Install target:** with no config, behaviour is unchanged (blank disk only, else abort). With a config:
    `serial` installs to that disk even if it holds data; `rule` matches by bus, size range and model and requires
    `wipe = true`; zero or several matches abort; the boot medium is never a candidate.
  - **Configure:** on the installed system's first boot a oneshot applies the config: hostname and role, owner key, network
    (incl. Wi-Fi through NetworkManager keyfiles), `veg-node init --hub` with the tunnel and Access values for a hub, and the
    pairing secret stored root-only for adoption (Phase 8). It runs once and records a non-secret result in the facts file.
  - **Wipe:** after a successful install the installer zeroes the `VEGCONFIG` partition on the stick (when the medium is
    writable) and verifies it; it never copies the config into logs, the journal or the image.
  - **Headless feedback:** progress and the abort reason on the serial console and screen as today; on failure it powers off.
  - Evidence: `cargo test -p veg-install` covers rule matching (single match, ambiguity, boot medium excluded, `wipe`
    required); config secrets are absent from `journalctl` and from every file outside their root-only destinations.
  - PR: parent `vob/p1/t16-config-media`.
    - **What:** plug in the stick, power on, walk away.
    - **Changed:** `crates/veg-install/**`, `crates/veg-node/**`, `image/rootfs/usr/lib/systemd/system/vegetableos-firstboot.service`,
      `image/checks/*`, `image/README.md`, `reviews/p1/VOBP1T17*`.
    - **Not changed:** the adoption protocol itself (Phase 8); the generic no-config path.
    - **Risks:** wiping the wrong disk (rules are strict and ambiguity aborts); a lost stick before install (revocable credential).
    - **Mermaid:**
      ```mermaid
      flowchart TD
        B[boot personal ISO] --> R{VEGCONFIG present?}
        R -->|no| G[generic: blank disk only]
        R -->|yes| M{target: blank / serial / rule+wipe}
        M -->|exactly one| I[bootc install] --> W[zero VEGCONFIG] --> F[first boot: apply config]
        M -->|none or several| A[abort, power off]
      ```
  - Opus review: OPUS(#VOBP1T17; `code-review`, `security-review`, `tdd`; disk-rule safety, secret handling, first-boot idempotency).
  - Commit: `#VOBP1T17: Install and configure headlessly from vegos.toml`

- [ ] #VOBP1T18 Prove the personalised path in the committed QEMU suite.
  - **S9:** a personalised hub ISO installs with no keyboard to an internal disk that holds data, matched by a `rule` with
    `wipe = true`, while a second data disk is left byte-identical; the node comes up as the configured hub (hostname,
    role, owner key, rendered tunnel config with the origin Access block, tunnel inactive without real credentials).
  - **S10:** an ambiguous rule (two matches) aborts and writes nothing; a `rule` without `wipe = true` is rejected.
  - **S11:** after S9 the stick's `VEGCONFIG` partition is zeroed, and no config secret appears in the journal, logs or image.
  - Evidence: `cargo xtask itest installer` passes S1–S11 from a clean checkout.
  - PR: parent `vob/p1/t17-headless-install`.
    - **What:** evidence that headless installs are safe.
    - **Changed:** `xtask/itest/installer/**`, `xtask/src/itest/installer.rs`, `reviews/p1/VOBP1T18*`.
    - **Not changed:** product code.
    - **Risks:** test fixtures must never use real credentials.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        P[personal ISO] --> S9[S9 rule+wipe install] --> S11[S11 stick wiped, no secrets]
        P --> S10[S10 ambiguity aborts]
      ```
  - Opus review: OPUS(#VOBP1T18; `code-review`, `tdd`, `security-review`; scenario fidelity, no real secrets).
  - Commit: `#VOBP1T18: Test personalised headless installs in QEMU`

- [ ] #VOBP1T19 Turn the personalised stick into **fleet install media** (founder decision 39).
  - **Schema v2** (`veg-common::install_config`, `version = 2`; v1 files keep today's explicit role and the full
    `VEGCONFIG` wipe; S1–S11 otherwise unchanged except the deliberate #VOBP1T18 personalised abort-hint fix; only v2 takes the fleet path): a fleet
    profile (fleet ID, owner keys, network, install rules, naming defaults, optional per-machine overrides keyed by disk
    serial or DMI), a hub block (Cloudflare values from #VOBP1T20 or the wizard), and a fleet join credential
    (256-bit, expiry, use cap) for #VOBP8T1.
  - **Hub claim:** the first machine installed becomes the hub (decision 39). It validates its install target and writability, keeps
    the join verifier and private identity in memory until carried, then, with exclusive access to the config partition,
    erases the hub block and writes the non-secret claim marker (DMI product UUID (when present and not a known placeholder) and target disk serial, plus time) and its public identity key in one
    write, flushes, and verifies both by O_DIRECT read-back, before any later node install is permitted;
    a retry refuses with recovery guidance if either matches; missing or
    incomplete claim metadata aborts. A read-only stick refuses the hub role and aborts; ambiguous or corrupt state aborts. A failed hub
    install after the erase never becomes a node and never restores the hub block: the screen tells the owner to rerun
    `veg cloudflare setup` (rotating the tunnel credential) and personalise again. Personalise prefers writing the device directly
    and warns that a second stick or image copy would also try to become the hub; a hub refuses to start its tunnel if another hub answers for its
    fleet ID. Every later machine installs as a node, pins the hub identity key, and keeps the fleet profile on the stick.
  - **Phase boundary:** in Phase 1 nodes only store the join credential and wait; the join protocol, batch approval, name
    allocation and Revoke remaining uses land in #VOBP8T1 and #VOBP8T2.
  - **Identity and names:** every machine generates its own keys at first boot, except the hub identity key, which the
    installer generates at claim time; nodes store the join credential and fleet
    ID root-only and wait for the hub (#VOBP8T1). The hub allocates `veg-<model>-NN` names unless an override applies.
  - **Wizard and CLI:** `veg iso personalize` asks how many machines and for how long the stick may join machines,
    writes one fleet ISO, and shows that the stick stays sensitive until scrubbed (credential expiry does not erase
    stored secrets); `veg iso scrub` wipes a stick.
  - Evidence: unit tests (v1 compatibility, hub-claim erase and refusal on read-only media, overrides, expiry fields);
    `IT installer` gains **S12**: one personalised fleet ISO installs a hub (hub block erased from the stick) and then a
    node from the same stick, each with distinct keys; the node waits for adoption and never claims the hub role.
    **S12b:** a second hub for the same fleet ID refuses to start its tunnel. **S12c:** after a hub install fails past
    the erase, a retry on that machine stops with the recovery message instead of installing a node. **S12d:** a fake hub
    holding the join credential but not the pinned identity key is rejected by a node. Unit tests cover the uncached
    read-back and its failure, interruption between erase and claim-metadata persistence, and competing claims.
  - PR: parent `vob/p1/t18-itest-personalised`.
    - **What:** one stick for the whole fleet.
    - **Changed:** `crates/veg-common/**` (schema, identity, media and fixtures), `crates/veg-cli/**`, `crates/veg-install/**`,
      `crates/veg-node/**`, `Cargo.lock`, `xtask/src/**`, `xtask/itest/installer/**`,
      `image/rootfs/**` (discovery, firstboot and tunnel units), `image/checks/**`, `docs/personalised-install.md`,
      `research/council/beta-conclusion.md`, `AGENTS.md`, `plans/beta-phased-plan.md`, `reviews/p1/VOBP1T19*`.
    - **Not changed:** the adoption protocol (#VOBP8T1, #VOBP8T2).
    - **Risks:** a failed erase leaving two would-be hubs (verified erase or abort); a lost stick (expiry, use cap,
      Revoke this stick in #VOBP8T2).
    - **Mermaid:**
      ```mermaid
      flowchart TD
        B[boot fleet stick] --> H{hub block on stick?}
        H -->|yes, stick writable| E[erase hub block, verify] --> I1[install as hub]
        H -->|yes, read-only| A[abort: cannot claim hub]
        H -->|no| I2[install as node] --> W[wait for hub, join #VOBP8T1]
      ```
  - Opus review: OPUS(#VOBP1T19; `code-review`, `security-review`, `tdd`; hub-claim atomicity, secret lifetime on the stick, v1 compatibility).
  - Commit: `#VOBP1T19: Install a fleet from one personalised stick`

- [ ] #VOBP1T20 Add **`veg cloudflare setup`** (founder decision 41).
  - **Spike (done, `reviews/p1/VOBP1T20-oauth-spike.md`):** OAuth with S256 PKCE exists but needs a registered client,
    and the Tunnel, Access and DNS-edit scopes are unconfirmed. Founder choice (2026-10-29): token now, OAuth later. The
    command opens a pre-filled API-token template link and accepts a short-lived, zone-scoped user token pasted once
    into a hidden prompt. The founder-present dry run lists the account's OAuth scopes; if they cover the task, OAuth
    becomes a follow-up task.
  - **Then, with that access:** create a locally managed tunnel, proxied DNS records for the UI and SSH hostnames
    (decision 38), and two Access applications whose policy requires the owner's identity and a hardware key; read back
    the team domain and AUD tags; check that an unauthenticated request to each hostname is redirected to Access; write
    the hub block for personalise (0600) and, as the single writer, the workstation SSH entry for the hub jump host (no
    secrets; never a T3 Code target). A pasted token is checked with `/user/tokens/verify` and rejected without a near
    expiry (15 minutes to 48 hours remaining; TTL end date today, or tomorrow late in the day); tunnel and Access permissions are account-level, DNS edit is limited to the one zone. If the identity provider
    cannot enforce a hardware key (Access MFA restricted to security keys), the command stops with an error instead of
    relaxing the policy. The token is held in memory only, and the command ends by linking to where the owner revokes it (self-deletion needs API Tokens Edit, which is not requested). `cloudflared tunnel login` is not used.
  - Evidence: unit tests against a local mock of the Cloudflare API (permissions requested, idempotent reruns, partial
    failure cleanup, no secret on disk except the 0600 hub block); a dry run against the real account only with the
    founder present.
  - PR: parent `vob/p1/t19-fleet-media`.
    - **What:** no hand-copied tunnel JSON or AUD tags.
    - **Changed:** `crates/veg-cli/src/cloudflare/**`, `docs/runbooks/hub-bootstrap.md`, `docs/personalised-install.md`,
      `reviews/p1/VOBP1T20*`.
    - **Not changed:** nodes (they never need Cloudflare, row 18).
    - **Risks:** a powerful credential while it is alive (short life, memory only, revoke link); Access policy errors
      (read-back plus redirect check).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        T[template link, paste short-lived token] --> VF[verify token and expiry]
        VF --> C[create tunnel, DNS, Access apps]
        C --> V[read back AUD, check redirects] --> H[hub block for personalise]
      ```
  - Opus review: OPUS(#VOBP1T20; `code-review`, `security-review`; least privilege, credential lifetime, policy correctness).
  - Commit: `#VOBP1T20: Add Cloudflare setup for the hub`

- [ ] #VOBP1T21 Close the first Phase 1 gate findings (remediation; the first gate run, 2026-10-29: Sol REJECT, Grok
  APPROVE WITH CHANGES; raw outputs in `reviews/p1/gate-run1.*.txt`).
  - **Reused media (Sol, blocking, #VOBP1T19):** a stick that held a larger image can keep that image's config
    partition, with its tunnel credential, beyond the end of a new image. `veg iso personalize --device` finds any
    existing config extent (primary GPT, else the old image's backup GPT) and zeroes and verifies it before writing;
    `veg iso scrub --full` zeroes and verifies the whole device for sticks of unknown history; the docs say a stick
    written by another tool must be scrubbed with `--full` before reuse.
  - **Interrupted fleet handoff (Sol, should-fix, #VOBP1T19):** first-boot cleanup also removes the fleet staging
    files (`fleet.pending`, `hub-identity.pending`) after an interrupted handoff.
  - **v1 wipe read-back (Grok, should-fix, #VOBP1T17):** the single-machine `VEGCONFIG` wipe verifies with the same
    `O_DIRECT` read-back as the fleet claim and fails closed on a block device that cannot do it.
  - Evidence: unit tests (larger-to-smaller image through rewrite, claim and scrub; interrupted fleet handoff; direct
    read-back failure); `mise run check`, `mise run deny`, `cargo xtask image`, `cargo xtask iso`,
    `cargo xtask itest installer` S1–S12 PASS.
  - PR: parent `vob/p1/t20-cloudflare-setup`.
    - **What:** close the gate's media and cleanup findings.
    - **Changed:** `crates/veg-cli/src/iso*`, `crates/veg-common/src/media/**`, `crates/veg-install/**`,
      `crates/veg-node/src/fleet.rs` (discovery waits for a LAN route), `crates/veg-cli/src/cloudflare/tests.rs` (mock
      ignores foreign local connections), `xtask/itest/installer/**`,
      `docs/personalised-install.md`, `plans/beta-phased-plan.md`, `reviews/p1/VOBP1T21*`, `reviews/p1/gate-run1.*`;
      carried-over early-task sign-off fixes: `reviews/p1/early-signoff.opus.txt`, the #VOBP7T3 tag ruleset in the plan,
      `AGENTS.md`'s gate description and `reviews/p1/VOBP1T6.md`'s gate pointer.
    - **Not changed:** schema, Cloudflare setup.
    - **Risks:** a wrong extent zeroes the wrong sectors (only the located config partition, after GPT validation).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D[--device write] --> L{old config extent?}
        L -->|yes| Z[zero + O_DIRECT verify] --> W[write new image]
        L -->|no| W
        S[scrub --full] --> A[zero whole device + verify]
      ```
  - Opus review: OPUS(#VOBP1T21; `code-review`, `security-review`, `tdd`; erasure completeness on reused media).
  - Commit: `#VOBP1T21: Erase old config extents and verify every wipe`
- [ ] #VOBP1T22 Independent AI review gate. The owner is a separate set of `code-reviewer` council agents, **Grok and Fable**, neither of which authored this phase (Sol implemented it and Opus co-authors the commits; founder choice 2026-10-29). Depends on #VOBP1T1–#VOBP1T21.
  - Review:
    - Inspect the complete `vob-p1-foundation` stack diff and its evidence.
    - Confirm each of the twenty-one tasks has a final `CLEAN REVIEW` from Opus in `reviews/p1/`; #VOBP1T1–T5 and
      #VOBP1T7, whose own records end in remediation, need an explicit cumulative Opus sign-off on their remediated state.
    - Check that the phase meets the week-1 milestone in beta-conclusion §5.
  - Exit:
    - All blocking findings are resolved through remediation tasks and PRs above the affected PR.
    - Checks are rerun, and Opus is rerun on every PR that changed.
    - The gate approval is recorded before Phase 2 starts.
  - Evidence: `reviews/p1/gate.md` lists:
    - the reviewers;
    - PR numbers and SHAs;
    - the Opus commands and skills;
    - findings and resolutions;
    - checks rerun;
    - the verdict.
  - PR: top of the stack, review record only.
    - **What:** phase approval.
    - **Changed:** `reviews/p1/gate.md`, `reviews/p1/gate-run2.*`, plus the gate's text-only changes:
      `docs/personalised-install.md`, `docs/runbooks/hub-bootstrap.md`, `plans/beta-phased-plan.md`,
      `reviews/p1/VOBP1T21.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P1 stack T1..T21] --> O[Opus CLEAN per PR]
        O --> G[Grok+Fable council gate]
        G -->|approve| N[Phase 2 base]
      ```
  - Opus review: OPUS(#VOBP1T22; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP1T22: Record independent Phase 1 review`

## Phase 2: Incus, LVM-thin, template, snapshots, containment drill 1 (week 2)

**Completion criteria:**
- A project VM can be created from the template with **no model access**.
- The template carries the agent toolkit tiers from `plans/agent-toolkit.md` (#VOBP2T2–T5), each install
  recorded in `tools.json` and smoke-tested.
- `IT worktree` passes on the btrfs workspace volume (#VOBP2T6, #VOBP2T7).
- Clean and crash-consistent snapshots work, with expiry.
- Restore is passkey-ready. It is CLI-only until phase 4.
- Restore hashes match.
- Containment drill 1 passes: the guest reaches nothing.
- Every PR has a clean Opus review, and the gate has approved the phase.

Stack: `vob-p2-workspaces`  
Base: `master` at the approved Phase 1 tip  
PR order: `vob/p2/t1-pool` -> `vob/p2/t2-template` -> `vob/p2/t3-runtimes` -> `vob/p2/t4-containers-infra` -> `vob/p2/t5-browser-docs-media` -> `vob/p2/t6-workspace-lifecycle` -> `vob/p2/t7-instant-worktrees` -> `vob/p2/t8-snapshots` -> `vob/p2/t9-containment-1` -> `vob/p2/t10-gate-fixes` -> `vob/p2/t11-gate` (PRs #17–#27; the branch names were corrected from the original plan at the gate)

- [ ] #VOBP2T1 In `veg-node`, add an Incus REST client over the unix socket. It provisions an idempotent, Incus-owned LVM-thin volume group on a dedicated SSD partition, with data and metadata reserves. Admission alerts at 80% and refuses new VMs at 85%.
  - Evidence:
    - `RUST` passes, including unit tests for the admission thresholds.
    - `IT pool` passes: the pool is created twice with no change on the second run, and admission is refused at a simulated 85%.
  - PR: bottom PR, targeting `master`.
    - **What:** VM storage and admission.
    - **Changed:** `crates/veg-node/src/{incus.rs,pool.rs,admission.rs}`.
    - **Not changed:** no VMs yet.
    - **Risks:** the Incus socket is never exposed beyond `veg-node`.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        N[veg-node] -->|unix socket| I[Incus API]
        N --> L[LVM-thin VG on SSD part]
        N --> A{pool >= 85%?}
        A -->|yes| R[refuse VM]
      ```
  - Opus review: OPUS(#VOBP2T1; `code-review`, `tdd`; idempotency, thresholds, socket confinement).
  - Commit: `#VOBP2T1: Provision LVM-thin pool and VM admission`

- [ ] #VOBP2T2 Add a versioned Ubuntu 26.04 guest template in `templates/ubuntu-26.04/`, built by `cargo xtask template`, with no network credentials.
  - **Toolkit:** the base system and the **core CLI** tier of `plans/agent-toolkit.md` (T2 rows), at pinned versions with checksums.
  - **Manifest:** a generated `tools.json` lists every tool, its version and its purpose. It is the single source for the `AGENTS.md` tool section (#VOBP4T5) and the smoke test.
  - Evidence:
    - `cargo xtask template` produces an image with a version tag.
    - `IT template` boots the image and runs `--version` for every `tools.json` entry offline.
    - Template size is recorded.
    - Guest updaters are masked/inactive and apt sources are absent.
    - Node SSH generator is masked; installed-system S6 has no AF_VSOCK listener
      or loaded/active sshd-vsock unit, and the guest refuses host-vsock SSH without
      test-only masking. Production networking is still covered by containment drill 1.
  - PR: parent `vob/p2/t1-pool`.
    - **What:** a reproducible guest base.
    - **Changed:** `templates/ubuntu-26.04/**`, `xtask/src/template.rs`, `xtask/itest/template.sh`,
      `image/Containerfile`, `image/rootfs/etc/systemd/system-generators/systemd-ssh-generator`, `image/checks/units.sh`,
      `xtask/itest/installer/inspect.sh`, `image/README.md`, `docs/dev-bench.md`.
    - **Not changed:** no harness installs, which come with recipes in P3 and P5.
    - **Risks:** supply chain. Pin versions and checksums.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        CI[cloud-init + pinned tools] --> X[cargo xtask template]
        X --> IMG[ubuntu-26.04 vN image]
        IMG --> INC[Incus image store]
      ```
  - Opus review: OPUS(#VOBP2T2; `code-review`, `security-review`; pinning and checksums, absence of secrets).
  - Commit: `#VOBP2T2: Add versioned Ubuntu 26.04 guest template`

- [ ] #VOBP2T3 Add the **languages and runtimes** tier of `plans/agent-toolkit.md` (T3 rows) to the template: uv/uvx, mise, Volta, Node.js, pnpm, Bun, Ruff, rustup with Cargo, Clippy, rustfmt and rust-analyzer, the .NET SDK, and sccache (conditional). Pnpm is configured with `package-import-method=clone`, and cargo and uv use reflink-friendly settings.
  - Evidence: `IT template` smoke-tests every new `tools.json` entry offline; template size delta recorded.
  - PR: parent `vob/p2/t2-template`.
    - **What:** language toolchains preinstalled for agents.
    - **Changed:** `templates/ubuntu-26.04/**`, `tools.json` generator.
    - **Not changed:** project-local libraries (listed in `AGENTS.md` only).
    - **Risks:** supply chain of upstream installers; pin versions and checksums, no `curl | sh` without a checksum.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        P[pinned installers + checksums] --> T[template layer: runtimes]
        T --> J[tools.json entries]
        J --> S[offline --version smoke]
      ```
  - Opus review: OPUS(#VOBP2T3; `code-review`, `security-review`; pinning, checksums, manager coexistence of mise and Volta).
  - Commit: `#VOBP2T3: Add language runtimes to the workspace template`
- [ ] #VOBP2T4 Add the **containers, infrastructure and security** tier (T4 rows) to the template:
  - **Containers:** Docker Engine with Compose and Buildx, inside the VM only, with no host socket;
  - **Infrastructure:** Ansible, OpenTofu, Terraform (with a BUSL third-party notice), kubectl, Helm, kubeconform;
  - **Security:** Gitleaks, Trivy, and SOPS/age (conditional).
  - Evidence: smoke tests pass; `docker run hello-world` works from a local image tarball without network; third-party notices are generated.
  - PR: parent `vob/p2/t3-runtimes`.
    - **What:** container and infra tooling for agents.
    - **Changed:** `templates/ubuntu-26.04/**`, `templates/ubuntu-26.04/THIRD_PARTY_NOTICES.md`.
    - **Not changed:** the host has no Docker.
    - **Risks:** licence obligations for redistributed binaries; Docker-in-VM is fine, Docker on the host is forbidden.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D[docker engine in guest] --> C[compose/buildx]
        I[tofu/terraform/ansible/kubectl/helm] --> N[notices]
        S[gitleaks/trivy] --> N
      ```
  - Opus review: OPUS(#VOBP2T4; `code-review`, `security-review`; licences, isolation assumptions).
  - Commit: `#VOBP2T4: Add container, infra and security tools to the template`
- [ ] #VOBP2T5 Add the **browser, documents, media and local AI** tier (T5 rows) to the template: Playwright with Chromium, Poppler, Pandoc, Tesseract, OCRmyPDF, libvips, FFmpeg/ffprobe, LibreOffice headless (conditional) and llama.cpp.
  - Evidence:
    - smoke tests pass;
    - a headless Playwright Chromium test renders a local page;
    - OCRmyPDF processes a sample;
    - the template size total is recorded.
  - PR: parent `vob/p2/t4-containers-infra`.
    - **What:** document, media and browser capabilities for agents.
    - **Changed:** `templates/ubuntu-26.04/**`.
    - **Not changed:** GPU passthrough (out of scope); llama.cpp is CPU-only in workspaces.
    - **Risks:** template size growth, mitigated by thin LVM clones that share blocks.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        B[Playwright + Chromium] --> T[template]
        D[poppler/pandoc/tesseract/ocrmypdf] --> T
        M[libvips/ffmpeg/libreoffice] --> T
        L[llama.cpp CPU] --> T
      ```
  - Opus review: OPUS(#VOBP2T5; `code-review`, `security-review`; sandboxing of Chromium, sizes, licences).
  - Commit: `#VOBP2T5: Add browser, document, media and local AI tools to the template`
- [ ] #VOBP2T6 Add the project workspace lifecycle: `veg workspace create|start|stop|delete`, with one persistent VM per project. **As built:** the node-local entry point is `veg-node workspace create|start|stop|delete <project>` as root, because the `veg` CLI is not shipped on nodes (decision 32); `veg workspace` (and `veg restore`, #VOBP2T8) only hands off to `/usr/bin/veg-node` where it exists, and owner-side control goes through the hub API in Phase 4. Each VM gets a dedicated **btrfs workspace volume** (`zstd:1`, `noatime`; founder decision 30) on its LVM-thin disk. Each VM has no host mounts, no Docker or Incus socket, and sits on a per-node `vegbr-ws` bridge whose nftables policy is **deny all**.
  - **Precondition:** `veg-node` refuses to start a workspace while the node has any AF_VSOCK listener other than Incus's own.
  - Evidence:
    - `RUST` passes.
    - `IT workspace` passes: create, stop, start and delete work, and the VM config has no disk devices with a host-path source.
  - PR: parent `vob/p2/t5-browser-docs-media`.
    - **What:** isolated persistent VMs.
    - **Changed:** `crates/veg-node/src/{workspace.rs,net.rs}`, `crates/veg-cli/src/workspace.rs`.
    - **Not changed:** no egress paths, which come in P3.
    - **Risks:** no host-path disk devices, and the bridge defaults to deny.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        CLI[veg workspace create] --> N[veg-node]
        N --> VM[Incus VM from template]
        VM --- BR[vegbr-ws nft: deny all]
      ```
  - Opus review: OPUS(#VOBP2T6; `code-review`, `security-review`; isolation config, nftables default deny).
  - Commit: `#VOBP2T6: Add isolated project workspace lifecycle`

- [ ] #VOBP2T7 Add **instant worktrees** (founder decision 30).
  - **Guest-local helper:** `veg-guest worktree new <name> [--from <worktree>]` runs **inside the VM** and creates a btrfs subvolume snapshot of a warm worktree inside the workspace volume. Repository, `node_modules`, `target/` and `.venv` are included, and git worktree metadata is fixed up. `veg-guest worktree list|rm` manage the rest. `veg-guest` is a new guest-only crate (`crates/veg-guest`) installed into the template; it holds no credentials and never runs on the host. The host `veg` CLI and the broker gain **no** in-guest execution channel.
  - **MCP:** the in-guest `veg-mcp` (#VOBP4T5) serves `worktree` locally by calling this helper.
  - Evidence:
    - `IT worktree`: a new worktree of a warmed repository appears in under 1 s and builds incrementally.
    - Benchmark against ext4, over clone, worktree and dependency install, recorded with `hyperfine`.
  - PR: parent `vob/p2/t6-workspace-lifecycle`.
    - **What:** parallel agents on one repository without re-installing dependencies.
    - **Changed:** `crates/veg-guest/**` (new guest-only crate), `Cargo.toml` (workspace member), template install in `templates/ubuntu-26.04/**`.
    - **Not changed:** host storage (LVM-thin); the broker and host `veg` CLI (no in-guest exec path).
    - **Risks:** git worktree metadata correctness after snapshot; btrfs space accounting.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        W[warm worktree subvolume] -->|btrfs subvolume snapshot| N[new worktree]
        N --> G[git worktree metadata fix-up]
        G --> A[agent starts with deps + build cache]
      ```
  - Opus review: OPUS(#VOBP2T7; `code-review`, `tdd`; git correctness, snapshot semantics, benchmark honesty).
  - Commit: `#VOBP2T7: Add instant btrfs worktrees`
- [ ] #VOBP2T8 Add snapshots and restore:
  - clean snapshots taken with the VM stopped, kept 7 days;
  - crash-consistent snapshots every 30 minutes, kept 24 hours;
  - `veg restore`, which takes a pre-restore clean snapshot and then rolls back.

  Restore is CLI-only until passkey gating lands in P4.
  - Evidence:
    - `RUST` passes.
    - `IT restore` passes: write files, run `find -delete`, restore, and the file hashes match.
    - Expiry is pruned on schedule.
  - PR: parent `vob/p2/t7-instant-worktrees`.
    - **What:** undo for the local disk.
    - **Changed:** `crates/veg-node/src/snapshot.rs`, `crates/veg-cli/src/restore.rs`.
    - **Not changed:** no external-effect compensation.
    - **Risks:** restore must never run without a pre-snapshot, and retention must be bounded.
    - **Mermaid:**
      ```mermaid
      stateDiagram-v2
        Running --> Stopped: task boundary
        Stopped --> Clean: snapshot (7d)
        Running --> Crash: 30min timer (24h)
        Clean --> Restored: veg restore (pre-snapshot first)
      ```
  - Opus review: OPUS(#VOBP2T8; `code-review`, `tdd`; retention, pre-restore snapshot, honest scope wording in CLI output).
  - Commit: `#VOBP2T8: Add clean and crash snapshots with restore`

- [ ] #VOBP2T9 Add the itest suite `containment-1`. Run as root inside a guest, it asserts that the guest cannot reach the host, the LAN (RFC1918 and CGNAT ranges), metadata addresses, peer VMs or the internet, over IPv4 and IPv6.
  - Evidence:
    - `IT containment-1` passes on the dev VM and on `veg-xps-01`. **As of the Phase 2 gate:** PASS on the dev VM; the `veg-xps-01` run is PENDING hardware (founder decision) and needs a hardware runner with prebuilt, hash-pinned artifacts; its must-prove list is in `reviews/p2/containment-1.md`.
    - Results are recorded in `reviews/p2/containment-1.md`.
  - PR: parent `vob/p2/t8-snapshots`.
    - **What:** the first containment proof.
    - **Changed:** `xtask/itest/{containment-1.sh,containment.py}` (as built, following the sibling suites; #VOBP2T10 adds `containment-channels.py`), `xtask/src/devvm.rs`, `reviews/p2/containment-1.md`.
    - **Not changed:** product code.
    - **Risks:** a false pass caused by DNS failures. The probes must use literal IPs.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        G[root in guest] -.x.- H[host ports]
        G -.x.- L[LAN/CGNAT/metadata]
        G -.x.- P[peer VM]
        G -.x.- I[internet v4/v6]
      ```
  - Opus review: OPUS(#VOBP2T9; `code-review`, `security-review`, `tdd`; probe completeness, false-pass risks).
  - Commit: `#VOBP2T9: Add containment drill 1 suite`

- [ ] #VOBP2T10 Close the containment gaps found by the Phase 2 gate (remediation; gate run 1 approved with changes).
  - **Blocking:** frames to link-local destination MACs (`01:80:c2:00:00:0X`) reached the node's own addresses past the
    fence; a bridge `input` drop, an inet `input` drop and an `arp` `input` drop on the workspace taps (`ws-*`, names
    pinned before start) close it, proven in a guest. Guest-to-host vsock is pinned to decision 44's single exception
    (`security.guestapi=false`) and its scope is proven in `containment-1`.
  - **Should-fix:** restore harness verifies the binaries it stages; the vsock precondition fails closed; frozen-VM
    recovery only for VMs a capture froze, and restore admission/target checks; guest SSH generator masked; `veg-guest`
    provenance; record corrections; template, worktree and restore VM suites rerun at the stack top.
  - Evidence: `RUST`; template built twice; `IT` template, worktree, restore, workspace and containment-1 pass, with the
    link-local and ARP cases red before the fix and blocked after.
  - PR: parent `vob/p2/t9-containment-1`.
  - Opus review: OPUS(#VOBP2T10; `code-review`, `security-review`, `tdd`; fence change, vsock carve-out scope and evidence,
    no false claims).
  - Commit: `#VOBP2T10: Close containment gaps found by the Phase 2 gate`

- [ ] #VOBP2T11 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP2T1–#VOBP2T10.
  - Review:
    - Inspect the complete `vob-p2-workspaces` stack and its evidence.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
    - Check that the phase meets the week-2 milestone: no live agent runs.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p2/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p2/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P2 T1..T10] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 3 base]
      ```
  - Opus review: OPUS(#VOBP2T11; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP2T11: Record independent Phase 2 review`

## Phase 3: Ledger, broker, egress, publisher, live Codex (week 3)

**Completion criteria:**
- The broker is the only path to models. Historical spent-plus-reserved ceiling criteria are superseded by decision 64; workspace usage stays recorded.
- CLIProxyAPI is enabled, or its fallback is recorded.
- Egress allows only the broker and the proxy.
- Publishing is bound to the exact operation, and the workflow guards hold.
- Containment drill 2 passes **before** Codex goes live.
- Every PR is clean under Opus, and the gate has approved the phase.

**Carried from the Phase 2 gate** (`reviews/p2/gate.md`):
- When the broker and proxy exceptions open the bridge chains, test the fence's inet `input`, `forward` and `output`
  rules directly (#VOBP3T4 and containment drill 2).
- After a restore, issue new broker credentials (the marker from #VOBP2T8 is in place); broker bindings must never live
  in a workspace's Incus instance config, which restore rolls back.
- Before the first template upgrade on a node, add a template-upgrade and snapshot-compatibility path: the exact config
  check pins the template version, so a bump makes existing workspaces and snapshots fail verification and restore.
- The 4 GiB workspace volume is small for real projects: add a size option when workspaces start hosting live work.

Stack: `vob-p3-broker`  
Base: `master` at the approved Phase 2 tip  
PR order: `vob/p3/t7-brave` -> `vob/p3/t8-largest-disk` -> `vob/p3/t9-real-hardware` -> `vob/p3/t1-ledger` -> `vob/p3/t2-broker` -> `vob/p3/t3-cliproxy` -> `vob/p3/t4-egress` -> `vob/p3/t5-publisher` -> `vob/p3/t10-pool-partition` -> `vob/p3/t11-bench-fixes` -> `vob/p3/t6-codex-live` -> `vob/p3/t12-gate` (#VOBP3T7–T9 were added after the plan and have no Phase 3 dependencies, so they sit at the bottom; #VOBP3T10 sits below #VOBP3T6 because the hub needs a workspace pool before Codex runs live)

- [ ] #VOBP3T1 Add the ledger in `veg-common::ledger`:
  - per-node SQLite that guests cannot write to;
  - records tagged trusted or untrusted;
  - the schema for tasks, decisions, reservations, approvals, publish bindings, snapshots and Vej scores;
  - a nightly JSONL export.
  - Evidence:
    - `RUST` passes, including schema migration and export round-trip tests.
  - PR: bottom PR, targeting `master`.
    - **What:** the durable record of decisions.
    - **Changed:** `crates/veg-common/src/ledger/**`, `crates/veg-node/src/export.rs`.
    - **Not changed:** no hash chain (deferred to post-beta).
    - **Risks:** file permissions and append-only discipline.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        BR[broker] --> LG[(ledger.sqlite root-only)]
        N[node] --> LG
        LG --> J[nightly JSONL -> workstation]
      ```
  - Opus review: OPUS(#VOBP3T1; `code-review`, `tdd`; schema, permissions, trusted and untrusted tagging).
  - Commit: `#VOBP3T1: Add per-node ledger with JSONL export`

The spending ceiling, reservation, crash-charge and overrun-pause requirements in #VOBP3T2 below are historical and superseded by decision 64. Request safety, authentication, restore barriers and usage recording remain required.

- [ ] #VOBP3T2 Add `veg-broker`. It is an OpenAI-compatible reverse proxy that issues guest-scoped task tokens and routes to the host-only subscription adapter (#VOBP3T3). Decision 47 removed the metered OpenAI key: there is no metered upstream, and models pause when the subscription is unavailable. It enforces a **reservation-based spend cap**: spent plus reserved must stay at or below the ceiling, per task and per day, in dollars and in token/request quotas. Every decision is written to the ledger.
  - Evidence:
    - `RUST` passes, including property tests where concurrent reservations never exceed the ceiling.
    - `IT broker` passes: requests through a stub upstream work, and the cap is honoured across a broker restart.
  - PR: parent `vob/p3/t1-ledger`.
    - **What:** the only path to models.
    - **Changed:** `crates/veg-broker/**`, `image/systemd/veg-broker.service`.
    - **Not changed:** no CLIProxyAPI yet.
    - **Risks:**
      - Reservations stay atomic across a crash.
      - Task tokens are revocable within 5 seconds.
    - **Mermaid:**
      ```mermaid
      sequenceDiagram
        Guest->>Broker: /v1/chat (task token)
        Broker->>Ledger: reserve worst-case
        alt within ceiling
          Broker->>OpenAI: forward + host key
          Broker->>Ledger: settle actual
        else over
          Broker-->>Guest: 429 paused
        end
      ```
  - Opus review: OPUS(#VOBP3T2; `code-review`, `security-review`, `tdd`; atomicity, concurrency, token scoping, key confinement).
  - Commit: `#VOBP3T2: Add model broker with reservation spend cap`

- [ ] #VOBP3T3 Check OpenAI's terms for proxying a ChatGPT subscription and record the outcome in `docs/decisions/openai-terms.md`. Add CLIProxyAPI as a pinned, host-only podman quadlet with its management API disabled, reachable only by the broker, with an owner device-code login on the hub. Per decision 47 there is no metered fallback: when the subscription is unavailable, the broker returns an explicit "models paused" error.
  - Evidence:
    - The decision record cites OpenAI's terms and the founder's accepted risk (decision 47).
    - `IT broker-route` passes for the subscription route, and the paused route contacts no upstream.
    - A port scan from a guest shows CLIProxyAPI unreachable.
  - PR: parent `vob/p3/t2-broker`.
    - **What:** connecting the ChatGPT subscription.
    - **Changed:** `deploy/cliproxyapi/*`, `crates/veg-broker/src/route.rs`, `docs/decisions/openai-terms.md`, decision 47.
    - **Not changed:** no other providers, no metered key.
    - **Risks:**
      - Terms compliance (accepted by the founder).
      - The management API must stay off.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        B[broker route] -->|subscription| C[CLIProxyAPI host-only]
        B -->|unavailable| P[503 models paused]
        C --> OAI[OpenAI]
      ```
  - Opus review: OPUS(#VOBP3T3; `code-review`, `security-review`; terms evidence, exposure of CLIProxyAPI, paused routing).
  - Commit: `#VOBP3T3: Route the subscription through host-only CLIProxyAPI`

- [ ] #VOBP3T4 Add egress control. smokescreen runs with a per-template allowlist. nftables on `vegbr-ws` permits only the broker and smokescreen ports on the host. `request_egress` creates a pending approval in the ledger; it cannot be approved yet, because approvals arrive in P4.
  - Evidence:
    - `RUST` passes.
    - `IT egress` passes: allowlisted hosts succeed, everything else fails, and direct sockets are blocked.
  - PR: parent `vob/p3/t3-cliproxy`.
    - **What:** the default-deny network fence.
    - **Changed:** `crates/veg-node/src/net.rs`, `deploy/smokescreen/*`, `crates/veg-broker/src/egress.rs`.
    - **Not changed:** approval UX.
    - **Risks:** IPv6 and DNS bypasses; disclose that data can still be uploaded to an allowed host.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        G[guest] -->|allowed| BR[broker]
        G -->|CONNECT| SM[smokescreen allowlist]
        SM --> NET[allowed hosts]
        G -.x.- OTHER[anything else]
      ```
  - Opus review: OPUS(#VOBP3T4; `code-review`, `security-review`; nftables and IPv6 coverage, allowlist enforcement).
  - Commit: `#VOBP3T4: Enforce broker-and-proxy-only egress`

- [ ] #VOBP3T5 Add `veg-publisher`:
  - a host-side git remote for guests;
  - pushes to GitHub with a GitHub App token held only on the host;
  - each push bound to repo, branch, expected head SHA and payload digest;
  - `agent/<task>` branches pre-authorised, with replay rejection;
  - a **workflow-path guard**: `.github/workflows/**`, `.github/actions/**` and action refs need a passkey;
  - a **repo workflow-permission check** that refuses repos whose `master` workflows violate row 11.
  - Evidence:
    - `RUST` passes.
    - `IT publish` passes. Pushes are rejected for `master`, another task's branch, a wrong SHA, a replayed approval, and a workflow-path diff.
  - PR: parent `vob/p3/t4-egress`.
    - **What:** git publishing that agents cannot escalate.
    - **Changed:** `crates/veg-publisher/**`, `image/systemd/veg-publisher.service`.
    - **Not changed:** passkey approval itself, which comes in P4. Non-pre-authorised pushes stay pending until then.
    - **Risks:** binding correctness and parsing the workflow permissions.
    - **Mermaid:**
      ```mermaid
      flowchart TD
        G[guest git push] --> HR[host remote]
        HR --> P{binding + guards}
        P -->|agent/task, no workflow paths, repo compliant| GH[GitHub via App]
        P -->|else| PEND[pending owner approval]
      ```
  - Opus review: OPUS(#VOBP3T5; `code-review`, `security-review`, `tdd`; binding, replay, workflow escalation, App token confinement).
  - Commit: `#VOBP3T5: Add bound host publisher with workflow guards`

- [ ] #VOBP3T6 Add the itest suite `containment-2`: the guest reaches only the broker and proxy. Install Codex into the template, with a broker provider config and no keys. **Codex goes live only after `containment-2` passes**, and runs one real-repo task end to end through the broker and publisher.
  - Evidence:
    - `IT containment-2` passes on `veg-xps-01`.
    - The live Codex task is recorded in `reviews/p3/codex-live.md`, including ledger rows and the published `agent/<task>` branch.
  - PR: parent `vob/p3/t5-publisher`.
    - **What:** the first live agent.
    - **Changed:** `templates/ubuntu-26.04/codex.yaml`, `xtask/src/itest/containment2.rs`, `reviews/p3/*`.
    - **Not changed:** catalog formalisation (P5).
    - **Risks:** Codex config must not fall back to `api.openai.com` directly.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D2[containment-2 PASS] --> GO[enable Codex]
        GO --> CX[Codex in VM] --> BR[broker] --> OAI[OpenAI]
        CX --> PUB[publisher] --> GH[agent/task branch]
      ```
  - Opus review: OPUS(#VOBP3T6; `code-review`, `security-review`; ordering gate, absence of direct-provider fallback).
  - Commit: `#VOBP3T6: Gate live Codex on containment drill 2`

- [ ] #VOBP3T7 Replace Google's Chrome for Testing and chrome-headless-shell in the workspace template with **headless Brave** (decision 45; Phase 2 gate run 2, F2). Added after the plan; it has no Phase 3 dependencies and sits at the bottom of the stack.
  - Pinned Brave release from Brave's signed packages, hash-locked and installed offline; Playwright keeps working for any copy through the #VOBP2T5 launchers and AppArmor profile, with the sandbox always on; Brave's online features off by managed policy.
  - Evidence: template built twice with identical `tools.json` and notices; `IT` template (Playwright renders through Brave from the global and a project-local package; sandbox and red checks; no outside connect attempts under `strace`), workspace and worktree pass.
  - PR: base `master`.
  - Opus review: OPUS(#VOBP3T7; `code-review`, `security-review`; sandbox and launcher parity, policy hardening, licences, no network).
  - Commit: `#VOBP3T7: Replace Chrome for Testing with headless Brave`

- [ ] #VOBP3T8 Add a **largest internal SSD** install target to personalised media (decision 46), so `veg-xps-01` and later machines install without the owner naming a disk serial.
  - Schema, selection, wizard option with the `ERASE` gate, `veg iso inspect`, and docs; works for single-machine and fleet media.
  - Evidence: `RUST`; image and ISO build; `IT installer` passes every existing scenario plus the new ones (largest internal SSD chosen over a larger USB disk and a larger rotational disk, others byte-unchanged; tie aborts with no write; fleet stick).
  - PR: parent `vob/p3/t7-brave`.
  - Opus review: OPUS(#VOBP3T8; `code-review`, `security-review`, `tdd`; disk-selection safety, abort paths, schema compatibility, docs).
  - Commit: `#VOBP3T8: Add a largest-internal-SSD install target`

- [ ] #VOBP3T9 Make the node image work on real laptops (found by the first `veg-xps-01` install, 2026-10-31).
  - **Wi-Fi:** the image lacked NetworkManager's Wi-Fi plugin, `wpa_supplicant`, regulatory data and Wi-Fi firmware, so a personalised Wi-Fi config could never connect. Add them, with an image check.
  - **Console:** the login banner reads "VegetableOS (based on Fedora Linux 44)", and the non-secret SSH overview (now with a Network section: state, LAN addresses, Wi-Fi) is shown above the console login prompt and refreshed every minute and on network changes, so an owner at the machine sees first-boot and network status.
  - **RAID-mode storage:** the live initramfs explicitly includes Intel `vmd` (newer "RAID On" platforms), the installed initramfs is checked for it, and when disk selection fails while a non-VMD RAID-class controller is present, the installer explains that older Intel RST NVMe remapping is unsupported by Linux and the firmware should use AHCI.
  - Evidence: `RUST`; image and ISO build with the new checks; `IT installer` passes; the founder's `veg-xps-01` reinstalls over Wi-Fi and shows its status on the console.
  - PR: parent `vob/p3/t8-largest-disk`.
  - Opus review: OPUS(#VOBP3T9; `code-review`, `security-review`; package additions, console exposure of non-secret facts, agetty escaping, VMD honesty).
  - Commit: `#VOBP3T9: Make the node image work on real laptops`

- [ ] #VOBP3T10 Reserve a workspace pool partition at install (found by the first `veg-xps-01` install, 2026-10-31; decision 48).
  - The installer gives the OS a 100 GiB root and leaves the rest of the target disk as one blank Linux LVM GPT partition labelled `vegetableos-pool`, when the disk is at least root + 67 GiB (167 GiB by default); smaller disks install whole-disk and say there is no pool. `vegos.toml` v1, v2 and fleet machine overrides gain an optional, strictly validated storage setting. `veg-node pool ensure` finds the partition on the running root disk by exact label and type, with no device argument, after stable-identity, blankness and busy checks. Existing whole-disk installs are not repartitioned.
  - Evidence: `RUST`; image and ISO build; `IT installer` passes all scenarios including the two new pool scenarios (S18 pool created on the installed node and a second `ensure` unchanged; S19 no-pool disk).
  - PR: parent `vob/p3/t5-publisher`.
  - Opus review: OPUS(#VOBP3T10; `code-review`, `security-review`, `tdd`; GPT append safety, disk identity, no data loss on non-target disks, pool discovery).
  - Commit: `#VOBP3T10: Reserve a workspace pool partition at install`

- [ ] #VOBP3T11 Fix what the Phase 3 bench run found (2026-11-01). Running the image build and `IT egress`, `IT workspace`, `IT containment-1` and `IT restore` on the ProBook against an ISO built from the stack found two image-build bugs, one guest-networking bug and three stale test fixtures:
  - **Image:** the build context omitted `deploy/cliproxyapi` and `deploy/smokescreen` (`.dockerignore`), and Skopeo rejects a source with both a tag and a digest (the CLIProxyAPI base image keeps only its digest pin).
  - **Guest networking:** cloud-init's earlier DHCP definition overrode the workspace's static netplan; cloud-init network regeneration is disabled and its file removed before the static address is applied.
  - **Egress policy:** the image shipped the proxy policy for template 2.6.0 while workspaces are created from 3.0.0, so every proxied CONNECT was refused; the policy is renamed, a test ties its file name to the workspace template, and the egress suite checks the shipped file exists before writing its test hosts.
  - **Fixtures:** the egress fixture uses `nsenter` (with SELinux enforcing) instead of `ip netns exec` and follows the template's version for its policy file; the workspace suite expects the Phase 3 fence refusal; the containment observers bracket the Phase 3 inet fence priority (0) instead of Phase 2's (-300).
  - Evidence: on the ProBook, the image and ISO build, and `IT egress`, `IT workspace`, `IT containment-1` and `IT restore` passed against an ISO built from the bench fixes on `b2d32c8` (bench run 1); `IT pool` and `IT egress` then pass on an ISO built from the final tree, which also ships the egress policy for the 3.0.0 template (bench run 2). Both are recorded in `reviews/p3/VOBP3T11.md`.
  - PR: parent `vob/p3/t10-pool-partition`.
  - Opus review: OPUS(#VOBP3T11; `code-review`, `security-review`; each fix is minimal and correct, no fence weakened, fixtures still fail on a real breach).
  - Commit: `#VOBP3T11: Fix the Phase 3 bench findings`

- [ ] #VOBP3T12 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP3T1–#VOBP3T11.
  - Review:
    - Inspect the full stack, with a security focus on the broker, egress and publisher.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
  - Exit: blocking findings are resolved, checks are rerun, Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p3/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p3/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P3 T1..T11] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 4 base]
      ```
  - Opus review: OPUS(#VOBP3T12; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP3T12: Record independent Phase 3 review`

## Phase 4: Hub v0, owner authorisation and UI v0 (week 4)

**Completion criteria:**
- The passkey owner plane works from end to end. Nodes verify the passkey key pinned at bootstrap for the first node, plus `rpIdHash`, the exact origin, the operation digest, a single-use ID and expiry.
- The UI shows the canonical action computed by the node.
- Panic and thaw work.
- Templates are passkey-gated.
- The in-guest MCP and AGENTS.md are live.
- Kill test 1 is evaluated.
- Every PR is clean under Opus, and the gate has approved the phase.

Stack: `vob-p4-owner-plane`  
Base: `master` at the approved Phase 3 tip  
PR order: `vob/p4/t1-roles` -> `vob/p4/t2-webauthn` -> `vob/p4/t3-hub-api` -> `vob/p4/t4-ui` -> `vob/p4/t5-guest-mcp` -> `vob/p4/t6-tunnel` -> `vob/p4/t7-killtest1` -> `vob/p4/t8-web-configurator` -> `vob/p4/t9-t3-access` -> `vob/p4/t10-bench-fixes` -> `vob/p4/t11-gate`

- [ ] #VOBP4T1 Add role separation. `veg-hub` serves a node API over mutual TLS, where a node credential may only submit telemetry and requests for its own node. Owner routes live on a separate listener. The first node's hub enrols its own node locally.
  - Evidence:
    - `RUST` passes, with authz unit tests: a node credential calling owner routes or another node's routes is rejected.
  - PR: bottom PR, targeting `master`.
    - **What:** the node/owner trust boundary.
    - **Changed:** `crates/veg-hub/src/{nodeapi.rs,authz.rs}`, `crates/veg-common/src/tls.rs`.
    - **Not changed:** adoption of other nodes (P8).
    - **Risks:** authz matrix completeness.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        NC[node cred mTLS] --> NA[node API: own telemetry/requests]
        NC -.x.- OR[owner routes]
        OW[owner] --> OL[owner listener]
      ```
  - Opus review: OPUS(#VOBP4T1; `code-review`, `security-review`, `tdd`; authz matrix, mutual TLS configuration).
  - Commit: `#VOBP4T1: Separate node and owner authorisation`

- [ ] #VOBP4T2 Add owner authorisation in `veg-common::authz`. WebAuthn registration uses an RP ID set to the **exact PWA hostname**. Each node verifies assertions itself with `webauthn-rs`: pinned owner key, `rpIdHash`, exact `clientDataJSON.origin`, operation digest, single-use ID and expiry. Wired into restore, workspace-specific expiring egress grants, and exact-digest publish through node-local approval commands. The Phase 3 wiring follow-up is complete: break-glass audit (decision 49) now writes a trusted per-node ledger Decision before restore, retaining the fsynced file and journal. Keep this task unticked until independent review.
  - Evidence:
    - `RUST` passes, with negative tests rejecting:
      - a wrong origin;
      - a parent-domain RP;
      - a replay;
      - an expired assertion;
      - a digest mismatch;
      - an unpinned key.
  - PR: parent `vob/p4/t1-roles`.
    - **What:** cryptographic owner approval that a hub or guest cannot forge.
    - **Changed:** `crates/veg-common/src/authz/**`, `crates/veg-node/src/approve.rs`.
    - **Not changed:** UI (T4).
    - **Risks:** misusing WebAuthn libraries, and canonicalising the digest.
    - **Mermaid:**
      ```mermaid
      sequenceDiagram
        Node->>Hub: pending op (canonical digest)
        Hub->>PWA: render node canonical action
        PWA->>Owner: passkey (rpId=exact host)
        PWA->>Hub: assertion
        Hub->>Node: relay
        Node->>Node: verify key, rpIdHash, origin, digest, nonce, expiry
      ```
  - Opus review: OPUS(#VOBP4T2; `code-review`, `security-review`, `tdd`; WebAuthn verification completeness, digest canonicalisation, replay protection).
  - Commit: `#VOBP4T2: Add node-verified WebAuthn owner authorisation`

- [ ] #VOBP4T3 Add the hub API and its OpenAPI spec. It covers:
  - the approvals and change-set queue;
  - templates (edited only with a passkey);
  - panic, per node or fleet-wide (one-way);
  - thaw (passkey);
  - completion summaries;
  - task listing.
  - Evidence:
    - `RUST` passes.
    - The OpenAPI spec is generated and checked in.
    - `IT owner-plane` passes: panic freezes VMs, drops egress and revokes tokens, and thaw needs a passkey.
  - PR: parent `vob/p4/t2-webauthn`.
    - **What:** the owner control surface.
    - **Changed:** `crates/veg-hub/src/{api/**,openapi.rs}`, `crates/veg-node/src/panic.rs`.
    - **Not changed:** the fleet MCP (P5).
    - **Risks:** a panic path that can fail open. The panic freeze must take the node's workspace lock so it serialises
      with snapshot capture, whose resume would otherwise undo a freeze landing in its window (#VOBP2T10).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        UI[PWA] --> API[hub API]
        API --> Q[approval queue]
        API -->|panic| N[node: freeze, drop egress, revoke]
        API -->|thaw + passkey| N
      ```
  - Opus review: OPUS(#VOBP4T3; `code-review`, `security-review`, `tdd`; panic semantics, template gating, API contract).
  - Commit: `#VOBP4T3: Add hub API for approvals, templates and panic`

- [ ] #VOBP4T4 Add UI v0: a React, Vite and TanStack PWA with **shadcn/ui** (deferred here from #VOBP1T2: `components.json`, the `cn` utility, path aliases), served statically by the hub, with types generated from OpenAPI. It covers passkey registration and sign-in, the approval screen showing the node's canonical action (with any assistant text labelled untrusted), templates, panic and thaw. The garden vocabulary appears in the UI only.
  - Evidence:
    - `UI` passes, with component tests for the approval screen.
    - shadcn/ui is initialised (`components.json`, `cn` utility, aliases) and used for the approval screen.
    - A manual passkey flow on the phone is recorded.
  - PR: parent `vob/p4/t3-hub-api`.
    - **What:** Canopy v0.
    - **Changed:** `apps/apps/ui/src/**`, `crates/veg-hub/src/static.rs`.
    - **Not changed:** monitoring and the assistant (later phases).
    - **Risks:**
      - XSS on the approval screen.
      - Using the canonical text, not text from the hub.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        HUB[veg-hub static] --> SPA[React+TanStack PWA]
        SPA -->|openapi client| API[hub API]
        SPA --> PK[navigator.credentials]
      ```
  - Opus review: OPUS(#VOBP4T4; `code-review`, `security-review`, `ui-ux-pro-max`, `design:accessibility-review`; approval-screen integrity, XSS, accessibility).
  - Commit: `#VOBP4T4: Add Canopy PWA v0 with passkey approvals`

- [ ] #VOBP4T5 Add the **system-level tenant MCP** as one in-guest stdio server, `veg-guest mcp` (registered as `veg-mcp`), with eight tools. `worktree` runs locally through the #VOBP2T7 helper. `status`, `checkpoint`, `request_egress`, `request_publish`, `ask_owner`, `budget` and `metrics` are forwarded to the broker's tenant endpoint over the guest's only permitted path, scoped by the task token; the broker never executes anything inside the guest. `metrics` returns **only the calling workspace's** CPU, memory, disk and network usage, read by the node agent from that instance's Incus state; #VOBP5T4 later backs it with rollups. It never exposes other VMs, the node or the pool. It is **pre-registered automatically** in every agent configuration in each VM (Codex `config.toml`, OpenCode, generic MCP JSON). Add an `AGENTS.md` generator, symlinked as `CLAUDE.md` and containing no authorisation material, that lists the tenant MCP, the **tool inventory** from `tools.json`, and the **preferred libraries** from `plans/agent-toolkit.md`.
  - Evidence:
    - `RUST` passes.
    - `IT guest-mcp` passes: Codex and OpenCode each list all eight tools from the pre-registered `veg-mcp`, `worktree` creates a worktree locally, `metrics` returns the calling workspace's usage while a request naming another workspace is refused, and `request_publish` records an untrusted request without creating an approval.
  - PR: parent `vob/p4/t4-ui`.
    - **What:** the agent's front door.
    - **Changed:** `crates/veg-guest/src/mcp.rs`, `crates/veg-broker/src/tenant.rs` (broker-side tenant endpoint), `crates/veg-node/src/metrics.rs` (own-instance Incus state for the broker; extended in #VOBP5T4), `templates/ubuntu-26.04/agents-md.rs.tmpl`, and the template's agent configuration generators (Codex `config.toml`, OpenCode config, generic MCP JSON).
    - **Not changed:** the fleet MCP.
    - **Risks:** tool scoping by task token.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        AG[agent in VM] -->|stdio| VM[veg-mcp in guest: 8 tools]
        VM -->|worktree, local| WT[veg-guest worktree]
        VM -->|7 tools + task token| BR[broker tenant endpoint]
        BR --> PEND[pending approvals]
        BR -->|metrics, own workspace| NA[node agent: own instance Incus state]
        AGM[AGENTS.md] --> AG
      ```
  - Opus review: OPUS(#VOBP4T5; `code-review`, `security-review`; tenant scoping, absence of fleet capabilities).
  - Follow-up before live task start (owned by #VOBP5T8): provision the revocable `VEG_TASK_TOKEN` handle into the guest agent process environment, refresh it after restore and revoke it on stop/panic. Task start does not deliver it yet; registrations explicitly pass the variable but cannot create it. Codex uses `env_vars`, OpenCode uses `{env:VEG_TASK_TOKEN}`, and generic MCP clients supporting environment substitution use `${VEG_TASK_TOKEN}`. Verify full-client discovery and token delivery on the bench.
  - Commit: `#VOBP4T5: Add tenant MCP and generated AGENTS.md`

- [ ] #VOBP4T6 Publish the UI and owner API through `cloudflared` behind Access on `vegos.lodekennes.com` (decision 38). Configure the WebAuthn RP as that exact host. Write Access policy-as-docs in `deploy/cloudflared/fleet.yml`.
  - Evidence:
    - The PWA is reachable from the phone only after Access sign-in.
    - A passkey registered on that host verifies on the node.
    - Requests without Access are rejected; a curl transcript is recorded.
  - PR: parent `vob/p4/t5-guest-mcp`.
    - **What:** remote access for the owner.
    - **Changed:** `deploy/cloudflared/fleet.yml`, `docs/runbooks/access.md`.
    - **Not changed:** the guest domain (P5).
    - **Risks:**
      - Hostname and RP mismatch.
      - Access misconfiguration.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        PH[phone] --> AC[Cloudflare Access] --> TUN[cloudflared] --> HUB[veg-hub owner listener]
      ```
  - Opus review: OPUS(#VOBP4T6; `code-review`, `security-review`; Access coverage, RP ID exactness).
  - Commit: `#VOBP4T6: Publish Canopy behind Cloudflare Access`

- [ ] #VOBP4T7 Evaluate **kill test 1**: tally the share of effort spent on host enablement so far, and record the decision (continue, or switch to Ubuntu plus a `.deb`) in `reviews/p4/kill-test-1.md`.
  - Evidence: a decision record with the effort breakdown and the founder's sign-off.
  - PR: parent `vob/p4/t6-tunnel`.
    - **What:** a pre-registered pivot check.
    - **Changed:** `reviews/p4/kill-test-1.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        E[effort tally] --> D{host > 1/3?}
        D -->|yes| U[Ubuntu .deb fallback]
        D -->|no| C[continue bootc]
      ```
  - Opus review: OPUS(#VOBP4T7; `code-review`; evidence sufficiency).
  - Commit: `#VOBP4T7: Record kill test 1 evaluation`

- [ ] #VOBP4T8 Add the **web configurator** (founder decision 35): a static page on the public site that asks for every
  `vegos.toml` field, explains each one (including headless installs and the internal-disk rule), downloads the published
  generic ISO, verifies its checksum and signature, and writes the config into `VEGCONFIG` **entirely in the browser**
  (nothing is uploaded; no analytics on the page). It produces the same bytes as `veg iso personalize` for the same input,
  including fleet profiles (decision 39). It never calls Cloudflare: it imports the hub block produced by
  `veg cloudflare setup`.
  - Evidence:
    - Byte-identical output with the CLI for the same `vegos.toml` (test vectors shared with #VOBP1T16).
    - A network capture of the page shows only static asset and ISO downloads, no upload.
    - Accessibility check passes; the stick-is-a-key warning is shown before download.
  - PR: parent `vob/p4/t7-killtest1`.
    - **What:** the easy path for owners who prefer a browser.
    - **Changed:** `apps/configurator/**` (or a route in `apps/ui`), `packages/install-config` (shared schema), `docs/personalised-install.md`.
    - **Not changed:** the CLI and the ISO format.
    - **Risks:** a compromised page could exfiltrate secrets (static hosting, Subresource Integrity, CSP with `connect-src` limited to the ISO origin).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        F[form in browser] --> V[validate vegos.toml] --> D[download + verify generic ISO]
        D --> W[write VEGCONFIG in browser] --> O[personal ISO saved locally]
      ```
  - Opus review: OPUS(#VOBP4T8; `code-review`, `security-review`, `ui-ux-pro-max`, `design:accessibility-review`; no exfiltration path, CLI parity, clarity).
  - Commit: `#VOBP4T8: Add the in-browser install configurator`

- [ ] #VOBP4T9 Add **T3 Code remote access to workspace VMs** (founder decision 37): a per-workspace SSH target reached with
  `cloudflared access ssh` through the hub as jump host, the T3 Code runtime prerequisites in the workspace template
  (Node 24, curl, tar and sha256sum already ship), and `veg workspace ssh-config` that prints the owner's
  SSH stanza using the node's actual reserved address. **Parent decision (2026-11-01):** VegetableOS does not
  ship, bake, pin or redistribute the T3 runtime. The owner's desktop installs its own runtime in
  `~/.t3/runtime` through the proxy only after #VOBP4T2 passkey approval of release hosts (`github.com` and
  the observed redirect `release-assets.githubusercontent.com`). This is owner-chosen third-party software,
  like a workspace package install; the Apache-compatible rule for VegetableOS code/dependencies is not
  engaged. The observed proprietary bundled Cursor SDK terms are the owner's concern. Decision 51 allows
  only guest-local SSH pairing state; T3 Connect/account/cloud/provider credentials stay forbidden.
  **Superseded for SSH-mode runtime delivery by #VOBP9T63 (2026-11-05) and its decision-52 clarification:**
  the owner-triggered CLI now fetches a pinned, hash-verified upstream runtime on the owner's computer
  and transfers it over SSH without guest download grants; the historical no-pin and guest-download
  approval instructions above no longer apply to this flow. No archive is baked or redistributed.
  **As built:** hub-local jump-only principal, exact workspace TCP-22 nft exception and guest SSH policy;
  lifecycle refresh, validators, CLI/unit tests and `cargo xtask itest t3-access` are implemented.
  Keep unticked pending ProBook itest, real owner desktop/Access evidence and independent review.
  Phase 8 must provide authenticated hub-to-node transport for overlapping node-local subnets.
  See `docs/runbooks/t3-code.md` for pinned upstream findings and operational steps.
  - Evidence:
    - T3 Code opens a session in a workspace VM from the workstation through Access and the hub jump host.
    - No credential other than decision-51 guest-local T3 pairing state is present in the guest (scan); Codex inside reaches models only through the broker.
    - The host runs no T3 Code runtime and no agent.
  - PR: parent `vob/p4/t8-web-configurator`.
    - **What:** use T3 Code against the fleet's workspaces.
    - **Changed:** `crates/veg-node/src/{t3_access,init,workspace,net}.rs`, `crates/veg-cli/src/workspace.rs`, `templates/ubuntu-26.04/**`, `docs/runbooks/t3-code.md`.
    - **Not changed:** host access (needs its own decision).
    - **Risks:** inbound SSH widening guest exposure (owner key only, via the hub; guest egress rules unchanged).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        T3[T3 Code on workstation] -->|cloudflared access ssh| A[Access] --> H[hub jump host] --> W[workspace VM sshd]
        W --> C[Codex via broker]
      ```
  - Opus review: OPUS(#VOBP4T9; `code-review`, `security-review`; invariant 2 and 4 compliance, jump-host scoping).
  - Commit: `#VOBP4T9: Add T3 Code remote access to workspace VMs`

- [ ] #VOBP4T10 Fix the Phase 4 bench findings (added by the Phase 4 gate, finding H1). Squash the ProBook `bench:` fixes that touch Phase 4 product code: the hub returns node control output without passing pipe descriptors through PID 1 (SELinux broke every owner route that reaches the node, including panic), the tenant control socket is not bind-mounted into the broker, tmpfiles creates the private node state, the image build gets its vendored-OpenSSL tools and UI build context, the image ships the T3 Code provisioning script, and T3 access resolves Fedora's `/var/roothome`.
  - Evidence: `mise run check` passes; bench runs 2 and 3 passed the affected suites with these fixes (`reviews/p4/VOBP4T10.md`); the suites on this exact tree follow the ProBook disk cleanup.
  - PR: parent `vob/p4/t9-t3-access`.
    - **What:** Phase 4 works on the real SELinux image.
    - **Changed:** `crates/veg-hub/{Cargo.toml,src/api/mod.rs}`, `crates/veg-node/src/t3_access.rs`, `image/{Containerfile,checks/cliproxyapi.sh,checks/units.sh}`, `image/rootfs/usr/lib/systemd/system/veg-broker.service`, `image/rootfs/usr/lib/tmpfiles.d/vegetableos.conf`, `.dockerignore`, `xtask/itest/{owner-plane,guest-mcp}.sh`.
    - **Not changed:** the harness-only bench commits (#VOBP5T6).
    - **Risks:** a sandbox change that widens access; each one narrows or keeps it.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        H[hub owner route] --> R[systemd-run veg-node control]
        R --> F[result file in root-only dir]
        F --> H
      ```
  - Opus review: OPUS(#VOBP4T10; `code-review`, `security-review`; no weakened assertion, minimal sandbox changes).
  - Commit: `#VOBP4T10: Fix the Phase 4 bench findings`

- [ ] #VOBP4T11 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP4T1–#VOBP4T10.
  - Review:
    - Inspect the full owner-plane stack. The security focus is the WebAuthn and authz matrix, panic, and the integrity of the approval screen.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p4/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p4/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P4 T1..T10] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 5 base]
      ```
  - Opus review: OPUS(#VOBP4T11; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP4T11: Record independent Phase 4 review`

## Phase 5: Fleet MCP, catalog, Rakazo, monitoring, Web Push, dogfood start (week 5)

**Completion criteria:**
- The fleet MCP serves the owner's harnesses, with `start_task` limited to templates.
- The catalog verifies recipes, and Codex and Rakazo install from it.
- Rakazo runs on the guest domain under the bypass exception, and its app is signed in.
- Monitoring and alerts are live.
- Daily dogfooding has started.
- Every PR is clean under Opus, and the gate has approved the phase.

Stack: `vob-p5-p9-integrated` (Phase 5 segment; actual delivered task order below)  
Base: `master` at the approved Phase 4 tip  
PR order: `vob/p5/t1-fleet-mcp` -> `vob/p5/t2-catalog` -> `vob/p5/t3-rakazo` -> `vob/p5/t4-monitoring` -> `vob/p5/t5-webpush` -> `vob/p5/t6-bench-fixes` -> `vob/p5/t7-workspace-size` -> `vob/p5/t8-token-reissue` -> `vob/p5/t9-ledger-export` -> `vob/p5/t10-cloudflare-resume` -> `vob/p5/t14-bench4-fixes` -> `vob/p5/t16-auto-setup` -> `vob/p5/t18-release-storage`

Stack notes: see the [Phase 9 delivery stack](#phase-9-soak-drills-attention-routing-week-9).

- [ ] #VOBP5T1 Add the fleet MCP on the hub. Every tool takes a `node` argument. The tools are `nodes`, `status`, `list_tasks`, `start_task` (template only), `stop_task`, `checkpoint`, `ledger_query`, `metrics` (stub) and `panic`. It has no approve, budget, policy, restore or thaw capability. Clients authenticate with an Access service token plus a per-client bearer token.
  - Evidence:
    - `RUST` passes.
    - `IT fleet-mcp` passes: Claude Code and Codex on the workstation list the tools and start a task from a template.
    - Forbidden operations are absent from the tool list, and calls to them are rejected.
  - PR: bottom PR, targeting `master`.
    - **What:** one MCP endpoint for the whole fleet.
    - **Changed:** `crates/veg-hub/src/fleet_mcp/**`, `deploy/cloudflared/fleet.yml`.
    - **Not changed:** `install_recipe`, `add_skill` and `propose_change`, which arrive in P6 with change sets.
    - **Risks:** capability leakage and token scoping.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        WS[workstation harness] -->|Access svc token + bearer| MCP[fleet MCP]
        MCP --> N1[node: start_task template]
        MCP -.x.- APPROVE[approve/budget/restore/thaw]
      ```
  - Opus review: OPUS(#VOBP5T1; `code-review`, `security-review`, `tdd`; tool capability set, auth, template enforcement).
  - Commit: `#VOBP5T1: Add fleet MCP with template-only task start`

- [ ] #VOBP5T2 Add the recipe catalog in `recipes/`. A manifest schema declares egress, ports, credential types and skills or MCP. A verifier pins recipes by digest. A recipe that exposes a port or needs a credential becomes a change set and is never a free install. Migrate Codex into `recipes/codex/`.
  - Evidence:
    - `RUST` passes, with manifest validation tests.
    - `IT recipe codex` passes: a fresh VM installs Codex from the catalog, and the egress allowlist is unchanged.
  - PR: parent `vob/p5/t1-fleet-mcp`.
    - **What:** a format for installing upstream software safely.
    - **Changed:** `recipes/schema.json`, `recipes/codex/**`, `crates/veg-node/src/recipe.rs`.
    - **Not changed:** Rakazo (T3).
    - **Risks:** digest verification, and stopping manifests from expanding egress.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        M[manifest@digest] --> V{verify}
        V -->|ports/creds| CS[change set]
        V -->|plain| I[install into VM]
      ```
  - Opus review: OPUS(#VOBP5T2; `code-review`, `security-review`; supply chain, manifest semantics).
  - Commit: `#VOBP5T2: Add verified recipe catalog with Codex recipe`

- [ ] #VOBP5T3 Add the Rakazo recipe in `recipes/rakazo/`. Its persistent bot VM has 4 vCPU and 8 GiB and runs the Compose stack inside the VM. Configuration:
  - models through the broker via an OpenAI-compatible base URL, with the private-host flags set on the API and the worker;
  - skills imported only from the catalog, with Rakazo's skill-write tools removed;
  - `MCP_STDIO_ENABLED` off;
  - integrations and analytics off;
  - `SIGNUPS_ENABLED=false` set **before** publishing.

  Publish it on the **guest domain** through a `cloudflared` route under the Access-bypass exception, with WAF and rate-limit config. The egress allowlist adds only `exp.host:443`. The workspace template's Docker daemon cannot publish ports (#VOBP2T4), so the recipe overrides `daemon.json` deliberately and only for its web origin, under Rakazo's Access-bypass exception (decision 15).

  **Acceptance criteria (founder request during Phase 2):**
  - **A team, not one bot.** The owner runs several persistent Rakazo agents that can hand work to each other
    (delegation), each with its own role, inside the same bot VM and the same broker and egress policy.
  - **Headless setup from the dashboard.** Installing, configuring and adding agents happens entirely from the
    VegetableOS dashboard: no SSH, no terminal and no separate browser trip to Rakazo's own admin pages.
  - **Phone pairing by QR.** The dashboard shows a QR code that signs the Rakazo phone app in to the owner's team.
  - Evidence:
    - `IT recipe rakazo` passes.
    - Two agents delegate a task end to end, set up only through the dashboard.
    - The phone app is paired by scanning the dashboard's QR code.
    - An outbound capture with direct sockets denied shows broker and `exp.host` only.
    - The phone app is signed in with OIDC or a password.
    - Sign-up is refused.
    - `reviews/p5/rakazo.md` records all of the above.
  - PR: parent `vob/p5/t2-catalog`.
    - **What:** the always-on agent for this beta, in the Grok Bot style.
    - **Changed:** `recipes/rakazo/**`, `deploy/cloudflared/guest.yml`.
    - **Not changed:** OpenClaw.
    - **Risks:**
      - The bypass exposure.
      - The guest domain must be separate from the fleet RP.
      - Expo push is disclosed.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        APP[Rakazo app] -->|bypass + Rakazo auth| GD[guest domain] --> TUN[cloudflared] --> RVM[Rakazo VM]
        RVM --> BR[broker]
        RVM --> EXPO[exp.host push]
      ```
  - Opus review: OPUS(#VOBP5T3; `code-review`, `security-review`; bypass scope, domain separation, sign-up off, egress capture).
  - Commit: `#VOBP5T3: Add Rakazo recipe on guest domain`

Spend-near-ceiling alerts in #VOBP5T4 are superseded by decision 64.

- [ ] #VOBP5T4 Add monitoring. Node agents collect host CPU, memory and pressure, disk, network and the LVM pool, and read the Incus OpenMetrics endpoint for each VM. The hub keeps 7-day rollups in SQLite. The UI shows gauges and sparklines. The `metrics` fleet-MCP tool is read-only. Alert rules cover pool ≥80%, memory pressure, a node offline, a stuck VM, and spend near its ceiling.
  - Evidence:
    - `RUST` passes.
    - `UI` passes.
    - `IT metrics` passes: rollups are produced and the alerts fire on synthetic thresholds.
  - PR: parent `vob/p5/t3-rakazo`.
    - **What:** fleet visibility.
    - **Changed:** `crates/veg-node/src/metrics.rs`, `crates/veg-hub/src/{rollup.rs,alerts.rs}`, `apps/ui/src/routes/monitoring/**`.
    - **Not changed:** Prometheus or Grafana.
    - **Risks:** collection cost on a 30 GiB host.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        HOST[host stats] --> NA[node agent]
        INC[Incus OpenMetrics] --> NA
        NA -->|mTLS| HUB[(hub rollups 7d)]
        HUB --> UI[gauges/sparklines]
        HUB --> AL[alert rules]
      ```
  - Opus review: OPUS(#VOBP5T4; `code-review`, `tdd`, `ui-ux-pro-max`; correctness of collection, retention, UI clarity).
  - Commit: `#VOBP5T4: Add built-in resource monitoring and alerts`

- [ ] #VOBP5T5 Add Web Push. The hub holds the VAPID keys, the PWA has a service worker, and notifications carry no secrets: they only deep-link to items that need a passkey. Rule-based urgency applies until P9.
  - Evidence:
    - `UI` passes.
    - A phone receives a push for a pending approval, recorded as evidence.
    - The payload inspection shows no secrets.
  - PR: parent `vob/p5/t4-monitoring`.
    - **What:** reaching the owner.
    - **Changed:** `crates/veg-hub/src/push.rs`, `apps/apps/ui/src/sw.ts`.
    - **Not changed:** Vej routing.
    - **Risks:** leaking content in the payload.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        EV[alert/approval] --> HUB[hub VAPID] --> PS[browser push service] --> PH[phone SW]
        PH -->|tap| PWA[item, passkey required]
      ```
  - Opus review: OPUS(#VOBP5T5; `code-review`, `security-review`; payload content, key handling).
  - Commit: `#VOBP5T5: Add Web Push notifications`

Tasks #VOBP5T6–#VOBP5T11 come from: the ProBook bench runs 2–3 (#VOBP5T6, whose harness fixes the later tasks need for
their bench evidence), the Phase 3 gate findings M1, M2 and M3 and the Phase 2 carry-overs (#VOBP5T7–#VOBP5T9 and
#VOBP5T11; see `reviews/p3/gate.md`), and the founder's live Cloudflare setup on 2026-11-01 (#VOBP5T10).

- [ ] #VOBP5T6 Fix the bench findings from ProBook runs 2 and 3. Squash the `bench:` commits those runs made (test-harness robustness on a loaded nested VM, SELinux labels on transported test binaries, pending Incus operation waits, workspace device discovery timeout, and a commented owner route in the tunnel template), plus the publisher, broker, hub and pool lock-lifetime fixes, into this task with the bench reports. T3 provisioning, Fedora's `/var/roothome` and cross-domain pipe fixes belong to #VOBP4T10.
  - Evidence: the bench reports in `reviews/p5/VOBP5T6.bench.txt`; `mise run check` passes; the suites listed there pass on the ProBook where recorded (run 3's disk-capacity skips remain explicit).
  - PR: parent `vob/p5/t5-webpush`.
    - **What:** the fixes the real bench needed, lock guards that release despite inherited descriptors, and deterministic refusal and recipe tests.
    - **Changed:** `crates/veg-publisher/src/lib.rs`, `crates/veg-broker/{Cargo.toml,src/lib.rs,tests/broker.rs}`,
      `crates/veg-hub/src/main.rs`, `crates/veg-node/src/{incus,init,init/tests,pool,recipe}.rs`, `Cargo.lock`,
      `templates/ubuntu-26.04/{build.sh,test-input.py}`, `xtask/**`, `plans/beta-phased-plan.md`,
      `reviews/p5/VOBP5T6.bench.txt`.
    - **Not changed:** product behaviour beyond the listed fixes.
    - **Risks:** harness changes that hide a real failure; each fix is reviewed for that.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        B[bench run] --> F[bench: fixes] --> T[this task] --> R[rerun suites]
      ```
  - Opus review: OPUS(#VOBP5T6; `code-review`, `security-review`; no weakened assertions).
  - Commit: `#VOBP5T6: Fix the ProBook bench run 2 and 3 findings`

- [ ] #VOBP5T7 Add a workspace volume size option and a template-upgrade path. `veg-node workspace create` takes a bounded size (default 4 GiB, owner-capped by the pool admission rules). A template bump migrates existing workspaces and snapshots explicitly: snapshots record their template version, restore of an older-template snapshot is refused with a clear message unless the owner runs the documented upgrade, and the exact-config check stays strict (Phase 2 gate carry-overs).
  - Evidence: `RUST` passes with size-bound and version-mismatch tests; `IT workspace` and `IT restore` pass with a non-default size and across a template bump on the ProBook bench.
  - PR: parent `vob/p5/t6-bench-fixes`.
    - **What:** workspaces large enough for real projects, and template bumps that do not strand snapshots.
    - **Changed:** `crates/veg-node/src/workspace.rs`, `crates/veg-node/src/snapshot.rs`, `docs/workspaces.md`.
    - **Not changed:** the exact-config verification itself.
    - **Risks:** a migration that silently changes isolation config; refusing is the default.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        C[create --size] --> A{pool admission} --> W[workspace]
        S[snapshot vN] --> R{restore on vM}
        R -->|N=M| OK[restore]
        R -->|N!=M| U[refuse; documented upgrade]
      ```
  - Opus review: OPUS(#VOBP5T7; `code-review`, `security-review`, `tdd`; isolation config unchanged by migration).
  - Commit: `#VOBP5T7: Add workspace size option and template upgrade path`

- [ ] #VOBP5T8 Deliver task tokens into guests, re-issue them after a restore, and gate `clear_pause` behind a passkey (Phase 2/3 gate carry-overs and Phase 4 gate M1).
  - **Delivery at task start:** the node issues the task token through the broker's root-only control socket and places it in the workspace through a host-controlled channel into a root-provisioned file readable only by the task's process user, never Incus instance config, cloud-init, `environment.*`, argv, logs or the template. `veg-guest mcp` and the Codex launcher read `VEG_TASK_TOKEN` from it. If issue or delivery fails, the task does not start.
  - **Revocation:** task stop, workspace stop or delete, and panic remove the guest copy and revoke the token in the broker.
  - **Re-issue after restore:** the node revokes the restored workspace's tokens and issues replacements (paused tasks keep their pause) through the same channel; failure keeps the workspace blocked, and no window exists where an old token works.
  - **Unpause:** `clear_pause` is a node-verified passkey operation bound to the specific pause; the node consumes the assertion and relays only the verified operation, and the broker never touches the passkey store.
  - Evidence: `RUST` passes: a started task's guest receives a working token and stop revokes it; failed delivery refuses the start; a restored workspace's old token is refused and the new one works; `clear_pause` without a fresh assertion, with a stale pause, or from a bearer/Access/fleet-MCP path is refused. `IT guest-mcp` (a tenant tool succeeds with a delivered token) and `IT restore` pass on the bench.
  - PR: parent `vob/p5/t7-workspace-size`.
    - **What:** guests get, and lose, exactly the credential they should; no unapproved un-pause.
    - **Changed:** `crates/veg-node/src/{workspace,snapshot,panic}.rs`, `crates/veg-hub/src/fleet_mcp/**`, `crates/veg-broker/src/{lib,main}.rs`, `crates/veg-common/src/authz/**`, `crates/veg-common/fixtures/operation-digests.json`, `crates/veg-guest/**`, `templates/ubuntu-26.04/codex-launch.py`, `crates/veg-hub/src/api/**`, `apps/ui/src/**`, `docs/runbooks/codex-live.md`.
    - **Not changed:** spend accounting.
    - **Risks:** a delivery channel that restore or a guest could replay; tokens are host-held and revoked on every lifecycle exit.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[task start] --> I[broker issue via root socket] --> D[host channel to 0600 file in guest]
        D --> G[veg-guest mcp / Codex]
        X[stop / delete / panic] --> R[remove copy + revoke]
        Z[restore] --> V[revoke + re-issue] --> D
        P[clear_pause] --> K{node consumes passkey} --> U[broker unpauses this pause]
      ```
  - Opus review: OPUS(#VOBP5T8; `code-review`, `security-review`, `tdd`; credential lifecycle, invariants 2 and 3).
  - Commit: `#VOBP5T8: Deliver and re-issue task tokens and passkey-gate unpause`

- [ ] #VOBP5T9 Export every authoritative ledger. `veg-node ledger export` reads the node, broker and publisher ledgers (and the publication ledger) through one list of authoritative paths, merges them by time with their source named, and a nightly timer writes the export where the owner's workstation pulls it (Phase 3 gate M1).
  - Evidence: `RUST` passes with a merge test across all ledgers; the timer unit passes `systemd-analyze verify`; a bench node produces an export containing spend and publish rows.
  - PR: parent `vob/p5/t8-token-reissue`.
    - **What:** one export that covers every spend and publish decision.
    - **Changed:** `crates/veg-node/src/export.rs`, `image/` (timer), `docs/operations/ledger.md`.
    - **Not changed:** ledger schemas.
    - **Risks:** leaking untrusted guest text into the export; rows keep their trust label.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        N[(node)] --> E[export]
        B[(broker)] --> E
        P[(publisher)] --> E
        E --> W[workstation pull]
      ```
  - Opus review: OPUS(#VOBP5T9; `code-review`, `tdd`; completeness and trust labels).
  - Commit: `#VOBP5T9: Export every authoritative ledger nightly`

- [ ] #VOBP5T10 Make `veg cloudflare setup` reliable on a first run. The Access redirect check waits for new names (bounded 3-minute poll, hostname resolved through 1.1.1.1 DNS over HTTPS), the token link pre-fills the Cloudflare Tunnel row, a late failure keeps a private 0600 resume checkpoint validated before it is published, a rerun re-checks every object before writing `hub.toml`, and `--restart` cleans up. `hub.toml` is ignored in checkouts.
  - Evidence: `RUST` passes (setup tests, 108); the founder's live setup on 2026-11-01 completed with this code's redirect fix; Opus rounds recorded in `reviews/p5/VOBP5T10.md`.
  - PR: parent `vob/p5/t9-ledger-export`.
    - **What:** a first-run setup that does not fail on DNS propagation, and a resume instead of a full redo.
    - **Changed:** `crates/veg-cli/src/cloudflare/**`, `.gitignore`, `docs/runbooks/access.md`.
    - **Not changed:** what setup creates in Cloudflare.
    - **Risks:** a resume that accepts a relaxed or tampered Access object; every check is repeated on resume.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[setup] --> C{late failure?}
        C -->|yes| K[0600 checkpoint]
        K --> R[rerun: recheck all] --> H[hub.toml]
        C -->|security mismatch| X[roll back]
      ```
  - Opus review: OPUS(#VOBP5T10; `code-review`, `security-review`, `tdd`; resume state machine, secret handling).
  - Commit: `#VOBP5T10: Make Cloudflare setup wait for new names and resume`

- [ ] #VOBP5T11 Go live with Codex. On the reinstalled `veg-xps-01`: run containment drill 2 (after its PASS on the ProBook dev VM), then the owner runs `sudo veg-model-login`, installs the GitHub App on a test repository, and completes `reviews/p3/codex-live.md` with a sanitized ledger export (#VOBP5T9). Any fix found is reviewed by Opus with the containment-2 transfer hashes regenerated (Phase 3 gate M3).
  - Evidence: `reviews/p3/codex-live.md` filled in; containment-2 PASS on the dev VM and on `veg-xps-01`; one task opens a PR on the test repository through the bound publisher; the containment-2 port sweep includes one probe from a LAN host (Phase 3 gate L7); `IT template` passes on the Codex template (3.2.0); the drill script has a test that runs it with its system calls stubbed (`reviews/p3/VOBP3T6.md`).
  - PR: parent `vob/p5/t10-cloudflare-resume`.
    - **What:** the first real agent work on the fleet.
    - **Changed:** `reviews/p3/codex-live.md`, `reviews/p5/go-live.md`.
    - **Not changed:** product code, unless the drill finds a defect.
    - **Risks:** going live before the drill passes; the runbook orders the steps and the adapter stays disabled until then.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D[containment-2 dev VM] --> H[containment-2 veg-xps-01] --> L[veg-model-login] --> T[first task] --> P[PR via publisher]
      ```
  - Opus review: OPUS(#VOBP5T11; `code-review`, `security-review`; evidence completeness, gate order).
  - Commit: `#VOBP5T11: Record containment drill 2 and Codex go-live`

- [ ] #VOBP5T12 Start daily dogfooding. Add `reviews/dogfood/log.md` for daily entries, covering unattended agent-hours by route, tasks, PRs and Rakazo use. Add the kill test 10 tracker. Starts after go-live (#VOBP5T11), so the log records real unattended work.
  - Evidence: the first dogfood entry exists, and the kill test 10 checklist is initialised.
  - PR: parent `vob/p5/t11-go-live`.
    - **What:** measurement for exit criteria.
    - **Changed:** `reviews/dogfood/*`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D[daily use] --> L[dogfood log] --> K[kill tests 3/10 trackers]
      ```
  - Opus review: OPUS(#VOBP5T12; `code-review`; whether the metrics support §6 and §7).
  - Commit: `#VOBP5T12: Start dogfood log and kill test 10 tracker`

- #VOBP5T13 retired, never used: the gate moved to #VOBP5T15 so the gate stays the highest task.

- [ ] #VOBP5T14 Fix the ProBook bench run 4 findings. Fold the 19 bench commits on `83db426` and the RUN5 fixes into one task commit. Keep all security properties strict and record each corrected assertion's justification.
  - Evidence: RUN5 results in `reviews/p5/VOBP5T14.bench.txt`; `IT template`, `IT containment-2`, `IT t3-access`, `IT owner-plane`, `IT restore` and `IT containment-1` pass twice, including the ordered final rerun; `mise run check` and `mise run deny` pass, with `check` repeated on the final commit. `changeset` belongs to Phase 6 and is excluded from the Phase 5 bench list.
  - PR: parent `vob/p5/t10-cloudflare-resume` (T12 live dogfood is outside this stack).
    - **What:** digest-bound public-artifact scanner exceptions, PID probe isolation, framed control replies, correct adapter streaming and spend stimuli, reliable early HTTP denials, offline signed Access and passkey sessions, exact snapshot counts, and measured link-local drop attribution with independent veg-fence controls.
    - **Changed:** the inherited run-4 changes in `.dockerignore`, `image/Containerfile`, `crates/veg-node/src/**`, `xtask/**` and `templates/ubuntu-26.04/**`; the HTTP response close fix and regressions in `crates/veg-broker/{src/frontend.rs,tests/frontend.rs}`; the debug-only JWKS seam in `crates/veg-hub/src/owner.rs`; offline local gates in `mise.toml`; bench regression checks, `docs/testing/phase5-bench.md`, this plan, and the RUN5 evidence.
    - **Not changed:** release authentication, CAP64, credential policy, or Phase 6 scope.
    - **Risks:** a harness correction hiding a real security failure; digest mutation negatives and fence controls must stay red-capable.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        B[Run 4 findings] --> F[Measured fixes] --> R[RUN5 suites twice] --> C[Local gates] --> T[One task commit]
      ```
  - Opus review: OPUS(#VOBP5T14; `code-review`, `security-review`; no weakened assertions).
  - Commit: `#VOBP5T14: Fix the ProBook bench run 4 findings`

- #VOBP5T15 retired, never used: the gate moved again, to #VOBP5T17, when #VOBP5T16 was added.

- [ ] #VOBP5T16 Make first-run setup automatic. Implements founder decision 53: installing the OS makes the dashboard appear.
  - Evidence: hermetic Rust fake-API tests cover the minimal token permissions, the additive one-time-PIN login, owner-only email Access with MFA disabled on the VegetableOS apps, the exact tunnel-config digest that activates the tunnel at first boot, the installer-created pool marker, and the single-use first-owner setup code (hash-only on the stick, rate-limited, consumed with the owner pin); Canopy shows only welcome or sign-in screens before an owner session; `mise run check` and `mise run deny` pass. Live: a personalised stick installs a hub whose dashboard is reachable with the email code, the setup code and a passkey.
  - PR: parent `vob/p5/t14-bench4-fixes`.
    - **What:** `veg iso personalize` runs Cloudflare setup inline; first boot activates the verified tunnel and creates the pool; the console shows the dashboard URL and a QR code; Canopy's first run registers the owner passkey with the setup code.
    - **Changed:** Cloudflare and ISO CLI, the install schema and tunnel renderer, installer and firstboot, the pool and owner-bootstrap units, node bootstrap verification, the hub bootstrap relay, Canopy entry screens, owner docs and decision 53.
    - **Not changed:** the passkey approval boundary, guest credentials, node-side Cloudflare management.
    - **Risks:** org changes must stay additive; the setup code must only ever let its holder become owner; config changes must invalidate tunnel activation; existing storage must refuse.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        O[personalize + one token] --> S[Verified stick: config digest, code hash]
        S --> H[First boot: tunnel on, pool created, URL + QR]
        H --> C[Email code -> setup code -> passkey] --> D[Dashboard]
      ```
  - Opus review: OPUS(#VOBP5T16; `code-review`, `security-review`, `ui-ux-pro-max`; additive settings, exact-byte activation, first-owner bootstrap).
  - Commit: `#VOBP5T16: Make first-run setup automatic`

- #VOBP5T17 retired, never used: the gate moved to #VOBP5T19 after #VOBP5T18.

- [ ] #VOBP5T18 Release old storage on reinstall. Disable automatic storage assembly in live media and release only storage wholly contained on an explicitly authorised wipe target. The gate is #VOBP5T19.
  - Evidence: installer scenario S20-reinstall-existing-pool passes on the bench (pending bench execution); `mise run check` and `mise run deny` pass locally.
  - PR: parent `vob/p5/t16-auto-setup` (restacked in the delivery stack).
    - **What:** reinstall over an existing VegetableOS LVM thin pool without touching other disks.
    - **Changed:** live ISO builder, installer storage preflight and unit tests, installer suite S20 and dry run.
    - **Not changed:** installed system activation policy or disk selection consent.
    - **Risks:** cross-disk storage must refuse before any release; mounted targets and unknown holders remain forbidden.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D[Selected wipe target] --> P[Prove all PVs and holders local] --> R[Release swap and LVM] --> E[Exclusive probe] --> I[Reinstall and boot]
        P --> F[Refuse shared or mounted storage]
      ```
  - Opus review: OPUS(#VOBP5T18; `code-review`, `security-review`; confirmation review remains required; no clean verdict is claimed by this plan edit).
  - Commit: `#VOBP5T18: Release old storage on reinstall`

- [ ] #VOBP5T19 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP5T1–#VOBP5T12, #VOBP5T14, #VOBP5T16 and #VOBP5T18.
  - Review:
    - Inspect the full stack. The security focus is the fleet MCP capability set, the Rakazo bypass and domain separation, and the catalog.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p5/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p5/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P5 T1..T12 + T14 + T16 + T18] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 6 base]
      ```
  - Opus review: OPUS(#VOBP5T19; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP5T19: Record independent Phase 5 review`

## Phase 6: Operator assistant, change sets, Vej shadow scoring (week 6)

**Completion criteria:**
- OpenCode Server runs in the operator VM on its own bridge.
- The assistant chat works in the UI.
- Change sets with passkey approval work, along with digest-pinned skills.
- Vej shadow scoring is running.
- Kill test 10 is evaluated.
- Every PR is clean under Opus, and the gate has approved the phase.

Stack: `vob-p5-p9-integrated` (Phase 6 segment; actual delivered task order below)  
Base: `master` at the approved Phase 5 tip  
PR order: `vob/p6/t1-operator-vm` -> `vob/p6/t2-changesets` -> `vob/p6/t3-chat` -> `vob/p6/t6-hub-privilege`

Stack notes: see the [Phase 9 delivery stack](#phase-9-soak-drills-attention-routing-week-9).

- [ ] #VOBP6T1 Add the operator VM recipe in `recipes/opencode-operator/`. OpenCode Server runs on the `vegbr-op` bridge, where the host proxies only the fleet MCP and the broker's model endpoint. The **fleet MCP is pre-registered** in the operator's OpenCode configuration, so the web UI agent speaks to the OS out of the box. Verify the OpenCode server API version (the founder's "v2") and record it in `docs/decisions/opencode-api.md`.
  - Evidence:
    - `IT operator` passes. From the operator VM, only the fleet MCP and the broker are reachable.
    - OpenCode `/doc` is fetched and the version recorded.
  - PR: bottom PR, targeting `master`.
    - **What:** an isolated assistant runtime.
    - **Changed:** `recipes/opencode-operator/**`, `crates/veg-node/src/net.rs`, `docs/decisions/opencode-api.md`.
    - **Not changed:** chat UI (T3).
    - **Risks:** reachability from the bridge, and OpenCode basic-auth secrets staying on the host.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        OP[operator VM OpenCode] -->|vegbr-op| PX[host proxy]
        PX --> MCP[fleet MCP]
        PX --> BR[broker]
        OP -.x.- ELSE[anything else]
      ```
  - Opus review: OPUS(#VOBP6T1; `code-review`, `security-review`; bridge isolation, secret handling).
  - Commit: `#VOBP6T1: Add isolated OpenCode operator VM`

- [ ] #VOBP6T2 Add change sets. `propose_change` creates a canonical diff that the node computes. `install_recipe` installs freely only when a recipe has no ports and no credentials; otherwise it becomes a change set. `add_skill` accepts only digest-pinned catalog skills. Approval requires a passkey and node verification.
  - Evidence:
    - `RUST` passes.
    - `IT changeset` passes:
      - the assistant installs a plain recipe freely;
      - a port-exposing recipe and a free-form skill both require a passkey;
      - an approval replay is rejected.
  - PR: parent `vob/p6/t1-operator-vm`.
    - **What:** the envelope-widening path.
    - **Changed:** `crates/veg-hub/src/fleet_mcp/{changes.rs,recipes.rs,skills.rs}`, `crates/veg-node/src/changes.rs`.
    - **Not changed:** the UI renders through the existing approval screen.
    - **Risks:** the change-set boundary in the classification.
    - **Mermaid:**
      ```mermaid
      flowchart TD
        A[assistant tool call] --> C{widens envelope?}
        C -->|no| DO[apply]
        C -->|yes| CS[change set: node canonical diff]
        CS --> PK[owner passkey] --> NV[node verifies] --> DO
      ```
  - Opus review: OPUS(#VOBP6T2; `code-review`, `security-review`, `tdd`; classification completeness, replay protection).
  - Commit: `#VOBP6T2: Add passkey change sets and pinned skills`

- [ ] #VOBP6T3 Add the assistant chat to the UI. The hub proxies the OpenCode Server session stream, and assistant output is rendered as untrusted, with no HTML injection.
  - Evidence:
    - `UI` passes, with stream-rendering tests.
    - A manual session operates the fleet through the chat.
  - PR: parent `vob/p6/t2-changesets`.
    - **What:** the operator assistant inside Canopy.
    - **Changed:** `apps/apps/ui/src/routes/assistant/**`, `crates/veg-hub/src/opencode_proxy.rs`.
    - **Not changed:** no approval actions from chat; they open the approval screen.
    - **Risks:** XSS, and approvals being reachable from chat.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        UI[chat] --> HUB[hub proxy] --> OC[OpenCode Server]
        OC --> MCP[fleet MCP]
        OC -->|change set| AQ[approval screen]
      ```
  - Opus review: OPUS(#VOBP6T3; `code-review`, `security-review`, `ui-ux-pro-max`; untrusted rendering, separation from approvals).
  - Commit: `#VOBP6T3: Add assistant chat to Canopy`

- [ ] #VOBP6T4 Add Vej shadow scoring. The host builds allowlisted records: action type, reversibility, profile, task-scope ID and a target slug derived by the host. Trusted sources are host-observed events; the untrusted source is a fail-open Codex hook, if Codex supports one, otherwise nothing. A hosted Pea client stores scores in the ledger. Unsupported cases abstain. Founder consent is recorded.
  - Evidence:
    - `RUST` passes. Tests show that raw commands and transcripts never appear in records.
    - `IT vej-shadow` passes: scores appear in the ledger and nothing is blocked.
  - PR: parent `vob/p9/t55-workspace-exec` (delivery deferred to Phase 9).
    - **What:** Vej dataset collection.
    - **Changed:** `crates/veg-broker/src/vej/**`, `docs/decisions/vej-consent.md`.
    - **Not changed:** attention routing (P9).
    - **Risks:** data leaking into records, and Pea being down (fail-open for scoring, never for policy).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        EV[host events + hook] --> RB[allowlisted record builder] --> PEA[hosted Pea]
        PEA --> LG[(ledger shadow score)]
        LG -.no effect.- POL[policy]
      ```
  - Opus review: OPUS(#VOBP6T4; `code-review`, `security-review`, `tdd`; data minimisation, no policy influence).
  - Commit: `#VOBP6T4: Add Vej Pea shadow scoring`

- [ ] #VOBP6T5 Install Rakazo through the change-set executor and evaluate **kill test 10**. Publication prerequisites carried from the P5 gate M2–M4: rerun the node’s public-suffix/registrable-domain check with the owner RP immediately before prepare and publish; create and verify the required WAF and rate-limit rules on the Access-bypassed origin; prove that every enabled sign-up path (including OIDC/social implicit account creation) refuses registration, extending the probe beyond email as needed. #VOBP6T2 deferred Rakazo's end-to-end adapter here: Rakazo is installed on the reinstalled `veg-xps-01` by an owner-approved change set (its runtime, egress and guest-domain ingress all in the signed diff), with the broker credential and source binding the adapter needs. Then check whether Rakazo is reliable: models via the broker only, skills from the catalog only, the egress allowlist holding, and its app working through the bypass. Record the decision, keep Rakazo or switch to OpenClaw, in `reviews/p6/kill-test-10.md`.
  - Evidence: `IT changeset` installs Rakazo end to end through one passkey-approved change set; a decision record with dogfood-log data and the founder's sign-off.
  - PR: parent `vob/p6/t4-vej-shadow`.
    - **What:** a pre-registered pivot check.
    - **Changed:** the Rakazo change-set adapter (`crates/veg-node/src/changes_*.rs`, `recipes/rakazo/**`) and `reviews/p6/kill-test-10.md`.
    - **Not changed:** the change-set approval contract. If OpenClaw is chosen, a remediation task is added to this phase.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        L[dogfood log] --> D{Rakazo meets 4 conditions?}
        D -->|yes| K[keep Rakazo]
        D -->|no| O[OpenClaw recipe remediation]
      ```
  - Opus review: OPUS(#VOBP6T5; `code-review`; evidence sufficiency).
  - Commit: `#VOBP6T5: Install Rakazo by change set and record kill test 10`

- [ ] #VOBP6T6 Run the hub unprivileged (Phase 4 gate H2). `veg-hub` runs as its own system user with no write access to `/var/lib/vegetableos/authorization`; passkey sign-in reads a read-only copy of the pinned owner credential and keeps sign counters in its own store; node control goes through a root, socket-activated `veg-node control` service with a fixed argument grammar instead of `systemd-run`. This restores beta-conclusion row 19 on the hub's own node: a compromised hub cannot forge an approval.
  - Evidence: `RUST` passes; tests show the hub user cannot open the owner store for writing or start arbitrary units, and that thaw resumes nothing before the passkey operation is consumed (Phase 4 gate L3); `IT owner-plane` passes on the bench.
  - PR: parent `vob/p6/t3-chat` (T5 remains outstanding).
    - **What:** a compromised hub can misrepresent but cannot approve.
    - **Changed:** `crates/veg-hub/**`, `crates/veg-node/src/control.rs`, `image/rootfs/usr/lib/systemd/system/vegetableos-{hub,node-control}*`, `docs/owner-authorisation.md`.
    - **Not changed:** what the node verifies.
    - **Risks:** a control grammar that admits more than today's routes; it is closed and tested.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        H[veg-hub, unprivileged] -->|fixed grammar| S[veg-node control socket, root]
        S --> N[node operation]
        H -. read-only .-> P[(owner pin copy)]
      ```
  - Opus review: OPUS(#VOBP6T6; `code-review`, `security-review`; privilege separation, invariant 3).
  - Commit: `#VOBP6T6: Run the hub unprivileged`

- [ ] #VOBP6T7 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP6T1–#VOBP6T6. #VOBP6T4 is delivered after #VOBP9T55 in the Phase 9 stack because it depends on Phase 9 hub code; this gate must record that deviation and cannot claim Phase 6 completion before its evidence and #VOBP6T5 are complete.
  - Review:
    - Inspect the full stack. The security focus is operator isolation, the change-set boundary and Vej data minimisation.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p6/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p6/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P6 T1..T6] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 7 base]
      ```
  - Opus review: OPUS(#VOBP6T7; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP6T7: Record independent Phase 6 review`

## Phase 7: GARM runners and fleet CI reviews (week 7)

**Completion criteria:**
- GARM creates ephemeral runner VMs on their own bridge for private repos.
- The org and repo workflow policy holds.
- OpenCode reviews run on VegetableOS PRs on the fleet.
- Kill tests 3, 7 and 8 are evaluated.
- Every PR is clean under Opus, and the gate has approved the phase.

Stack: `vob-p5-p9-integrated` (Phase 7 segment; actual delivered task order below)  
Base: `master` at the approved Phase 6 tip  
PR order: `vob/p7/t1-garm` -> `vob/p7/t2-runner-vm` -> `vob/p7/t3-workflow-policy` -> `vob/p7/t5-releases`

Stack notes: see the [Phase 9 delivery stack](#phase-9-soak-drills-attention-routing-week-9).

- [ ] #VOBP7T1 Run GARM on the hub as a podman quadlet with the Incus provider, scoped to the `ItsVej` org and private repos only. Runner admission respects node headroom: queue the job when memory is short, and prefer the ProBook from P8.
  - Evidence:
    - The GARM pool registers with the org.
    - `IT garm` passes: a job request creates a VM, and the job is queued when headroom is insufficient.
  - PR: bottom PR, targeting `master`.
    - **What:** runner orchestration.
    - **Changed:** `deploy/garm/**`, `crates/veg-node/src/admission.rs`.
    - **Not changed:** the runner image (T2).
    - **Risks:** org scoping and GARM credentials staying on the host.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        GH[GitHub job] --> GARM[GARM on hub] --> ADM{headroom?}
        ADM -->|yes| RV[Incus runner VM]
        ADM -->|no| Q[queue]
      ```
  - Opus review: OPUS(#VOBP7T1; `code-review`, `security-review`; scoping, credential handling).
  - Commit: `#VOBP7T1: Add GARM with Incus provider and admission`

- [ ] #VOBP7T2 Add the ephemeral runner image and lifecycle. The CI runner image builds on the versioned Ubuntu 26.04 guest template (#VOBP2T2, decision 43). Each job runs in a fresh VM on the `vegbr-ci` bridge, separate from workspaces, with broker and proxy egress only, no fleet MCP, and destruction after the job.
  - Evidence:
    - `IT runner-escape` passes: a runner cannot reach workspace VMs, the LAN or the fleet MCP.
    - The VM is gone after the job.
  - PR: parent `vob/p7/t1-garm`.
    - **What:** isolated CI compute.
    - **Changed:** `templates/runner/**`, `crates/veg-node/src/net.rs`.
    - **Not changed:** workflows.
    - **Risks:** bridge separation and teardown.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        J[job] --> RV[fresh runner VM vegbr-ci] --> BR[broker/proxy only]
        RV -.x.- WS[workspaces/LAN/fleet MCP]
        RV -->|job done| DEL[destroyed]
      ```
  - Opus review: OPUS(#VOBP7T2; `code-review`, `security-review`, `tdd`; isolation, teardown guarantees).
  - Commit: `#VOBP7T2: Add ephemeral isolated runner VMs`

- [ ] #VOBP7T3 Add the workflow policy:
  - `.github/workflows/review.yml`: the OpenCode GitHub Action with `use_github_token: true`, `contents: read` plus PR write, `persist-credentials: false`, no OIDC, models via the broker;
  - org settings documented in `docs/runbooks/github-org.md`: default `GITHUB_TOKEN` read-only, a `master` ruleset requiring a PR with no Actions bypass, and a `v*` tag ruleset that restricts tag creation, updates and deletion to the owner with no Actions bypass (the real control behind #VOBP1T7's publish guard, which `image.yml` names as defence in depth only);
  - build and publish workflows on `master` and tags only.
  - Evidence:
    - The `v*` tag ruleset is active: a non-owner push of a `v*` tag, and moving an existing one, are both refused.
    - A VegetableOS PR gets an OpenCode review from a fleet runner.
    - `IT workflow-escalation` passes: a guest-authored workflow or script change cannot run with write permissions or reach `master`.
  - PR: parent `vob/p7/t2-runner-vm`.
    - **What:** safe AI reviews on the fleet.
    - **Changed:** `.github/workflows/review.yml`, `.github/workflows/*.yml` triggers, `docs/runbooks/github-org.md`.
    - **Not changed:** public repos.
    - **Risks:** permission scoping and trigger correctness.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        PR[PR opened] --> W[review.yml contents:read]
        W --> RV[fleet runner] --> OC[OpenCode action] --> BR[broker]
        OC -->|comment only| PR
      ```
  - Opus review: OPUS(#VOBP7T3; `code-review`, `security-review`; workflow permissions, triggers, escalation paths).
  - Commit: `#VOBP7T3: Add fleet OpenCode reviews and workflow policy`

- [ ] #VOBP7T4 Evaluate **kill tests 3, 7 and 8**:
  - 3: is at least 50% of unattended work on the fleet?
  - 7: does OpenCode reliably drive the fleet MCP and change sets?
  - 8: does GARM work on Incus?

  Record the decisions in `reviews/p7/kill-tests.md`.
  - Evidence: decision records with data and the founder's sign-off.
  - PR: parent `vob/p7/t3-workflow-policy`.
    - **What:** pre-registered pivot checks.
    - **Changed:** `reviews/p7/kill-tests.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        L[dogfood + itests] --> K3{>=50%?} & K7{OpenCode ok?} & K8{GARM ok?}
      ```
  - Opus review: OPUS(#VOBP7T4; `code-review`; evidence sufficiency).
  - Commit: `#VOBP7T4: Record kill tests 3, 7 and 8 evaluations`

- [ ] #VOBP7T5 Publish signed releases and enable the configurator download (founder decision to make the repository public; Phase 4 gate M2; making it public is deferred to beta exit by decision 62, so until then releases are distributed through an owner-supplied update source). Implemented deviations, all **pending founder confirmation**: release builds use GitHub-hosted runners; the configurator verifies owner-selected files with `connect-src` remaining `'self'`; fleet CI is private-only with no forks. The original design called for fleet runners; the generic ISO, image digest and a manifest are signed offline with an Ed25519 release key whose public half ships in the configurator; GitHub Releases and GHCR host them. The configurator downloads the ISO from the exact release origin, verifies the manifest signature and the ISO checksum in the browser before writing, with CSP `connect-src` limited to that origin, and test vectors cover a bad signature, a wrong key and a swapped ISO.
  - Evidence: a signed release exists; configurator tests pass for the good and every bad vector; the release key's private half never touches a runner.
  - PR: parent `vob/p7/t4-killtests`.
    - **What:** owners can trust a downloaded ISO without trusting the website.
    - **Changed:** `.github/workflows/release.yml`, `xtask/src/release.rs`, `apps/configurator/**`, `docs/releases.md`.
    - **Not changed:** the personalised-media format.
    - **Risks:** key handling; signing is offline and the key never enters CI.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        B[runner build] --> M[manifest + digests]
        M --> S[offline Ed25519 signature]
        S --> R[GitHub Release / GHCR]
        R --> C[configurator verifies, then writes]
      ```
  - Opus review: OPUS(#VOBP7T5; `code-review`, `security-review`; signature verification, key handling, CSP).
  - Commit: `#VOBP7T5: Publish signed releases and enable configurator download`

- [ ] #VOBP7T6 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP7T1–#VOBP7T5.
  - Review:
    - Inspect the full stack. The security focus is runner isolation and workflow escalation.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p7/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p7/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P7 T1..T5] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 8 base]
      ```
  - Opus review: OPUS(#VOBP7T6; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP7T6: Record independent Phase 7 review`

## Phase 8: Adoption and second node `veg-probook-01` (week 8)

**Completion criteria:**
- The ProBook boots the fleet stick that installed `veg-xps-01` (or the generic ISO) from its SSD and is adopted:
  fleet media through the join credential and batch approval, the generic ISO through the pairing secret.
- The UI and fleet MCP span both nodes.
- The full containment suite passes on both nodes.
- Kill test 6 is evaluated.
- Every PR is clean under Opus, and the gate has approved the phase.

Stack: `vob-p5-p9-integrated` (Phase 8 segment; actual delivered task order below)  
Base: `master` at the approved Phase 7 tip  
PR order: `vob/p8/t1-adopt-node` -> `vob/p8/t2-adopt-hub` -> `vob/p8/t3-multinode`

Stack notes: see the [Phase 9 delivery stack](#phase-9-soak-drills-attention-routing-week-9).

- [ ] #VOBP8T1 Add the node side of adoption (generic ISO: console path; fleet media: join credential, decision 40):
  - fleet media: find the hub by mDNS fleet ID, authenticate it by the hub identity key pinned from the stick, prove the
    join credential (node to hub only) bound to the TLS channel; for an existing fleet, require the owner's WebAuthn
    public key, exact RP ID and origin pinned from the stick and reject hub-supplied replacements; only for a new fleet,
    whose owner passkey does not exist at personalise time, accept the owner key delivered under the pinned hub identity; verify batch membership, the own provisioning digest, expiry and the
    single-use operation ID; the credential can never approve;
  - a first-boot adoption keypair;
  - the fingerprint and a single-use, high-entropy pairing secret shown on the console only;
  - an mDNS `_veg._tcp` advertisement and an adoption endpoint;
  - a check of the MAC keyed by the secret over the node key, the owner key and the payload digest;
  - decryption of the blob, atomic consumption of the secret, pinning of the owner COSE key, and closing of the endpoint.
  - Evidence:
    - `RUST` passes, with negative tests: a wrong MAC, a replay, a second adopter, and an attempt after the endpoint has closed.
  - PR: bottom PR, targeting `master`.
    - **What:** adoption that cannot be hijacked.
    - **Changed:** `crates/veg-node/src/adopt/**`.
    - **Not changed:** the hub UI (T2).
    - **Risks:**
      - The secret must never reach the journal or the network.
      - The MAC check must run in constant time.
    - **Mermaid:**
      ```mermaid
      sequenceDiagram
        Node->>Console: fingerprint + pairing secret
        Node->>LAN: mDNS _veg._tcp
        Hub->>Node: blob(enc to adoption key, MAC_secret(nodekey,ownerkey,digest))
        Node->>Node: verify MAC, consume secret, pin owner key, close endpoint
      ```
  - Opus review: OPUS(#VOBP8T1; `code-review`, `security-review`, `tdd`; protocol soundness, secret handling, race resistance).
  - Commit: `#VOBP8T1: Add node-side pairing-secret adoption`

- [ ] #VOBP8T2 Add the hub and UI side of adoption:
  - machine states **Discovered, Awaiting approval, Ready, Offline** (decision 42); joined machines listed with model,
    disk serial and fingerprint; **batch approval**: one passkey assertion over the digest of exactly the selected
    machines, verified by each node (decision 40); the hub atomically enforces the join credential's expiry, use cap
    and revocation; **Revoke remaining uses of this stick's credential**;
  - the Discovered list, with the typed-code fallback;
  - fingerprint comparison and secret entry;
  - a passkey bound to the fingerprint and the payload digest;
  - an encrypted provisioning blob containing the node credential, the owner's SSH public key and the owner's COSE key.
  - Owner rotation must call `sync_owner` after pin replacement so hub sign-in uses the new key.
  - owner-key rotation (`rotate-owner`) shows the new key's RP ID and origin, not only a hash (Phase 4 gate L2).
  - Evidence:
    - `UI` and `RUST` pass.
    - `IT adoption-spoofing` passes: spoofed discovery, intercepted provisioning, a racing adopter, an expired join
      credential and one over its use cap are all rejected.
    - `UI` and `RUST`: the owner-key rotation screen shows the new key's RP ID and origin.
  - PR: parent `vob/p8/t1-adopt-node`.
    - **What:** the owner adoption flow.
    - **Changed:** `crates/veg-hub/src/adopt.rs`, `apps/ui/src/routes/adopt/**`, `crates/veg-common/src/authz/**` and the
      `rotate-owner` path.
    - **Not changed:** adoption across networks.
    - **Risks:** UI bindings, and the provisioning payload's contents.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D[Discovered] --> F[compare fingerprint] --> S[enter pairing secret] --> PK[passkey bound to fp+digest] --> B[encrypted blob -> node]
        J[fleet join: credential + pinned hub key] --> W[Awaiting approval list] --> BA[one passkey over selected set] --> B
      ```
  - Opus review: OPUS(#VOBP8T2; `code-review`, `security-review`, `ui-ux-pro-max`; binding, payload minimality, UX clarity).
  - Commit: `#VOBP8T2: Add hub and Canopy adoption flow`

- [ ] #VOBP8T3 Add multi-node operation. The hub aggregates telemetry, tasks and ledgers across nodes. The fleet MCP's `node` argument works across nodes. Nodes show as offline when away. Approvals still go through node-side verification.
  - Evidence:
    - `IT multinode` passes with both nodes visible and controllable.
    - A stolen ProBook node credential cannot call owner routes or act on `veg-xps-01`.
  - PR: parent `vob/p8/t2-adopt-hub`.
    - **What:** one fleet.
    - **Changed:** `crates/veg-hub/src/{fleet.rs,aggregate.rs}`, `apps/apps/ui/src/routes/garden/**`.
    - **Not changed:** hub failover.
    - **Risks:** cross-node authz.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        X[veg-xps-01 node] --> HUB[hub aggregate]
        P[veg-probook-01 node] --> HUB
        HUB --> UI[Canopy] & MCP[fleet MCP]
      ```
  - Opus review: OPUS(#VOBP8T3; `code-review`, `security-review`, `tdd`; cross-node authz, stolen-credential case).
  - Commit: `#VOBP8T3: Aggregate fleet across nodes`

- [ ] #VOBP8T4 Bring up `veg-probook-01`. The ProBook leaves dev-bench duty, boots the same fleet stick that installed `veg-xps-01` (or the generic ISO) from its SSD, and gets its DHCP reservation and its own host key. The registry marks it skip-apply and no-offload; the founder confirms. Adopt it, then run the full containment suite on both nodes. Evaluate **kill test 6**.
  - Evidence:
    - `reviews/p8/probook.md` records the install, adoption, `IT containment-all` passing on both nodes, and the kill test 6 decision.
  - PR: parent `vob/p8/t3-multinode`.
    - **What:** real second-node proof.
    - **Changed:** `reviews/p8/*`, `docs/runbooks/add-node.md`.
    - **Not changed:** code.
    - **Risks:** the dev bench is unavailable from now on.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        ST[fleet stick or generic ISO] --> PB[veg-probook-01 on SSD] --> AD[join + batch approval / pairing secret]
        AD --> CT[containment-all both nodes] --> K6{kill test 6}
      ```
  - Opus review: OPUS(#VOBP8T4; `code-review`; evidence completeness).
  - Commit: `#VOBP8T4: Bring up veg-probook-01 and record containment`

- [ ] #VOBP8T5 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP8T1–#VOBP8T4.
  - Review:
    - Inspect the full stack. The security focus is the adoption protocol and cross-node authz.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p8/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p8/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P8 T1..T4] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 9 base]
      ```
  - Opus review: OPUS(#VOBP8T5; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP8T5: Record independent Phase 8 review`

## Phase 9: Soak, drills, attention routing (week 9)

**Completion criteria:**
- Every drill in beta-conclusion §6 passes and is automated.
- Vej attention routing is switched on behind kill test 5's comparison.
- The soak is logged.
- Every PR is clean under Opus, and the gate has approved the phase.

Stack: `vob-p5-p9-integrated` (Phase 9 segment; actual delivered task order below)  
Base: `master` at the approved Phase 8 tip  
PR order: `vob/p9/t1-drills` -> `vob/p9/t5-canopy-redesign` -> `vob/p9/t7-fleet-update` -> `vob/p9/t9-owner-user` -> `vob/p9/t11-incus-boot` -> `vob/p9/t12-start-work` -> `vob/p9/t14-keep-awake` -> `vob/p9/t16-battery` -> `vob/p9/t48-assistant-auto` -> `vob/p9/t49-assistant-access` -> `vob/p9/t50-connect-github` -> `vob/p9/t52-github-binding` -> `vob/p9/t51-t3-connect` -> `vob/p9/t53-workspaces` -> `vob/p9/t54-skills-agents` -> `vob/p9/t55-workspace-exec` -> `vob/p6/t4-vej-shadow` (#VOBP6T4) -> `vob/p9/t2-attention` -> `vob/p9/t56-busy-timers` -> `vob/p9/t59-release-key` -> `vob/p9/t60-iso-cap` -> `vob/p9/t57-plain-canopy` -> `vob/p9/t58-guided-install` -> `vob/p9/t61-no-templates` -> `vob/p9/t64-peer-default` -> `vob/p9/t62-agents-cliproxy` -> `vob/p9/t63-t3-setup` -> `vob/p9/t65-workspace-skills` -> `vob/p9/t66-workspace-agents-md` -> `vob/p9/t67-workspace-mcp` -> `vob/p9/t68-egress-boxes-v2` -> `vob/p9/t18-multi-provider-design-v2` -> `vob/p9/t70-simple-multi-provider-v2` -> `vob/p9/t69-simple-canopy` -> `vob/p9/t71-workspace-page` -> `vob/p9/t72-cliproxy-config` -> `vob/p9/t74-workspace-host-keys` -> `vob/p9/t73-opencode-v2` -> `vob/p9/t75-macos-cli` -> `vob/p9/t76-workspace-root-size` -> `vob/p9/t77-t3-connect-default` -> `vob/p9/t80-restore-itest` -> `vob/p9/t78-scrap-assistant-rakazo-v2` -> `vob/p9/t79-simple-settings-v2` -> `vob/p9/t81-settings-polish` -> `vob/p9/t82-managed-t3-connect` -> `vob/p9/t83-whole-machine` -> `vob/p9/t85-configurator-focus-test` -> `vob/p9/t86-boot-units` -> `vob/p9/t84-replace-passkey` -> `vob/p9/t87-guest-boot-wait` -> `vob/p9/t88-no-downgrade-v2` -> `vob/p9/t90-hub-t3-runtime` -> `vob/p9/t89-models-redesign`

Stack notes: The integrated stack delivers 13 Phase 5 tasks, then Phase 6 T1, T2, T3, T6; Phase 7 T1, T2, T3, T5; Phase 8 T1, T2, T3; and the Phase 9 sequence above. **Plan deviation:** #VOBP6T4 (Vej shadow scoring) is delivered in the Phase 9 stack after #VOBP9T55 because it depends on Phase 9 hub code; #VOBP9T2 follows it. Phase gates record final squashed SHAs separately. P5T11, P5T12, P6T5, P7T4, P8T4 and P9T3 remain outstanding with their task-specific live-evidence requirements.

- [ ] #VOBP9T1 Add the itest suite `drills-all`, which automates:
  - disk-full;
  - hub-down;
  - runner-escape;
  - workflow-escalation;
  - assistant-injection (an injected page or skill tries to install a bot exposed through the tunnel, or write a free-form skill);
  - adoption-spoofing;
  - guest-page passkey phishing;
  - a stolen node credential;
  - the spend cap under concurrency and restart;
  - a stopped task losing the broker within 5 seconds;
  - restore drills (at least 10 hash matches);
  - alert drills.
  - Evidence:
    - `IT drills-all` passes on the fleet.
    - The results table is in `reviews/p9/drills.md`.
  - PR: bottom PR, targeting `master`.
    - **What:** exit-criteria proof that can be rerun.
    - **Changed:** `xtask/src/itest/drills/**`, `reviews/p9/drills.md`.
    - **Not changed:** product code. Failures become remediation tasks in this phase.
    - **Risks:** drill realism.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        D[drills-all] --> C1[containment/escape] & C2[owner-plane/phishing] & C3[spend/restore/alerts]
        C1 & C2 & C3 --> R[reviews/p9/drills.md]
      ```
  - Opus review: OPUS(#VOBP9T1; `code-review`, `security-review`, `tdd`; drill coverage against §6, false-pass risks).
  - Commit: `#VOBP9T1: Automate full exit drill suite`

- [ ] #VOBP9T2 Switch on Vej attention routing. Pea decides push-now versus the digest and orders the approval queue. It is compared against the rule-based urgency list in parallel, and the comparison metric for kill test 5 is logged. It never affects authorisation.
  - Evidence:
    - `RUST` passes. A test shows authorisation paths have no dependency on Vej.
    - The comparison metrics are logged in the ledger.
  - PR: parent `vob/p6/t4-vej-shadow`.
    - **What:** Vej's active, safe role.
    - **Changed:** `crates/veg-hub/src/{push.rs,attention.rs}`.
    - **Not changed:** gating.
    - **Risks:** that Vej could leak into decisions.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        EV[event] --> PEA[Pea urgency] --> R{push now / digest}
        EV --> RULE[rule urgency] --> CMP[(comparison log)]
        R --> CMP
        PEA -.x.- AUTH[authorisation]
      ```
  - Opus review: OPUS(#VOBP9T2; `code-review`, `security-review`, `tdd`; isolation from authorisation, metric validity).
  - Commit: `#VOBP9T2: Enable Vej attention routing with rule comparison`

- [ ] #VOBP9T3 Close out the soak. Summarise the 14-day dogfood run in `reviews/p9/soak.md`, covering:
  - unattended-hour share by route;
  - tasks and PRs;
  - Rakazo use;
  - incidents and fixes, each linked to its remediation PR.
  - Evidence: the soak summary has data for every §6 "Use" criterion.
  - PR: parent `vob/p9/t2-attention`.
    - **What:** use evidence.
    - **Changed:** `reviews/p9/soak.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        LOG[dogfood log] --> S[soak summary] --> EX[exit evidence]
      ```
  - Opus review: OPUS(#VOBP9T3; `code-review`; whether the data supports the §6 "Use" criteria).
  - Commit: `#VOBP9T3: Record soak summary`

- #VOBP9T4 Retired (never used). The Phase 9 gate is #VOBP9T38.

- [ ] #VOBP9T5 Redesign Canopy. Implement the approved owner-dashboard mockup in `apps/ui`, with Today, Approvals, Garden, Assistant and Settings routes. Preserve all API and passkey security paths.
  - Exit: every existing feature remains reachable; responsive light/dark UI and sign-in-only state match the mockup.
  - Evidence: UI tests plus visual review against `/home/lode/.t3/vob-design/canopy-mockup.html`; screenshots in `/home/lode/.t3/vob-design/build/`.
  - PR: after T3, before the gate.
    - **What:** owner dashboard redesign.
    - **Changed:** UI presentation, routes and tests; machine discovery adds role and improves display-name fallback.
    - **Not changed:** signing bytes or security policy.
    - **Risks:** presentation regressions; covered by UI tests and visual review.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Owner session] --> S[App shell] --> R[Five routed areas]
        R --> P[Existing passkey verification]
      ```
  - Opus review: OPUS(#VOBP9T5; `code-review`; feature reachability, accessibility and unchanged signing paths).
  - Commit: `#VOBP9T5: Redesign Canopy`

- #VOBP9T6 Retired (never used). The Phase 9 gate is #VOBP9T38.

- [ ] #VOBP9T7 Add fleet updates. Implement decision 54: signed digest-only OS updates,
  node-verified batch approval, rolling apply with hub last, checkpointed workspace packages,
  CLI self-update and Canopy Settings → Updates.
  - Evidence: `mise run check`, `mise run deny`, `cargo xtask itest fleet-update --hermetic`;
    responsive Updates screenshots. Real bootc upgrade/rollback remains hardware evidence.
  - PR: parent `vob/p9/t5-canopy-redesign`, before T8.
    - **What:** owner-controlled fleet maintenance.
    - **Changed:** node, hub, CLI, release tooling, dashboard and update documentation.
    - **Not changed:** egress policy, guest credentials or host toolkit.
    - **Risks:** reboot availability, boot health and release trust.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        R[Signed release] --> V[Node verification] --> A[Batch passkey]
        A --> S[Stage digest] --> N[Rolling reboot, hub last] --> H[Health or rollback]
      ```
  - Opus review: OPUS(#VOBP9T7; `code-review`, `security-review`; node authority, digest binding, rollback).
  - Commit: `#VOBP9T7: Add fleet updates`
  - **Round 1 remediation:** separate fleet-wide approval consumption from staging;
    track health before deployment creation; undo partial stages and record cleanup
    failures; recognize bootloader fallback without flipping deployments. Expired
    inbox entries and failed requests no longer block batches. Added orchestration,
    lifecycle, MCP denial and unusual-approval regressions; corrected independent CLI
    self-update and per-node package failure reporting. Hardware-only checks remain
    explicitly listed in `docs/updates.md`.

- #VOBP9T8 Retired (never used). The Phase 9 gate is #VOBP9T38.

- [ ] #VOBP9T9 Owner user and operator shell. Depends on #VOBP9T7.
  - Evidence: config, firstboot, SSH policy and migration hermetic tests; local `mise run check`. Installed boot and migration remain bench checks.
  - PR: owner account, SSH migration, local shell and completions.
    - **Changed:** config, installer, node, CLI, configurator, image, installer drills and runbook.
    - **Risks:** account provisioning, remote access and SSH policy ordering.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        C[Owner config] --> U[User and keys] --> P[Validated SSH policy]
        R[Existing root keys] --> M[Local migration] --> U
      ```
  - Opus review: pending parent review; no review was run by this implementation child.
  - Commit: `#VOBP9T9: Add the owner user and operator shell`

- #VOBP9T10 Retired (never used). The Phase 9 gate is #VOBP9T38.

- [ ] #VOBP9T11 Start Incus at boot behind the fence and keep monitoring alive. Depends on #VOBP9T9. Found on the first real hub install: after a reboot nothing started Incus (disabled by design), so monitoring failed and the hub reported itself offline.
  - Evidence: boot unit ordering and refusal-before-start tests; monitoring host-only samples with unknown workspaces; hub rollup does not mark the node offline or raise missing-workspace alerts; local `mise run check`. Live boot under SELinux remains a bench check.
  - PR: fenced Incus boot start and resilient monitoring.
    - **Changed:** `vegetableos-incus-boot.service`, `veg-node incus-fence` and boot start, firstboot pool gate, node monitoring, hub rollup tests, image checks and docs.
    - **Not changed:** `incus.service` and `incus.socket` stay disabled; VMs never autostart; start admission and policy are unchanged.
    - **Risks:** fence ordering before the daemon; boot ordering of dependent units.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        B[Boot] --> F[Install and validate nft fences] -->|valid| I[Start incus.service] --> N[Ensure workspace bridge]
        F -->|invalid| X[Incus stays stopped, logged]
        I --> M[Monitoring, snapshots, broker, updates]
      ```
  - Opus review: OPUS(#VOBP9T11; `code-review`, `security-review`; fence-before-daemon ordering and no new start path for VMs).
  - Commit: `#VOBP9T11: Start Incus at boot behind the fence and fix machine alert copy`

- [ ] #VOBP9T12 Start work from Canopy. Depends on #VOBP9T11.
  - Exit: Today has a live checklist; owners connect ChatGPT, connect GitHub,
    create appropriately sized workspaces, open T3 Code and start owner templates.
    Every widening operation retains node-verified passkey approval.
  - Evidence: endpoint/authentication/control grammar tests, UI state tests,
    `mise run check`, desktop and mobile screenshots; real-hub checks recorded separately.
  - PR: parent `vob/p9/t9-owner-user`, before the gate.
    - **What:** Canopy as the place to start work (decision 56).
    - **Changed:** owner API, closed node control, workspace defaults, UI and docs.
    - **Not changed:** fleet MCP authority or guest credentials. The route model is the shared `DEFAULT_MODEL` (`gpt-6.1-sol` since 2026-11-03); a stale installed model shows **Update ChatGPT**, applied through the same passkey-approved model-route operation.
    - **Risks:** root-control scope, secret output and resource admission.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        C[Canopy checklist] --> H[Owner session API] --> N[Closed node control]
        N --> P[Passkey verification] --> W[Workspace creation]
        N --> T[Existing owner template start]
      ```
  - Implemented: session-scoped in-memory browser device login, polling/cancel and
    separate exact-config/previous-digest node-passkey route opt-in; independent
    setup statuses, responsive numbered checklist and collapsed completion.
    GitHub manifest provisioning and live T3 detection remain deferred.
    See `docs/start-work.md`; live-hub acceptance remains a deployment check.
  - Round 1 fixes: closed approval grammar, bounded asynchronous login, narrow broker
    config writes, plain approval summaries and inline three-step setup with optional
    T3/GitHub; running tasks are not described as completed work. Re-review pending.
  - Opus review: pending parent re-review after round 1 fixes.
  - Commit: `#VOBP9T12: Start work from Canopy`

- #VOBP9T13 Retired (never used). The Phase 9 gate is #VOBP9T38.

- [ ] #VOBP9T14 Keep nodes awake. Depends on #VOBP9T12. Nodes are always-on appliances, often spare laptops with the lid closed; Fedora's default suspends on lid close, which took the first real hub offline. The same PR stops the serial login prompt from restarting every few seconds on laptops without a UART.
  - Evidence: image checks read the merged logind and sleep configuration (`systemd-analyze cat-config`) for all eight `Handle*`/`IdleAction` keys and the four `Allow*=no` keys, require the masked sleep targets and the serial-getty UART guard; on the real hub the guard skipped a typeless ttyS0 with result `exec-condition` and no restarts; local `mise run check`. A lid-close test on the real hub remains a live check.
  - PR: always-on power policy.
    - **Changed:** `image/rootfs/usr/lib/systemd/logind.conf.d/50-vegetableos-always-on.conf`, `sleep.conf.d/50-vegetableos-never-sleep.conf`, `serial-getty@.service.d/50-vegetableos-real-uart.conf`, `image/Containerfile`, `image/checks/units.sh`.
    - **Not changed:** power-button handling (a deliberate physical shutdown still works).
    - **Risks:** none beyond battery drain on unplugged laptops, which an appliance accepts.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        L[Lid close, sleep key or idle] --> D[logind: ignore] --> U[Node stays up]
        T[Any tool requesting sleep] --> M[Masked sleep targets] --> U
        S[Sleep service started directly] --> P[sleep.conf: Allow*=no] --> U
        G[Serial getty on a typeless ttyS0] --> C[ExecCondition skips it, no restarts]
      ```
  - Opus review: OPUS(#VOBP9T14; `code-review`; no path left that suspends a node).
  - Commit: `#VOBP9T14: Keep nodes awake`

- #VOBP9T15 Retired (never used). The Phase 9 gate is #VOBP9T38.

- [ ] #VOBP9T16 Warn when a node runs on battery. Depends on #VOBP9T14.
  - Evidence: fixture sysfs parsing, inclusive alert thresholds, firing values and recovery, push payloads and UI copy tests; local `mise run check`. Live charger and phone push checks remain required.
  - PR: advisory battery monitoring.
    - **Changed:** node sysfs collection, monitoring metric allowlist, hub battery alerts and push routing, Canopy alert copy and machine battery percentage, monitoring docs.
    - **Not changed:** control operations and power policy.
    - **Risks:** unavailable sysfs readings retain active battery alerts. Discharging warns even with an online charger; low-charge recovery uses hysteresis (above 25% if fired on battery, above 15% if fired and still charging).
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[Host power supply sysfs] --> M[Optional battery metrics] --> R[Hub advisory rules]
        R --> A[Active alerts and recovery] --> U[Canopy and push]
      ```
  - Opus review: OPUS(#VOBP9T16; `code-review`; battery readings and alerts remain advisory).
  - Commit: `#VOBP9T16: Warn when a node runs on battery`

- [ ] #VOBP9T48 Set up the Assistant from Canopy. Depends on #VOBP6T1–#VOBP6T3 and #VOBP9T12.
  - One node-verified change-set approval installs the pinned operator, checks its API and fence, generates a host-only root-0600 password, enables the channel and reloads the hub credential with a delayed restart. Today and Assistant poll closed setup states; repeat approval repairs partial installs.
  - Keep the recipe's broker task-token path and the single ChatGPT route model (`veg_common::DEFAULT_MODEL`, `gpt-6.1-sol` since 2026-11-03; `gpt-5-codex` was retired from the subscription). #VOBP9T20 must formalise this as the **first-party OpenCode on Codex** grant; this task does not implement decision 57's route model.
  - The fleet MCP/Cloudflare Access service identity comes from owner-side Cloudflare setup (#VOBP9T49); a node cannot mint that Cloudflare token. Live containment acceptance remains a bench gate.
  - Evidence: exact signed binding/drift, password mode and non-disclosure, service/reload and UI state tests; `mise run check`. Real hub acceptance remains required.
  - Commit: `#VOBP9T48: Set up the Assistant from Canopy`

- [ ] #VOBP9T49 Provision the Assistant's Access identity during Cloudflare setup.
  - Owner-machine setup and inline personalisation reconcile a dedicated operator service token and a path-scoped `/mcp` Access application. UI and SSH retain owner-only policies.
  - Carry the identity only in the private hub block; hub firstboot consumes it and creates the root-owned 0600 operator recipe config and a dedicated fleet MCP bearer.
  - Existing hubs: `veg cloudflare setup --operator-access` sends the identity through SSH stdin to the root-only importer. No Cloudflare API credentials reach the hub or guest.
  - The tunnel gets a separate owner-verified `/mcp` ingress rule bound only to the MCP app AUD. Fleet MCP accepts Cloudflare's service-token JWT form (`aud` as one string) and its forwarded `CF_Authorization` cookie, and still refuses any other cookie and any `Origin` (both observed on the live hub).
  - Validate mocked Cloudflare rotation, secret transport/scrubbing, import validation and bearer scope; run the full local gate.
  - Depends on #VOBP9T48. Commit: `#VOBP9T49: Provision the Assistant's Access identity during Cloudflare setup`.

- [ ] #VOBP9T50 Connect GitHub from Canopy. Depends on #VOBP9T12 and #VOBP4T2–#VOBP4T3.
  - Create the App through a session-bound manifest callback; convert and stage secrets on the hub only. Node-verified passkey approval binds the exact credential digest before installation.
  - Discover installations and repositories with host-signed App JWTs. Fail closed on broken keys, missing permissions and incomplete inventories.
  - Workspace repository provisioning remains explicitly unavailable in Canopy; preserve the publisher runbook and all repository/publication passkey guards.
  - Commit: `#VOBP9T50: Connect GitHub from Canopy`

- [ ] #VOBP9T52 Bind a GitHub repository to a workspace. Depends on #VOBP9T50 and #VOBP3T5.
  - Prepare a canonical node passkey operation from fresh App discovery, binding repository and installation IDs, default branch, workspace and exact receiver/publication configuration digests. Re-discover before consumption and refuse drift.
  - Provision receiver state inside its DynamicUser namespace, separate public receiver and root-private publication configs, real ledger paths, locks and root-owned publication repositories. Preserve every publisher guard; enable only after quota and configuration validation and daemon-reload.
  - Unbind with an exact-operation passkey, disable the receiver and preserve repositories and ledgers. Rebinding to a different repository requires a new explicit approval.
  - Report per-workspace readiness only after configuration validation and receiver enablement. Document the host-mediated Git bundle staging fallback and guarded publication; direct guest transport and a Canopy publish button remain separate work.
  - Implementation status: owner-only node prepare/apply, fresh-discovery drift refusal, separate configs, namespace provisioning, bounded-filesystem validation, lifecycle, unbind, readiness and Canopy controls are implemented. Live first-publish acceptance remains for the parent on the hub; this entry stays open until that evidence is recorded.
  - Evidence required: loopback discovery, operation drift, provisioning modes/owners/configuration, unexpected-state refusal, service lifecycle, status and UI; full local gate and live first-publish acceptance.
  - Commit: `#VOBP9T52: Bind a GitHub repository to a workspace`

- [ ] #VOBP9T51 Allow T3 Connect in approved workspaces. Depends on #VOBP4T2, #VOBP4T9 and #VOBP9T12.
  - Decision 58 permits owner-managed T3 OAuth in individually approved workspaces; recommend a dedicated fleet account and display the account-management risk.
  - Node passkey approval binds workspace address, previous grant, exact hosts, install expiry, firewall and guest environment. Stop before applying or removing access.
  - Exact source-bound IPv4 TCP 7844 Cloudflare edge exceptions, restricted argotunnel DNS and per-workspace proxy policy; all other fences remain fail closed.
  - Provision service.env through Incus on start; Canopy requests approval and explains owner login and disable steps.
  - Evidence: binding/drift, firewall/removal, DNS, proxy, provisioning and UI tests; full local gate. Live cloudflared acceptance remains a bench gate.
  - Commit: `#VOBP9T51: Allow T3 Connect in approved workspaces`

- [ ] #VOBP9T53 Add a workspaces overview and delete in Canopy. Depends on #VOBP9T12 and #VOBP9T51.
  - List workspaces across machines with independent loading/error states, shared machine cards, lifecycle and T3 Connect actions, SSH setup and a create entry point.
  - Require typed-name confirmation followed by a node-verified, single-use, 300-second passkey approval bound to node, workspace, Incus creation/config identity and disk configuration before stopping and permanently deleting through the existing cleanup routine.
  - State plainly that deletion removes the VM, /workspace disk and all snapshots irreversibly; restore cannot recover it and external effects remain. Fleet MCP tools remain unchanged.
  - Test identity drift, stop/delete ordering, panic/restore barriers, owner-only routing, closed diagnostics, confirmation and partial-machine failure. Run the full local gate; no image build.
  - Commit: `#VOBP9T53: Add a workspaces overview and delete in Canopy`

- [ ] #VOBP9T54 Manage fleet skills and AGENTS.md from Canopy. Depends on #VOBP9T12 and #VOBP4T3.
  - Decision 59: owner-session settings manage exact Git commit skill pins and fleet instructions without a passkey; fleet MCP and Assistant cannot mutate them.
  - Host fetch validates HTTPS repositories, bounded skill trees and SKILL.md; nodes sync running workspaces and refresh all CLI locations on start.
  - Tests: hostile URLs/trees, pinning, owner-only routes, MCP exclusion, delivery/removal and Canopy flows; full local gate.
  - Commit: `#VOBP9T54: Manage fleet skills and AGENTS.md from Canopy`

- [ ] #VOBP9T55 Let workspaces run commands in other workspaces through the VegetableOS MCP. Depends on #VOBP4T2, #VOBP4T5 and #VOBP9T12.
  - Decision 60: standing directed workspace pairs; one node-verified passkey binds all pairs, limits, previous policy and workspace incarnations. No per-call grants.
  - Tenant capability establishes source; root-local node endpoint rechecks policy and live workspace state before Incus exec as ubuntu. Same node only; no network or SSH changes.
  - Default MCP registrations, peer discovery, bounded command execution, append-only host audit, and Canopy access editor/activity.
  - Evidence: policy, binding/drift, capability spoofing, limits, argv/environment, panic, audit and UI tests; full offline local gate. Live Incus acceptance remains a bench gate.
  - Commit: `#VOBP9T55: Let workspaces run commands in other workspaces through the VegetableOS MCP`

- [ ] #VOBP9T56 Skip busy timers and migrate the node ledger at boot. Depends on #VOBP9T2 and #VOBP6T4.
  - Migrate the host node ledger before readers start; older ledgers remain actionable and newer schemas are refused without losing node reachability.
  - Audit every timer and periodic node entry point; skip only lifecycle contention, log once per cycle, and preserve real failures. Update workers and boot health wait briefly for short operations.
  - Evidence: held-lock and lock-I/O-error regression tests; timer audit and full offline local gate in the implementation handoff.
  - Tick older-template workspaces whose recorded isolation validates; report upgrade available without failing stopped workspaces, and refuse drift or newer templates. Snapshots cover local disk only.
  - PR: `vob/p9/t56-busy-timers` (stacks on `vob/p9/t2-attention`).
  - Opus review: pending; independent review required before the Phase 9 gate.
  - Commit: `#VOBP9T56: Skip busy timers and migrate the node ledger at boot`

- [ ] #VOBP9T59 Pin the owner's production release key. Depends on #VOBP7T5. Implements decision 61.
  - Pin only the founder's public Ed25519 key in `releases/keys.json`; the private key stays offline with the founder. The TEST fixture key is never pinned.
  - Production verification (Rust, CLI, node updates and the configurator) accepts only releases signed with the pinned key and refuses fixture-signed releases.
  - Evidence: tests assert the production list is exactly the owner's key, excludes the fixture key, refuses a fixture-signed release, and that `publish` allows only the owner's key. Still required: the founder's first signed release verifying with `release verify` and on the hub through a local update source (decision 62); that proves the pinned hex is a usable Ed25519 key.
  - PR: `vob/p9/t59-release-key` (stacks on `vob/p9/t56-busy-timers`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T59: Pin the owner's production release key`

- [ ] #VOBP9T60 Allow release ISOs up to 4 GiB. Depends on #VOBP9T59. Implements decision 63.
  - The generic ISO measured 2,541,252,608 bytes on 2026-11-05 (hub36 build), above the old 2 GiB format cap, so `release manifest` refused it. Raise `MAX_ISO_SIZE` to 4 GiB minus one byte in `veg_common::release` and the configurator's `release.ts`; do not slim the image.
  - GitHub's per-asset limit (under 2 GiB) still applies to GitHub Releases: `release.yml` keeps its check, `publish` refuses an ISO of 2 GiB or more before signing, and while the repository is private the media and manifest come from the owner-supplied source (decision 62). Hosting larger public media is decided at beta exit.
  - Evidence: Rust and configurator tests accept 2,541,252,608 bytes, exactly 2 GiB and the new maximum, and refuse zero and the maximum plus one; an xtask test shows `publish` refuses 2 GiB and today's ISO before signing.
  - PR: `vob/p9/t60-iso-cap` (stacks on `vob/p9/t59-release-key`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T60: Allow release ISOs up to 4 GiB`

- [ ] #VOBP9T57 Make Canopy usable for non-technical owners. Depends on #VOBP9T60.
  - Improve first-task setup, approvals, workspace navigation, connections, feedback and accessibility through independent UX review rounds.
  - Preserve node-verified passkeys, exact-name deletion, signed parameters and local-disk-only restore scope.
  - Evidence: full local gate, behaviour tests, comparable mobile/desktop screenshots and two independent Sol UX reviews per round.
  - PR: `vob/p9/t57-plain-canopy` (stacks on `vob/p9/t59-release-key`).
  - Commit: `#VOBP9T57: Make Canopy usable for non-technical owners`

- [ ] #VOBP9T58 Guide owners through the install. Depends on #VOBP9T57.
  - Explain prerequisites and guide local installer preparation, boot, dashboard and passkey handoff in plain language.
  - Block unavailable browser preparation before collecting settings; production release-key pinning remains a founder decision with no verification bypass.
  - Preserve generic secret-free release media, local personalisation, explicit disk erasure consent and node-verified joining.
  - Evidence: install behaviour tests, full local gate and mobile/desktop configurator screenshots with independent UX reviews.
  - PR: `vob/p9/t58-guided-install` (stacks on `vob/p9/t57-plain-canopy`).
  - Commit: `#VOBP9T58: Guide owners through the install`

- [ ] #VOBP9T61 Remove task templates and budgets. Depends on #VOBP9T58.
  - Remove template stores, approvals, API/UI and fleet grammar; start existing workspaces with normal lifecycle checks. Migrate old mappings by logged, idempotent removal. Remove spending ceilings and reservations while preserving request safety and read-only workspace usage.
  - Evidence: workspace lifecycle/prompt/migration tests; streaming broker usage, overflow/restart and restore-scope tests; updated bench scripts; full local gate. Review record: `reviews/p9/VOBP9T61.md`.
  - PR: `vob/p9/t61-no-templates`.
  - Opus review: CLEAN REVIEW in round 4; `reviews/p9/VOBP9T61.md`. Full local gate passed; live bench execution remains with the parent.
  - Commit: `#VOBP9T61: Remove task templates and budgets`

- [ ] #VOBP9T62 Route every T3-supported agent through CLIProxyAPI. Depends on #VOBP9T61.
  - Template 3.4.0 installs Codex and OpenCode by default with the workspace broker endpoint/token and auto-approved tenant MCP. Existing workspaces use the signed template update path; old egress configs remain supported.
  - Settings → Models lists redacted hub ChatGPT accounts and live CLIProxyAPI models, reuses the session-bound device login, and signs out accounts. Account sign-in/out needs only the owner session; model-route enablement still needs a node-verified passkey. Management API stays disabled.
  - Scope conflict: decisions 23–25/47 still prohibit Claude and non-ChatGPT subscriptions. Cursor requires its own credential; Grok Build/fx require TLS (fx permits HTTP only on localhost); Antigravity needs a Gemini-compatible endpoint. The existing bridge broker offers OpenAI-compatible HTTP. Excluded pending founder direction; no guest provider credentials are introduced.
  - Prompts remain bounded untrusted ledger data: no supervised default-agent job/selection exists, and launching an unmanaged second agent alongside T3 risks concurrent workspace edits. The API states this limit explicitly.
  - Evidence: config/token isolation, account redaction, hub owner API, Models component tests and full local gate. Parent bench evidence is mandatory before #VOBP9T38: signed 3.4.0 refresh, a live T3 → OpenCode → broker turn with tenant MCP, a long peer command, and compaction/byte-admission verification. See `docs/decisions/t3-workspace-agents.md`.
  - PR: `vob/p9/t62-agents-cliproxy`.
  - Opus review: **CLEAN REVIEW** after three rounds; record `reviews/p9/VOBP9T62.md`. Live bench acceptance remains required before the Phase 9 gate.
  - Commit: `#VOBP9T62: Route every T3-supported agent through CLIProxyAPI`

- [ ] #VOBP9T63 Set up T3 Code for a workspace in one step. Depends on #VOBP9T62.
  - Export a self-contained hub + workspace SSH config; `--write` updates the managed workspace block while preserving existing hub routes. Diagnose local cloudflared/Access prerequisites on stderr.
  - Fetch pinned, hash-verified T3 0.1.6 on the owner computer and transfer it over SSH into the guest runtime cache; no guest download or policy change. Canopy offers a copyable setup command and SSH host; Connect instructions require existing opt-in.
  - Evidence: isolated-HOME CLI tests, injectable prerequisite probes, Canopy action tests, and full local gate.
  - PR: `vob/p9/t63-t3-setup`.
  - Opus review: **CLEAN REVIEW**, round 5; [review record](../reviews/p9/VOBP9T63.md). Full local gate passed (298 UI tests); live desktop/bench validation remains separate.
  - Commit: `#VOBP9T63: Set up T3 Code for a workspace in one step`

- [x] #VOBP9T64 Let workspaces reach each other by default. Depends on #VOBP9T61.
  - Decision 67: default same-node tenant MCP execution without stored pairs or passkey. Reuse peer discovery with plain names and running status; remove policy APIs, approval and Canopy configuration.
  - Keep live instance checks, operator exclusion, self/stopped refusal, limits, typed BUSY, audit and retention. Migrate the legacy SQLite policy table once with a removal audit; preserve command history.
  - Evidence: default access in both directions, cross-node refusal, discovery, idempotent migration and command/refusal audit tests; `mise run check` PASS on db-xps-02 (155.32 s); narrow peer-access suite PASS (17 tests).
  - PR: `vob/p9/t64-peer-default` (stacks directly on `vob/p9/t61-no-templates`; independent of T62/T63).
  - Opus review: **CLEAN REVIEW**, round 2; [record](../reviews/p9/VOBP9T64.md).
  - Commit: `#VOBP9T64: Let workspaces reach each other by default`

- [x] #VOBP9T65 Deploy skills per workspace. Depends on #VOBP9T64.
  - Deploy pinned host-fetched skills to all workspaces by default or explicit node/workspace targets. Canopy Set up and owner-session CLI list/add/update/remove reuse the hub API; fleet editor stays under Settings.
  - Evidence: shared targeting/exclusion/migration tests, existing guest managed-skill removal tests, stale API and Canopy draft tests, CLI mutation tests, Canopy targeting tests, and `mise run check`.
  - PR: `vob/p9/t65-workspace-skills`.
  - Opus review: CLEAN REVIEW, round 2; `reviews/p9/VOBP9T65.md`.
  - Commit: `#VOBP9T65: Deploy skills per workspace`

- [x] #VOBP9T66 Edit AGENTS.md per workspace. Depends on #VOBP9T65.
  - Edit optional workspace AGENTS.md in Canopy Set up or owner-computer `veg workspace agents-md show|set|clear`. Preserve Settings fleet text and built-ins; push on save and start in built-in → fleet → workspace order.
  - Evidence: merge/clear and hostile-path guest script tests, scoped shared validation and migration, hub replacement/conflict tests, CLI show/set/clear and size tests, Canopy save/clear/stale/UTF-8 tests, and full `mise run check`.
  - PR: `vob/p9/t66-workspace-agents-md`.
  - Opus review: CLEAN REVIEW, round 1; `reviews/p9/VOBP9T66.md`.
  - Commit: `#VOBP9T66: Edit AGENTS.md per workspace`

- [x] #VOBP9T67 Manage MCP servers per workspace. Depends on #VOBP9T66.
  - Owner-session Canopy/API and CLI add/remove/list, scoped root node controls, revisioned guest push on save/start, mandatory veg-mcp and per-harness managed entries. Static Apache-2.0 offline reference catalog with host-side SHA-256 verification; custom installed commands and remote HTTP/SSE endpoints never open guest egress. Environment names only; T3 Code supplies secrets (decision 66). See `docs/decisions/workspace-mcp.md`.
  - Evidence: per-harness generation/removal/idempotence, builtin protection, secret-literal and catalog-pin validation, workspace scoping, owner authorization, CLI and Canopy tests; full `mise run check`.
  - PR: `vob/p9/t67-workspace-mcp`.
  - Opus review: CLEAN REVIEW, round 3; `reviews/p9/VOBP9T67.md`.
  - Commit: `#VOBP9T67: Manage MCP servers per workspace`

- [x] #VOBP9T68 Add simple egress checkboxes per workspace. Depends on #VOBP9T67.
  - Expose owner-session peer, private LAN and public IPv4 checkboxes, default off. Direct routed egress and NAT use the existing atomic nftables fence; host INPUT/OUTPUT stays fixed and forwarded control ports stay excluded. Stop before durable changes; boot/start reapply and delete removes settings. No MCP or Assistant mutation.
  - Evidence: all eight rule combinations, host fence and port exclusions, default/persistence/removal, owner-route authorization and MCP refusal tests; generated JSON from the Network show API/CLI; full local gate. Real nftables load/list tests cover all eight combinations in isolated namespaces. The parent performs bench packet validation, including NetworkManager reconnect and revocation.
  - PR: `vob/p9/t68-egress-boxes-v2`.
  - Opus review: CLEAN REVIEW (original 4 rounds; restacked confirmation 1 round); [record](../reviews/p9/VOBP9T68.md).
  - Commit: `#VOBP9T68: Add simple egress checkboxes per workspace`

- [x] #VOBP9T69 Simplify Canopy to models and workspaces. Depends on #VOBP9T68.
  - Primary navigation contains Models, Workspaces and Settings. Models retains T62 component boundaries. Workspace links open Set up with T3 Code first, skills/AGENTS.md/MCP, Network, existing agent controls and read-only daily usage. Creation keeps its passkey.
  - Settings retains machines/adoption, fleet instructions, updates, records/monitoring, Assistant, connections, approvals and recovery. Old routes redirect with query/hash intact. Existing runtime, repository and deletion controls remain available.
  - Evidence: route/navigation/focus, workspace lifecycle/deletion/network and scoped delayed usage behaviour tests; full local gate. Before/after Models, workspace list and Set up screenshots at 390/1280 px: `/home/lode/.t3/vob-ux-iterations/t69/` (mock API fixture, no live connection or passkey claim).
  - PR: `vob/p9/t69-simple-canopy`.
  - Opus review: CLEAN REVIEW (3 rounds); [record](../reviews/p9/VOBP9T69.md).
  - Commit: `#VOBP9T69: Simplify Canopy to models and workspaces`

- [x] #VOBP9T71 Redesign the workspace page. Depends on #VOBP9T69. Implements the workspace page audit (`vob-ux-iterations/t71/AUDIT.md`): the founder's verdict on the live page was that it was unusable.
  - The workspace page has a real header (name, status pill with a dot and a word, machine) with one primary action (Start when stopped, Open in T3 Code when running) and an actions menu for Stop and Delete. Four deep-linkable tabs: Set up (three numbered T3 Code steps with copy buttons, a security and troubleshooting disclosure, agent status, and a summary rail), Agent context (skills, AGENTS.md, MCP servers), Network (the three boxes), Settings (resources, repository row with a Connect flow, T3 Connect with its risks at the decision point, read-only usage, danger zone with exact-name delete). The old workspace URL redirects to Set up.
  - Shell polish: full-height sidebar, one type scale, semantic status tokens, buttons for actions and links for navigation. The list page shows workspace cards. No new runtime dependencies; no fonts or analytics.
  - Evidence: route, header action, menu keyboard, tab deep-link, settings, T3 Connect confirmation, guide and card tests; full local gate. Screenshots at 390/1280 px for every tab in the running and stopped states plus browser checks (no horizontal overflow, 44 px targets, 4.5:1 text, skip link first, sticky sidebar) in `/home/lode/.t3/vob-ux-iterations/t71/` (mock API fixture, no live connection or passkey claim).
  - PR: `vob/p9/t71-workspace-page`.
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T71: Redesign the workspace page`

### Multi-provider design and queued follow-up

T19–T47 are queued, not in this round, superseded in part by #VOBP9T70.
T38 remains the existing Phase 9 gate; T39–T47 were unused on this base and
retain their original IDs. No ID was reused or renumbered. Retired IDs stay retired.
Original queued task text below is historical scope, not authorization to add budgets
or require passkeys for owner-session account sign-in/sign-out. Proprietary CLIs
remain runtime-only; existing Apache-licensed template tools remain permitted.

- [ ] #VOBP9T18 Design multi-provider fleet models. Depends on #VOBP9T16, #VOBP9T61 and #VOBP9T62.
  - Scope: Record founder decision 57 and the hub-only architecture, pinned provider inventory, protocol accounting, licence-safe installs and implementation plan in docs/design/multi-provider.md.
  - Evidence: Documentation links and full local gate; distinguish verified support from integration blockers.
  - PR: `vob/p9/t18-multi-provider-design-v2`.
    - **Changed:** Decision 57 and design docs.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** policy and implementation claims diverge.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Founder decision] --> B[Design] --> C[Scoped tasks]
      ```
  - Opus review: OPUS(#VOBP9T18; `code-review`; policy and implementation claims diverge; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T18: Design multi-provider fleet models`

### Multi-provider stack 1: Codex and Claude end to end

Historical proposal, queued and superseded in part by T70; not this round.
The original review order below is not an
artificial dependency chain: T27 needs T19 contracts, and T36 needs policy/adapter;
they need no deferred protocol work. The gate remains last in this stack.

- [ ] #VOBP9T19 Pin Codex and Claude compatibility contracts. Depends on #VOBP9T18.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Audit Codex and Claude Code only: exact versions, upstream URLs/digests, licences/notices, endpoint overrides, auth carriers and retry/telemetry controls. Pin CLI-specific header values (including anthropic-version/beta), request-byte input bounds plus fixed injection allowance, and cancellation propagation. Defer other providers to stack 2; do not change the no-plugin pin.
  - Evidence: Mock endpoint capture for Codex and Claude, complete artifact dependency locks, licence evidence; incompatible clients remain blocked.
  - PR: pin codex and claude compatibility contracts.
    - **Changed:** Compatibility manifests and protocol fixtures.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** vendor CLI needs guest OAuth or has no custom endpoint.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Pinned source] --> B[CLI audit] --> C[Compatibility fixtures]
      ```
  - Opus review: OPUS(#VOBP9T19; `code-review`; vendor CLI needs guest OAuth or has no custom endpoint; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T19: Pin Codex and Claude compatibility contracts`

- [ ] #VOBP9T20 Bind task tokens to approved provider routes. Depends on #VOBP9T19.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add versioned provider/CLI/protocol/model route records and scoped child tokens sharing task/day budgets. Extend exact prior/proposed digest passkey operations to each node; the hub independently verifies the same assertion for every node portion and stores per-node grants. Define and store the hub-side narrowing day/concurrency limits and hub-coordinated passkey-approved allocation transfers; the hub ingress relay enforces them from #VOBP9T22. Include per-pinned-CLI header allowlists and approved expansion values. Preserve Codex quotas and explicit first-party OpenCode on Codex grants for Rakazo, the OpenCode operator/Assistant and CI reviews; no new providers for these consumers.
  - Evidence: Wrong vendor/model/protocol, alias collision, stale revision, replay, partial batch and restore tests; forged spoke grants, stored hub limit records (enforced in #VOBP9T22) and allocation-transfer crash tests. Test all named first-party consumers keep working with UI copy “ChatGPT/Codex only; other providers require a separate decision”.
  - PR: bind task tokens to approved provider routes.
    - **Changed:** Broker policy and approval types.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** profile tokens cannot attest guest executables.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Passkey] --> B[Node policy] --> C[Scoped tokens]
      ```
  - Opus review: OPUS(#VOBP9T20; `code-review`; profile tokens cannot attest guest executables; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T20: Bind task tokens to approved provider routes`

- [ ] #VOBP9T21 Centralize and harden the hub model adapter. Depends on #VOBP9T20.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Keep one adapter on hub loopback, validate approved multi-provider stores/config, separate root management secret, disable panel/retries/fallbacks. Add staging/atomic pool reload. Preserve spoke adapters until T22 proves their replacement relay; no credential copying. No key is readable by veg-hub.
  - Evidence: Root ownership, symlink, store-schema, config drift, wrong key, migration and secret namespace tests.
  - PR: centralize and harden the hub model adapter.
    - **Changed:** Adapter deployment and host control.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** reload or migration interrupts active requests.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Approved policy] --> B[Hub adapter] --> C[Vendor pools]
      ```
  - Opus review: OPUS(#VOBP9T21; `code-review`; reload or migration interrupts active requests; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T21: Centralize and harden the hub model adapter`

- [ ] #VOBP9T22 Stream broker requests over fleet mTLS. Depends on #VOBP9T21.
  - Status: **Superseded by #VOBP9T115 under decision 73.** The historical limits/grants below are not current requirements.
  - Scope: Add bounded streams on the existing node listener: veg-hub checks certificate/node ID only, then hands off over a peer-checked Unix socket to a separate root-owned or dedicated-user model-ingress relay. Only that relay reads the adapter key and enforces independently stored grants/day/concurrency limits. Bind route revision and reservation context; keep streams separate from command polling. Propagate cancellation through relay request context to CLIProxyAPI and its upstream HTTP call. Retire each spoke adapter/key only after a working relay cutover, with draining and atomic switch; never copy OAuth stores.
  - Evidence: Two-node fixtures, wrong certificate/path, revocation, backpressure, cancellation and hub-down charging; panic remains responsive. Prove veg-hub cannot read the key, compromised spokes cannot exceed grants, upstream calls abort, and Codex works before/after spoke retirement.
  - PR: stream broker requests over fleet mtls.
    - **Changed:** Fleet model transport and root relay.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** ambiguous disconnect must retain reservation.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Node broker] --> B[Fleet mTLS veg-hub] --> C[Unix socket ingress relay] --> D[Hub adapter]
      ```
  - Opus review: OPUS(#VOBP9T22; `code-review`; ambiguous disconnect must retain reservation; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T22: Stream broker requests over fleet mTLS`

- [ ] #VOBP9T23 Add Anthropic Messages admission and accounting. Depends on #VOBP9T22.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add bounded Messages/count_tokens and CLI-required model reads; profile-specific auth/header/body validators, tools and SSE. Count cache and cumulative output correctly; reserve counted admitted body bytes plus fixed injection allowance and maximum output, never model context capacity. Reject unknown header values; require route approval for cost/reach expansion. Release count_tokens token reservations only after proven non-generating completion, retain request charges and ambiguous reservations.
  - Evidence: Pinned Claude fixtures for JSON/SSE, cache, reasoning, duplicate events, missing usage, count calls, overflow and abort; parallel Claude main/small/subagent reservations use actual admitted sizes without context-window starvation.
  - PR: add anthropic messages admission and accounting.
    - **Changed:** Broker Messages protocol.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** cache or stream totals undercount spend.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Scoped token] --> B[Messages admission] --> C[Durable settlement]
      ```
  - Opus review: OPUS(#VOBP9T23; `code-review`; cache or stream totals undercount spend; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T23: Add Anthropic Messages admission and accounting`

- [ ] #VOBP9T25 Add approved Codex and Claude sign-ins. Depends on #VOBP9T23.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Combine Codex device codes and the Claude callback in one session-bound in-memory login task with fresh hub-node passkey approval, bounded parsers and atomic staged store commit. Preserve working credentials on failure. Bind Claude state/PKCE, exact loopback redirect and expiry; paste over the session, never fetch pasted URLs or accept raw tokens. Isolate callback listeners; defer other provider sign-ins.
  - Evidence: Session/CSRF/replay, concurrency, timeout/cancel, regional mismatch, unexpected account, false-success and no-secret-log tests; wrong state/port/provider, duplicate callback params, malicious URLs and wildcard-listener isolation.
  - PR: add approved codex and claude sign-ins.
    - **Changed:** Hub node login control and owner API.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** upstream output and key minting contain secrets.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Passkey session] --> B[Device consent] --> C[Hub store]
      ```
  - Opus review: OPUS(#VOBP9T25; `code-review`; upstream output and key minting contain secrets; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T25: Add approved Codex and Claude sign-ins`

- [ ] #VOBP9T27 Hydrate workspace CLI artifacts from node-local pins. Depends on #VOBP9T19; ordered after #VOBP9T25 in this stack.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Implement upstream-only digest-verified fetch/cache and journaled workspace install mechanism. Fetch enabled Claude Code and Codex only through one path; remove baked Codex and bake no vendor CLI, Apache-licensed ones included. Disabled providers show unavailable without blocking readiness. Verify digest first, then extract as an unprivileged sandboxed user with path, expanded-size and file-count limits; no network or installer execution. Publish the shared task-private config and loopback relay mechanism, not every vendor launcher.
  - Evidence: Digest-before-extract, sandbox, oversized archive, disabled-provider outage, traversal/tamper, local cache, interrupted install, restore inventory and no-redistribution tests.
  - PR: hydrate workspace cli artifacts from node-local pins.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Node fetch] --> B[Verified cache] --> C[Workspace install]
      ```
  - Opus review: OPUS(#VOBP9T27; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T27: Hydrate workspace CLI artifacts from node-local pins`

- [ ] #VOBP9T28 Configure Claude Code with task-scoped broker access. Depends on #VOBP9T23, #VOBP9T25 and #VOBP9T27.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add pinned Claude runtime manifest and launcher, exact primary/small/subagent models and isolated config. Retain Codex behavior and clear inherited vendor credentials.
  - Evidence: Mock Claude Messages/auth/base URL, login refusal, updater/telemetry egress and wrong-profile tests.
  - PR: configure claude code with task-scoped broker access.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Claude Code] --> B[Task profile] --> C[Messages broker]
      ```
  - Opus review: OPUS(#VOBP9T28; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T28: Configure Claude Code with task-scoped broker access`

- [ ] #VOBP9T36 Show read-only subscription state in Canopy. Depends on #VOBP9T20 and #VOBP9T21; ordered after #VOBP9T28 in this stack.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add hub-only closed model-status verb, fixed v8 credential/health/catalog GETs and allowlisted DTO. Show passive quota freshness separately from local budgets; VegetableOS sign-in/route approval actions never proxy management. Label per-CLI cross-vendor settings explicitly, disclose token/executable identity limits, show installed-but-unavailable blockers and first-party OpenCode on Codex-only status. New routes outside this slice stay unavailable.
  - Evidence: Secret canaries, hostile metadata/errors, unavailable/stale quotas, fixed-path enforcement, session access and UI state tests.
  - PR: show read-only subscription state in canopy.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Loopback status] --> B[Closed DTO] --> C[Canopy]
      ```
  - Opus review: OPUS(#VOBP9T36; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T36: Show read-only subscription state in Canopy`

- [ ] #VOBP9T37 Verify multi-provider accounting and containment. Depends on #VOBP9T19–#VOBP9T23, #VOBP9T25, #VOBP9T27, #VOBP9T28 and #VOBP9T36.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Run two-node model relay and guest isolation drills, concurrent task/day/fleet-allocation budgets, restore/restart, protocol-drift and hub-down cases. Verify Codex/Claude only, first-party consumer continuity, hub key isolation, independent grants, header allowlists, request-sized parallel reservations, count-call release and upstream cancellation. New Codex/Claude routes stay inactive until this evidence passes; other providers remain deferred/unavailable.
  - Evidence: Full mise run check plus real guest scans, five-second revocation, no-secret evidence and one owner-consented live turn per newly enabled provider; no invented live evidence.
  - PR: verify multi-provider accounting and containment.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Protocol fixtures] --> B[Two-node drills] --> C[Activation evidence]
      ```
  - Opus review: OPUS(#VOBP9T37; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T37: Verify multi-provider accounting and containment`


### Multi-provider stack 2: deferred follow-up, outside the week-9 slice

Not required for the soak or Phase 10. Base this separate stack on the approved
T38 tip. Review order: T39 → T40 → T41 → T42 → T43 → T44 → T45 → T46 → T47.
T42–T45 share prerequisites and need not depend on each other. Each enabled CLI
uses the common fetch path; installed but unsafe integrations stay unavailable.
No provider activation before T46; T47 is this stack's final gate.

- [ ] #VOBP9T39 Pin deferred CLI contracts and sign-ins. Depends on #VOBP9T38.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Audit Gemini, Qwen, Antigravity, Kimi, Grok, Devin and Muse artifacts, licences, endpoint overrides and safe hub sign-ins. Extend the merged login worker to audited device/callback flows, with regional pool isolation and Meta key minting host-only. Use the common enabled-only fetch path. Preserve first-party Codex-only consumers.
  - Evidence: Exact digest/licence and mock endpoint evidence; login state/session/CSRF/cancel tests. Installed clients without safe login or endpoint override show unavailable; credentials never enter a VM.
  - PR: pin deferred cli contracts and sign-ins.
    - **Changed:** Deferred provider integration and evidence only.
    - **Risks:** Credential-free compatibility or upstream drift; unavailable routes stay blocked.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Pinned artifacts] --> B[Hub sign-ins] --> C[Unavailable or reviewed route]
      ```
  - Opus review: OPUS(#VOBP9T39; `code-review`; decision 57, credential isolation, exact route grants and conservative accounting).
  - Commit: `#VOBP9T39: Pin deferred CLI contracts and sign-ins`

- [ ] #VOBP9T40 Add Gemini generation admission and accounting. Depends on #VOBP9T39 and #VOBP9T23.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add bounded generateContent, streamGenerateContent and countTokens plus filtered model reads. Define thought/cache usage semantics and conservative unknown-usage settlement. Keep Interactions/media/remote tools disabled.
  - Evidence: Pinned Gemini fixtures for query/path validation, stream boundaries, thought/cache totals, malformed usage and cancellation.
  - PR: add gemini generation admission and accounting.
    - **Changed:** Broker Gemini protocol.
    - **Not changed:** unrelated phase work; security invariants.
    - **Risks:** translation changes token semantics.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Scoped token] --> B[Gemini admission] --> C[Durable settlement]
      ```
  - Opus review: OPUS(#VOBP9T40; `code-review`; translation changes token semantics; decision 57 and design acceptance criteria).
  - Commit: `#VOBP9T40: Add Gemini generation admission and accounting`

- [ ] #VOBP9T41 Integrate Gemini Qwen and Antigravity routes. Depends on #VOBP9T39 and #VOBP9T40.
  - Antigravity delivery is superseded by #VOBP9T103; the other provider work remains queued.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Merge former Google/Qwen gap and profile tasks. Close Gemini/Qwen gaps only through a reviewed digest-pinned CLIProxyAPI integration; no dynamic plugins. Install enabled CLIs with credential-free endpoint settings and fixed loopback relay if needed. Gemini/Qwen default to their vendors; Antigravity permits any signed-in subscription, including Claude/OpenAI, through explicit per-CLI approved cross-vendor settings and exact pools/models.
  - Evidence: Mock all three CLIs, safe login, header allowlists, URL/auth handling, cross-vendor on/off approval, telemetry/updater negatives; unresolved integrations installed but unavailable.
  - PR: integrate gemini qwen and antigravity routes.
    - **Changed:** Deferred provider integration and evidence only.
    - **Risks:** Credential-free compatibility or upstream drift; unavailable routes stay blocked.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Reviewed adapter] --> B[CLI route settings] --> C[Exact subscription pools]
      ```
  - Opus review: OPUS(#VOBP9T41; `code-review`; decision 57, credential isolation, exact route grants and conservative accounting).
  - Commit: `#VOBP9T41: Integrate Gemini Qwen and Antigravity routes`

- [ ] #VOBP9T42 Configure Kimi Code with regional task profiles. Depends on #VOBP9T39, #VOBP9T40 and #VOBP9T41; ordered here for review.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add the audited current Kimi CLI artifact/licence, task-private custom provider config and regional pool binding. Block newer incompatible proprietary replacements until reviewed.
  - Evidence: Mock Kimi config/token transport, region mismatch, missing endpoint override and updater negatives.
  - PR: configure kimi code with regional task profiles.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Kimi CLI] --> B[Regional profile] --> C[Hub pool]
      ```
  - Opus review: OPUS(#VOBP9T42; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T42: Configure Kimi Code with regional task profiles`

- [ ] #VOBP9T43 Configure the official Grok CLI task profile. Depends on #VOBP9T39, #VOBP9T40 and #VOBP9T41; ordered here for review.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Install only the audited official xAI artifact, licence and notices; implement its proven custom-endpoint configuration. No unrelated third-party grok package or guest OAuth substitute.
  - Evidence: Mock CLI endpoint/key capture, xAI-only allowlist, zero vendor credentials and retry/telemetry checks.
  - PR: configure the official grok cli task profile.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Grok CLI] --> B[Scoped profile] --> C[xAI pool]
      ```
  - Opus review: OPUS(#VOBP9T43; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T43: Configure the official Grok CLI task profile`

- [ ] #VOBP9T44 Configure credential-free local Devin CLI access. Depends on #VOBP9T39, #VOBP9T40 and #VOBP9T41; ordered here for review.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add pinned upstream artifact and local-only broker configuration if supported. Disable cloud handoff and guest login; keep unavailable if mandatory account tokens or endpoint constraints prevent integration. Allow any signed-in subscription through explicit per-CLI cross-vendor settings, including Claude/OpenAI; test approval and exact model/pool scope.
  - Evidence: Mock local CLI turn, cloud/credential negatives, exact model allowlist and blocked integration state.
  - PR: configure credential-free local devin cli access.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Devin CLI] --> B[Local broker profile] --> C[Approved pool]
      ```
  - Opus review: OPUS(#VOBP9T44; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T44: Configure credential-free local Devin CLI access`

- [ ] #VOBP9T45 Configure Muse Code with scoped broker access. Depends on #VOBP9T39, #VOBP9T40 and #VOBP9T41; ordered here for review.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Add pinned Meta upstream artifact and licence notices, META_API_KEY task token and verified base URL override in isolated settings. No Meta OAuth store or hosted tool bypass in guest.
  - Evidence: Mock Muse request/auth/endpoint, Meta-only allowlist, no-secret inventory and updater negatives.
  - PR: configure muse code with scoped broker access.
    - **Changed:** task-specific manifests, integration and evidence above.
    - **Not changed:** unrelated provider profiles and security invariants.
    - **Risks:** vendor protocol/licence drift; unsupported routes must stay disabled.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Muse Code] --> B[Scoped profile] --> C[Meta pool]
      ```
  - Opus review: OPUS(#VOBP9T45; `code-review`; decision 57, scope isolation, no guest credentials and conservative accounting).
  - Commit: `#VOBP9T45: Configure Muse Code with scoped broker access`

- [ ] #VOBP9T46 Verify deferred provider accounting and containment. Depends on #VOBP9T39–#VOBP9T45.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Repeat T37 containment/accounting drills for every proposed deferred route and protocol. Keep routes inactive until verified; prove first-party bot/operator/Assistant/CI consumers still use Codex only.
  - Evidence: Full local gate, independent review, real two-node/guest scans, count release, headers, cancellation and owner-consented smoke evidence for each activated route. Unresolved routes remain unavailable.
  - PR: verify deferred provider accounting and containment.
    - **Changed:** Deferred provider integration and evidence only.
    - **Risks:** Credential-free compatibility or upstream drift; unavailable routes stay blocked.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Deferred fixtures] --> B[Two-node containment] --> C[Activation evidence]
      ```
  - Opus review: OPUS(#VOBP9T46; `code-review`; decision 57, credential isolation, exact route grants and conservative accounting).
  - Commit: `#VOBP9T46: Verify deferred provider accounting and containment`

- [ ] #VOBP9T47 Record independent deferred-stack review. Depends on #VOBP9T39–#VOBP9T46.
  - Status: **Queued, not in this round; superseded in part by #VOBP9T70.** Original scope below is retained for re-scoping under decisions 64–67.
  - Scope: Fresh read-only Opus reviewer gates stack 2 last; list every PR/SHA and clean per-task review in reviews/p9/stack2-gate.md. No expansion for first-party consumers.
  - Evidence: All blocking findings resolved, checks passed and clean reviews recorded; unavailable routes explicitly listed.
  - PR: record independent deferred-stack review.
    - **Changed:** Deferred provider integration and evidence only.
    - **Risks:** Credential-free compatibility or upstream drift; unavailable routes stay blocked.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        A[Deferred stack] --> B[Independent Opus gate] --> C[Approved routes]
      ```
  - Opus review: OPUS(#VOBP9T47; `code-review`; decision 57, credential isolation, exact route grants and conservative accounting).
  - Commit: `#VOBP9T47: Record independent deferred-stack review`

Retired IDs are permanent; the fresh follow-up IDs above replace their scope:

- #VOBP9T24 Retired in the design revision; never reuse. Gemini accounting moved to T40.
- #VOBP9T26 Retired in the design revision; never reuse. Callback sign-in merged into T25.
- #VOBP9T29 Retired in the design revision; never reuse. Google/Qwen gaps merged into T41.
- #VOBP9T30 Retired in the design revision; never reuse. Google profiles merged into T41.
- #VOBP9T31 Retired in the design revision; never reuse. Qwen profile merged into T41.
- #VOBP9T32 Retired in the design revision; never reuse. Kimi moved to T42.
- #VOBP9T33 Retired in the design revision; never reuse. Grok moved to T43.
- #VOBP9T34 Retired in the design revision; never reuse. Devin moved to T44.
- #VOBP9T35 Retired in the design revision; never reuse. Muse moved to T45.


- [ ] #VOBP9T70 Sign in any provider and add Claude Code. Depends on #VOBP9T18, #VOBP9T62 and #VOBP9T67.
  - Scope: Extend hub owner-session sign-in to the pinned adapter's audited device/callback flows; add bounded Anthropic Messages forwarding and per-workspace usage; fetch pinned Claude Code on the node at workspace start, without guest egress or proprietary template binaries. Register veg-mcp and fleet instructions for T3 SSH mode.
  - Evidence: Broker forwarding and usage fixtures, callback/session negatives, artifact integrity and launcher tests, Models UI tests, full local gate. Gemini/Qwen lack login in the no-plugin pin. Devin's manual token flow remains unavailable pending review. Parent bench must verify the real T3 Claude provider, login callbacks and one Claude turn with tenant MCP before activation. Remote node relay remains queued in T22; remote routes must stay unavailable rather than start a second adapter.
  - PR: `vob/p9/t70-simple-multi-provider-v2`.
    - **Changed:** Hub sign-in, broker Messages, node-local runtime Claude install and Models view.
    - **Risks:** Provider protocol drift and proprietary artifact availability; unknown health/quota stays unknown.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        C[Claude in workspace] --> B[Broker admission and ledger] --> P[Hub CLIProxyAPI]
        N[Node verified artifact] --> C
        O[Owner session] --> L[Hub login worker] --> P
      ```
  - Opus review: OPUS(#VOBP9T70; `code-review`; guest credential isolation, callback containment, artifact integrity and usage).
  - Commit: `#VOBP9T70: Sign in any provider and add Claude Code`

- [ ] #VOBP9T72 Restore the CLIProxyAPI config after updates. Depends on #VOBP9T70.
  - Found live on 2026-11-05 (hub40): #VOBP9T70 changed the immutable CLIProxyAPI template, the stored config still matched the old one, and the preflight failed closed, so the model route, CLIProxyAPI and the broker stayed down after the update until the next sign-in.
  - `deploy/cliproxyapi/check.sh` now regenerates `config.json` from the image template plus the validated local key when they differ, and logs it. The served config is still exactly the template plus the key; credential-store checks still fail closed.
  - Evidence: `scripts/cliproxyapi.test.mjs` shows drift is repaired and leaves no `expected.json`; the other fail-closed fixtures are unchanged. Live: after regenerating on veg-hub-01, the preflight passed and CLIProxyAPI and the broker started.
  - PR: `vob/p9/t72-cliproxy-config` (stacks on `vob/p9/t71-workspace-page`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T72: Restore the CLIProxyAPI config after updates`

- [ ] #VOBP9T74 Pin workspace host keys through the hub. Depends on #VOBP9T72.
  - Evidence: versioned node identity and strict key validation; CLI known-hosts replacement/removal, isolated HOME setup and SSH stanza tests; full local gate.
  - PR: `vob/p9/t74-workspace-host-keys` (stacks on `vob/p9/t72-cliproxy-config`).
  - Opus review: CLEAN REVIEW, round 2; see [review record](../reviews/p9/t74-workspace-host-keys.md).
  - Commit: `#VOBP9T74: Pin workspace host keys through the hub`

- [ ] #VOBP9T75 Build the veg CLI for macOS. Depends on #VOBP9T73 and #VOBP9T74.
  - Founder request (2026-11-05): a `veg` build for the MacBook, so `veg workspace ssh-config NAME --write` runs on the owner's Mac.
  - `veg-common`'s install-media writer used Linux-only `fadvise` and `O_DIRECT`. On other systems, regular image files now verify through buffered reads, and raw device writes fail closed before anything is written, because a page-cache bypass cannot be guaranteed there. The CLI says "Writing a stick needs Linux or the in-browser configurator. On this computer, use --out <file>."; docs say macOS cannot write sticks. Linux behaviour is unchanged.
  - Build: `cargo zigbuild --locked --release -p veg-cli --target universal2-apple-darwin` in the digest-pinned `ghcr.io/rust-cross/cargo-zigbuild@sha256:3abe26afb5537ea225c223c6790c1bf056271ef51ea52d2c4e343c569c8f129a` container on the bench, with Rust 1.98.0. No Actions minutes are used.
  - Evidence: Linux media tests unchanged and passing; `buffered_only` (the non-Linux decision) is unit-tested on Linux; the universal binary builds; the founder's first run on macOS is the live check.
  - PR: `vob/p9/t75-macos-cli` (stacks on `vob/p9/t73-opencode-v2`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T75: Build the veg CLI for macOS`

- [ ] #VOBP9T76 Give workspaces a larger system disk. Depends on #VOBP9T75.
  - Founder decision (2026-11-05): 15 GiB is enough for the system disk.
  - New workspaces use a thin-provisioned 15 GiB root with config version 3.5.0; explicit stopped upgrades grow older roots, never shrink, and keep every other isolation key/device exact. Snapshot restore reapplies authorized growth, including same-version snapshots.
  - Evidence: desired/profile sizing, stopped grow-only upgrade, drift refusal, pool admission and snapshot compatibility tests; full local gate. Parent validates real partition/filesystem growth on the bench and live; no image build in this task. Cache defaults stay unchanged to avoid cross-harness state migration.
  - PR: `vob/p9/t76-workspace-root-size` (stacks on `vob/p9/t75-macos-cli`).
    ```mermaid
    flowchart LR
      S[Stopped workspace] --> V[Exact config and snapshot validation]
      V --> G[Grow root to 15 GiB]
      G --> B[Boot: growpart and resizefs]
    ```
  - Opus review: round 3 accepts as CLEAN after its sole docs correction, now applied; see [review record](../reviews/p9/t76-workspace-root-size.md).
  - Commit: `#VOBP9T76: Give workspaces a larger system disk`

- [ ] #VOBP9T77 Make T3 Connect the default connection. Depends on #VOBP9T76.
  - Decision 68: creation defaults to T3 Connect with an explicit opt-out. The node binds the flag and policy into its passkey operation; existing workspaces retain their separate enablement approval.
  - Evidence: checked/unchecked creation, flag/policy tampering refusal, scoped grants and T3-first Set up tests; full local gate. Live T3 pairing remains a bench check.
  - PR: `vob/p9/t77-t3-connect-default` (stacks on `vob/p9/t76-workspace-root-size`).
  - Opus review: [review record](../reviews/p9/t77-t3-connect-default.md).
  - Commit: `#VOBP9T77: Make T3 Connect the default connection`

- [ ] #VOBP9T80 Repair the restore integration test after budget removal. Depends on #VOBP9T61.
  - #VOBP9T61 removed broker reservations, but the bench-only `restore-authenticator` binary (feature `itest-authenticator`, not built by the local gate) still called `reserve` and `settle` to force a budget overrun, so `cargo check --all-features` failed.
  - Its `overrun` step becomes `pause`, which durably pauses the task through `Broker::pause_workspace` (the OS-update pause), and `xtask/itest/restore.sh` calls it. The rest of the scenario (passkey clear-pause, replay refusal) is unchanged.
  - Evidence: `cargo check --workspace --all-features --all-targets` passes and `bash -n` passes; the restore itest itself runs on the bench.
  - PR: `vob/p9/t80-restore-itest` (stacks on `vob/p9/t77-t3-connect-default`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T80: Repair the restore integration test after budget removal`

- [ ] #VOBP9T78 Remove the Assistant and Rakazo. Depends on #VOBP9T80.
  - Evidence: remove UI, API and host adapters; retain shared workspace OpenCode and deny-only legacy fences. Never auto-delete VM data; report exact deletion commands from workspace list.
  - PR: `vob/p9/t78-scrap-assistant-rakazo-v2` (stacks on `vob/p9/t80-restore-itest`).
  - Opus review: `reviews/p9/t78.md` (raw output in the delivery review archive).
  - Commit: `#VOBP9T78: Remove the Assistant and Rakazo`

- [ ] #VOBP9T79 Simplify Settings. Depends on #VOBP9T78.
  - Evidence: Approvals, Machines, Agent defaults and Safety & account; contextual GitHub callbacks and machine recovery; CLI ledger read; desktop/mobile screenshots. Passkey replacement transport is a separate follow-up; retain the console/library procedure link.
  - PR: `vob/p9/t79-simple-settings-v2` (stacks on `vob/p9/t78-scrap-assistant-rakazo-v2`).
  - Opus review: `reviews/p9/t79.md`.
  - Commit: `#VOBP9T79: Simplify Settings`

- [ ] #VOBP9T81 Polish Settings after the council review. Depends on #VOBP9T79.
  - Evidence: update status and badge, contextual signed workspace refresh, read-only frozen status with a fail-safe thaw path, visible machine actions and paused counts, plain agent-default sync status, deliberate focus and conditional welcome panel; desktop/mobile captures and full local gate.
  - Package refresh keeps the existing signed-release verification and checkpoint path, without a passkey flow. Decision 71 confirms that no passkey approval is required.
  - PR: `vob/p9/t81-settings-polish` (stacks on `vob/p9/t79-simple-settings-v2`).
  - Opus review: `reviews/p9/t81.md` (raw output in the delivery review archive).
  - Commit: `#VOBP9T81: Polish Settings after the council review`

- [ ] #VOBP9T85 Fix the configurator's focus-after-validation race. Depends on #VOBP4T8, which introduced the focus code.
  - `keeps help and errors out of accessible names` failed once in the full gate at `bd7972a6`, with focus left on the consent checkbox.
  - Cause, found in review: `report()` and release verification focused fields inside `requestAnimationFrame`. React commits `busy=false`, which re-enables the fieldsets, on its own scheduler. If the animation frame ran first, `focus()` on a control in a still-disabled fieldset was silently ignored and never retried. That can also happen in a real browser, so it is a small accessibility bug, not only a test flake.
  - Fix: `useFocusWhenIdle(busy)` applies a focus request (id plus sequence number) in a `useEffect` once `busy` is false, so focus moves only after the enabled form has rendered. Each request is applied exactly once, so later busy cycles (a successful submit, a save) never pull focus back. All three former animation-frame focus moves use it. The test keeps its default timeout, and no assertion changed.
  - Evidence: `focus.test.tsx` covers a request made while busy, no re-application after a later busy cycle, and repeat requests. The configurator suite passed 5 sequential runs and 12 runs as 4 concurrent copies (simulated load), plus the full gate.
  - PR: `vob/p9/t85-configurator-focus-test` (stacks on `vob/p9/t83-whole-machine`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T85: Fix the configurator focus-after-validation race`

- [ ] #VOBP9T86 Fix two boot-time unit problems found live. Depends on #VOBP9T78.
  - **Live (2026-11-05, hub42 on veg-hub-01):** `vegetableos-retire-assistant.service` (#VOBP9T78) had default dependencies (after `basic.target`) and `Before=vegetableos-node-control.socket`. Sockets start before `basic.target`, so systemd found an ordering cycle and dropped jobs. `vegetableos-hub` never started, the update health check failed, and the hub rolled back to hub41 automatically. The unit is now ordered only before `vegetableos-hub.service`.
  - `vegetableos-console.service` is a oneshot driven by a 1-minute timer. Boot fired it 5 times in about a second and hit systemd's default start limit on every boot (seen on hub40–hub42), marking the system degraded. It now allows a burst of 20 starts within 10 s, instead of the default 5, while keeping a limit.
  - `image/checks/units.sh` now also runs `systemd-analyze verify multi-user.target` once and fails on any "ordering cycle". Per-unit verification cannot see cycles that only exist in the full boot job set.
  - Evidence: a negative bench test, where the old retire unit inside the built image makes the new check fail; the bench image build passes with the fixed unit; the hub boots healthy and `systemctl is-system-running` reports running; the console unit settles to about one start per minute.
  - PR: `vob/p9/t86-boot-units` (stacks on `vob/p9/t85-configurator-focus-test`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T86: Fix two boot-time unit problems found live`

- [ ] #VOBP9T87 Wait for the guest boot before provisioning a workspace. Depends on #VOBP9T63 and #VOBP9T77.
  - Live (2026-11-05, hub43): the first `veg-node workspace start snoepje` after an upgrade failed with "Failed to connect to system scope bus via local transport", and the workspace was stopped again. `provision_start` ran `t3_access::provision`, whose guest scripts call `systemctl`, before `wait_guest_ready`. The readiness wait itself only checked the Incus agent and the `/workspace` mount, which can be ready before the guest's systemd has a system bus.
  - `wait_guest_ready` now also waits, within the same 60 s budget, for the guest's system bus (`systemctl show-environment` succeeds), not for the whole boot. That way slow unrelated units, such as wait-online, never refuse a start or stop a running VM on a repeat start. Each probe has a 2 s inner timeout. `provision_start` waits before T3 provisioning.
  - Evidence: veg-node tests (381) pass, with the start-order tests updated to the new order; live, a fresh start after a hub reboot provisions without the bus error.
  - PR: `vob/p9/t87-guest-boot-wait` (stacks on `vob/p9/t84-replace-passkey`).
  - Opus review: required before the Phase 9 gate.
  - Commit: `#VOBP9T87: Wait for the guest boot before provisioning a workspace`

- [ ] #VOBP9T88 Refuse older signed releases as updates. Depends on #VOBP9T7.
  - Live (2026-11-05): the hub's local update source held `v0.1.0-beta.2`, whose image is hub38. On hub43, the update check offered it as available because the digest differed. The owner pressed "Update all machines", which approved and tried to stage a downgrade. It failed only because the registry is private, and left a pending-health marker that would have rolled back the next boot. The parent cleared the marker after inspection and paused the update source.
  - A verified release whose digest is booted establishes a root-only, fsynced installed-release record `{tag, image_digest, created}`; healthy blessed updates also record it. For that digest, only a strictly greater signed v-prefixed SemVer 2.0 tag is offered, consumed or staged; invalid versions refuse. Without a matching record, retain the fail-closed signed-created versus booted-image-time fallback. Identical digests always refuse. The node checks before spending the passkey assertion and before `bootc switch`; Canopy shows plain refusal reasons.
  - Evidence: SemVer precedence and malformed identifiers; installed-record persistence/permissions; check reasons for older/equal tags and missing time; refusal before passkey consumption and staging; newer-target end-to-end stage and health. Full local gate and security-focused Opus review.
  - PR: `vob/p9/t88-no-downgrade-v2` (stacks on `vob/p9/t87-guest-boot-wait`).
  - Opus review: CLEAN REVIEW in round 2 (zero Standards/Spec findings), recorded in `reviews/p9/VOBP9T88.md`; raw rounds archived as `/home/lode/.t3/vob-review-archive/VOBP9T88.round*.opus.txt`.
  - Commit: `#VOBP9T88: Refuse older signed releases as updates`

- [ ] #VOBP9T90 Deliver the T3 runtime from the hub. Depends on #VOBP9T63, #VOBP9T82 and #VOBP9T88.
  - Owner-triggered node download of the shared pinned T3 0.1.6 artifact, verified root-only cache and Incus delivery as ubuntu on managed login and enabled workspace starts. No guest download fallback.
  - Evidence: checksum refusal, guest install paths/ownership, missing/present runtime, sanitised diagnostics and Canopy reason tests; full local gate.
  - PR: `vob/p9/t90-hub-t3-runtime` (stacks on `vob/p9/t88-no-downgrade-v2`).
  - Opus review: archived as `VOBP9T90.*` in the delivery review archive; required CLEAN REVIEW before handoff.
  - Commit: `#VOBP9T90: Deliver the T3 runtime from the hub`

- [ ] #VOBP9T89 Redesign the Models page. Depends on #VOBP9T90.
  - Evidence: category-based Sol/Terra/Opus screenshot rounds 0–3 (whole-app mean 8.52/10); committed 390px/1280px before/after captures; account, route, provider identity and recovery regression tests; full local gate after rebase.
  - PR: `vob/p9/t89-models-redesign` (stacks on `vob/p9/t90-hub-t3-runtime`).
  - Opus review: CLEAN REVIEW after three code-review passes; see `reviews/p9/VOBP9T89.md`.
  - Commit: `#VOBP9T89: Redesign the Models page`

- [ ] #VOBP9T91 Accept T3's account-portal verification URL. Depends on #VOBP9T82.
  - Live T3 0.1.6 headless login now prints `https://accounts.t3.codes/device?user_code=…` (Clerk's account portal, returned by the unchanged `clerk.t3.codes` device endpoint); the node rejected it as "Invalid T3 verification URL". Accept exactly that second authority for the owner's browser link; guest egress stays `clerk.t3.codes` and `relay.t3.codes`.
  - Evidence: parser test with the live output shape plus suffix/userinfo/port/subdomain refusals; full local gate; live managed sign-in on the hub reaches URL and code.
  - PR: `vob/p9/t91-t3-accounts-url` on `master`.
  - Opus review: archived as `VOBP9T91.*` in the delivery review archive; required CLEAN REVIEW.
  - Commit: `#VOBP9T91: Accept T3's account-portal verification URL`

- [ ] #VOBP9T92 Let T3 Connect workspaces download their relay client. Depends on #VOBP9T90 and #VOBP9T91.
  - Decision 72 permanently allows the three exact GitHub release-download hosts on CONNECT 443 for T3-enabled workspaces; T3 downloads and verifies its own relay client.
  - Map bounded boot-service diagnostics to fixed owner-facing reasons; keep all other egress rules unchanged.
  - Evidence: exact permanent/temporary host policy, approval copy, fixed-reason tests and full local gate.
  - Opus review: archived as `VOBP9T92.*` in the delivery review archive; required CLEAN REVIEW.
  - Commit: `#VOBP9T92: Let T3 Connect workspaces download their relay client`

- [ ] #VOBP9T93 Explain T3 Connect setup failures in Canopy. Depends on #VOBP9T92.
  - Founder: "Please show a better error message on failure of connecting." The T3 sign-in card now shows an alert with a plain headline, what to do next and the node's fixed reason under Details, for the account machine limit, relay-client download, 10-minute deadline, unrecognised sign-in link or code, T3 Connect off, stopped workspace, restore pending, rate limit, Frost, lost contact, runtime download in progress, other runtime failures, setup changed, sign-in and `t3 up` failures; unknown reasons stay generic. UI only; node reasons are unchanged and guest text is never shown.
  - Evidence: mapping and rendering tests in `apps/ui/src/components/t3-login.test.tsx`; 390px/1280px fixture screenshots; full local gate; deployed hub image serves the new copy.
  - PR: `vob/p9/t93-t3-connect-errors` on `master`.
  - Opus review: archived as `VOBP9T93.*` in the delivery review archive; recorded in `reviews/p9/VOBP9T93.md`.
  - Commit: `#VOBP9T93: Explain T3 Connect setup failures in Canopy`

- [ ] #VOBP9T94 Name each workspace guest after its workspace. Depends on #VOBP9T93.
  - Founder: workspace `snoepje` "showed up as \"ubuntu\" can we make sure it gets the proper hostname / workspace name?" T3 labels an environment with `PRETTY_HOSTNAME`, else the hostname. Every workspace start now sets `/etc/hostname`, the kernel hostname and `127.0.1.1` in `/etc/hosts` to the workspace name, and cloud-init's `preserve_hostname`.
  - Evidence: idempotent hostname-script test; full local gate; live on `snoepje`, T3 Connect shows `snoepje` after a T3 restart.
  - PR: `vob/p9/t94-workspace-hostname` on `master`.
  - Opus review: archived as `VOBP9T94.*` in the delivery review archive; recorded in `reviews/p9/VOBP9T94.md`.
  - Commit: `#VOBP9T94: Name each workspace guest after its workspace`

- [ ] #VOBP9T95 Enable installed agent providers in T3 settings. Depends on #VOBP9T94.
  - Founder: T3 listed only its built-in Codex and Claude defaults although OpenCode was installed and broker-configured. Every workspace start now merges installed VegetableOS providers into T3 settings as ubuntu, preserving owner settings and explicit disabled instances. Registration is atomic, bounded, refuses unsafe files and never blocks workspace start.
  - Evidence: fresh/existing settings, idempotency, owner opt-out, missing CLI, invalid/oversized files and symlink refusal tests; full local gate. Parent verified live OpenCode discovery after a settings merge.
  - PR: `vob/p9/t95-t3-provider-settings` on `master`.
  - Opus review: archived as `VOBP9T95.*` in the delivery review archive; recorded in `reviews/p9/VOBP9T95.md`.
  - Commit: `#VOBP9T95: Enable installed agent providers in T3 settings`

- [ ] #VOBP9T97 Upgrade workspace Claude Code to 2.1.311. Depends on #VOBP9T70.
  - Pin the official stable Linux x64 binary by independently verified manifest SHA-256 and size; fetch only on the node at workspace start, never in templates or releases (decisions 52/57).
  - Review launcher traffic controls and model defaults against vendor docs and the broker's exact-model route; retain Sonnet 4.5 until a separately approved route serves newer models.
  - Evidence: installer/launcher script tests and `CARGO_INCREMENTAL=0 mise run check`; parent verifies the live workspace install. Pin and environment review: `docs/decisions/simple-multi-provider.md`.
  - Commit: `#VOBP9T97: Upgrade workspace Claude Code to 2.1.311`

- [ ] #VOBP9T96 Let T3 title generation through the Codex wrapper. Depends on #VOBP9T94.
  - Permit only T3's plugin/app disable, bounded reasoning effort/service tier, and strict disable-only MCP config overrides; keep provider, auth, profile and login refusals.
  - Evidence: exact T3 0.1.7 title argv and adversarial parser tests, recipe manifest hashes, template 3.5.1 inventory and unchanged egress policy; full local gate.
  - Delivery: rebuild/import the template; existing workspaces require explicit stopped `veg-node workspace upgrade` plus a signed root refresh or verified recipe install to replace guest software. Live T3 and VM integration validation remain bench work.
  - Commit: `#VOBP9T96: Let T3 title generation through the Codex wrapper`

- [ ] #VOBP9T98 Add the Pi agent to workspaces through the broker. Depends on #VOBP9T73, #VOBP9T90, #VOBP9T95 and #VOBP9T96.
  - Template 3.6.0 installs Pi 0.84.1 and its complete integrity-locked MIT/permissive npm closure offline, without lifecycle scripts. The existing Node 24.19.0 meets its engine requirement.
  - The launcher supplies only the workspace capability to broker Responses/Messages, defaults to gpt-6.1-sol, refuses vendor login and preserves T3 RPC/session/extension injection. No egress or route grant changes.
  - Adds `pi` to #VOBP9T95's provider table, so T3 lists Pi when it is installed. Template 3.6.0 also carries #VOBP9T96.
  - Evidence: wrapper/installer and licence-pin tests plus the full local gate. Parent must verify T3 readiness, two-turn file edits, MCP/session continuity, broker usage and Internet-denied cold start on the rebuilt guest.
  - PR: `vob/p9/t98-pi` on `master`.
  - Opus review: archived as `VOBP9T98.*` in the delivery review archive; recorded in `reviews/p9/VOBP9T98.md`.
  - Commit: `#VOBP9T98: Add the Pi agent to workspaces through the broker`

- [ ] #VOBP9T99 Allow every served Claude model, newest first. Depends on #VOBP9T97.
  - Intersect validated Claude IDs with the live hub adapter catalog under a fresh passkey-bound Claude catalog grant; previous exact-model approvals remain exact.
  - Order broker and Canopy listings by numeric version, tier and date; discover guest Claude defaults and Pi models.
  - Preserve Codex-only CI, usage accounting and no metered fallback; verify live Claude sign-in and tool/stream usage on the parent bench.
  - Opus review: delivery Standards/Spec findings and final recheck are recorded in `reviews/p9/VOBP9T99.md`.
  - Commit: `#VOBP9T99: Allow every served Claude model, newest first`

- [ ] #VOBP9T102 Integrate the official Grok harness through the broker. Depends on #VOBP9T99 and #VOBP9T101.
  - Founder priority: Grok, then Antigravity, then Muse. Supersedes the queued #VOBP9T43 delivery scope.
  - Fetch the pinned official xAI 1.0.77 runtime on the node; verify archive and executable digests, install without vendor code execution on the host, retain notices, and register the installed T3 driver while preserving owner opt-outs.
  - Default to the native exact `grok-4.7` model through the signed-in hub xAI subscription. Add that exact model only through a fresh node-verified model-route passkey; legacy routes gain no model access. No guest xAI login, real credentials, metered fallback or new guest egress.
  - Validate real ACP initialization, capability authentication, session creation, streamed tool/result/follow-up and cancellation with local protocol fixtures. Verify catalog outage, unserved/unapproved models, CI restrictions, wrapper bounds and installer failures. Live xAI entitlement and owner approval remain deployment checks.
  - Opus review: required before merge; record in `reviews/p9/VOBP9T102.md`.
  - Commit: `#VOBP9T102: Integrate the official Grok harness through the broker`

- [ ] #VOBP9T103 Integrate Antigravity through the broker gateway. Depends on #VOBP9T102.
  - Founder priority places Agy after Grok and before Muse. Supersedes the Antigravity portion of queued #VOBP9T41 under the simple workspace model.
  - Pin Google's ACP 1.4.1 archive and both native executables; fetch only on the node, verify before bounded guest delivery, preserve notices, and register the manual runtime in T3.
  - Use gateway mode with only a workspace broker capability and an isolated guest profile. Bridge T3 0.1.6's eager personal-auth request to real gateway authentication, without fabricating successful responses or permitting guest Google OAuth.
  - Add only the exact native Gemini 3.8 Flash High route through a new node-verified passkey grant and the signed-in hub adapter. Implement bounded text/tool Gemini unary/SSE validation, usage settlement, revocation and cancellation. Refuse media, hosted tools, stateful upstream context and arbitrary paths/headers. No new guest egress, Google credentials, cloud billing or fallback.
  - Evidence: real pinned native ACP gateway stream to a synthetic loopback endpoint already observed without browser sign-in. Require protocol fixtures, tool/result/cancel and T3 compatibility checks, full gate and independent Opus review; live Google subscription entitlement and owner passkey remain deployment checks.
  - Opus review: required before merge; [review record](../reviews/p9/VOBP9T103.md).
  - Commit: `#VOBP9T103: Integrate Antigravity through the broker gateway`

- [ ] #VOBP9T105 Fix provider sign-in startup thread starvation. Depends on #VOBP9T103.
  - Founder reported Antigravity immediately returning failed before the Google sign-in link. The real hub reproducer observed the same failed state with 20 new cgroup PID-limit denials; the service had 40 earlier denials and no OOM events.
  - Raise only the finite model-login service task cap from 16 to 64, leaving credentials, owner/session binding, callback validation, privilege restrictions and model-route passkey requirements unchanged.
  - Evidence: the same real startup/poll/cancel loop passed 12/12 after a live runtime-only cap adjustment, with a Google URL and callback available and zero new PID denials. Retain an opt-in root-only diagnostic that never prints or stores OAuth values. No provider consent or model call is claimed.
  - Opus review: required before merge; [record](../reviews/p9/VOBP9T105.md).
  - Commit: `#VOBP9T105: Give provider sign-in bounded thread headroom`

- [x] #VOBP9T104 Integrate Muse Code through the workspace broker. Depends on #VOBP9T103 and #VOBP9T105.
  - Complete the founder's Grok → Antigravity → Muse priority with the official Meta runtime, independently verified against its versioned manifest. Runtime-only node fetch, no redistributed proprietary binary or vendor installer.
  - Isolate Muse settings/auth through private XDG directories; only the workspace capability enters its bearer profile. Preserve native MSP session MCP, resume, tools and owner T3 opt-outs. No guest Meta account, contributor mode or automatic vendor updates.
  - Add only exact `muse-wonder-1.0` through a fresh node-verified model-route passkey and live hub Meta catalog. Provide authenticated, scope-filtered `/muse-code/models` metadata for the known native model, with broker limits, while keeping inference on Responses. Native tool requests exceed the old 128 KiB input cap: bind a 1 MiB encoded-input ceiling into the fresh route passkey, display input units as bytes, and keep legacy configurations unchanged until owner approval. No arbitrary upstream routes, guest egress, cross-vendor substitution or metered fallback; CI stays Codex-only.
  - Evidence: pinned native version and T3 SDK 1.4.6 MSP v1/sessionMcp handshake and capability-only catalog/stream already observed locally. Require real native tool/result/cancel/resume checks, endpoint/profile/installer negatives, broker scope/catalog/protocol tests, full local gate and independent Opus reviews. Live Meta entitlement and owner approval remain deployment acceptance.
  - Opus review: both axes found only the stale input-unit test assertion; corrected and full gate passed (115.68 s, 329 UI tests), satisfying the Spec clean condition. [Record](../reviews/p9/VOBP9T104.md).
  - Commit: `#VOBP9T104: Integrate Muse Code through the workspace broker`

- [x] #VOBP9T106 Accept Google consent metadata in Antigravity callbacks. Depends on #VOBP9T105 and #VOBP9T104.
  - Fix the owner-reported callback POST rejection after Google consent: permit only Google consent metadata (`scope`, `authuser`, `prompt`, `hd`) and standard OAuth issuer metadata (`iss`) for Antigravity, alongside the required code and state.
  - Keep exact localhost origin/port/path, matching owner and nonce, expiry, unique code/state, single stdin delivery, successful child exit and verified host store. Claude and other providers retain their narrower callback schema. No callback value is logged or persisted; account sign-in does not widen model-route grants.
  - Evidence: a synthetic Google callback failed in the real callback/child/worker path before the fix, then passed. Reject wrong owner, state, duplicate code/state, wrong host/port/path, fragments and unknown parameters while retaining the valid session. Require full local gate and independent Opus review; [record](../reviews/p9/VOBP9T106.md).
  - Commit: `#VOBP9T106: Accept Google consent metadata in Antigravity callbacks`

- [x] #VOBP9T107 Record verified callback hotfix deployment. Depends on #VOBP9T106.
  - Correct the T106 executable checksum, which initially copied a container ID. The integrity guard refused deployment before service replacement; the actual builder artifact matches independently on bench, owner host and hub.
  - Record the active root-owned runtime path, exact ExecStart-only drop-in hash, shared-lock deployment, unchanged sandbox and removal/rollback procedure. Documentation only; reviewed executable and runtime behavior are unchanged.
  - Require the local gate and an independent Opus provenance check; [record](../reviews/p9/VOBP9T107.md).
  - Commit: `#VOBP9T107: Record verified callback service deployment`

- [x] #VOBP9T108 Simplify subscription inference to a credential-isolating proxy. Depends on #VOBP9T107. Implements founder decision 73.
  - Remove per-model and catalog-family approval checks and broker byte/token/output, concurrency and generation-duration limits. Forward provider options without duplicating upstream schemas. CLIProxyAPI determines model availability and provider request validity.
  - Keep capability authentication/scope/expiry/revocation, fixed loopback origin, no redirects or environment proxies, host credential injection, usage/redaction and network isolation. Preserve initial host-connection approval; no repeat model grants. Retain legacy config decoding only for compatibility.
  - Verify Claude Haiku 5.5 Medium native output_config requests, automatically available new models, large requests and unchanged requested limits/options, and denied invalid/revoked capabilities or management paths. Require full local gate and independent Opus review.
  - Review: [Opus reviews and resolved findings](../reviews/p9/VOBP9T108.md); full local gate passed, including tenant guard regressions.
  - Commit: `#VOBP9T108: Delegate model requests to CLIProxyAPI`

- [x] #VOBP9T109 Keep an active model adapter available during provider sign-in. Depends on #VOBP9T108.
  - Shared browser/console login preparation must preserve an active adapter, its verified configuration and readiness. Adding an account must not interrupt existing subscription models. Preserve stopped/first-time behavior, owner binding, callback validation and initial connection passkey.
  - Clarify first-time-only connection copy and the live startup probe's active/stopped behavior. Verify active and inactive prepare/finish fixtures, full gate and independent Opus review.
  - Review: [provider sign-in availability](../reviews/p9/VOBP9T109.md).
  - Commit: `#VOBP9T109: Keep connected models available during provider sign-in`

- [x] #VOBP9T110 Show installed workspace skills and native OpenCode models. Depends on #VOBP9T109. Implements decision 74.
  - Read-only workspace Skills inventory includes direct installations and deduplicates client links; stopped/offline states remain explicit.
  - OpenCode discovers Console/Go aliases from CLIProxyAPI, inherits native model names and capabilities, and no longer shows a single Broker model. Free Console models work without a provider key.
  - Owner-only Go and optional Console key configuration stores credentials on the hub, under the existing login lock. Separate exact aliases prevent cross-provider fallback. Native session headers pass through the broker.
  - Refresh the managed launcher on workspace start; retain guest isolation, no model approvals/limits, owner opt-outs and the initial connection passkey.
  - Validation: UI regression red/green; focused script and UI checks; native OpenCode 2.2.5 catalog probe passed. Full gate passed (132.47 s, 329 UI/114 script tests); Opus blocker recheck clean after accepted fixture fix. Live rollout recorded operationally after merge.
  - Review: [workspace discovery and OpenCode](../reviews/p9/VOBP9T110.md).
  - Commit: `#VOBP9T110: Show installed skills and native OpenCode models`

- [x] #VOBP9T111 Prefer configured OpenCode Go and clarify provider errors. Depends on #VOBP9T110.
  - Reproduce: saved Go key and 32 served Go models, but default selected Console/free Big Pickle; the native Go GLM-5.3-Flash turn succeeds. The provider reports a free-route quota cooldown.
  - Default new OpenCode processes to a served Go model when available; label Big Pickle Free and preserve its independent Console route. Existing explicit choices are unchanged.
  - Keep upstream HTTP error status with a closed safe reason, without exposing private error bodies or redirect destinations. Explain the required provider restart for shared-server catalog refresh.
  - Validation: red/green default and HTTP-status regressions; full gate passed (117.53 s, 329 UI tests); independent Opus Standards and Spec CLEAN REVIEW.
  - Review: [OpenCode Go selection](../reviews/p9/VOBP9T111.md).
  - Commit: `#VOBP9T111: Prefer configured OpenCode Go and clarify provider errors`

- [x] #VOBP9T112 Recover T3 Connect DNS after workspace restart. Depends on #VOBP9T111.
  - Reproduce: T3 boot service active and local health 200, but cloudflared stalls on DNS; cached A lookups wait about six seconds for silently dropped AAAA requests.
  - Answer denied well-formed DNS queries from approved workspaces with empty local responses. Keep upstream forwarding restricted to the same exact discovery names/types and preserve source authorization and malformed-packet rejection.
  - Validation: handler regression red/green; live uncached discovery lookups 4–5 ms; full gate passed (117.32 s, 329 UI tests), independent Opus Standards/Spec CLEAN REVIEW. Four established tunnel connections and public environment endpoint HTTP 200; guest self-check is denied by its existing egress policy.
  - Review: [T3 Connect DNS recovery](../reviews/p9/VOBP9T112.md).
  - Commit: `#VOBP9T112: Answer denied DNS queries without delaying T3 Connect`

- [x] #VOBP9T113 Install a shared Git SSH identity in every workspace. Depends on #VOBP9T112. Implements founder decision 75.
  - Generate one persistent hub Ed25519 identity; owner Settings exposes only its public key for Git-provider registration.
  - Deliver the same identity to enrolled nodes over mTLS and install it automatically in workspaces at start, preserving personal SSH configuration; retrofit running workspaces during deployment.
  - GitHub SSH uses port 443 through the existing proxy with pinned host keys and an exact default host allowance. Do not open port 22 or general internet.
  - Explicitly record shared guest credentials and Git-provider permissions as the founder's exception; no key in images/source/logs/argv or owner responses.
  - Validation: full gate passed (120.45 s, 329 UI / 115 script tests); Opus security recheck accepted S1/P1 fixes, final one-line contract and gate conditions resolved.
  - Review: [Shared workspace SSH key](../reviews/p9/VOBP9T113.md).
  - Commit: `#VOBP9T113: Install the shared workspace Git SSH identity`

- [x] #VOBP9T114 Enable configurable native session affinity. Depends on #VOBP9T113. Implements decision 76.
  - Default to affinity, parent-account inheritance, 60-minute retention and quota/access rebinding; preserve explicit owner overrides across config rebuilds.
  - Expose Models routing controls through the existing authenticated hub account channel, with no passkey or account/credential widening. Preserve native session headers through the broker.
  - Validation: full local gate passed (135.55 s, 331 UI / 116 script tests); independent Opus Standards and Spec CLEAN REVIEW, minor findings resolved. Runtime rollout receipt is retained locally.
  - Review: [Account routing](../reviews/p9/VOBP9T114.md).
  - Commit: `#VOBP9T114: Enable configurable subscription session affinity`

- [ ] #VOBP9T115 Make joining and hub subscriptions work across physical nodes. Depends on #VOBP9T114. Implements decision 77 and replaces T22's transport scope under decision 73.
  - Enable generic-hub discovery as well as fleet media; preserve pinned identity and node-verified passkey adoption, and reconcile a missing listener/firewall.
  - Use the existing authenticated node ingress with a separate credential-owning hub relay. Spokes keep only fleet TLS and their local workspace broker capabilities; no provider credentials, per-model approvals or model request limits are added.
  - Exercise streaming, cancellation, TLS trust, wrong-node denial, native headers and private-key redaction. Require the full gate and independent Opus review before merge.
  - Validation: full gate passed (123.83 s, 332 UI / 116 script tests), hermetic adoption and real HTTP/TLS/cancellation tests pass. Founder authorized independent Sol instead of rate-limited Opus; CLEAN REVIEW after minor startup/header-redaction fixes and actual sandbox verification.
  - Updated installations include the relay services; live hub rollout and physical-node/media acceptance are recorded separately.
  - Review: [Fleet joining and shared models](../reviews/p9/VOBP9T115.md).
  - Commit: `#VOBP9T115: Connect fleet nodes to shared hub subscriptions`

- [ ] #VOBP9T116 Align image checks with keyless fleet brokers. Depends on #VOBP9T115.
  - Correct the remaining image-unit assertion to accept the optional provider-key mount required by spokes; the hub still requires its configured credential file at runtime.
  - Guard the ingress role-file binding and socket-group membership found during T115 review. Exercise the actual image-check shell blocks against source units and negative fixtures.
  - Validation: full gate passed (117.21 s, 332 UI / 118 script tests); independent authorized Sol review found one fixture-targeting error, corrected and verified. Final CLEAN REVIEW. Canonical image/ISO packaging remains a deployment check.
  - Review: [Fleet image checks](../reviews/p9/VOBP9T116.md).
  - Commit: `#VOBP9T116: Align image checks with keyless fleet brokers`

- [ ] #VOBP9T117 Add the owner-authorized replacement release key. Depends on #VOBP9T116.
  - Generate the signing key locally outside the repository with mode 0600; commit only its public half. Retain the original public pin for historical releases.
  - Ship the updated trust list to Rust and browser verifiers, document the trusted verifier update, and rebuild/sign generic fleet media without reinstalling the live hub.
  - Validate production-pin and fixture-key rejection checks plus the full gate. Use the founder-authorized independent Sol review because Opus is rate-limited.
  - Validation: full gate passed (156.14 s, 332 UI / 46 configurator / 118 script tests); independent authorized Sol Standards and Spec CLEAN REVIEW. Real media signing remains packaging acceptance.
  - Review: [Replacement release key](../reviews/p9/VOBP9T117.md).
  - Commit: `#VOBP9T117: Trust the owner-authorized replacement release key`

- [x] #VOBP9T118 Honor owner-approved internet and LAN access. Depends on #VOBP9T117. Implements decision 78.
  - Proxy hostname lists apply only in restricted mode. Owner internet access permits public HTTP/HTTPS and CONNECT; LAN access permits other LAN devices, including SSH, while known appliance addresses and guest classes remain fenced.
  - Make non-secret owner network settings readable by the sandboxed proxy; migrate their directory/file permissions. Preserve root-only writes and per-workspace address binding.
  - Publish selected network settings inside the guest, update inherited built-in guidance without changing owner instructions, and permit owner-authorized GitHub CLI credentials for repo/PR work.
  - Validate real proxy requests, private/control denial, policy off/on, kernel fence roundtrip, full gate and founder-authorized independent Sol review. Live emergency mitigation and owner OAuth remain distinct evidence.
  - Validation: full local gate passed (117.32 s); independent authorized Sol findings resolved with focused regressions and parent CLEAN REVIEW. Live proxy and Mac SSH reachability verified; owner OAuth remains acceptance.
  - Review: [Owner network access](../reviews/p9/VOBP9T118.md).
  - Commit: `#VOBP9T118: Honor owner-approved internet and LAN access`

- [x] #VOBP9T119 Deliver installed instructions to every coding service. Depends on #VOBP9T118.
  - Link composed fleet/workspace AGENTS.md into all seven native instruction locations; preserve private profile ownership and mode, owner text, credentials, sessions and project instructions.
  - Use pinned Antigravity ACP's native system-prompt append extension for new/load/resume; prove installed instructions reach native requests while retaining client prompts and MCP definitions.
  - Validate repeated installation and workspace overrides, native Antigravity/Grok/Muse synthetic probes, the full gate and founder-authorized independent Sol review.
  - Validation: full gate passed (117.56 s); real pinned Antigravity/Grok/Muse instruction markers verified in synthetic coding requests; independent authorized Sol Standards/Spec CLEAN REVIEW.
  - Review: [Coding service instructions](../reviews/p9/VOBP9T119.md).
  - Commit: `#VOBP9T119: Load installed instructions in every coding service`

- [x] #VOBP9T120 Remove obsolete direct-GitHub publishing blockers. Depends on #VOBP9T119.
  - Correct generated and inherited gh instructions: owner-requested direct git push and gh pr create do not wait for the separate host-managed publisher.
  - Clarify tenant tool catalog and pending responses while retaining host publisher approval, exact bindings, scope and credential isolation.
  - Verify generated/retained instructions, owner-text preservation and the tenant response, full local gate and independent authorized Sol review; merge and deploy.
  - Validation: full gate passed (121.42 s); red/green generator and retained-owner-text migration; broker scope/no-approval regression passed; independent authorized Sol CLEAN REVIEW.
  - Review: [Direct GitHub instructions](../reviews/p9/VOBP9T120.md).
  - Commit: `#VOBP9T120: Remove obsolete direct GitHub approval blockers`

- [x] #VOBP9T121 Allow explicit mise installs through owner network access. Depends on #VOBP9T120.
  - Stop forcing mise offline in managed runtime defaults. Keep auto-install/update warnings disabled and the existing proxy/firewall permission boundary.
  - Migrate exact legacy defaults in retained Bash/Fish/PAM/systemd environment files on workspace start without changing other settings, file ownership or mode.
  - Verify retained-file migration and template defaults, full gate and independent authorized Sol review; install the requested Bun 1.4.3 in the live workspace and deploy.
  - Validation: full gate passed (115.57 s); template/migration red-green and Docker context checks passed; independent Sol finding resolved, parent CLEAN REVIEW; real Bun 1.4.3 installation and execution verified.
  - Review: [Mise install defaults](../reviews/p9/VOBP9T121.md).
  - Commit: `#VOBP9T121: Allow explicit mise installs with workspace network access`

- [ ] #VOBP9T38 Independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP9T1–#VOBP9T3 and #VOBP9T5, #VOBP9T7, #VOBP9T9, #VOBP9T11, #VOBP9T12, #VOBP9T14 and #VOBP9T16, #VOBP9T48, #VOBP9T49, #VOBP9T50, #VOBP9T51, #VOBP9T52, #VOBP9T53, #VOBP9T54, #VOBP9T55, #VOBP9T56, #VOBP9T57, #VOBP9T58, #VOBP9T59, #VOBP9T60 and #VOBP9T61–#VOBP9T69, #VOBP9T71, #VOBP9T72, #VOBP9T73, #VOBP9T74, #VOBP9T75, #VOBP9T76, #VOBP9T77, #VOBP9T80, #VOBP9T78, #VOBP9T79, #VOBP9T81, #VOBP9T82, #VOBP9T83, #VOBP9T85, #VOBP9T86, #VOBP9T84, #VOBP9T87, #VOBP9T88, #VOBP9T90, #VOBP9T89, #VOBP9T91, #VOBP9T92, #VOBP9T93, #VOBP9T94, #VOBP9T95, #VOBP9T96, #VOBP9T97, #VOBP9T98, #VOBP9T99, #VOBP9T100, #VOBP9T101, #VOBP9T102, #VOBP9T103, #VOBP9T105, #VOBP9T104, #VOBP9T106, #VOBP9T107, #VOBP9T108 #VOBP9T109 and #VOBP9T110 and #VOBP9T111 and #VOBP9T112 and #VOBP9T113 and #VOBP9T114 and #VOBP9T115 and #VOBP9T116 and #VOBP9T117 and #VOBP9T118 and #VOBP9T119 and #VOBP9T120 and #VOBP9T121, plus #VOBP9T18 and #VOBP9T70.
  - Review:
    - Inspect the full stack and the drill evidence.
    - Confirm every PR has a `CLEAN REVIEW` from Opus.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and approval is recorded.
  - Evidence: `reviews/p9/gate.md`.
  - PR: top of the stack.
    - **What:** phase approval.
    - **Changed:** `reviews/p9/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        S[P9 T1..T3, T5, T7, T9, T11, T12, T14, T16 and T48] --> O[Opus CLEAN] --> G[Opus gate] --> N[Phase 10 base]
      ```
  - Opus review: OPUS(#VOBP9T38; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP9T38: Record independent Phase 9 review`

## Phase 10: Vej report, exit evidence, next step (week 10)

**Completion criteria:**
- The Vej week-10 report is delivered.
- Every §6 exit criterion has linked evidence.
- Every kill-test outcome is recorded.
- Licence readiness for Apache-2.0 is checked.
- The next-step decision is recorded.
- Every PR is clean under Opus, and the final gate has approved the phase.

Stack: `vob-p10-exit`  
Base: `master` at the approved Phase 9 tip  
PR order: `vob/p10/t1-vej-report` -> `vob/p10/t2-exit-evidence` -> `vob/p10/t3-next-step` -> `vob/p10/t4-gate`

- [ ] #VOBP10T1 Add the Vej report generator, `cargo xtask vej-report`, and the report in `reviews/exit/vej-report.md`. It contains:
  - volumes by trusted and untrusted source;
  - at least 200 adjudicated decisions;
  - a reliability diagram, ECE and Brier score;
  - rule agreement and abstain behaviour;
  - counterfactual prompt reduction;
  - attention-routing quality;
  - hosted latency;
  - the bundle ID;
  - the kill test 5 verdict.
  - Evidence: the generator reproduces the report from the ledger exports.
  - PR: bottom PR, targeting `master`.
    - **What:** the week-10 Vej deliverable.
    - **Changed:** `xtask/src/vej_report.rs`, `reviews/exit/vej-report.md`.
    - **Not changed:** models.
    - **Risks:** statistical honesty at a sample of about 200.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        LG[(ledger exports)] --> GEN[xtask vej-report] --> RPT[report + K5 verdict]
      ```
  - Opus review: OPUS(#VOBP10T1; `code-review`, `tdd`; metric correctness, honesty of claims).
  - Commit: `#VOBP10T1: Generate Vej week-10 report`

- [ ] #VOBP10T2 Build the exit evidence pack, `reviews/exit/evidence.md`. Map every §6 criterion to its evidence: drills, soak, reviews and ledger queries. Record the outcome of every §7 kill test.
  - Evidence: every criterion is marked met, or not met with the gap explained.
  - PR: parent `vob/p10/t1-vej-report`.
    - **What:** the beta exit decision record.
    - **Changed:** `reviews/exit/evidence.md`.
    - **Not changed:** code.
    - **Risks:** overclaiming.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        C6[§6 criteria] --> EV[evidence links]
        K7[§7 kill tests] --> EV
        EV --> V{beta exit}
      ```
  - Opus review: OPUS(#VOBP10T2; `code-review`; criterion-by-criterion verification).
  - Commit: `#VOBP10T2: Compile beta exit evidence pack`

- [ ] #VOBP10T3 Record the next-step decision in `reviews/exit/next-step.md`: Kubernetes SandboxTemplates, external testers, or local Pea. Add the licence-readiness checklist (`cargo deny`, the UI licence audit, NOTICE). Include scrubbing LAN addresses, hostnames and the personal domain from `research/` and the docs before the repo opens. Plan the switch from private to Apache-2.0 publication, but do not perform it.
  - Evidence:
    - `cargo deny check` and the UI licence audit pass.
    - The decision has the founder's sign-off.
  - PR: parent `vob/p10/t2-exit-evidence`.
    - **What:** what comes after the beta.
    - **Changed:** `reviews/exit/next-step.md`, `NOTICE`, `docs/licensing.md`.
    - **Not changed:** repo visibility.
    - **Risks:** licence gaps.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        EX[exit evidence] --> NS{next step}
        LIC[licence audit] --> PUB[Apache-2.0 publication plan]
      ```
  - Opus review: OPUS(#VOBP10T3; `code-review`; licence audit completeness).
  - Commit: `#VOBP10T3: Record next step and licence readiness`

- [ ] #VOBP10T4 Final independent AI review gate. The owner is a fresh, read-only Opus `code-reviewer` session that wrote no code in this phase (Sol implements; Opus co-authors the commits and runs the per-PR reviews). Depends on #VOBP10T1–#VOBP10T3.
  - Review:
    - Inspect the Phase 10 stack and the complete exit evidence against beta-conclusion §6 and §7.
    - Confirm every PR across Phases 1–10 has a recorded `CLEAN REVIEW` from Opus, and every phase gate is approved.
  - Exit: blocking findings are resolved, checks and Opus reviews are rerun, and the final beta verdict is recorded.
  - Evidence: `reviews/p10/gate.md` with the final verdict.
  - PR: top of the stack.
    - **What:** beta sign-off.
    - **Changed:** `reviews/p10/gate.md`.
    - **Not changed:** code.
    - **Risks:** none.
    - **Mermaid:**
      ```mermaid
      flowchart LR
        ALL[P1..P10 gates + Opus CLEAN] --> EXIT[exit evidence] --> V[final council verdict]
      ```
  - Opus review: OPUS(#VOBP10T4; `code-review`; review record is complete and accurate: every PR in the stack is listed with SHA, its Opus command and skills, and its CLEAN REVIEW verdict).
  - Commit: `#VOBP10T4: Record final independent beta review`

Phase 7 gate carry-overs: kill test 8 exercises GARM through the custom host
adapter, not the upstream Incus provider. Row 17’s exception must explicitly
name the single-job JIT runner registration capability entering the runner
guest and destroyed with its VM; this wording is pending founder confirmation.
Public-repository versus private-only fleet-review evidence also needs a founder
decision. Phase 8 gate G-L1/G-L2 remain accepted beta availability risks pending
founder confirmation: discovery has a 32-entry unauthenticated budget, owner
candidates can be evicted during a flood, and node-side hub candidates are
unbounded with first TCP acceptance winning. These paths fail closed.
