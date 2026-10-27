# Big-vendor moves toward agentic operating systems (2025–2026)

Research date: 2026-10-27. What the platform vendors shipped or announced for agent execution, and what that means for a vendor-neutral bare-metal agent OS. Cited facts carry a URL and date in [Sources](#7-sources). Sentences marked **Inference** or **Unverified** are not vendor claims.

## 1. TL;DR

- Nobody shipped a new kernel called an "agentic OS." The product is a control plane (identity, policy, audit) plus an execution boundary (Seatbelt, bubblewrap, gVisor, Kata, Firecracker, or a Windows container) around existing harnesses.
- Microsoft is the only desktop vendor trying to make the general-purpose OS the place agents are allowed to run. "Agentic OS" (Pavan Davuluri, 10 Nov 2025) drew a user revolt. The engineering is concrete: MCP connectors, Agent 365 (GA 1 May 2026), Windows 365 for Agents (GA week of 1 Jun 2026), Microsoft Execution Containers (GA 7 Oct 2026), Azure Container Apps Sandboxes (GA 23 Sep 2026).
- NVIDIA is the bare-metal threat. DGX Spark has shipped since 15 Oct 2025 on Ubuntu-based DGX OS. OpenShell (Apache 2.0, per Jensen Huang at GTC Berlin) plus NemoClaw is what people install on that box. Microsoft already lists OpenShell among MXC-integrated agents.
- Google's durable move is Kubernetes, not ChromeOS or Fuchsia. GKE Agent Sandbox went GA on 20 May 2026. Upstream `kubernetes-sigs/agent-sandbox` (SIG Apps) is the portable API. gVisor and Kata are the isolators. Jules is a proprietary cloud VM, not an OS.
- Anthropic and OpenAI did not build operating systems. They built harness sandboxes (Seatbelt / bubblewrap, and on Windows a path onto MXC) and a split where the lab runs the loop and the customer runs the tools. Anthropic's `sandbox-runtime` was reported open-sourced Apache-2.0 on 24 Oct 2026.
- AWS productized the microVM. Bedrock AgentCore: preview 16 Jul 2025, GA 13 Oct 2025, one session per microVM, MCP and A2A. Firecracker is open source. AgentCore is not self-hostable. Bottlerocket was not repositioned as an agent OS.
- The Linux Foundation's Agentic AI Foundation (9 Dec 2025) now hosts MCP, A2A (joined 17 Aug 2026), AGENTS.md, goose, and as of 22 Oct 2026 Agent Skills, Open Responses, OpenEnv, and OpenSandbox.
- **Inference.** The open gap is a headless, image-based, bare-metal host whose user is the agent, that runs several vendors' harnesses, and that can refuse a tool call before it executes. Incumbents gate with identity and isolation. They do not gate with a small calibrated model.

## 2. Vendor-by-vendor

| Vendor | Initiative | Shipped / announced | Openness | Bare metal / self-host? | Relevance |
| --- | --- | --- | --- | --- | --- |
| Microsoft | "Agentic OS", MCP registry, Agent Workspace, Agent ID | Phrase 10 Nov 2025, then backlash. Registry and Agent ID on the Feb 2026 developer page; Workspace was private preview | Proprietary Windows | Yes, on Windows | Copy the separate agent identity. Ignore the slogan |
| Microsoft | Agent 365; Windows 365 for Agents | Agent 365 GA 1 May 2026. W365 preview Ignite Nov 2025 (~$0.40/hr); GA week of 1 Jun 2026 | Proprietary cloud control plane and Cloud PC | Azure for the PC; control plane over customer devices | The procurement gate |
| Microsoft | MXC | GA on Windows 11, 7 Oct 2026. Ladder from process to microVM to W365. Codex, Copilot, OpenClaw, Replit, LM Studio, OpenShell, Unsloth in; Claude Code in progress | Proprietary | Yes, on Win11 | The desktop containment API agents already call |
| Microsoft | ACA Sandboxes; AKS Kata; OS Guard | ACA GA 23 Sep 2026, own-kernel microVM. AKS Kata on Azure Linux (docs through Oct 2026). OS Guard preview ends for new pools 10 Dec 2026 | Managed; Kata is open | Not customer metal | Microsoft's Firecracker-class offer. Do not bet on OS Guard |
| Apple | Containerization; no agent OS | WWDC 9 Jun 2025, Apache 2.0, one VM per container, Apple silicon. CLI 1.0.0 reported 9 Jun 2026. Minions paper 9 Oct 2026 is internal, not a product. No agent OS found | Open source, silicon-only | Yes, on a Mac | Mac mini is already the box. Seatbelt is the local sandbox |
| Google | GKE Agent Sandbox; Substrate; gVisor | Preview Nov 2025; GA 20 May 2026 (gVisor, warm pool). RL path 29 Sep 2026. Substrate first look 20 May; "any cluster" is **secondary** (22 Oct). gVisor CNCF accept reported 28 Sep (**secondary**) | GKE managed; gVisor Apache-2.0 | gVisor anywhere. Sandbox is GKE | The sandbox-as-CRD pattern |
| Google | Jules; Chrome; Fuchsia | Jules: cloud VM per GitHub task, proactive features 10 Dec 2025. Chrome I/O 19 May 2026 gives agents DevTools. No Fuchsia agent-OS found | Jules proprietary | No | Client and cloud coder, not a host OS |
| Anthropic | `srt`; computer-use demo; Managed Agents; Skills | `srt` reported Apache-2.0 on 24 Oct 2026 (**secondary**): Seatbelt, bubblewrap, Windows alpha. Docker desktop demo still maintained. Self-hosted sandboxes beta 19 May 2026. Skills to AAIF 22 Oct 2026 | Demo and (reported) runtime open; service is not | Yes, if you bring the machine | Brain in the lab, hands on your metal |
| OpenAI | Codex sandbox; cloud envs; `exec-server`; Operator | Local: Seatbelt / bubblewrap / Windows sandbox; MXC opt-in **secondary**. Cloud envs 29 Sep 2026, GitHub.com only, no computer use at launch. Self-hosted executor docs 26 Oct 2026. Operator 23 Jan 2025, absorbed 17 Jul, site shut 31 Aug 2025. Aug 2026 mode removal **unverified** | Hosted loop; tools can be yours | Tools yes; cloud env no | The integration contract |
| NVIDIA | DGX OS; OpenShell; NemoClaw; reference architecture | Spark shipping 13–15 Oct 2025, DGX OS = Ubuntu (7.6.0 in Oct 2026). OpenShell blog 16 Mar 2026; Apache 2.0 claimed 21 Oct. NemoClaw is the installer. RA "available" at GTC Berlin 21 Oct (press): Vera Rubin, Vera CPU, BlueField Sentry | Open runtime, NVIDIA-led, 0.1.x (**secondary**). OS is supported Ubuntu | Yes. This is the appliance | Host OpenShell, or lose to `curl \| sh` |
| Canonical | Workshop; 26.10; Charmed OpenShell; LXD 6.10 | "Not an AI product" (reported 27 Apr 2026). Workshop 27 May 2026 (LXD sandbox). 26.10 on 15 Oct: on-device speech. OpenShell charm alpha previewed 21 Oct. LXD 6.10 LTS 19 Oct, GPU CDI, on metal via MicroCloud | Open source, wrapping NVIDIA | Yes | A sandbox tool and a package, not an agent OS |
| Red Hat | Image mode; Tank OS; Desktop; goose; RHEL for NVIDIA | RHEL 10 bootc shipping. Tank OS 28 Apr 2026, research image, OpenClaw in rootless Podman. Desktop GA 12 May 2026. goose on RHEL 29 Jun 2026. RHEL for NVIDIA 26.03 on 21 Oct for Vera Rubin | Subscription plus one prototype | Yes | Right image shape. Not a productized agent OS |
| SUSE | AI Factory + OpenShell RA | 21 Oct 2026. SLES for NVIDIA scheduled Nov 2026 | Subscription | Designed for customer infra; not shipping that day | Sovereign packaging of NVIDIA's design |
| AWS | AgentCore; Firecracker; Strands Box; Bottlerocket | AgentCore preview 16 Jul 2025, GA 13 Oct 2025: session microVM, A2A, MCP, code interpreter, browser. Shell API 17 Mar 2026. Strands Box 7 Oct 2026 (preview). Firecracker is the open VMM. Bottlerocket 1.67.0 (13 Oct 2026) has no agent repositioning found | AgentCore managed. Firecracker and Strands Box open | Firecracker on KVM. AgentCore no | Copy the microVM. Skip the control plane |
| Kubernetes / CNCF | `agent-sandbox`; AI Conformance | SIG Apps CRD, 1.0.x controllers, API still beta in docs (v1.0.8 / still beta is **secondary**, 25 Oct). Conformance launched 11 Nov 2025; v1.35 agentic KARs 24 Mar 2026; v1.38 still editing 26 Oct | Apache-2.0; open program | Any cluster, including metal | Implement the CRD. Conformance is a checklist |
| AAIF | MCP, A2A, AGENTS.md, Skills, Open Responses, OpenEnv, OpenSandbox | Founded 9 Dec 2025. A2A to the LF 23 Jun 2025, v1.0 Mar 2026, AAIF 17 Aug 2026. Four more projects 22 Oct 2026. Ten projects total | Neutral charter; platinum board is the labs and clouds | N/A | The protocol set to speak |

## 3. Deep dives

### Microsoft

Fact. "Evolving into an agentic OS" (Davuluri, 10 Nov 2025) drew a locked-reply pile-on (The Verge, 20 Nov 2025). Ignite still shipped MCP on Windows and, per Computerworld that week, Windows 365 for Agents: pooled Cloud PCs at about $0.40/hour. Agent 365 GA (1 May 2026) named that Cloud PC as the workplace, then US-only preview; Learn records GA the week of 1 Jun 2026 with Entra and Intune. The Feb 2026 developer page adds an on-device MCP registry, a private-preview Agent Workspace, and an Agent ID distinct from the human. MXC GA (7 Oct 2026) is a ladder from process to WSL to microVM to Windows 365. Integrated names include Codex, Copilot, OpenClaw, and OpenShell; Claude Code was still in progress. Technology Match (13 Oct 2026) quotes a README saying no MXC profile is yet a security boundary. **Unverified against the repo.**

**Inference.** The buyable product is Agent 365 plus every coding agent calling MXC. Copy Agent ID.

### NVIDIA

Fact. DGX Spark shipped the week of 13 Oct 2025 on DGX OS, documented as customized Ubuntu (7.6.0 on Founders in Oct 2026). OpenShell (16 Mar 2026) is deny-by-default sandbox, policy, and privacy router, from one Spark to a cluster, and names Claude Code, Codex, Copilot CLI, Hermes, OpenClaw, and OpenCode. NemoClaw is the installer; the Spark guide assumes Ubuntu 24.04 and Docker. GTC Berlin (21 Oct 2026) called the reference architecture available: Vera Rubin for models, Vera CPUs for agents, BlueField Sentry outside the host. Press quoted Apache 2.0. Red Hat, SUSE, and Canonical packaged it the same week.

**Inference.** Boot a locked image where OpenShell is a tenant, or lose to a script on Ubuntu. Keep identity, disks, and the allow decision on the host.

### Google and Kubernetes

Fact. GKE Agent Sandbox went from a Nov 2025 KubeCon preview to GA on 20 May 2026: gVisor, default-deny, warm pool at about 200 ms p90, Kata as the VM option. An RL path (29 Sep 2026) claimed 10–45× faster time-to-first-command than a raw pod. Upstream `agent-sandbox` only orchestrates; isolation is a RuntimeClass. AKS maps the same CRD to Kata on Azure Linux. CNCF AI Conformance (11 Nov 2025; agentic items in v1.35, 24 Mar 2026) is still mostly GPUs, scheduling, and ingress, and the v1.38 file was edited again on 26 Oct 2026. Jules is a Google VM for GitHub pull requests. No Fuchsia agent-host turned up. "Agent Compute Engine" is a New Stack description (22 Oct 2026), not a page opened from Google.

**Inference.** Implement the Sandbox CRD. On metal, offer the same pause/resume lifecycle without etcd. The API was still beta in the docs.

### Anthropic and OpenAI

Fact. Both local sandboxes are Seatbelt and bubblewrap, plus a Windows sandbox; `@anthropic-ai/sandbox-runtime` was reported Apache-2.0 on 24 Oct 2026, Windows alpha. That is not a VM. The split is the same. Anthropic (19 May 2026) runs tools in your sandbox or on Cloudflare, Daytona, Modal, or Vercel. OpenAI (docs 26 Oct 2026) runs the harness and you run `codex exec-server`. Codex cloud (29 Sep 2026) is the other choice: their VM, GitHub.com only, no computer use at launch. The computer-use quickstart is still a reference Ubuntu desktop in Docker. Operator launched 23 Jan 2025, was absorbed 17 Jul 2025, and the site closed 31 Aug 2025. An Aug 2026 retirement of the successor is **unverified**.

**Inference.** The labs specified the machine and will not build it: executor inside, credentials outside, egress default-deny, per-agent audit.

### AWS and the Linux distributors

Fact. AgentCore (preview 16 Jul 2025, GA 13 Oct 2025) is any framework, any model, one microVM per session, eight-hour runs at launch, A2A, an MCP gateway, a code interpreter, and a browser. Shell execution followed on 17 Mar 2026, Cedar policies as a 2 Dec 2025 preview. Firecracker is the open VMM and runs on customer KVM. AgentCore does not. Strands Box (7 Oct 2026) is an early open sandbox with Dogwood policies. Bottlerocket 1.67.0 (13 Oct 2026) is still a container host. Red Hat ships RHEL 10 image mode (bootc). Tank OS (28 Apr 2026) is a research fedora-bootc image running OpenClaw in rootless Podman. Desktop sandboxing went GA 12 May 2026; goose on 29 Jun 2026; RHEL for NVIDIA 26.03 on 21 Oct 2026 is Vera Rubin enablement. Canonical said Ubuntu is not becoming an AI product (The Verge, 27 Apr 2026), shipped Workshop as an LXD sandbox (27 May 2026), and shipped speech-to-text in 26.10 (15 Oct 2026). SUSE on 21 Oct 2026 scheduled SLES for NVIDIA for November and adopted the OpenShell architecture.

**Inference.** AWS owns the buyer who will not operate hosts. Distributors will sell the image and the GPU driver, then install OpenShell. Tank OS is the proof an agent OS inside Red Hat was still a prototype in April 2026.

### AAIF

Fact. Launch on 9 Dec 2025: MCP, goose, AGENTS.md. A2A was given to the Linux Foundation on 23 Jun 2025, hit v1.0 in Mar 2026, and joined AAIF on 17 Aug 2026. On 22 Oct 2026: Agent Skills (Anthropic), Open Responses (OpenAI), OpenEnv (Hugging Face), OpenSandbox (Alibaba), mapped by the foundation onto skills, model calls, training environments, and safe execution. Membership above 300 is The Register's figure (23 Oct 2026).

**Inference.** Neutrality is the charter. The specs were written by the labs. Implement them as a client and keep host policy local.

## 4. Standards to adopt

| Layer | Standard | Why it is native | Maturity, 27 Oct 2026 |
| --- | --- | --- | --- |
| Tools | MCP | Windows registry, AgentCore Gateway, OpenShell, and every serious harness | Founding AAIF project, Dec 2025. Non-negotiable |
| Agent-to-agent | A2A | Delegation across harnesses. v1.0 added signed agent cards | Stable Mar 2026; AAIF-hosted Aug 2026 |
| Repo instructions | AGENTS.md | Coding agents read it. Founding project | Wide adoption claimed at launch |
| Task knowledge | Agent Skills (`SKILL.md`) | Anthropic: 70+ platforms, including ChatGPT, Cursor, Copilot, VS Code | Donated 22 Oct 2026. Pin a version |
| Model API | Open Responses | One request shape across providers | Days old. Read it. Do not block on it |
| Cluster API | `agent-sandbox` CRD | GKE, AKS examples, SIG Apps | Controller 1.0.x; CRD still beta in docs |
| Images | OCI, bootc-style OS images | RHEL image mode, Tank OS, every sandbox image | Boring and correct |
| Isolators | gVisor, Kata, Firecracker | What the CRD's RuntimeClass expects. `srt` and OpenShell are finer policy inside or beside them | Production-grade, different tradeoffs |
| Identity | OIDC or SPIFFE-style workload identity, distinct from the human | Agent 365, LXD OIDC, AgentCore Identity, OpenShell's credential broker | No single AAIF spec. Emit the token outside the sandbox |
| Traces | OpenTelemetry | What AgentCore and enterprise buyers already ask for | De facto |
| Watch | OpenSandbox | Self-hosted sandbox API, Alibaba, now AAIF, code/browser/desktop | New and active. Not a dependency yet |

Host policy stays VegetableOS's. MXC profiles, OpenShell YAML, Dogwood, Cedar, Seatbelt, and bubblewrap arguments are backends, not the policy language.

## 5. Gaps and existential risks

**Gaps.** No shipping OS makes the agent the primary user. Windows adds agents to a desktop people already resent. Ubuntu's vendor refused the label. Red Hat's sketch is a research image. DGX OS is Ubuntu plus CUDA, and the agent model is a userspace installer. No host is multi-vendor: Microsoft's Oct 2026 list leads with Copilot, Codex, and OpenShell, with Claude Code still in progress; Codex cloud does not run Anthropic's harness; Jules is a Gemini VM. Self-host stops at the sandbox. Managed Agents and `codex exec-server` accept a machine you bring. They do not ship a fleet image, a headless installer, or an agent that survives reboot while the human is offline. Bare metal today is a GPU appliance or a Kubernetes node (Bottlerocket, Azure Linux, RHEL, SLES), and neither gates tool calls. Calibrated refusal is absent from every announcement read for this note. Isolation stops an escape. Policy stops a forbidden call. Neither says the model was uncertain and a human should take over.

**Risks.**

1. **Procurement.** Agent 365, Intune, and Windows 365 for Agents is a CISO story that does not require evaluating a new OS.
2. **OpenShell wins the runtime.** It already wraps the target harnesses, it is open source, and Canonical, Red Hat, and SUSE are packaging it. An OS that is worse than Ubuntu 24.04 plus the NemoClaw script loses the buyer of a Spark.
3. **The laptop stops mattering.** Codex cloud, Jules, Managed Agents, and ACA Sandboxes keep working with the lid closed. **Inference:** metal stays necessary where data cannot leave, the GUI under test is local, or long-running agents must sit next to files and GPUs.
4. **Standards capture.** AAIF's charter is neutral and its platinum board is the labs and clouds. Implement the spec. Keep policy and audit on the host.
5. **A ninth sandbox.** Seatbelt, bubblewrap, MXC, gVisor, Kata, Firecracker, OpenShell, Strands Box, and `srt` already exist. Another incompatible one means Claude Code and Codex will not run unmodified. Put their sandboxes inside a VM the host owns.
6. **One public escape.** Assume the process in the sandbox is hostile, which is how Google's engineers described their own agent compute (The New Stack, 22 Oct 2026). A customer-OS escape produces rules only hyperscalers can meet.
7. **Shadow-agent bans.** Secondary coverage of the Oct 2026 Windows event describes Intune finding and blocking OpenClaw. "Agents are easy" can be classified as the thing those policies forbid. The counter is audit, a distinct identity, and default-deny egress.

## 6. Implications for VegetableOS

Be a host, not a harness. Claude Code, Codex, OpenShell, and whatever replaces OpenClaw should run unmodified. The OS owns the image, the boot, the network default, agent identity, the credential broker, and the decision to let a tool call out.

Use an immutable bootc-style image, the shape of RHEL image mode and of Tank OS. Headless from first boot. The human attaches over SSH or a remote UI. The Nov 2025 backlash says people do not want this forced onto a daily driver.

Put untrusted or multi-tenant agents in Firecracker or Kata on KVM. Use gVisor when density matters. Run `srt` or OpenShell inside that VM for the file and network policy the harness already understands. Pause idle sandboxes; agents mostly wait on a model.

Terminate MCP and A2A on the host, so a tool call or a delegation can be allowed, denied, or escalated before it runs. That is the hook for Pea, Pepper, and Pumpkin. Incumbents gate with policy and isolation. None of them gates with a calibrated probability, and the models cannot do it from inside the sandbox they police.

Two modes, one image. Bare metal is the default: many agents, no cluster. Kubernetes is the other mode, scheduled with `agent-sandbox` and a RuntimeClass, not a private CRD. Leave NVIDIA's board enablement and Microsoft's desktop alone. A DGX-class machine is Linux with a GPU. MXC is a guest story for sites that insist on Windows. The machine to build is the one in the rack that several vendors' agents share, that boots without a vendor's permission, and that can show which agent acted and why it was allowed.

## 7. Sources

Retrieved 27 Oct 2026. Dates are publication dates, or the date the page says it was updated.

**Microsoft.** [Windows agent platform](https://developer.microsoft.com/en-us/windows/agentic/) (Feb 2026). [Windows 365 for Agents](https://learn.microsoft.com/en-us/windows-365/agents/introduction-windows-365-for-agents), [what's new](https://learn.microsoft.com/en-us/windows-365/agents/whats-new) (GA week of 1 Jun 2026; pages updated Aug 2026). [Agent 365 GA](https://www.microsoft.com/en-us/security/blog/2026/05/01/microsoft-agent-365-now-generally-available-expands-capabilities-and-integrations/) (1 May 2026). [Cloud PC next chapter](https://blogs.windows.com/windowsexperience/2026/01/22/windows-365-for-agents-the-cloud-pcs-next-chapter/) (22 Jan 2026). [Computerworld, Ignite preview](https://www.computerworld.com/article/4093823/microsoft-now-lets-customers-run-agents-on-windows-365-cloud-pcs.html) (20 Nov 2025). [The Verge, backlash](https://www.theverge.com/tech/825022/microsoft-windows-40-year-anniversary-agentic-os-future) (20 Nov 2025). [Computer Weekly, MXC](https://www.computerweekly.com/news/366652039/Microsoft-tweaks-Windows-to-secure-agentic-AI) (9 Oct 2026). [Jon Peddie Research](https://www.jonpeddie.com/news/microsoft-wants-windows-to-be-the-safest-place-to-run-ai-agents/) (15 Oct 2026). [ACA Sandboxes GA](https://techcommunity.microsoft.com/blog/appsonazureblog/azure-container-apps-sandboxes-now-generally-available/4559125) (23 Sep 2026). [AKS pod sandboxing](https://learn.microsoft.com/en-us/azure/aks/concepts-pod-sandboxing) (20 Oct 2026). [OS Guard retirement](https://learn.microsoft.com/en-us/azure/azure-linux/os-guard-overview) (12 Sep 2026). MXC "not a security boundary": Technology Match, 13 Oct 2026, **repo not opened**.

**Apple.** [WWDC25 Containerization](https://www.youtube.com/watch?v=JvQtvbhtXmo) (9 Jun 2025). [WWDC26 container machines](https://www.youtube.com/watch?v=Q2xD6zkDz-s) (8 Jun 2026). [apple/containerization](https://github.com/apple/containerization). CLI 1.0.0: [Cloud Native Now](https://cloudnativenow.com/features/apple-ships-stable-1-0-of-its-native-container-tool-for-macos/) (6 Jul 2026), **secondary**. Minions: Mac Observer, 19 Oct 2026, citing arXiv 9 Oct 2026, **paper not re-read**.

**Google, Kubernetes, CNCF.** [GKE GA and Substrate](https://cloud.google.com/blog/products/containers-kubernetes/bringing-you-agent-sandbox-on-gke-and-agent-substrate) (20 May 2026). [RL path](https://cloud.google.com/blog/products/containers-kubernetes/accelerate-agentic-rl-with-gke-agent-sandbox) (29 Sep 2026). [agent-sandbox](https://github.com/kubernetes-sigs/agent-sandbox). [CNCF launch](https://www.cncf.io/announcements/2025/11/11/cncf-launches-certified-kubernetes-ai-conformance-program-to-standardize-ai-workloads-on-kubernetes/) (11 Nov 2025). [v1.35](https://www.cncf.io/announcements/2026/03/24/cncf-nearly-doubles-certified-kubernetes-ai-platforms/) (24 Mar 2026). [ai-conformance](https://github.com/kubernetes-sigs/ai-conformance) (26 Oct 2026). [Jules](https://blog.google/innovation-and-ai/technology/developers-tools/jules-proactive-updates/) (10 Dec 2025). [Chrome at I/O](https://developer.chrome.com/blog/chrome-at-io26) (19 May 2026). Substrate "any cluster" and Agent Compute Engine: [The New Stack](https://thenewstack.io/google-agent-compute-engine/) (22 Oct 2026), **secondary**.

**Anthropic and OpenAI.** [Managed Agents](https://claude.com/resources/articles/claude-managed-agents-updates) (19 May 2026). [Claude Code sandbox docs](https://code.claude.com/docs/en/sandbox-environments.md). [Computer-use README](https://github.com/anthropics/anthropic-quickstarts/blob/main/computer-use-demo/README.md) (fetched 27 Oct 2026). `srt` license: MarkTechPost, 24 Oct 2026, **secondary**. [Codex sandbox](https://developers.openai.com/codex/concepts/sandboxing). [Self-hosted executors](https://developers.openai.com/api/docs/guides/agents-api/environments/self-hosted) (26 Oct 2026). [Codex cloud, OpenAI Developers](https://x.com/OpenAIDevs/status/2104997734294139151) (29 Sep 2026). [SiliconANGLE](https://siliconangle.com/2026/09/29/openais-codex-gets-reusable-cloud-environments-that-follow-developers-across-devices/) (29 Sep 2026). [Codex mobile / Mac mini](https://openai.com/am-ET/index/work-with-codex-from-anywhere/) (14 May 2026). Operator dates from secondary trackers; Aug 2026 agent-mode removal **unverified**.

**NVIDIA.** [Spark ships](https://nvidianews.nvidia.com/news/nvidia-dgx-spark-arrives-for-worlds-ai-developers) (13 Oct 2025). [DGX OS](https://docs.nvidia.com/dgx/dgx-spark/dgx-os.html), [release notes](https://docs.nvidia.com/dgx/dgx-spark/release-notes.html). [64 GB](https://blogs.nvidia.com/blog/local-ai-dgx-spark-64gb-sync/) (2 Oct 2026). [OpenShell blog](https://developer.nvidia.com/blog/run-autonomous-self-evolving-agents-more-safely-with-nvidia-openshell/) (16 Mar 2026). [OpenShell](https://www.nvidia.com/en-us/ai/openshell/), [NemoClaw](https://www.nvidia.com/en-us/ai/nemoclaw/). Reference architecture: The Next Web, 21 Oct 2026, **press**.

**Distributors and AWS.** [Workshop](https://canonical.com/blog/introducing-workshop-sandboxed-development-environments) (27 May 2026). [Charmed OpenShell preview](https://canonical.com/blog/simplify-your-enterprise-kubernetes-and-govern-your-ai-agents-with-canonical) (21 Oct 2026). [LXD 6.10](https://canonical.com/blog/microcloud-and-lxd-lts-releases-2026) (19 Oct 2026). [The Verge on Seager](https://www.theverge.com/tech/919411/canonical-ubuntu-linux-ai-features) (27 Apr 2026). [Tank OS](https://www.redhat.com/en/blog/building-hardened-image-based-foundation-ai-agents) (28 Apr 2026). [RHEL image mode](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/10/html/using_image_mode_for_rhel_to_build_deploy_and_manage_operating_systems/introducing-image-mode-for-rhel). [goose](https://www.redhat.com/en/blog/supercharge-rhel-troubleshooting-agentic-ai-introducing-goose) (29 Jun 2026). [Red Hat Desktop](https://www.redhat.com/en/about/press-releases/red-hat-launches-new-developer-tools-agentic-ai) (12 May 2026). [RHEL for NVIDIA](https://www.redhat.com/en/blog/rhel-nvidia-delivers-trusted-foundation-next-gen-ai-workloads) (21 Oct 2026). [SUSE](https://www.globenewswire.com/news-release/2026/10/21/3385421/0/en/suse-brings-sovereign-control-to-enterprise-agentic-ai-with-nvidia.html) (21 Oct 2026). [AgentCore preview](https://aws.amazon.com/about-aws/whats-new/2025/07/amazon-bedrock-agentcore-preview/) (16 Jul 2025). [GA](https://aws.amazon.com/about-aws/whats-new/2025/10/amazon-bedrock-agentcore-available/) (13 Oct 2025). [Runtime](https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/agents-tools-runtime.html). [Shell](https://aws.amazon.com/about-aws/whats-new/2026/03/bedrock-agentcore-runtime-shell-command/) (17 Mar 2026). [Strands Box / Infinity index](https://aws.amazon.com/blogs/opensource/) (7 Oct and 23 Oct 2026).

**AAIF.** [MCP joins](https://modelcontextprotocol.info/blog/joins-agentic-ai-foundation/) (9 Dec 2025). [A2A anniversary](https://opensource.googleblog.com/2026/04/a-year-of-open-collaboration-celebrating-the-anniversary-of-a2a.html) (16 Apr 2026). [A2A joins AAIF](https://aaif.io/blog/a2a-joins-aaif) (17 Aug 2026). [Four new projects](https://www.linuxfoundation.org/press/agentic-ai-foundation-announces-four-new-projects-agent-skills-open-responses-openenv-and-opensandbox) (22 Oct 2026).
