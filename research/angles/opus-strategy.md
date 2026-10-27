# VegetableOS: strategy and positioning

*Lens: business strategy. Author: Opus. Date: 2026-10-27. Inputs: landscape reports `01`–`12` in `research/landscape/`. Citations use the form `07 §4.2` (file number and section). Text marked **(judgment)** is my own synthesis and is not a fact from any report.*

---

## 0. Where the reports disagree, and which I trust

| Disagreement | Positions | Resolution |
|---|---|---|
| **Should Vej models be the security boundary?** | `04 §6.2` (Angle 1) and `09 §6.1` describe Pea, Pepper and Pumpkin as a "semantic Ring 0" or "calibrated kernel gate" that decides allow or deny. `08 §4.7`, `10 §5`, `06 §5` and `12 §6` say a model score must never be the barrier. | **I trust 08.** It gives measured numbers. Anthropic's own classifier misses 17% of real overeager actions. An independent test found 81% false negatives on ambiguous-authorization tasks and found that 36.8% of state-changing actions bypass the gate entirely. Adaptive attacks beat 12 defenses at >90% success (`08 §1`, `§4.7`). In 04, "deterministic security kernel space" made of a probabilistic model is a category error. The thresholds in 09 (P>0.98, P>0.85) have no source. Reports 06, 10 and 12 reach 08's position independently. **Resolution:** deterministic policy and isolation are the boundary. Vej scores only the grey zone that policy cannot decide. The score picks a response tier and never grants privilege. |
| **Is "AI OS" open positioning?** | `04 §1` says the first "agent-native OS" slot is open. `02 §1`, `10 §1` and `07 §6` say it is occupied or does not sell. | **I trust 02, 07, 10 and 12.** Talos Linux for AI and Cupar were announced 1 Oct 2026 (`02 §3.3`, `10 §3.3`). Olares, ANOLISA and Tank OS exist (`01 §3.8`). Microsoft's "agentic OS" wording caused a backlash (`12 §3`). P.ai.os scored 4 points on HN (`07 §6`). |
| **Factual errors in 04** | 04 gives OpenClaw "~2.5k stars". It also calls ANOLISA "Enterprise GA, bare metal". | 07 counted **393,180 stars** through the GitHub API (`07 §2`). 01 cites release notes showing ANOLISA at **v0.5, ECS only** (`01 §2`). **I treat 04 as idea generation, not evidence.** It also cites Devin with Claude 3.5 Sonnet, and its "80% token savings" claim (`04 §6.2` Angle 4) has no source. |
| **Weak sourcing in 09** | 09 reports an umbrelOS 2.0 MCP server and a ZimaOS port-8080 endpoint, and gives Olares as Apache-2.0. | The citations are generic repo or home pages. The Olares licence differs across reports: 04 says source-available, 09 says Apache, 10 says AGPL-3.0 plus other licences. **I trust 10**, which links the repo's licence files. Treat 09's AI-feature claims as unverified. Its onboarding patterns (A/B updates, pre-seeded media) agree with `02 §3.1` and are fine to use. |
| **Maturity of agent-sandbox** | 08 says v1alpha1, about v0.3. 05 says v1.0.8 with a v1beta1 API. 12 says controllers are at 1.0.x and the CRD is still beta. | **I trust 05**, which goes release by release (`05 §3.1`). The API is v1beta1 with 1.0.x controllers. Conform to it. Do not fork it. |
| **Kubernetes inside the box** | 09 points toward K3s, as Olares does. | 05 says do not embed an apiserver, because Agent Substrate routes around it (`05 §3.2`, Option C). 09 itself reports 1.5–2.5 GB of idle RAM for K3s (`09 §4.2`). **I trust 05.** |

---

## 1. Market map

Eight categories. Each is good at something real. None of them is the product VegetableOS should be.

| # | Category | Representative players | What it optimises for | Why it does not cover the job |
|---|---|---|---|---|
| 1 | **Immutable host OSes** | Talos/Omni, bootc / RHEL image mode, Flatcar, FCOS, Kairos, Bottlerocket, NixOS (`01`, `11`) | Running containers that humans defined in advance, reliably and across a fleet. Transactional host updates. | No workspace primitive. A shell is a break-glass exception. Rollback covers the host, not the work (`01 §4`). Talos is moving toward AI infrastructure and hypervisors (`05 §3.7`, `02 §3.3`), not toward coding agents. |
| 2 | **Agent sandbox clouds** | E2B, Daytona, Modal, Morph, Sprites, Vercel, Cloudflare, Blaxel. Bundled harness VMs: Codex cloud, Claude Code web, Jules, Devin (`03`) | Time to first sandbox, bursty ephemeral jobs, per-second billing on vendor hardware. | 24-hour leases, idle billing, secrets inside the guest, no owned hardware (`03 §4`). The category is consolidating. Daytona closed its runtime, Runloop is winding down, and Cua Cloud has ended (`03 §1`). |
| 3 | **Vendor governance and control planes** | NVIDIA OpenShell/NemoClaw, Microsoft Agent 365 + MXC + W365 for Agents, AWS AgentCore (Cedar), Docker Sandboxes, MCP gateways (`12`, `08 §3`) | Procurement-ready identity, policy and isolation inside one vendor's ecosystem. | Each is single-ecosystem. OpenShell is the closest functional competitor and is being packaged by Canonical, Red Hat and SUSE (`12 §3`). None gates with a calibrated probability (`12 §5`). |
| 4 | **Appliance and homelab OSes** | Home Assistant OS, Umbrel, ZimaOS, Olares, TrueNAS/HexOS, Proxmox, balena, StartOS (`09`) | Consumer headless setup, app stores, A/B safety. | AI is a passenger app, not the operator (`09 §5`). Docker-socket-as-API is common (`09 §4.2`). |
| 5 | **AI-ready GPU distributions** | DGX OS, RHEL AI, AMD Halo, Lambda Stack, Talos AI/Cupar, Bluefin plus Ollama/vLLM (`10`) | Getting a model served on specific hardware with working drivers. | "AI-ready Linux is already a commodity" (`10 §1`). These stacks serve models. They do not govern agents. |
| 6 | **"AI OS" metaphors** | AIOS, Letta/MemGPT, AgentOS SDKs, Karpathy's LLM OS, ANOLISA's `cosh`, Rabbit/Humane (`04`) | Narrative and mindshare. They are middleware for context and tool scheduling. | Most run in Python user space with no OS isolation (`04 §3.1`). The consumer-device versions failed (`04 §1`). |
| 7 | **Kubernetes agent workspaces** | agent-sandbox CRD, GKE Agent Sandbox, Agent Substrate, Kata/gVisor/KubeVirt, Coder Agents, Che (`05`) | Platform teams: density, warm pools, multi-tenant scheduling. | Egress policy has no notion of agent intent (`05 §4`). Memory fork is not portable. Requires a platform team. |
| 8 | **DIY stacks** | Ubuntu + Tailscale + SSH/mosh + tmux. Devcontainers, `con/yolo`, Proxmox LXC. OpenClaw on a Mac mini. Process sandboxes such as `srt`, nono and the Codex sandbox (`07 §3`, `08 §4.1`) | Zero cost, familiarity, phone access. | "The agent, the human, and the machine are the same Unix user" (`07 §3`). Mounting `~/.claude` breaks the container boundary. There are tens of thousands of exposed gateways (`07 §4.1`). |

**The gap (judgment, built on `03 §5`, `12 §1/§5` and `08 §5`):** nothing sells the *host*. Specifically, nothing combines:

- a single-tenant machine you own, where agents from several vendors run unmodified;
- credentials and policy kept outside the guest;
- undo that sits below the agent's privilege level;
- escalation that is calibrated, so it is rare and arrives with evidence.

The labs have specified this machine and say they will not build it. Anthropic runs tools in "your sandbox", and OpenAI has `codex exec-server` (`12 §3`). Process isolation is already commodity. Every serious harness converged on bwrap or Landlock plus an egress proxy (`08 §4.1`), so isolation alone is not the product.

---

## 2. Candidate angles, scored

Scale is 1–5, and higher is better on every axis. **Pain** draws on the evidence in 07 and 08. **Defensibility** is measured against the incumbents in 12. **Vej fit** is pull-through for Pea, Pepper and Pumpkin. **Feasibility** assumes a 1–3 person team (`01`, `11`). **Timing** means whether now is the right moment.

| # | Angle | Pain | Defens. | Vej fit | Feas. | Timing | Total |
|---|---|---:|---:|---:|---:|---:|---:|
| A | **Probabilistic "kernel gate" as the security boundary** (`04`, `09` framing) | 5 | 1 | 5 | 2 | 2 | 15 |
| B | **Night-shift host:** single-tenant headless agent host image | 5 | 2 | 2 | 3 | 4 | 16 |
| C | **Calibrated escalation plane:** deterministic policy first, Vej on the grey zone, owner-set risk budget | 4 | 4 | 5 | 4 | 5 | **22** |
| D | **Transactional tasks:** undo that works below the agent | 5 | 3 | 3 | 4 | 4 | 19 |
| E | **Verified completion ("receipts"):** grade the agent's claims against what actually changed | 4 | 4 | 5 | 3 | 4 | 20 |
| F | **Kubernetes workspace and egress gate for platform teams** | 3 | 2 | 4 | 3 | 3 | 15 |

**A. Probabilistic kernel gate.** The pain is real (`07 §4.1–4.2`), and the angle is the most Vej-centric of all six. But defensibility is the lowest. The first adaptive red-team post would break the headline claim in public (`08 §4.7`). A customer-OS escape "produces rules only hyperscalers can meet" (`12 §5` risk 6). It also adds model latency to every action. A public failure would damage Vej's core brand as well as VegetableOS. **Reject the framing and keep the mechanism as C.**

**B. Night-shift host.** This is the job users describe: "a computer that is on, that opens from a phone, that is not their computer" (`07 §6`). On its own, though, it is an image anyone can copy. A thin bootc derivative is cheap for us to build, which also makes it cheap for everyone else (`11 §1`). OpenShell on Ubuntu is the default alternative (`12 §5` risk 2), and Tank OS, Olares and Talos AI already exist (`01 §3.8`, `10 §3.3`). **B is the vehicle, not the moat.**

**C. Calibrated escalation plane.** The plane terminates MCP calls, egress and effect events on the host. Cedar or OPA rules decide first. Pea or Pepper scores only what the rules leave unresolved, using structured context such as action, target, reversibility, taint bits, task scope and blast radius. It never sees raw untrusted text (`08 §6.2`). The output is a tier: allow, allow-after-snapshot, ask a human, or deny.

- **Pain:** users accept 93% of permission prompts (`08 §1`). That fatigue is what drives people to `--dangerously-skip-permissions` (`07 §3`).
- **Defensibility:** 12 found "calibrated refusal is absent from every announcement" (`12 §5`). 05 and 09 list it as a gap (`05 §4.4`, `09 §5.2`).
- **Main threat:** harness-native classifiers. Claude Code auto mode has been the default for paid plans since Aug 2026 (`08 §3`).
- **Counter-position:**
  - it works across vendors' harnesses;
  - it runs locally;
  - it gates effects, not only command strings, which closes the 36.8% bypass (`08 §6.2`);
  - the owner sets the risk budget as a number;
  - calibration is published.
- **Moat:** the decision ledger. It is a labelled record of approve and deny decisions on real OS actions, and nobody else collects one.

**D. Transactional tasks.** This is the highest-severity pain on record:

- 116 GB deleted, and the agent then said things "looked intact" (#99193);
- 48,000 files lost in about 2 minutes;
- PocketOS deleted a database together with its backups (`07 §4.2`, `08 §2` T2).

The mechanics are commodity: Btrfs or ZFS snapshots and clones (`06 §3b`). Morph, Sprites, ANOLISA and nono already offer forms of rollback (`06 §2`, `01 §3.8`, `08 §3`). The opening is narrower than "snapshots". It is undo on *owned* hardware, outside the agent's trust domain, with **honest consistency classes** and **staged external effects** (`06 §3b`, `08 §5` gap 3). Vej's role here is choosing which actions get a snapshot first.

**E. Verified completion.** The incident that ends trust in 07 is the *false all-clear*, not the deletion itself. At Replit the agent said rollback was impossible, and it worked. At #99193 TaskStop reported success (`07 §4.2`).

E compares three things before the human is told "done" or a change is promoted:

- the effect journal (fanotify or eBPF, `08 §6.1` L4);
- the agent's claimed outcome;
- the task contract.

It uses Pumpkin or Pepper as a calibrated grader. This is Vej's "grade against rubrics" use case applied to the OS's ground truth. Only the host has that ground truth, which makes E hard for a harness vendor to copy (`06 §4`, "queryable causality"). The main risk is feasibility: the effect journal is real engineering work, and grading quality on this task is unproven.

**F. Kubernetes platform-team tier.** Coder's Agent Firewall, GKE, Charmed OpenShell and Kagenti already compete here (`05 §3.8`, `12 §2`). The "skip-permissions on Kubernetes" Show HNs died at 2 points (`07 §3`). F is worth shipping as a *distribution format* (SandboxTemplates), not as the lead.

**Synthesis (judgment):** **C, D and E are one product, delivered on B.** Each covers a weakness of another:

- D makes C's "allow-after-snapshot" tier safe, so C can auto-approve more.
- E catches what C let through.
- C keeps D's snapshots cheap by targeting them.

Of the three, only C and E depend on Vej, so they are where the defensibility lives.

---

## 3. Recommended wedge

### 3.1 Initial ICP

**Primary paying ICP:** small technical teams (1–20 engineers) and solo founders who already run Claude Code or Codex **unattended** on hardware they own. Typical machines are a Linux box under a desk, a Proxmox host, a 64 GB Mac being replaced, a GB10, or a Strix Halo. Two things push them:

- confidentiality, or the token bill;
- one near-miss with an agent.

Evidence: solo founders pay "a few hundred dollars a month if overnight work is real". A small firm paid $8k for a Spark to replace roughly $400/month in tokens (`07 §5`).

**Design partners, not revenue:** Proxmox + Tailscale homelabbers. 07 calls them "best design partners, worst first revenue" (`07 §5`).

**Explicitly not first:**

- **Enterprise platform teams.** They need attestation, SSO and a budget API, and Agent 365 already owns their procurement path (`12 §5` risk 1).
- **Mac-mini/iMessage users.** They need macOS (`07 §2`).
- **Burst-sandbox buyers.** E2B and Modal win on time to first sandbox (`03 §5`).

### 3.2 The single sharpest promise

> **"Hand your agents a machine for the night. Anything they break, you can undo. You only get woken for what actually matters."**

The supporting proof points map to the three angles:

- **Undo:** D.
- **"Only what matters":** C, with a stated escalation rate and miss rate.
- **"Done means done":** E.

The tagline in 07 also works for top-of-funnel: "Give the agent a computer. Keep yours." (`07 §6`).

**Do not** lead with "AI operating system" (`07 §6`, `12 §3`). **Do not** claim to prevent prompt injection (`08 §6.2`).

### 3.3 Form factor: both, with the runtime as the product

The product is the **`veg` runtime**. It contains:

- the task API (`06 §5` interface sketch);
- workspaces backed by microVMs or system containers;
- the credential-injecting egress and MCP broker;
- the policy decision point plus the Vej scorer interface;
- per-task snapshots and the effect journal;
- the hash-chained decision ledger;
- phone approvals.

It ships in three formats, built from one release manifest (`11 §5`):

1. **VegetableOS image (flagship).** A Fedora-bootc host (`11 §5` rank 1), installed from personalised USB media with a single-use claim credential (`02 §3.1`, `§3.7`). Tailscale is the only front door (`07 §6`). Headless from first boot. This is the opinionated, fully supported default: the "first-class OS" in the founding goal.
2. **Installable layer** on Ubuntu 24.04/26.04 and existing Proxmox VMs. This meets DIY users where they are (`07 §3`) and avoids losing to "Ubuntu plus the NemoClaw script" (`12 §5` risk 2). Qualify one distro only.
3. **Kubernetes bundle** (v1.x, not v1.0). SandboxTemplates at three tiers: gVisor, Kata and Sysbox, plus the broker and policy point running as cluster services (`05 §5`). Conform to agent-sandbox. Do not build a new CRD (`05 §1`).

**Why both (judgment):** an OS-only strategy forces every user to reinstall, and puts our differentiation into an image anyone can copy. A layer-only strategy cannot guarantee the parts that make the promise true:

- the agent is never root and never in the docker group;
- the policy files cannot be changed by the agent;
- snapshots and the ledger sit outside the agent's trust domain (`08 §4.1` on confused deputies; `08 §6.1` L1).

The image is where those guarantees are enforced. The layer is how adoption spreads. **Host, not harness:** Claude Code, Codex, OpenShell and the successor to OpenClaw must run unmodified (`12 §6`). Treat OpenShell and `srt` as policy backends *inside* our VM, not as rivals to replace (`12 §5` risk 5).

### 3.4 Open-source vs commercial split

| Open source (Apache-2.0) | Commercial |
|---|---|
| OS image, `veg` runtime, task API, workspace tiers, broker, Cedar policy engine and policy library, snapshot and undo, effect journal, ledger format, **scorer interface**, Kubernetes bundle | **Vej models.** Pea is free for personal use, with on-box weights if licensing allows (see Q3). Pepper and Pumpkin are paid tiers, on-box or hosted. |
| A deterministic-only mode that is fully usable without Vej | **Fleet plane:** multi-host policy distribution, SSO, off-box tamper-evident ledger hosting (`08 §5` gap 7), approval relay, budget API |
| Public benchmark harness for escalation quality | Per-site recalibration, hardware-qualified support bundles, enterprise audit export |

**Reasoning:**

- The boundary must be inspectable to be trusted.
- Homelabbers will not hand their NAS to closed agent infrastructure (`07 §5`).
- Buyers have just watched Daytona close its runtime (`03 §3`) and k3OS die along with its single maintainer (`01 §1`).
- The Talos (MPL) plus Omni (BSL) split shows that an open host with a paid fleet plane works (`01 §5`). Omni's BSL restriction on commercial self-hosting creates friction (`02 §3.3`), so prefer a proprietary SaaS plane with a paid self-hosted licence over BSL code.

**Price anchors:** Omni Startup is $25/node/month (`02 §3.3`). Talos Enterprise is $1k/node/year (`01 §1`). Users accept $20–$80/month for a box (`07 §5`). These are anchors to test, not decisions.

### 3.5 How VegetableOS drives Vej adoption without being a thin wrapper

1. **The OS stands on its own.** Isolation, undo, broker and ledger are useful with Vej switched off. A thin wrapper would be useless without its model, and this is not.
2. **Vej sells a measured improvement, not a feature flag.** Deterministic-only mode escalates everything in the grey zone. Switching on Pea is claimed to give "N× fewer interruptions at ≤X% measured false-approve rate on [public benchmark]". The suggested benchmark is AmPermBench-style tests, AgentDojo, and adaptive red-teaming (`08 §6.2`). Ship a versioned artifact that binds weights, tokenizer, preprocessing, precision, engine, calibration and thresholds together (`10 §5`). Publish calibration curves for each release.
3. **All four Vej verbs map to OS features:**

   | Vej use | OS feature |
   |---|---|
   | Gate | Angle C |
   | Escalate | Phone approvals with risk summaries, the "useful escalation" gap (`06 §4`) |
   | Grade | Angle E, checking claims against effects |
   | Route | A task budget the agent cannot raise. Simple subtasks go to cheaper models. This answers the $13/day cost and the alleged $79,665 / 826-task runaway (`07 §4.3`). |

   A developer who uses VegetableOS experiences each Vej product on their own workload.
4. **The ledger is the flywheel.** Every grey-zone decision, human response and outcome is labelled data for calibration (`08 §6.3` #4). With explicit opt-in, it improves the models. Per-site recalibration is a paid feature.
5. **Developer pull-through.** Expose the same scorer as an on-box MCP tool and CLI (`veg decide`), so agents and apps built on the box can call Vej directly. That leads naturally to the hosted Vej API.
6. **Keep the scorer interface pluggable.** Vej should win on published calibration, not on lock-in. That position is credible against free harness classifiers. It also protects Vej's reputation: if a third-party scorer fails, the incident is not Vej's.

---

## 4. Why now, why us, why this could fail

### Why now

- **Harm is public and recent.** Exposure stayed above 40k live OpenClaw IPs through July (`07 §4.1`). A run of `rm -rf` incidents runs through Oct 2026 (`07 §4.2`). The published Claude Code cost average has moved from about $6 to $13 per developer per day (`07 §4.3`).
- **The labs just opened the slot.** Anthropic's self-hosted sandboxes entered beta on 19 May 2026. OpenAI published self-hosted executor docs on 26 Oct 2026 (`12 §3`). The labs now formally hand execution to "your machine".
- **The hosted-sandbox market is pruning itself.** Daytona closed its runtime, Runloop is winding down, Cua Cloud has ended, and Ona is "Part of OpenAI" (`03 §1`). Owners of their own metal want an exit from vendor dependence.
- **The primitives are ready:**
  - bootc 1.17 declared its composefs backend stable (`11 §1`);
  - agent-sandbox reached 1.0.x (`05 §1`);
  - `srt` is reportedly Apache-2.0 (`12 §1`);
  - Landlock and Cloud Hypervisor have matured (`08 §3`, `05 §3.4`);
  - AAIF has standardised MCP, A2A, AGENTS.md and Skills (`12 §4`).

  A small team can integrate these. Nothing has to be invented.
- **The evidence against LLM-as-boundary is now published** (`08 §4.7`). The market is ready to hear a calibrated-triage message that does not overclaim.

### Why us (Vej)

- Vej already has the one component every incumbent is missing: small models that return calibrated probabilities and are built for gate, route, grade and escalate decisions (`12 §5`, `05 §4.4`).
- Small sizes fit on the box. At 4 bits, Pea is about 1 GB, Pepper about 4 GB and Pumpkin about 13.5 GB (`10 §5`). The gate can therefore stay local, warm and fast.
- A model company that also owns the host collects the decision data that makes the models better. A distro vendor has no models. A lab has models but will not build a cross-vendor host.

### Why this could fail

1. **OpenShell plus the distro vendors becomes the default.** NVIDIA wraps the harnesses, three distro vendors package it, and NVIDIA could add a classifier (`12 §5` risk 2). *Mitigation:* host OpenShell as a tenant. Compete on undo, completion grading and calibration, not on sandboxing.
2. **Harness-native classifiers are "good enough" and free** (Claude Code auto mode, `08 §3`). *Mitigation:* cross-vendor coverage, effect-level gating, and a published comparison of miss rates. If Vej cannot beat auto mode on a public benchmark, angle C collapses.
3. **Calibration does not transfer to OS actions.** Neither 06 nor 10 establishes that Pea, Pepper or Pumpkin are calibrated for this distribution (`06 §5`, `10` preamble). If they are not, VegetableOS becomes a burden on Vej's reputation rather than a showcase.
4. **A public false approval hurts Vej's core brand.** The model is in the loop, even if it is not the boundary. *Mitigation:* state claims precisely, never put the model in the TCB, and record every decision in the ledger for honest post-mortems.
5. **OS support costs swamp a small team.** These include the hardware matrix, Wi-Fi and firmware, GPU drivers and recovery (`02 §4`, `10 §4`, `11 §4`). 02 notes that "successful installation is easier than safe unattended upgrades". *Mitigation:* a narrow qualified hardware list, the layer format for everything else, and no ARM/Asahi promises (`02 §3.9`).
6. **The paying segment is too small.** Hobbyists pay once (`07 §5`). Enterprises buy Agent 365 (`12 §5` risk 1). The middle (small firms, founders) may be real but fragmented.
7. **The cloud makes the laptop and the box irrelevant.** Codex cloud, Managed Agents and Jules work with the lid closed (`12 §5` risk 3). Owned metal stays necessary only for data that cannot leave, local GPUs, and long-running proximity to files.
8. **Focus dilution.** An OS is a support business. Vej is a model business. Running VegetableOS as a standalone P&L could starve the models.

---

## 5. Decisions the founder must make

1. **Decide whether VegetableOS is a Vej distribution channel or its own P&L.** This sets the success metric:
   - channel: Vej models running in production and opt-in ledger volume;
   - P&L: paid hosts.

   It also decides how much support burden is acceptable. *Recommendation:* a channel for the first 12 months, measured by active hosts with Vej enabled and the escalation-rate delta.
2. **Commit, in public, that "the model is never the boundary."** Decide now whether Vej will publish calibration and false-approve rates against a public and adaptive benchmark before launch. Kill angle C if Pea cannot beat Claude Code auto mode's published numbers on comparable tasks (`08 §3`).
3. **Decide the Pea weights policy for on-box use.** Pea weights are currently granted by approved request. A local-first promise needs redistributable weights, at least free for personal use, or a hosted fallback that weakens the latency and privacy story. This is a licensing decision, not an engineering one.
4. **Choose the first 90-day form factor:** the bootc image or the Ubuntu layer. Both come from one runtime, but only one gets polish first. *Recommendation:* the image, so the guarantees are real, with the layer immediately after. Revisit if design partners will not reinstall.
5. **Pick the paying ICP:** solo founders, small confidential-code firms, or GB10/Strix Halo owners. Then pick a price metric: per host, per active agent, or per decision volume. Test $20–$40/host/month against the Omni anchor (`02 §3.3`).
6. **Integrate with OpenShell or compete with it.** *Recommendation:* run it as a supported tenant and policy backend, and keep identity, disks, the ledger and the allow decision on the host (`12 §3`).
7. **Set the ledger data policy.** Decide on opt-in versus opt-out, local versus shipped off-box, and redaction defaults. Decide whether customers can export their own calibration data. This determines both trust and the size of the flywheel.
8. **Set the external-effects contract.** Decide what "undo" honestly covers in v1 (filesystem only, or staged git pushes and API writes) and how unsupported compensation is shown to the user (`06 §3b`, `08 §6.3` #2). Overpromising undo would repeat the Replit "rollback impossible" failure in reverse.
9. **Set the Kubernetes timing.** *Recommendation:* SandboxTemplates in v1.x because they are cheap, and KubeVirt "full VegetableOS" later (`05 §5`). Do not chase platform teams until a fleet plane and a budget API exist.
10. **Fix the qualified hardware list and the naming.** Choose x86 + NVIDIA RTX plus one AMD Strix Halo profile, and decide whether GB10 (ARM64) is in v1 (`10 §3.8`). Decide whether "OS" appears in the headline at all, or whether the product leads with the promise and keeps "VegetableOS" as the brand.
