# 03 — Compute for agents: sandbox and cloud-environment landscape

Checked 2026-10-27. A URL means the sentence is sourced. **Inference** is judgment. Prices are public list rates, not contracts. [Boxyard](https://boxyard.dev/) (2026-10-23) already lists **107** sandbox providers. This note keeps the ones that matter for a bare-metal agent OS, plus the named set.

A 2 vCPU / 4 GiB box left running an hour ("2×4") costs about **$0.07–$0.24** at the vendors people compare, before plan fees, disk, egress, and snapshots. `Sandbox.create()` is a commodity. A machine an agent can live on for days, on hardware the customer owns, with secrets and tool policy outside the guest, is not.

## 1. TL;DR

- E2B and Daytona both bill about **$0.1656/h** for an allocated 2×4 ([E2B](https://e2b.dev/pricing), [Daytona](https://www.daytona.io/pricing)). Warm-template cold start is largely solved (vendor claims ~90 ms to ~1 s). Session caps and idle billing are not.
- The price war is **what you pay while the model thinks**. Vercel and Cloudflare bill CPU only when it is active and still bill provisioned RAM ([Vercel](https://vercel.com/docs/sandbox), [Cloudflare](https://developers.cloudflare.com/containers/platform/pricing/)). Fly Sprites bill measured CPU and resident RAM and charge almost nothing asleep ([Fly](https://fly.io/pricing.md)). E2B, Daytona, and Runloop bill the reservation the whole time.
- E2B is CPU-only. Daytona, Modal, Northflank, Beam, and Koyeb sell GPUs. Modal's GPU sandboxes are gVisor-only and preemptible ([Modal](https://modal.com/docs/guide/sandbox-resources)).
- Apache-2.0 self-host of the **runtime** exists: E2B ([open-source](https://e2b.dev/open-source)), microsandbox on libkrun ([site](https://microsandbox.dev/)), Perplexity SPACE on Firecracker (open-sourced 2026-10-16). A production control plane you operate on bare metal, vendor gone, is still rare. Coder is the closest ([docs](https://coder.com/docs/about)).
- The category is shrinking. Daytona closed its runtime in June 2026, left an unmaintained AGPL tree, then raised **$60M at a $1B valuation on 2026-10-20** ([close](https://www.daytona.io/dotfiles/updates/daytona-is-going-closed-source), [round](https://www.daytona.io/dotfiles/daytona-raises-60m-series-b-to-build-the-agent-cloud)). Runloop's rendered docs say support ends **2026-11-13 23:59 PT** (a plain fetch of that URL omitted the banner; confirm). Cua Cloud ended October 2026 ([llms.txt](https://cua.ai/llms.txt)). Ona's site says "Part of OpenAI" ([pricing](https://ona.com/pricing)).
- Codex, Claude Code on the web, Cursor, Jules, Copilot, and Devin do not rent computers. The VM is bundled into a chat plan and dies with the task.
- Browsers (Browserbase, Steel, Hyperbrowser) sell Chrome-hours and proxy gigabytes. Desktops (Cua, Orgo) are closer to "a computer" and still are not an OS.
- **Inference:** VegetableOS should not win as a cheaper `Sandbox.create()`. It should be the headless OS those APIs assume someone else runs: persistent identity, secrets outside the guest, no 24-hour lease, bare metal first, Kubernetes as one scheduler, and a small local model deciding when a tool call may leave the machine.

## 2. Landscape table

"Self-host" means the customer runs the runtime or control plane. BYOC means the vendor keeps the control plane. 2° = secondary source. URLs in §6.

| Name | Category | What it is | Status | License / price | Isolation | Self-host? | Persistence | Why it matters |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| E2B | Code sandbox | Linux microVM + SDK | Active. ~$32M; A $21M Jul 2025 | Apache-2.0. Hobby 1 h / 20 concurrent + $100 once. Pro $150, 24 h. 2×4 = $0.1656/h. No GPU, max 8/8 | Firecracker | Embed, TF, one K8s node | Pause keeps RAM | The reference API |
| Daytona | Sandbox + GPU | Linux; also Win/macOS VMs | $60M B at $1B, 2026-10-20. Runtime closed Jun 2026 | Same CPU/RAM. Disk after 5 GiB. GPU $0.57–$4.08/h. $200 credit. AGPL frozen | Container default; VM class separate (2°) | Frozen tree, or BYOC | No cap on the pricing page | GPU + code. Not forkable |
| Modal | Serverless | Sandbox beside GPU jobs | Active. Team $250/mo | 2×4 ≈ $0.238/h. H100 ≈ $3.95/h | gVisor; GPU preemptible | No | max(request, use); ~24 h (2°) | One bill for train and exec |
| Morph | Forkable VM | Infinibranch | Active, closed. SDKs Apache-2.0 (2°) | $0.05/MCU-h (1 vCPU or 4 GB or 16 GB). 2×4 = $0.10/h. Team $40 | Full VM, hypervisor unnamed | No | Restore <250 ms. Fork is the product | Best-of-N branches |
| Runloop | Devbox | Snapshots, policy, Axons | Wind-down to 2026-11-13 | Was $250 + $0.108/CPU-h + $0.0252/GB-h. Seed $7M (2°) | VM, unnamed | VPC, not a public runtime | Suspend on Pro | Do not build on it |
| Northflank | PaaS sandbox | MicroVM in a platform | Active | $0.01667/vCPU-h + $0.00833/GB-h. BYOC $0.02083/node-vCPU-h. Free to $20 | Cloud Hypervisor; gVisor on GPU (2°) | BYOC | Disk billed while paused | Cheapest serious rate, plus GPU |
| Cloudflare | Edge container | Worker + container. SDK 1.0 on 2026-09-30 | Active. $5 plan | Active CPU $0.072/h, RAM $0.009/GiB-h. Max 4 vCPU / 12 GiB | Firecracker | No | FS snapshots (beta). Idle bills | Only if you live on Workers |
| Vercel | Edge microVM | Linux microVM | GA 2026-01-30 (2°) | Active CPU $0.128/h, RAM $0.0212/GB-h. Hobby 45 min. Pro 24 h / 10k | Firecracker | No | Files survive stop | Wins when the agent waits |
| Fly Machines | General VM | Any workload | Repriced 2026-10-01 | 2 CPU / 4 GB $0.0917/h. No free tier | Firecracker | No | Volumes. Stop, not a RAM fork | Plain-VM baseline |
| Fly Sprites | Stateful PC | Linux that sleeps | Launched 2026 | $0.0385/measured CPU-h, $0.021875/resident GB-h | Firecracker | No | Checkpoint. ~$0 asleep. Fixed image | Best managed "computer that waits" |
| Replit | App agent | IDE + Agent + host | Prices cut 2026-08-01 | Core $20/mo. Dev box to 4 vCPU / 8 GiB | Private VM | No | App disk, egress caps | App builder, not a substrate |
| CodeSandbox | SDK microVM | Together SDK | Live. Deal page not re-read | 2×4 ≈ $0.149/h (2°). Scale ~$170 | Firecracker | No | Clone <2 s claimed | Mid-pack legacy SDK |
| microsandbox | OSS runtime | libkrun library | YC. v0.7.x, Oct 2026 | Apache-2.0 free locally. Cloud $0 / $49 / $299 | libkrun | Yes, on metal | SDK snap/fork | "Run it on this box" |
| SPACE | OSS runtime | Perplexity's sandbox | Apache-2.0, 2026-10-16 | Free. Linux x86_64 + KVM + btrfs | Firecracker; egress outside the guest | Yes | Not hosted | Credentials never enter the VM |
| Cua | Desktop | Spaces, Driver, Lume | YC S25. Cloud ended Oct 2026 | MIT core. They don't rent machines | gVisor, Apple VM, your cloud | Yes | Your disks | Computer-use on your hardware |
| Orgo | Cloud desktop | Persistent desktop | YC F26. "1000+ teams" is theirs | ~$0.06/h in catalogs. Page not re-fetched | Streamed VM | Confirm | Persistent desktop | "An employee gets a PC" |
| Scrapybara, Bytebot | Desktop | Older computer-use | **Unverified** | — | VM | Often claimed | Sessions | Overlapped by Cua/Orgo |
| Browserbase | Browser | Hosted Chrome | B $40M Jun 2025 (2°) | $20 = 100 h then $0.12/h. Proxy $10–12/GB | Chrome | No | 7–30 day logs | The browser is the product |
| Steel | Browser | Chrome API | Active | $0.10/h; Scale $250 at $0.08/h. 15 min / 1 h caps | Chromium | Yes | Short sessions | Same job, self-host exit |
| Hyperbrowser | Browser | Credit Chrome | Active | ~$0.10/h (2°) | Chrome | Unclear | Sessions | Interchangeable |
| OpenHands | Agent | Docker or VM sandbox | MIT. ~$23.8M by Nov 2025 (2°) | OSS. Teams ~$499 quoted in one directory | Docker. Local mode unsandboxed | Yes | Per-task container | Docker socket ≈ root |
| Coder | CDE | Terraform workspaces; loop in the control plane | AGPL, active | Free, 5 agents. Premium unlisted | K8s, Docker, EC2, VM | **Yes** | Disk, idle stop | Closest control plane on your metal |
| Ona (Gitpod) | CDE | Cloud or VPC runner | "Part of OpenAI". End date 2026-10-31 is 2° only | Core from $20, to 32 vCPU | AWS VM | Their plane, your VPC | Idle delete at 7 days | Folding into Codex |
| Codespaces | CDE | devcontainer | Active | $0.18–$2.88/h. Disk $0.07/GB-mo. 120 h free | Hosted VM | No | Then deleted | Costly as an agent fleet |
| Copilot agent | Bundled | Issue → Actions → PR | Credits since 2026-06-01 | Seat $10–$39 + Actions minutes. ~59 min jobs | Actions VM | Self-hosted runners | Ephemeral | Distribution, not a computer |
| Devin | Bundled | Shell, browser, editor | Pro ~$20 **not re-read** | Quota, then API | Their VM | No | Sleeps (2°) | A product, not a platform |
| Codex cloud | Bundled | One VM per task | Reusable envs, 2026-09-29 | In ChatGPT. Pro VM ~2× Plus | Their VM. Net off after setup | No | ~7 days. No GitLab, no GUI | You cannot put an OS inside it |
| Claude Code web | Bundled | Anthropic VM | GA ~2026-09-23 (2°) | In the Claude plan | ~4 vCPU / 16 GB (2°) | Runner beta | Reclaimed idle. Env readable (2°) | Same shape, Claude only |
| Jules | Bundled | Gemini VM | Listed. Antigravity rumor | ~15 tasks/day free | Google VM | No | A branch | Don't architect on it |
| Cursor cloud | Bundled | VM with a desktop | Private workers (2°) | Plan + usage | Firecracker claimed; confirm | Workers (2°) | Disk snap + GUI video | Sees a screen. Still theirs |
| Blaxel | Perpetual sandbox | Standby microVM | Docs 2026-10-15. Baseten deal is 2° | $0.0000115/GB-s. Snaps $0.20/GB-mo. Custom = BYO | microVM | BYO on custom only | Processes survive standby | Best hosted pause |
| Beam | GPU sandbox | beta9 snapshots | Since 2021. SOC 2 | ~$0.19/core-h (Jun 2026 post). No egress, their claim. Team $89 | Containers | AGPL beta9; re-check the file | Restore <1 s claimed | GPU + self-host |
| Koyeb | Instances | Scale-to-zero, GPU | Active PaaS | Cents/h on eco shapes. H100 ~$2.50 (2°) | Their microVM | No | Scale to zero | Sandbox label on a cheap VM |
| Docker, HF, Railway, Azure CA, Lambda μVM, AgentCore | 2026 pack | Big-cloud sandboxes | Shipping | Lambda state ≤8 h, Lambda prices. Railway: full VM, no cap | FC, gVisor, or VM | Some | Varies | Incumbents will bundle this |

## 3. Deep dives

### E2B

Everyone else's pricing page is a footnote to E2B. Hobby: $100 once, 20 concurrent, **1 hour**. Pro: **$150/month**, 100 concurrent, **24 hours**; $650 and $1,150 add-ons reach 600 and 1,100. Enterprise minimum **$3,000/month**, which is also where BYOC sits. Usage is $0.000014/vCPU-s and $0.0000045/GiB-s on what you reserve, storage included, **no GPU**, public max 8 vCPU / 8 GiB ([pricing](https://e2b.dev/pricing)). The CPU meter runs while the model thinks.

The runtime is Apache-2.0 Firecracker. The company says Embed is the whole stack on one KVM host, with Terraform for AWS, GCP, and Azure and a Kubernetes manifest ([open-source](https://e2b.dev/open-source)). **Inference:** that is a real exit and still a single-machine package. A multi-host fleet, image pipeline, and pause store is a different product from `docker compose up`. The hosted moat is concurrency, templates, and the SDK, not the VMM.

### Daytona

On 2026-10-20 Daytona announced $60M at a $1B valuation, about $91M raised, and ~25× revenue since January ([post](https://www.daytona.io/dotfiles/daytona-raises-60m-series-b-to-build-the-agent-cloud)). The rate card matches E2B on CPU and RAM, then adds disk, Windows, and GPUs from a $0.57/h spot 4090 ([pricing](https://www.daytona.io/pricing)). In June 2026 they stopped maintaining the public runtime because "the product's job is to contain hostile code" ([post](https://www.daytona.io/dotfiles/updates/daytona-is-going-closed-source)). The repo remains AGPL and unmaintained ([README](https://github.com/daytonaio/daytona)). **Inference:** BYOC here is their control plane on your nodes. The frozen tree is a liability. This is the proof the market will pay unicorn prices for a hosted sandbox and will close the isolation layer once it works.

### What you pay while the agent waits

Vercel measured five agent benchmarks and found the model wait was **71–98% of runtime** ([docs](https://vercel.com/docs/sandbox)). Active CPU in iad1 is $0.128/h; RAM is $0.0212/GB-h the whole time. A 1 vCPU / 2 GB box at 10% CPU is $0.055/h. Hobby still dies at 45 minutes.

Cloudflare is the same idea on worse shapes: active CPU $0.072/h, but RAM is provisioned and shapes couple them (2 vCPU comes with 8 GiB) ([pricing](https://developers.cloudflare.com/containers/platform/pricing/)). Each container is its own Firecracker VM ([overview](https://developers.cloudflare.com/sandbox/)). In October 2026 a customer could read leftover disk blocks from other tenants. The VM boundary held; `dm-thin` with `skip_block_zeroing` did not ([InfoQ](https://www.infoq.com/news/2026/10/cloudflare-cross-tenant-exposure/)). **Inference:** "Firecracker" is not the isolation story. The allocator under it is.

Sprites bill $0.0385 per CPU-hour used and $0.021875 per resident GB-hour ([pricing](https://fly.io/pricing.md)). Fly's example puts an event-driven agent near **$0.95/month** against ~$14 for a small always-on Machine ([note](https://fly.io/learn/always-on-agent-hosting-cost/)). No custom image and no your hardware. Blaxel bills RAM only while active (4 GB ≈ $0.166/h) and stops compute in standby, at $0.20/GB-month for the snapshot ([pricing](https://blaxel.ai/pricing.html)). Modal is the expensive corner: non-preemptible, pay max(request, actual), GPU sandboxes preemptible and gVisor-only.

Morph sells the branch. One MCU at $0.05 is 1 vCPU or 4 GB or 16 GB, so 2×4 is **$0.10/h** ([catalog](https://sandbox.watch/p/morph)). **Inference:** fork fits best-of-N evals, not an agent that must still be there tomorrow. Runloop, at $0.108/CPU-hour plus a $250 plan, now tells customers to leave by 13 November 2026. A single-vendor sandbox is a going-concern risk.

### Desktops, browsers, and the bundled clouds

Cua no longer rents machines. On 2026-10-22 they said to attach your own Hetzner or AWS, and claimed 256 RL sandboxes × 8 h/day cost $10.2k on E2B versus $700 on that metal ([post](https://x.com/trycua/status/2113315281787617537)). The arithmetic is theirs. Orgo (YC F26) still rents the desktop ([YC](https://www.ycombinator.com/companies/orgo)). Scrapybara and Bytebot were not re-verified.

Browserbase Developer is $20 for 100 browser-hours, then $0.12/h, and proxy bandwidth at $12/GB dominates any agent on the real web ([Oct 2026 comparison](https://humanbrowser.cloud/blog/browserbase-alternative-2026)). Steel matches the hourly band and can be self-hosted. Hyperbrowser sits in the same band. **Inference:** buy the browser, or run Chromium in a microVM you own. A stealth farm is a different company.

The coding clouds set expectations and do not sell VMs. Codex gives each task a fresh VM, turns the network off after setup, and keeps state about seven days, with no GUI and no GitLab ([SiliconANGLE](https://siliconangle.com/2026/09/29/openais-codex-gets-reusable-cloud-environments-that-follow-developers-across-devices/)). Claude Code on the web is included in the plan (~4 vCPU / 16 GB in roundups). Cursor adds a desktop. Copilot is an Actions job. Jules is task-capped. Devin is a seat. **Inference:** integrate by giving those harnesses a workspace. Do not write a second harness.

### What actually runs on bare metal

| Stack | You get | You don't |
| --- | --- | --- |
| microsandbox | Apache-2.0 libkrun, OCI, snaps, network policy, laptop to metal | Multi-node control plane, SSO, a GPU story |
| E2B Embed | Apache-2.0 Firecracker on one KVM host | A blessed multi-node pattern |
| SPACE | Firecracker plus egress and credentials outside the guest | macOS, a UI, a scheduler |
| Coder | AGPL plane, Terraform anywhere, LLM keys outside the workspace, 5 free agents | A microVM per tool call |
| OpenHands | MIT agent, Docker sandboxes | Strong isolation |
| Daytona tree / Beam beta9 | Old AGPL code; Beam claims a cloud self-host | Patches (Daytona); a permissive license (Beam) |
| Northflank BYOC, Cua | Your nodes or your Macs | Independence from their plane (Northflank); a Linux fleet OS (Cua) |

## 4. Gaps nobody closes

**Idle time.** Reserved CPU (E2B, Daytona, Runloop, Modal's floor) taxes the wait. Active CPU (Vercel, Cloudflare) fixes that line and leaves the RAM line. Sprites, Blaxel standby, and "stop the VM" make the idle hour cheap, and each drops a different kind of state.

**Session caps.** One hour (E2B Hobby) and 45 minutes (Vercel Hobby) are prototypes. Twenty-four hours is still wrong for a checkout left overnight. Machines, Northflank, and Sprites have no such cliff. The bundled clouds reclaim the VM when the task or the idle timer ends.

**Secrets.** Codex strips setup secrets before the agent phase. Coder keeps model keys in the control plane ([docs](https://coder.com/docs/about)). SPACE terminates egress outside the VM. microsandbox's FAQ says an allow-listed host still receives the real credential ([site](https://microsandbox.dev/)). Claude Code cloud env vars are readable by the session, per 2026 roundups. **Inference:** the design that is missing is a broker beside the VM, default deny, and a local model that can refuse the call. The SDK default is the opposite: `env` in, agent is root.

**Egress.** Compute is $0.07–$0.17/h. Residential proxies are $5–$12/GB. Cloudflare and Fly charge ~$0.02/GB in the US and Europe and more elsewhere. Beam's "no egress fee" is unusual enough to treat as a feature.

**Cold start versus fat state.** A warm Firecracker snap is no longer the complaint. A desktop, a GPU context, or 20 GB of `node_modules` still is. Forking (Morph, E2B templates, Sprite checkpoints) copies that cost.

**The host underneath.** Cloudflare's October 2026 leak is the template: the microVM was fine, the block layer was not. Customers with their own metal will not accept "trust our allocator."

**No headless OS.** Nothing here standardizes agent identity, an audit log, or a human escalation path on a machine the customer owns. Coder is the nearest control plane and still thinks in seats. GPU and a strong VM boundary rarely arrive together.

## 5. Implications for VegetableOS

**Do not compete** on the create-sandbox API. E2B has the SDK and an Apache runtime. Daytona has the cap table and the GPUs. A tenth of a cent of vCPU will not move a buyer. Runloop, Cua Cloud, the frozen Daytona tree, and Ona's cloud show how fast a hosted-microVM startup dies once the feature is copied.

**Complement** them. An agent already running in E2B, a Sprite, or a Claude VM still needs a tool-call policy, a secret store, and a human escalation path. Pea, Pepper, and Pumpkin are a gate in front of the call, not a hypervisor. Ship the integration.

**Integrate** an open VMM instead of writing one. Short list: microsandbox (libkrun, runs on the machine you have), E2B Runtime (Firecracker, Apache-2.0), SPACE (Firecracker plus an external credential proxy). Coder is the control-plane prior art to study and not to fork blindly: AGPL, Terraform, the loop outside the workspace.

**Where a bare-metal agent OS wins.** The buyer already has metal or a cluster and will not pay $150 plus $0.17/h to park agents that wait. Work lasts past 24 hours. Egress is internal, where the sandbox cloud taxes it or cannot see it. Secrets and tool policy must be enforceable outside the guest, with a local model, and without a vendor account. Tenancy is one organization per machine, which sidesteps the multi-tenant disk bug by not being multi-tenant. Desktop and browser are workloads on that OS, not a second vendor.

**Where it loses.** Time to first sandbox for a startup with no hardware. Burst to thousands of short jobs: E2B, Modal, and Daytona already sell that, with SOC 2. Stealth browsing: buy Browserbase or Steel. Latest GPUs: buy Daytona or Modal and keep the OS on CPU metal. Distribution: you will not out-bundle ChatGPT or Claude. Be the machine they remote into.

**The angle, narrowly.** A headless, single-tenant OS image that boots on bare metal and as a Kubernetes workload. Each agent gets a microVM, a home directory, and a default-deny broker. Credentials stay on the host. A small on-box model allows, denies, or escalates each tool call. The guest pauses with no 24-hour lease and no per-GiB cloud meter. Sandbox vendors sell the guest. Coding vendors sell the harness. Nobody in this set sells that host.

## 6. Sources

Vendor pages: [e2b.dev/pricing](https://e2b.dev/pricing), [about](https://e2b.dev/about), [open-source](https://e2b.dev/open-source), [runtime](https://github.com/e2b-dev/runtime), [daytona.io/pricing](https://www.daytona.io/pricing), [Series B](https://www.daytona.io/dotfiles/daytona-raises-60m-series-b-to-build-the-agent-cloud), [closed source](https://www.daytona.io/dotfiles/updates/daytona-is-going-closed-source), [frozen repo](https://github.com/daytonaio/daytona), [modal.com/pricing](https://modal.com/pricing), [sandbox resources](https://modal.com/docs/guide/sandbox-resources), [northflank.com/pricing](https://northflank.com/pricing), [Cloudflare Containers pricing](https://developers.cloudflare.com/containers/platform/pricing/), [Sandbox overview](https://developers.cloudflare.com/sandbox/), [changelog](https://developers.cloudflare.com/changelog/product/sandbox/), [Vercel Sandbox](https://vercel.com/docs/sandbox), [pricing](https://vercel.com/docs/sandbox/pricing), [fly.io/pricing.md](https://fly.io/pricing.md), [Sprites cost note](https://fly.io/learn/always-on-agent-hosting-cost/), [Runloop docs](https://docs.runloop.ai/docs/overview/what-is-runloop), [blaxel.ai/pricing](https://blaxel.ai/pricing.html), [Blaxel overview](https://docs.blaxel.ai/Overview), [microsandbox.dev](https://microsandbox.dev/), [pricing](https://microsandbox.dev/pricing), [cua.ai/llms.txt](https://cua.ai/llms.txt), [Orgo on YC](https://www.ycombinator.com/companies/orgo), [Coder about](https://coder.com/docs/about), [Coder pricing](https://coder.com/pricing), [ona.com/pricing](https://ona.com/pricing), [Replit pricing](https://replit.com/pricing?active=core), [Codespaces billing](https://docs.github.com/en/billing/concepts/product-billing/github-codespaces), [Morph on sandbox.watch](https://sandbox.watch/p/morph).

Secondary, used where the vendor page was thin: [Boxyard](https://boxyard.dev/pricing), [Cloudflare disk leak](https://www.infoq.com/news/2026/10/cloudflare-cross-tenant-exposure/), [Codex environments](https://siliconangle.com/2026/09/29/openais-codex-gets-reusable-cloud-environments-that-follow-developers-across-devices/), [SPACE](https://www.marktechpost.com/2026/10/16/perplexity-open-sources-space-firecracker-microvm-sandbox-ai-agents/), [Runloop rates](https://controlplane.com/blog/post/best-ai-agent-sandboxes-2026), [CodeSandbox rates](https://withruntime.com/docs/codesandbox-alternative), [Browserbase rates](https://humanbrowser.cloud/blog/browserbase-alternative-2026), [Cua cost thread](https://x.com/trycua/status/2113315281787617537), [Ona shutdown, unverified](https://infragap.com/tools/ona/), [Blaxel acquisition, unverified](https://www.beri.net/article/baseten-blaxel-acquisition-agent-sandbox-continuity-migration-notice-portability).

Still unverified: Scrapybara and Bytebot's live status, Devin's current price, Jules vs Antigravity, Cursor's hypervisor, Morph's funding, and whether Ona Cloud actually ends on 2026-10-31.
