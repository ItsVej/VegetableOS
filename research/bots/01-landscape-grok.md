# Self-hostable always-on personal agents

**As of:** 2026-10-27
**Scope:** Software a person can install and leave running, with a path to a phone, tools, memory, and a computer. Grok Bot, OpenAI Dots, and Claude Duet appear only for bring-your-own-compute.
**Method:** GitHub REST API for stars, license, and releases at about 09:50 UTC on 2026-10-27, plus vendor docs and store pages fetched the same day. Rows marked "snapshot" missed the API after rate limiting.

## TL;DR

The category exists. No self-hosted project matches Grok Bot, Dots, and Duet together on a polished phone app and an always-on computer.

Three projects are the real peers. **OpenClaw** (MIT, 393,182 stars) is the gateway people already run: official iOS and Android companion apps, ClawHub skills, MCP, and cron. It is also the project with a documented malicious-skill campaign and a long CVE list. **Hermes Agent** (Nous Research, MIT, 257,558 stars, v0.22.5 on 23 Oct 2026) has the strongest skills, memory, and scheduler design. Its phone is Telegram, WhatsApp, Signal, or Discord, plus unofficial iOS clients. **Rakazo** (Apache-2.0, 5,984 stars, repo created 13 Aug 2026, v0.3.5 on 25 Oct 2026) is the closest product: per-bot memory and routines, a real computer provider, remote MCP, an App Store iOS app, and an Android APK.

**NanoClaw** is the container-per-agent alternative. **Kortix** (the Suna repo) has store mobile clients that can point at a self-hosted instance, under Elastic License 2.0. **Moltis** and **ZeroClaw** are small single-binary gateways. LibreChat, Open WebUI, LobeHub, Cherry Studio, and AnythingLLM are consoles that grew agents. They are not a per-bot computer.

Grok Bot, Dots, and Duet do not ship a self-hosted agent. Each can attach the user's desktop for some work. OpenAI's Agents API and Anthropic's Managed Agents can run tool calls on hardware you operate while the vendor keeps the model loop.

## Comparison

Stars and push times are the GitHub API on 2026-10-27 unless noted. "Phone" is how you reach the agent away from the host.

| Project | License | Stars | Latest release | Phone | MCP | Skills | Schedule | Computer |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| OpenClaw | MIT | 393,182 | v2026.10.7 (24 Oct); v2026.9.35 (27 Oct) | App Store + Play companion; Talk; push wakes | Client | ClawHub, SKILL.md-style | Cron, webhooks | Host tools plus sandbox; apps are nodes |
| Hermes Agent | MIT | 257,558 | v0.22.5 (23 Oct) | Chat apps; Termux; no first-party store app | Client and server; OAuth | agentskills.io SKILL.md; Skills Hub | Built-in cron | local, Docker, SSH, Daytona, Modal, Vercel |
| Open WebUI | BSD-3 plus branding | 156,901 | v0.12.4 (25 Oct) | Responsive web | Admin client; Streamable HTTP; mcpo for stdio | Python tools and skills | Light | Tools run on the server |
| LobeHub | Apache-2.0 plus extra terms | 83,522 | v2.2.20 (18 Oct) | Web | Client | Skill store | Agent groups and jobs | Agent operator, not a VM |
| AnythingLLM | MIT | 67,618 | v1.19.0 (26 Oct) | Android; no iOS build found | Client on self-host | @agent skills and flows | Scheduled jobs | Desktop or Docker workspace |
| Goose (Block) | Apache-2.0 | 55,802 | v1.56.0 (23 Oct) | Desktop | Client | Extensions | Recipes | Local shell and editor |
| Cherry Studio | AGPL-3.0 | 53,020 | v2.1.8 (26 Oct) | Desktop | Client | Agent mode | Not the center of the product | Local desktop client |
| LibreChat | MIT | 46,367 | v0.8.9-rc1 (26 Oct), prerelease | Web | stdio, SSE, HTTP, per-user OAuth | Builder skills; GitHub sync | Scheduled chats in the rc line | Optional code workspace |
| Khoj | AGPL-3.0 | 37,845 | beta.28 (26 Mar); last push 2 Aug | Web | Partial | Custom agents | Stale automations | Docs and research |
| ZeroClaw | Apache-2.0 | ~33.1k snapshot | Active on the page 27 Oct | 30+ channels | Client | Swappable runtime | In the assistant model | One Rust binary |
| NanoClaw | MIT | 31,029 | v2026.10.0 (9 Oct); rc 22 Oct | WhatsApp, Telegram, Slack, others | Through the agent SDK | Channel and provider skills | Scheduled tasks | One container per agent |
| Letta | Apache-2.0 | 25,265 | 0.16.8 (14 May); pushed 18 Oct | API and ADE | Around the agent server | Memory blocks | You schedule the service | Memory server |
| Kortix (Suna) | Elastic License 2.0 | 20,319 | v0.14.8 (23 Oct) | Play (21 Oct); iOS client in notes | `/v1/mcp` plus connectors | Project skills | Cron and triggers | Sandbox separate from the Compose stack |
| ElizaOS | MIT | 19,665 | PR-evidence tags; pushed 27 Oct | Messaging connectors | Plugins | Plugin packs | Agent runtime | Framework |
| Agent Zero | SPDX unset | 19,579 | v2.14 (13 Oct) | Web UI | Client, stdio and URL | Skills and plugins | Inside the loop | Docker Linux desktop |
| Leon | MIT | 17,611 | No stable 2026 app release | Old voice-assistant shape | Not a current peer | Legacy modules | Modules | Quiet in this race |
| Rakazo | Apache-2.0 | 5,984 | v0.3.5 (25 Oct) | App Store iOS; Android APK | Remote MCP, OpenAPI; Composio optional | `.agents/skills`; no marketplace in the README | Routines | Docker, E2B, Daytona, CreateOS, Boat, Railway, local |
| Moltis | MIT | 2,918 | 20261023.01 (23 Oct) | Chat apps; site says iOS soon | Built in | No large store | Built in | Docker or Apple Container; one binary |

PicoClaw (Go) showed about 30k stars and a last commit of 19 Aug 2026 on a comparison page dated 26 Oct 2026. That figure was not API-checked. IronClaw is NEAR's security-focused Rust runtime. NVIDIA NemoClaw is an OpenShell blueprint that wraps OpenClaw, Hermes, or LangChain. It is not another personal agent.

## Deep dives

### OpenClaw

[github.com/openclaw/openclaw](https://github.com/openclaw/openclaw) is MIT, created 24 Nov 2025, 82,668 forks, pushed 27 Oct 2026. It was Clawdbot, then Moltbot. Peter Steinberger started it. The README says the OpenClaw Foundation, a 501(c)(3), now stewards it, with no paid tier. TechCrunch (30 Jun 2026) reported he joined OpenAI in February. Shipping continued. Runtime is Node 22.19+ or 24, or Docker Compose. Claude, Codex, and local models are plugins, so an OpenAI-compatible base URL is a normal setup.

Official iOS and Android companion apps shipped 29 Jun 2026 ([9to5Mac](https://9to5mac.com/2026/06/29/openclaw-just-launched-an-official-app-for-iphone-details-here/), [TechCrunch](https://techcrunch.com/2026/06/30/openclaw-is-finally-available-on-android-and-ios/)). They pair to a gateway. They do not run the agent on the phone. The Play listing for `ai.openclaw.app` describes QR pairing, chat, Talk mode, approval review, optional camera, screen, and location, and push wakes. The captured listing showed 100,000+ downloads and 281 reviews, with a store date of 30 Jul 2026. APKMirror listed build 2026.10.50, uploaded 21 Oct 2026, including Wear OS, so the store date and the binary diverge. Android Authority (29 Jun 2026) said early users disliked the interface, pairing, and polish.

ClawHub was abused. In early February 2026 Koi Security called 341 of 2,857 listed skills malicious, 335 of them the ClawHavoc campaign. Antiy CERT counted 1,184 historical packages from 12 author IDs as of 5 Feb 2026. OpenClaw added VirusTotal scanning on 7 Feb 2026. CVE-2026-42428 (CVSS 7.1) is missing integrity checks on plugin archives before 2026.4.8. A community index, [jgamblin/OpenClawCVEs](https://github.com/jgamblin/OpenClawCVEs/blob/main/ADVISORIES.md), listed 60 CVE-backed advisories as of 27 Oct 2026. That index is a tracker, not an NVD export. Memory, cron, webhooks, browser, and shell live on the gateway. The computer is whatever that gateway can exec. Operators keep wrapping one agent per container because one shared gateway is one shared credential store.

### Hermes Agent

[NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent) is MIT, Python, 56,441 forks, created 22 Jul 2025, v0.22.5 on 23 Oct 2026. Docs are at hermes-agent.nousresearch.com. The agent writes skills from experience, keeps a bounded memory and a user profile, and searches past sessions with FTS5. Skills are agentskills.io `SKILL.md` files. Microsoft's Agent Package Manager documents Hermes as a reader of that format plus `AGENTS.md`, with MCP in `~/.hermes/config.yaml` ([APM page](https://microsoft.github.io/apm/integrations/hermes/), 22 Oct 2026). Hermes is an MCP client and a server, including OAuth login. Cron jobs are agent turns that deliver to Telegram, Discord, Slack, WhatsApp, Signal, email, or Home Assistant. Terminal backends include local, Docker, SSH, Daytona, Modal, and Vercel Sandbox. v0.22.0 (13 Oct 2026) added one-click local llama.cpp. OpenAI-compatible endpoints are ordinary config. A Nous Portal subscription can front search, image, speech, and browser tools. The CLI works without it.

There is no first-party store app. The UI is the CLI, a web dashboard, and Electron. Android is an aarch64 Termux package, without the local browser or Docker. Push exists because the chat app already has it. On 10 Oct 2026 @radnerus preferred the third-party Hermex iOS client to Slack or Telegram. On 21 Oct 2026 @thanhtran posted a Mac and iOS client that takes a VPS address and a bearer token. On 16 Oct 2026 @an_engineer_log noted that a laptop agent stops when the lid closes. That is the gap versus Grok Bot. No ClawHub-scale incident turned up for Hermes in this scan.

### Rakazo

[elie222/rakazo](https://github.com/elie222/rakazo) was created 13 Aug 2026, Apache-2.0, 1,059 forks, v0.3.5 on 25 Oct 2026, pushed 27 Oct 2026. The README names it as an alternative to Grok Bot, Muse, Dots, Instinct, OpenClaw, Hermes, and Duet. Each bot has conversations, memory, routines, and history, and can delegate to peers or short-lived subagents. Voice is dictation, spoken replies, and calls, using the operator's ElevenLabs, OpenAI, Cartesia, or Fish Audio key. Computers are Docker (on by default), E2B, Daytona, CreateOS, Boat, Railway, or a trusted local machine, shared or private, with browser, terminal, files, and a graphical desktop. Integrations are optional Composio or Pipedream, plus user-added remote MCP, Treg, and OpenAPI. v0.2.0 notes mention OpenAI-compatible settings and a Serenity memory option. The tree has `.agents/skills` and `skills-lock.json`. The README does not describe a public skill market.

Clients are the web app, Electron, an Expo iOS app (`id6801531099` on the App Store), and an Android APK on GitHub releases. No Play listing is linked. Push was not confirmed in the README. The published installer is Compose: API, worker, web, Postgres, and sandbox images. That is a control plane. Isolation lives in the computer provider, not in "one Incus VM per bot" unless a recipe builds it that way. The project is seven weeks old. A short record is a different fact from a clean one.

### NanoClaw

[nanocoai/nanoclaw](https://github.com/nanocoai/nanoclaw) is MIT, created 31 Jan 2026, stable v2026.10.0 on 9 Oct 2026, with v2026.10.1 still a release candidate on 22 Oct. It is the small, container-first answer to OpenClaw. Each agent group gets a container, a workspace, and memory. Channels install as skills. Scheduled tasks can message back. Claude Code is the native harness, with paths for Codex, OpenRouter, Google, DeepSeek, and Ollama. The phone is the chat app. No store client turned up. The 9 Oct notes tell OneCLI installs to stay on gateway 1.42.0: that build closes a credential-injection bypass, and 1.43 broke credential assignment. The secret broker is part of the trusted base.

### Kortix (Suna)

[kortix-ai/suna](https://github.com/kortix-ai/suna) has 20,319 stars, v0.14.8 on 23 Oct 2026, and an Elastic License 2.0 `LICENSE` on main. Personal use and modification are granted. Offering the software to third parties as a hosted service that exposes a substantial feature set is not. Agents, skills, and memory can live in Git. Sessions get an isolated sandbox. MCP is at `/v1/mcp` on the hosted API and on a self-hosted one. v0.14.4 defaults new sessions to the Pi harness and sends custom OpenAI-compatible endpoints through Kortix's gateway. Play app `com.kortix.application` (updated 21 Oct 2026) signs in to Kortix Cloud or a self-hosted URL and follows a live session. The same release's mobile notes mention an iOS build. A 26 Oct operations note says Compose self-host runs the app and database, while the sandbox provider stays separate. License first, packaging second.

### The console tier, and the small runtimes

**AnythingLLM** (MIT, v1.19.0 on 26 Oct) has MCP, flows, scheduled jobs, and an Android app. A 23 Oct 2026 review found no iOS build, and there is no Linux computer per bot. **LibreChat** (MIT; ClickHouse said in Nov 2025 it would acquire it) has the widest MCP client: stdio, SSE, Streamable HTTP, per-user OAuth, plus skills and scheduled chats in the current release candidates. **Open WebUI** (v0.12.4) is the largest chat UI. Its license adds a branding clause to BSD-3. MCP is admin-scoped and tools are server-side Python. **LobeHub** (v2.2.20) is the old LobeChat, now an agent operator with a skill store and extra license terms. **Cherry Studio** (AGPL-3.0, v2.1.8) and **Goose** (Apache-2.0, v1.56.0) are desktop clients. **Letta** is the memory server worth copying, and its last GitHub release is 14 May 2026. **Agent Zero** (v2.14) is a Docker Linux desktop with skills and MCP, no SPDX id on the API, and no store app. **Khoj** last pushed 2 Aug 2026. **Leon** has no stable 2026 app release. **ElizaOS** is an agent framework, not a personal phone product.

**Moltis** (MIT, Rust, release 20261023.01) is one binary: OpenAI-compatible and local providers, voice, memory, scheduling, chat networks, MCP, and a Docker or Apple Container sandbox. The site lists iOS as soon. **ZeroClaw** is the same shape at about 33.1k stars on its GitHub page during this scan (Apache-2.0, API not re-checked).

## Cloud products and someone else's computer

**Grok Bot** (beta 11 Aug 2026; docs dated 22 Oct 2026, [docs.x.ai/grok-bot](https://docs.x.ai/grok-bot/overview)). No self-hosted runtime and no source release. macOS, Windows, Linux, iPhone, iPad, and Android apps are clients. Work runs on one cloud computer per user. Every bot shares its files, browser sessions, and shell credentials. Docs say separate bots are not a security boundary. Each bot has its own screen. Since late August, each signed-in desktop has a local-execution policy (ask, always, or never), and cloud web traffic can egress through that desktop. Voice exists on desktop and both phone apps. The model is Grok.

**OpenAI Dots** (DevDay, 29 Sep 2026) run on GPT-6 Astra with an OpenAI-hosted computer and browser, included for ChatGPT Pro and expanding through business plans. Local computer use is off until the desktop app enables it, so a dot can drive that desktop, Codex, and local files (Rohan Varma, 30 Sep 2026). The Agents API also documents `environment.type: "self_hosted"` ([guide](https://developers.openai.com/api/docs/guides/agents-api/environments/self-hosted), 26 Oct 2026): OpenAI runs the harness, and `codex exec-server` on your laptop or container takes shell, file, and local MCP calls. That is a developer feature. It is not a self-hosted Dot.

**Claude Duet** (research preview, 21 Oct 2026, [announcement](https://claude.com/resources/articles/claude-duet)) is a US Pro and Max waitlist. Standalone iOS and Android apps plus claude.ai, on Opus 5.5, with Claude memory, skills, and connectors carried over. Text or voice in one thread. A cloud VM with a browser keeps working with the phone off and notifies when a person is needed. The 23 Oct safety note puts credentials and the browser VM off the model machine. Self-hosted sandboxes belong to Managed Agents (28 Sep 2026, with NVIDIA): the loop stays at Anthropic, bash and file calls run on your worker, and conversation, skills, and memory still go to Anthropic. That does not self-host Duet.

## Ranked shortlist

Ranked for native phone access, MCP, Agent Skills, routines, memory, a computer, and a license that can sit in a recipe catalog.

1. **Rakazo, as the product to package or copy.** Apache-2.0, App Store iOS, Android APK, voice with your own speech keys, routines, per-bot memory, remote MCP, and a pluggable computer. The control plane is Compose. A VegetableOS recipe still has to decide what runs on the host and what gets an Incus VM. Age is the risk.
2. **OpenClaw, as the gateway people will ask for, inside a VM treated as hostile.** Official phone nodes, Talk, push, MCP, cron, and memory are done. ClawHub without a default-deny skill policy repeats ClawHavoc. One gateway per VM matches how operators are already shrinking the blast radius.
3. **Hermes, as the skills and scheduler reference.** agentskills.io, MCP with OAuth, cron that lands in a chat app, bounded memory, and a Docker or SSH sandbox. The missing piece is a first-party phone app. Unofficial iOS clients need a review before a catalog trusts them.
4. **NanoClaw, when the recipe is one container and a chat app.** MIT and explicit about isolation. No store app and no first-party voice. Pin the credential gateway.
5. **Moltis or ZeroClaw, when the recipe wants one binary in the VM.** Sandbox by default, MCP, OpenAI-compatible providers. The phone is still a chat app. Moltis is small. ZeroClaw's star count was a page snapshot.
6. **Kortix only after a license read.** The mobile clients and the self-host URL are the next-best store story. Elastic License 2.0 restricts offering it as a hosted service, and the sandbox does not ship inside the Compose stack.
7. **Consoles stay consoles.** LibreChat for MCP and skills in a browser. AnythingLLM for an Android agent with schedules. Open WebUI for familiarity, with the branding clause. Letta for memory ideas. Leon, Khoj, ElizaOS, and Goose do not clear the always-on personal-agent bar this month.

## Sources

Checked 2026-10-27 unless noted.

- GitHub API the same morning for the seventeen repos in the table: stars, SPDX, `pushed_at`, newest tags. ZeroClaw stars are from the GitHub page snapshot, not that API call.
- Rakazo README: https://github.com/elie222/rakazo
- Hermes README and docs: https://github.com/NousResearch/hermes-agent , https://hermes-agent.nousresearch.com/docs/ , skill format https://microsoft.github.io/apm/integrations/hermes/
- OpenClaw README: https://github.com/openclaw/openclaw . Play `ai.openclaw.app`. APKMirror 2026.10.50 (21 Oct 2026). 9to5Mac and TechCrunch, 29–30 Jun 2026. Android Authority, 29 Jun 2026.
- ClawHavoc: Koi audit reported 2 Feb 2026 (341 of 2,857). Antiy historical count as of 5 Feb 2026 (1,184 packages, 12 authors). CVE-2026-42428. Tracker: https://github.com/jgamblin/OpenClawCVEs/blob/main/ADVISORIES.md
- NanoClaw v2026.10.0 notes (9 Oct 2026), OneCLI 1.42.0 pin: https://github.com/nanocoai/nanoclaw
- Kortix license text: https://raw.githubusercontent.com/kortix-ai/suna/main/LICENSE . Play `com.kortix.application` (21 Oct 2026). https://kortix.com/docs/clients and https://kortix.com/docs/connect/mcp
- Grok Bot docs dated 22 Oct 2026: https://docs.x.ai/grok-bot/overview , `/computer-and-apps`, `/mobile`, `/settings-and-notifications`. Changelog: https://x.ai/changelog/bot
- Dots: DevDay 29 Sep 2026. Rohan Varma, 30 Sep 2026, https://x.com/TheRohanVarma/status/2105413952121479203 . https://developers.openai.com/api/docs/guides/agents-api/environments/self-hosted
- Duet: https://claude.com/resources/articles/claude-duet (21 Oct 2026) and the safety article (23 Oct 2026). Managed Agents self-host: https://claude.com/resources/articles/giving-companies-more-control-over-their-ai-agents-with-nvidia (28 Sep 2026)
- Moltis: https://github.com/moltis-org/moltis . ZeroClaw snapshot: https://github.com/zeroclaw-labs/zeroclaw . NemoClaw: https://www.nvidia.com/en-us/ai/nemoclaw/
- Agent Zero MCP: https://github.com/agent0ai/agent-zero/blob/main/docs/guides/mcp-setup.md . LibreChat agents: https://www.librechat.ai/docs/features/agents
- Posts: @radnerus (10 Oct 2026), @thanhtran (21 Oct 2026), @an_engineer_log (16 Oct 2026). Hacker News threads on multi-tenant OpenClaw and CongaLine.
