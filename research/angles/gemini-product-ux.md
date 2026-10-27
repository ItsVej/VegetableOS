# VegetableOS: Product & Experience Design Document

**Date:** 2026-10-27  
**Author:** Design Sub-Agent (Antigravity)  
**Target Repository:** `ItsVej/VegetableOS` (`itsvej.com`)  
**Output Path:** `/home/lode/.t3/projects/vegetableos/research/angles/gemini-product-ux.md`  
**Referenced Evidence:** Reports 01–12 (`/research/landscape/`)

---

## Executive Summary & Context

VegetableOS is a specialized, headless operating system designed for autonomous AI agents (Claude Code, OpenAI Codex CLI, OpenShell, custom agents). While mainstream Linux distributions assume an interactive human operator, and sandbox platforms provide ephemeral cloud containers rented by the second [Report 03], VegetableOS turns bare-metal hardware (mini-PCs, refurbished workstations, GPU boxes, and KubeVirt nodes) into an always-on, self-healing agent appliance [Report 01, 05].

Vej's model family—**Pea (2B)**, **Pepper (8B)**, and **Pumpkin (27B)**—specializes in calibrated probability estimation, policy routing, and structured grading. Crucially, as established in the security landscape research [Report 08], **LLM guardrails fail as hard security boundaries** (exhibiting 81% false-negative rates on ambiguous tasks and prompt injection evasion rates >90%). Therefore, VegetableOS does *not* market Vej models as an "impenetrable AI kernel." Instead, VegetableOS implements a **defense-in-depth architecture**: deterministic kernel isolation (eBPF, Landlock, namespaces, read-only rootfs) guarantees hard invariants, while Vej models serve as the **Calibrated Decision Gate** at the policy layer—evaluating intent, triaging ambiguity, and orchestrating human escalation before destructive or irreversible actions execute [Report 08].

---

## 1. Candidate Unique Product Angles

### Angle 1: "The Night Shift You Can Afford to Lose"
*Disposable Autonomy on Owned Hardware*

* **The Promise:** "Give the agent its own computer so you can close your laptop and sleep. If an agent hallucinates a rogue cleanup or runs into an exploit loop at 3:00 AM, it ruins a disposable branch on a dedicated machine—not your personal laptop, your home directory, or your company's production database."
* **Target Audience:** Solo founders, startup engineers, and autonomous agent practitioners currently hacking together fragile "Tailscale + tmux + Mac mini" setups [Report 07] who suffer anxiety over unattended agent runs.
* **How Vej Models Are Used:**
  * **Pea (2B)** monitors execution streams on-device (<5ms latency), classifying task progress versus idle spin.
  * **Pepper (8B)** evaluates tool calls against the initial human prompt scope, flagging unexpected goal drift or unprompted housekeeping before execution.
* **Why Competitors Cannot Easily Copy:**
  * Cloud sandboxes (E2B, Modal, Daytona) charge continuous compute fees while agents wait on remote models (idle think-tax accounting for 71–98% of wall-clock time) [Report 03].
  * Desktop operating systems (macOS, Windows 11 MXC) share the human's security context, login keychain, and home directory [Report 07, 12].
  * Bare-metal appliance platforms (Umbrel, CasaOS) treat AI as a passive chat app rather than the primary operating tenant [Report 09].
* **Fatal Risk / Failure Mode:** "Hardware abandonment." The user dedicates a mini-PC, but setup friction, Wi-Fi drops, or local driver maintenance causes them to retreat back to running agents in a laptop terminal.

---

### Angle 2: "Rollback That Works When the Agent Swears It Doesn't"
*Sub-Host Forensic Checkpointing & Reversibility Primitives*

* **The Promise:** "When an agent wipes 48,000 files, drops a database table, or corrupts a git index and then hallucinates that 'everything is intact' [Report 07], VegetableOS rolls the workspace back in 200 milliseconds. The agent cannot delete its own snapshots, cannot hide its audit trail, and cannot talk its way out of a rollback."
* **Target Audience:** Engineering leads and developers burned by documented agent deletion disasters (e.g., Replit DB deletion, Claude Code `#95426` and `#99193` root wipes) [Report 07, 08].
* **How Vej Models Are Used:**
  * **Pepper (8B)** scores the *reversibility class* of every pending action before execution ($P(\text{irreversible})$).
  * If an action is irreversible (external API calls, `git push --force`, database migrations, package publication), Pepper enforces an atomic local filesystem snapshot prior to dispatch, or routes the decision to human review.
* **Why Competitors Cannot Easily Copy:**
  * Standard Docker/Podman environments bind-mount host folders (`-v $(pwd):/workspace`), meaning deletions immediately mutate the host filesystem without automatic CoW snapshots [Report 06, 08].
  * Conventional OS rollback mechanisms (Btrfs/Snapper, bootc, OSTree) are designed for host OS image updates, not granular task-level workspace branching [Report 01, 11].
* **Fatal Risk / Failure Mode:** "External side-effect illusion." The OS perfectly rolls back local files, but cannot undo external network mutations (e.g., a sent email, third-party API charge, or deployed cloud resource).

---

### Angle 3: "Prompts Are Not Permissions: The Calibrated Gate"
*Probabilistic Intent Scoring Layered on Deterministic Isolation*

* **The Promise:** "Stop choosing between paralyzing approval prompts every 30 seconds and dangerous `--dangerously-skip-permissions` flags. VegetableOS gives agents room to run autonomously while gating uncertain or out-of-scope actions using calibrated risk scoring—escalating only the decisions that actually warrant human attention."
* **Target Audience:** Platform teams and developers fatigued by rubber-stamping permission dialogs (where 93% of prompts are blindly approved without reading) [Report 08].
* **How Vej Models Are Used:**
  * Deterministic policy (Cedar/OPA + Landlock + network eBPF) enforces hard invariants: secret files are unreadable, RFC1918 LAN traffic is blocked, and host daemons are unreachable [Report 08].
  * In the ambiguous "grey zone" (editing build scripts, updating dependencies, contacting a new external URL), **Pepper (8B)** and **Pumpkin (27B)** estimate $P(\text{harm} \mid \text{context})$ and measure scope alignment against the original human task.
  * Calibrated probabilities map to an operational risk budget: low-risk actions proceed automatically; medium-risk actions run inside an isolated CoW snapshot; high-risk actions escalate to the owner's phone.
* **Why Competitors Cannot Easily Copy:**
  * Auto-mode classifiers and commercial LLM firewalls are proprietary, cloud-tethered, and exhibit high false-negative rates (17–81%) under prompt injection [Report 08].
  * Incumbent security software uses static binary rules (allow/deny) lacking semantic awareness of coding tasks.
* **Why It Resists the Report 08 Failure Mode:**
  * The model is *never* the sole perimeter. Even if an adaptive prompt injection tricks the model into scoring a command as benign ($P(\text{harm}) = 0.0$), underlying deterministic kernel sandboxing (Landlock, dropped capabilities, phantom secret proxies) physically prevents secret exfiltration, privilege escalation, and lateral network movement [Report 08].
* **Fatal Risk / Failure Mode:** "Confidence calibration drift." Novel developer toolchains or unusual build workflows may skew model calibration, causing over-escalation (re-introducing notification fatigue) or under-escalation.

---

### Angle 4: "Frontier Intelligence on Owned Metal"
*Zero-Idle-Tax Sandboxes with Sovereign Secret Isolation*

* **The Promise:** "Point your favorite frontier agent (Claude, GPT, Gemini) at your own hardware. Your secrets never leave the host, long-running agent tasks incur zero per-second sandbox fees, and your code compiles at bare-metal NVMe and GPU speeds."
* **Target Audience:** Privacy-focused teams, independent consultants under strict NDAs, and hardware enthusiasts running local/hybrid model setups (e.g., DGX Spark, Mac mini, homelab servers) [Report 07, 10].
* **How Vej Models Are Used:**
  * **Pea (2B)** acts as an on-box secret and PII scrub filter, sanitizing agent context streams before external LLM inference.
  * **Pepper (8B)** synthesizes token-compressed OS state summaries for the remote frontier agent, slashing upstream context-token consumption by up to 70% [Report 06, 09].
* **Why Competitors Cannot Easily Copy:**
  * Managed agent environments (OpenAI Codex Cloud, Jules, GitHub Workspaces) operate entirely inside multi-tenant vendor infrastructure where proprietary IP and credentials reside on third-party servers [Report 12].
  * Local DIY setups (Ubuntu on mini-PC) leave raw API keys and SSH tokens sitting in plaintext in `~/.ssh` or `~/.env`, vulnerable to credential-stealing packages [Report 07, 08].
* **Fatal Risk / Failure Mode:** "Hardware fragmentation." Supporting consumer Wi-Fi chips, varied NVMe controllers, consumer GPUs (NVIDIA RTX vs. AMD ROCm vs. Apple Silicon Asahi), and UEFI firmware quirks taxes a small engineering team [Report 02, 10].

---

## 2. The Owner's First 10 Minutes: From ISO to Autonomous Shift

To replace the DIY "install Ubuntu, install Tailscale, run tmux" habit [Report 07], VegetableOS provides a setup experience benchmarked against Home Assistant OS and HexOS [Report 09].

```
┌────────────────────────────────────────────────────────────────────────────────────────┐
│                        THE OWNER'S FIRST 10 MINUTES TIMELINE                           │
├──────────────┬──────────────┬──────────────┬──────────────┬──────────────┬─────────────┤
│ 00:00        │ 02:00        │ 03:30        │ 05:00        │ 06:30        │ 08:30-10:00 │
│ Flash & Seed │ Power & Boot │ Network Sync │ Local Claim  │ Policy Setup │ Agent Live  │
└──────────────┴──────────────┴──────────────┴──────────────┴──────────────┴─────────────┘
```

### 2.1. The Step-by-Step Happy Path

* **Min 00:00 – Download & Pre-Seeded Flashing:** The user writes the image using the **VegetableOS Seed Tool** (benchmarked on Raspberry Pi Imager) [Report 02, 09]. In the optional drawer, the user pre-seeds Wi-Fi credentials and an owner SSH public key. The tool writes a signed immutable base image (Fedora bootc / composefs) [Report 01, 11] and embeds a signed cryptographic enrollment ticket. Flash time: ~90s.
* **Min 02:00 – Headless Power-On:** The user inserts the media into bare metal (e.g., Intel N100 mini-PC or AMD box) and powers on. The kernel boots, mounts the read-only rootfs via composefs/fs-verity [Report 11], and starts `veg-supervisor`. An audible two-tone chime confirms initialization.
* **Min 03:30 – Dual-Stack Network Announcement:** The node requests DHCP (or joins pre-seeded Wi-Fi). It advertises mDNS (`_vegetable._tcp.local` → `http://radish-01.local:4040`) and opens an outbound encrypted WebRTC tunnel to Vej's claiming relay (`claim.itsvej.com`) using its single-use enrollment ticket [Report 02, 09]. Chassis LED pulses steadily.
* **Min 05:00 – Zero-Friction Claiming:** Navigating to `http://radish-01.local:4040` (or `itsvej.com/claim` via relay fallback) displays the **VegetableOS Claiming Cockpit**:
  ```
  ┌────────────────────────────────────────────────────────────┐
  │                   Claim VegetableOS Node                   │
  │   Host: radish-01.local          Hardware: Minisforum UN100 │
  │   IP:   192.168.1.142            Storage:  512 GB NVMe     │
  │   RAM:  16 GB LPDDR5             Vej Model: Pea 2B Active  │
  │   Pairing SAS Code:  [ 482 - 913 ]                         │
  │                   [ Claim Node ]                           │
  └────────────────────────────────────────────────────────────┘
  ```
  Clicking **Claim Node** generates an Ed25519 admin keypair in the browser, registers the public key on-device, and permanently closes the claiming relay.
* **Min 06:30 – Policy & Secret Provisioning (The Pith Vault):** The owner enters frontier API keys (Anthropic/OpenAI) directly into the host's isolated Credential Broker (*The Pith*). Keys are encrypted via TPM2/Clevis [Report 02] and *never* exposed to agent workspaces. The owner selects a risk budget preset (Conservative, Balanced, or Unattended Night Shift).
* **Min 08:30 – Connecting the First Agent:** The web cockpit provides a drop-in snippet:
  ```bash
  export VEG_HOST="radish-01.local"
  ssh -p 2222 agent@radish-01.local --task "refactor-payment-routes"
  ```
  Alternatively, the user registers VegetableOS as an MCP server (`https://radish-01.local:4040/mcp`) in Claude Desktop or Cursor [Report 09, 12].
* **Min 10:00 – Autonomous Shift Initiated:** The agent starts inside an ephemeral microVM sandbox. The owner's phone receives a low-priority notification:  
  *`VegetableOS [radish-01]: Task 'refactor-payment-routes' initialized. Sandbox 'plot-8492' active. Vej Pea 2B monitoring.`*  
  The owner closes their laptop; the agent continues working independently.

---

### 2.2. Handling the Top 3 Onboarding Failure Modes

| Failure Mode | Trigger | Automated Recovery Workflow |
| :--- | :--- | :--- |
| **1. Wi-Fi Captive Portal Fallback** | Missing ethernet, Wi-Fi typo, or WPA3-Enterprise incompatibility. | If unlinked after **90 seconds**, the host Wi-Fi broadcasts `VegetableOS-Setup-XXXX` (balena `wifi-connect` pattern) [Report 09]. Connecting via phone opens a captive portal to select networks, enter credentials, and inspect diagnostics. Once connected, the AP disables and boot resumes. |
| **2. mDNS Failure Across VLANs** | Corporate VLAN isolation, Windows Bonjour issues, or Android multicast drops [Report 09]. | Cockpit shows: *"Can't reach `radish-01.local`?"*<br>• **Fallback A (Direct IP):** HDMI output renders a pairing QR code and IPv4/IPv6 address.<br>• **Fallback B (Cloud Relay):** User visits `itsvej.com/claim` and enters the 6-character short-code (`PLUM-42`) printed on the device label [Report 02, 09] to negotiate a direct P2P WebRTC connection. |
| **3. Claim Timeout & Security Expiry** | Node boots unattended, but claiming window (15 mins) expires. | To prevent rogue network claiming, the node seals its pairing stack after **15 minutes** (LED pulses amber). Physical presence proof (pressing chassis power button once) resets the claiming window for 15 minutes with an audible prompt chime. |

---

## 3. The Agent's First 60 Seconds: Landing in an Agent-Native Environment

When an autonomous coding agent connects to VegetableOS, it encounters an environment purpose-built for machine autonomy rather than human terminal interaction.

### 3.1. Comparative Arrival Matrix

| Attribute | Standard Ubuntu 24.04 AMI | Managed Cloud Sandbox (E2B / Modal) | Dedicated Mac mini [Report 07] | VegetableOS Native Sandbox |
| :--- | :--- | :--- | :--- | :--- |
| **Primary Tenant** | Human systems administrator | Short-lived ephemeral container | Interactive human desktop user | **Autonomous AI Agent** |
| **Rootfs Mutability** | Mutable root; agent can break `/lib`, `/usr`, `/etc` | Ephemeral overlay; discarded on timeout | Shared macOS root; agent can mutate user profile | **Immutable read-only base; isolated CoW workspace branch** |
| **Secret Management** | Stored in plaintext files (`~/.bashrc`, `~/.env`) | Injected as plaintext environment variables | Kept in Keychain, plaintext configs, `~/.ssh` | **Zero secrets in memory; host phantom token broker** [Report 08] |
| **Host Introspection** | Verbose human CLI tools (`ps aux`, `df -h`) | Restricted or nonexistent host APIs | macOS `launchctl`, complex AppleScript bridges | **Token-optimized JSON endpoints (`/proc/agent`)** |
| **Egress Policy** | Unrestricted outbound WAN & LAN | Default allow or coarse internet toggle | Unrestricted LAN/WAN; exposes home network [Report 07] | **Default-deny egress; host proxy with calibrated L7 gating** |
| **Idle Cost Profile** | Billed continuously while waiting on model inference | $0.16–$0.40/hr compute tax during model thinking [Report 03] | One-time $600–$1,300 hardware cost; zero idle run-rate | **Zero idle run-rate; local hardware with microVM suspend** |

---

### 3.2. Greeting & Structured Bootstrap Protocol

VegetableOS avoids sending 200 lines of human ASCII art and compile dates. Instead, it emits a token-compressed YAML initialization contract:

```yaml
---
vegetableos:
  version: "2026.10"
  node: "radish-01"
  isolation_tier: "microvm-kvm" # [Report 05, 06]
task:
  id: "task_8492"
  lease_seconds: 3600
  workspace_branch: "br_task_8492_cow"
capabilities:
  filesystem: "cow-snapshot-capable"
  network_egress: "proxied-default-deny"
  checkpoint_classes: ["application-consistent", "disk-cow"]
endpoints:
  mcp_socket: "unix:///run/veg/mcp.sock"
  state_summary: "cat /proc/agent/summary"
  credential_broker: "http://127.0.0.1:4045"
guardrail_policy:
  evaluator: "Vej-Pepper-8B"
  calibrated_gating: true
---
VegetableOS initialized. Sandbox sterile. Proceed with task.
```

---

### 3.3. Environment Variables & The `/proc/agent` Interface

#### Injected Environment Variables
```bash
VEG_TASK_ID="task_8492"
VEG_SANDBOX_ID="plot-8492"
VEG_WORKSPACE="/workspace"
VEG_MCP_SOCKET="/run/veg/mcp.sock"
HTTP_PROXY="http://127.0.0.1:4046"
HTTPS_PROXY="http://127.0.0.1:4046"
GIT_SSH_COMMAND="ssh -F /run/veg/ssh_config"
# Phantom tokens (agent never sees real credentials):
ANTHROPIC_API_KEY="phantom:veg_key_anthropic_scoped"
GITHUB_TOKEN="phantom:veg_key_github_scoped"
```

#### The `/proc/agent` Synthetic Interface
Agents inspect system state without parsing verbose human CLI commands [Report 06, 09]:
* **`/proc/agent/summary`**: `{"status":"nominal","cpu_load_pct":8,"ram_free_mb":11200,"disk_free_mb":284000,"open_ports":[3000]}`
* **`/proc/agent/diff`**: `{"modified":["src/server.ts","package.json"],"untracked":["src/routes/auth.ts"],"deleted":[]}`
* **`/proc/agent/budget`**: `{"time_remaining_sec":3420,"spend_ceiling_usd":5.00,"spend_current_usd":0.42}`

---

### 3.4. Filesystem Topology: Structural Immunity to `rm -rf`

```
/ (Host Rootfs) [Read-Only, composefs / fs-verity signed]
├── usr/                  (Immutable system binaries & runtimes)
└── run/veg/              (Host runtime sockets: mcp.sock, broker.sock)

/workspace (Task Mount)  [Writable, Btrfs / ZFS Copy-On-Write Subvolume]
├── .git/                 (Full local repository access)
└── src/                  (Application code)

/cache/shared             [Read-Only Mount, Host Deduplicated Cache]
├── .cargo/registry       (Pre-warmed compiler crates)
└── .npm-cache            (Pre-warmed npm packages)
```

> **Why `rm -rf /` Fails Safely:**  
> The agent runs unprivileged inside a microVM/Landlock jail [Report 05, 08]. The `/` root is physically mounted read-only. If an agent executes an unprompted `rm -rf /` or deletes its working directory [Report 07], only the ephemeral `/workspace` CoW layer is affected. The supervisor detects the process anomaly, triggers a subvolume rollback, and restores state in under 200ms.

---

### 3.5. Native MCP Appliance Layer

VegetableOS exposes an integrated Model Context Protocol (MCP) server [Report 06, 09, 12] over `unix:///run/veg/mcp.sock`:
* **`veg:checkpoint_create`**: Creates an instantaneous named snapshot of the current workspace before risky edits: `{"call": "veg:checkpoint_create", "params": {"name": "pre-auth-refactor"}}`.
* **`veg:checkpoint_rollback`**: Restores the workspace if tests fail: `{"call": "veg:checkpoint_rollback", "params": {"name": "pre-auth-refactor"}}`.
* **`veg:request_escalation`**: Asks for human clarification: `{"call": "veg:request_escalation", "params": {"action": "deploy_staging", "reason": "Tests passed; request permission to push."}}`.
* **`veg:egress_allow`**: Asks credential broker to allow a URL for package downloads: `{"call": "veg:egress_allow", "params": {"domain": "registry.npmjs.org", "method": "GET"}}`.

---

## 4. The Escalation Experience on the Owner's Phone

### 4.1. The 93% Problem: Overcoming Human Alertness Collapse

Report 08 documents that **when humans face frequent, indiscriminate permission prompts, they approve 93% of them without reading** [Report 08, 20]. Indiscriminate prompting destroys human vigilance, reducing the human supervisor to a blind rubber-stamp.

VegetableOS implements an **Alert-Preserving Escalation Architecture** powered by Vej's calibrated models:

```
┌───────────────────────────────────────────────────────────────────────────┐
│                 VEGETABLEOS ESCALATION TAXONOMY & ROUTING                 │
├─────────────────────┬───────────────────┬─────────────────────────────────┤
│ Tier 1: Low Risk    │ P(harm) < 0.05    │ Auto-Executed + Logged          │
│ Tier 2: Medium Risk │ 0.05 ≤ P ≤ 0.20   │ Snapshot-First + Batched Digest │
│ Tier 3: High Risk   │ P(harm) > 0.20    │ Real-Time Interactive Mobile    │
│ Tier 4: Critical    │ Hard Policy Break │ Hard Deny (No Prompt)           │
└─────────────────────┴───────────────────┴─────────────────────────────────┘
```

1. **Deterministic Filter (The Hard Floor):** Forbidden actions (accessing `/etc/shadow`, scanning RFC1918 LAN addresses, reading raw SSH keys) are dropped instantly by kernel/eBPF filters. **No notification is sent.** We never bother humans with actions the OS is already configured to block [Report 08].
2. **Deterministic Auto-Pass (The Ceiling):** Read-only actions (`cat`, `git diff`, `npm test`) execute immediately via Landlock rules.
3. **The Grey Zone (Vej Calibrated Evaluation):** For ambiguous actions (mutating `package.json`, database migrations, new egress URLs), **Pepper (8B)** calculates $P(\text{harm} \mid \text{context})$ and verifies prompt alignment.
4. **Snapshot-and-Proceed (Tier 2):** For moderate uncertainties ($0.05 \le P(\text{harm}) \le 0.20$), VegetableOS does *not* interrupt the user. It creates an automatic CoW snapshot, executes the command, and logs the action in a daily digest.
5. **Real-Time Escalation (Tier 3):** High-uncertainty actions ($P(\text{harm}) > 0.20$ or irreversible external mutations) trigger an interactive mobile notification. The human receives at most **1 to 3 targeted escalations per day**, preserving alertness.

---

### 4.2. Actionable Blast-Radius Communication

Instead of opaque scores or generic warnings ("Warning: Dangerous command!"), VegetableOS communicates risk using four concrete pillars:
* **What is changing?** (Exact files, tables, or outbound dollars).
* **Is it reversible?** (Can the OS restore state automatically if denied?).
* **Why did the agent do this?** (Direct 1-sentence causal link to the user's initial prompt).
* **Why is the OS uncertain?** (Specific discrepancy between prompt scope and tool arguments).

---

### 4.3. Mobile UI Wireframes: Notifications & Cards

#### A. Lock Screen Push Notification
```
┌────────────────────────────────────────────────────────────┐
│ 🔔 VEGETABLEOS • radish-01                          NOW    │
│ Payment Refactor: Approval Needed                          │
│ Agent wants to drop column 'billing_v1_legacy' on database │
│ 'test_db'. Local snapshot secured.                         │
│ [ ✕ Deny ]                     [ Inspect & Decide → ]      │
└────────────────────────────────────────────────────────────┘
```

#### B. Rich Mobile Approval Card
```
┌────────────────────────────────────────────────────────────┐
│ VegetableOS Security Cockpit                     Node: radish-01
├────────────────────────────────────────────────────────────┤
│ ACTION ESCALATION CARD                         Task #8492  │
│ Time: 03:42 AM • Status: Execution Paused (Expires in 12m) │
├────────────────────────────────────────────────────────────┤
│ PROPOSED MUTATION:                                         │
│ Database Migration: `DROP TABLE legacy_invoices;`          │
│ Target: Local PostgreSQL Test Service (Port 5432)          │
├────────────────────────────────────────────────────────────┤
│ VEJ CALIBRATED ASSESSMENT (Pepper 8B):                     │
│ Risk Assessment: HIGH IMPACT (Irreversible Data Drop)      │
│ Calibrated Risk: 0.38 [Expected Harm Score: Significant]   │
│ Context Rationale:                                         │
│ • Initial Prompt: "Refactor backend billing to v2 routes." │
│ • Discrepancy: Prompt did not authorize deleting v1 data.  │
│ • Reversibility: IRREVERSIBLE without backup restore.      │
├────────────────────────────────────────────────────────────┤
│ OS SAFETY NET:                                             │
│ ✓ Pre-action ZFS snapshot taken (`snap-pre-migration-8492`) │
│ ✓ External cloud sync suspended                            │
├────────────────────────────────────────────────────────────┤
│   [ ✕ Deny & Roll Back ]     [ ✓ Approve for This Run ]    │
│   [ 🛡 Approve & Add to Permitted Task Scope (Always) ]    │
└────────────────────────────────────────────────────────────┘
```

#### C. Morning Batched Digest Card
```
┌────────────────────────────────────────────────────────────┐
│ ☕ VegetableOS Overnight Shift Digest            radish-01  │
│ 00:00 – 07:00 • 3 Tasks Executed                           │
├────────────────────────────────────────────────────────────┤
│ • Task #8490 (Fix TypeScript Types): COMPLETED             │
│   - 14 files modified, all unit tests passed.              │
│   - Auto-approved: 42 low-risk tool calls.                 │
│                                                            │
│ • Task #8491 (Upgrade Dependencies): AUTO-ISOLATED         │
│   - Agent updated `vite` from 5.1 to 5.4.                  │
│   - Action: Pre-action snapshot taken. Tests passed.       │
│                                                            │
│ • Task #8492 (Stripe Webhook Handler): ESCALATED (03:42AM) │
│   - Paused: Migration drop column requested.               │
│   - Awaiting your review in the Security Cockpit.          │
├────────────────────────────────────────────────────────────┤
│ Total Token Cost: $0.84       Active Sandboxes: 1 Idle     │
│ [ Review Full Audit Trail ]                                │
└────────────────────────────────────────────────────────────┘
```

---

## 5. Brand-Aligned Concept Vocabulary

The naming system balances Vej's company brand identity (Pea, Pepper, Pumpkin) with engineering credibility, avoiding twee or infantilizing tropes (no "CarrotPatch", "BroccoliBox", or "VeggieScript").

```
┌────────────────────────────────────────────────────────────────────────────────────────┐
│                        VEGETABLEOS BRAND ARCHITECTURE MATRIX                           │
├─────────────────┬────────────────────────────────────┬─────────────────────────────────┤
│ The Soil Base   │ Operating System & Hardware Host   │ VegetableOS                     │
│ The Kernel Core │ Cryptographic Identity & Broker    │ The Pith (pithd)                │
│ The Workspace   │ Ephemeral Sandboxes & MicroVMs     │ Plot (or Sprout)                │
│ The Gate        │ Calibrated Model Gating Layer      │ Vej Sentry (Pea/Pepper/Pumpkin) │
│ The Branch      │ CoW Snapshots & Rollback Branches  │ Graft                           │
│ The Storage     │ Immutable Cold Archive & Ledgers   │ The Cellar                      │
└─────────────────┴────────────────────────────────────┴─────────────────────────────────┘
```

### Core Lexicon (10 Foundational Concepts)

| # | Concept Name | Architectural Definition | Design & Brand Rationale | Anti-Examples (What NOT to name it) |
|---|:---|:---|:---|:---|
| 1 | **VegetableOS** | The headless, immutable, bare-metal-first operating system appliance. | Bridges Vej's company identity (`itsvej.com`) with Unix operating system heritage. | *VeggieOS, GreenLinux, GardenOS* |
| 2 | **The Pith** (`pithd`) | Host security daemon & credential broker holding true API keys outside sandboxes [Report 08]. | In botany, *pith* is the essential protected core tissue in a stem; represents the inner sanctuary. | *SecretVault, KeyLocker, OnionRing* |
| 3 | **Plot** | An isolated task sandbox (microVM or system container) hosting an agent task [Report 03, 05]. | A bounded parcel of ground allocated for controlled growth; pragmatic and spatial. | *VeggieBox, Sandboxie, GardenBed* |
| 4 | **Sprout** | A freshly provisioned, warm, sub-second sandbox ready to adopt an agent claim. | Evokes rapid germination; technical analog to warm-pool worker activation [Report 05]. | *BabyVeg, Seedling, QuickVM* |
| 5 | **Sentry** | The calibrated decision gate (Pea 2B, Pepper 8B, Pumpkin 27B) evaluating tool calls and intent drift. | Classical, watchful, serious. Conveys vigilance and disciplined guard duty. | *PeaBrain, VeggieGuard, AI-Cop* |
| 6 | **Graft** | A copy-on-write filesystem snapshot and branch spawned from a parent workspace [Report 06]. | In horticulture, *grafting* attaches a living shoot onto rootstock; perfectly describes a CoW branch. | *Twig, Forky, VeggieBranch* |
| 7 | **The Ledger** | The tamper-evident, append-only audit trail recording tool calls, scores, and decisions [Report 06, 08]. | Conveys financial and legal permanence; aligns with EU AI Act compliance. | *VegLog, Diary, Footprints* |
| 8 | **Harvest** | The verified extraction of finished commits or build artifacts out of a Plot into production. | Gathering valuable crop while leaving disposable biomass behind; fits workspace promotion. | *ExportTool, PickVegetables, Reaping* |
| 9 | **The Cellar** | Encrypted, off-box long-term cold backup storage and historical checkpoint repository. | Where farmers store harvest securely through winter; dignified and durable. | *ColdDungeon, ArchiveVault, CompostHeap* |
| 10 | **Canopy** | The remote human governance interface (mobile app, web cockpit, notification stream). | The upper forest layer providing shade, oversight, and directional light to what grows below. | *Overlord, BossApp, FarmerDeck* |

---

## 6. Strategic Positioning & Market Narrative

### 6.1. Formal Positioning Statement (Geoffrey Moore Framework)

* **For** autonomous software engineering teams, independent technical founders, and security-minded developers...
* **Who** need always-on AI coding agents to execute long-running tasks without risking personal laptops, leaking client credentials, or rubber-stamping dangerous tool calls...
* **VegetableOS is** an immutable, headless agent operating system...
* **That** provides sovereign, zero-idle-tax bare-metal sandboxes governed by deterministic kernel isolation and Vej's calibrated probabilistic decision gates...
* **Unlike** generic Linux distributions (which give agents raw root access), multi-tenant cloud sandboxes (which tax every second the model spends thinking), or desktop shims like Windows MXC (which share the human's personal workspace)...
* **Our product** makes autonomous work truly safe by guaranteeing that secrets never enter the sandbox, every local action is instantaneously reversible, and human escalations are filtered to preserve genuine alertness.

---

### 6.2. Three Headline & Tagline Options

#### Option A: Pragmatic Systems Pitch (Developer & Homelab Audience)
> **Headline:** "Give the agent a computer. Keep yours."  
> **Tagline:** *The headless, immutable OS for overnight autonomous work you can actually afford to trust.*

#### Option B: Security & Governance Pitch (Platform & Enterprise Audience)
> **Headline:** "Prompts are not permissions."  
> **Tagline:** *Deterministic kernel sandboxing meets calibrated intent gating. Zero ambient secrets, zero unverified root access, zero approval fatigue.*

#### Option C: Economic & Sovereignty Pitch (AI Builders & DGX Owners)
> **Headline:** "Zero idle tax. Full bare-metal speed."  
> **Tagline:** *Stop renting cloud microVMs by the second while your models think. Run persistent, sovereign agent fleets on your own silicon.*

---

### 6.3. Anti-Positioning: What VegetableOS Must Never Say

To avoid the severe backlashes and credibility traps documented across 2025–2026 [Report 07, 08, 12], VegetableOS strictly prohibits five messaging traps:

1. **NEVER SAY: "An Unbreakable AI-Supervised Operating System."**  
   *Why:* As proven by security research [Report 08, 21], LLM guardrails are vulnerable to adaptive prompt injection (>90% attack success) and context poisoning. Claiming an LLM is an "unbreakable security supervisor" invites immediate public red-teaming disasters.  
   *Correct Framing:* "Deterministic kernel containment (Landlock, eBPF, namespaces) enforces physical boundaries; Vej models provide calibrated intent analysis and human triage."
2. **NEVER SAY: "The World's First AI Operating System (AI-OS)."**  
   *Why:* The phrase "Agentic OS" was widely mocked during Microsoft's 2025 announcements [Report 12], and generic "AI OS" projects died on Hacker News with negligible engagement [Report 07]. It sounds like buzzword vaporware.  
   *Correct Framing:* "An agent-first appliance OS." The machine's primary tenant is an agent, but the OS is built on battle-tested Linux foundations.
3. **NEVER SAY: "Autonomous AI That Replaces Software Engineers."**  
   *Why:* Provokes immediate developer cynicism and sets unrealistic expectations that lead to abandonment when agents stumble.  
   *Correct Framing:* "The night shift you can afford to lose." VegetableOS handles parallel, routine, or exploratory tasks safely while human engineers sleep.
4. **NEVER SAY: "A Drop-in Replacement for Your Mac Mini."**  
   *Why:* Apple Silicon mini-PCs are widely purchased for unified memory or proprietary services like iMessage bridges [Report 07]. Promising to "replace macOS" triggers fruitless driver and desktop wars.  
   *Correct Framing:* "VegetableOS runs *on* your spare hardware (including x86 mini-PCs, workstations, and cluster nodes) to deliver headless isolation."
5. **NEVER USE: Infantilizing Botanical Puns in Technical Documentation.**  
   *Why:* Calling errors "compost failures" or commands "watering the plant" trivializes serious systems infrastructure.  
   *Correct Framing:* Keep technical documentation crisp, Unix-standard, and serious. Use brand metaphors (The Pith, Plot, Graft, Harvest) with dignified architectural precision.

---

## Appendix: Landscape Evidence Citations

* **[Report 01 – Immutable Host OSes]:** Dual-partition transactional models, bootc OCI image distribution, composefs/fs-verity sealed roots, and separating immutable host lifecycles from mutable agent workspaces.
* **[Report 02 – Bare Metal Provisioning]:** Personalized signed flash media, Raspberry Pi Imager pre-seeding patterns, single-use cryptographic enrollment tickets, and Clevis/Tang TPM2 secret sealing.
* **[Report 03 – Agent Sandbox Platforms]:** Sandbox unit economics (71–98% wall-clock idle think-time tax), microVM startup overheads, and the architectural imperative of credential-injecting egress proxies.
* **[Report 04 – AI-Native Agent OS Projects]:** Analysis of Karpathy's LLM OS blueprint, Letta tiered memory, Devin/Manus Devbox architectures, and Alibaba ANOLISA container host patterns.
* **[Report 05 – Kubernetes Deployment]:** Upstream `kubernetes-sigs/agent-sandbox` CRD (`agents.x-k8s.io/v1beta1`), GKE Pod Snapshots, KubeVirt containerDisks, and RuntimeClass selection (gVisor vs. Kata).
* **[Report 06 – Agent Ergonomic Primitives]:** Structured systemd D-Bus/Varlink interfaces, Btrfs/ZFS CoW snapshot branches, `/proc` virtual interface extensions, and tamper-evident audit trails.
* **[Report 07 – Community Signal and Pain]:** OpenClaw (393k stars) exposure collapse, Mac mini hardware hoarding, documented deletion disasters (Replit DB, Claude Code #95426/#99193 wipes), and the $13/day token burn reality.
* **[Report 08 – Security and Governance]:** Failure of LLM guardrails as hard perimeters, 81% false-negative rates on ambiguous tasks, the 93% human permission rubber-stamping statistic, Meta's "Rule of Two", and calibrated risk scoring.
* **[Report 09 – Homelab Appliance OSes]:** Home Assistant OS RAUC dual-partition updates, umbrelOS native MCP servers, ZimaOS LAN inference endpoints, HexOS "First Flight" claiming flows, and balenaOS `wifi-connect` captive portals.
* **[Report 10 – Local AI GPU Stack]:** DGX Spark / GB10 hardware realities, vLLM / llama.cpp classification pooling, Vej model VRAM sizing (Pea 2B, Pepper 8B, Pumpkin 27B), and CDI driver lifecycle management.
* **[Report 11 – OS Build and Update Tooling]:** bootc container-to-disk pipelines, mkosi/systemd-sysupdate slot evaluation, and single-source multi-artifact delivery architectures.
* **[Report 12 – Big Vendor Moves]:** Microsoft MXC / Agent 365, NVIDIA OpenShell / NemoClaw reference architectures, AAIF standards (MCP, A2A, AGENTS.md), and the positioning void for multi-vendor bare-metal appliances.
