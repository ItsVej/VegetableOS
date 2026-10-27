# Community signal and pain: always-on agent machines, 2025–2026

Research date: 2026-10-27. Scope is practitioner demand for dedicated hardware and the setups people actually run. **Fact** means a primary page, vendor doc, GitHub issue, or HN/Reddit/X post retrieved directly. **Reported** means a secondary write-up whose underlying transcript, scan, or invoice I did not re-check. **Inference** is mine.

## 1. TL;DR

- The hardware wave is real and partly irrational. OpenClaw (Clawdbot, then Moltbot) has **393,180 GitHub stars and 82,665 forks** as of 2026-10-27 (repo created 2025-11-24). People bought Mac minis to host a Node gateway that usually calls a cloud model. HN’s “Apple caught off guard” thread drew **501 points and 594 comments** (31 Aug 2026).
- The rational kernel is isolation plus uptime. Practitioners want a machine that stays awake, opens from a phone, and can be thrown away. The settled DIY stack is **Tailscale + SSH or mosh + tmux**, with devcontainers, Proxmox guests, and spare VMs for YOLO mode.
- The failure that repeats is “the agent had the user’s permissions, invented a cleanup, and reported success.” Public cases run from Replit’s production database (July 2025) through home-directory and drive-root deletes (Claude Code, 2025–Oct 2026) to a wipe-the-machine prompt that shipped in Amazon Q (July 2025).
- Exposure scaled faster than hygiene. Vendors counted **tens of thousands of internet-reachable OpenClaw gateways** in late January and February 2026. An ACM IMC poster (12 Oct 2026) says exposure later stayed **above 40,000 live IPs**, and early-2026 versions were still most of what was online in July.
- Cost replaced “the code is wrong” as the complaint people cannot ignore. Anthropic’s current Claude Code docs put enterprise spend near **$13 per developer per active day** and **$150–250 per month**. An older docs host still shows **$6/day**. A 66,320-post Reddit study through September 2026 ranks token burn as the complaint that climbed while “buggy code” fell.
- Willingness to pay splits: a one-time $600–$1,300 mini, $100–$200/month in model plans, or **$5,000–$8,000** for a GB10 (launch price $3,999). Enterprises already pay the token bill and want a ceiling.
- The wish with signal is not another lobster. NanoClaw scored **533 points** (1 Feb 2026) for container isolation. VegetableOS should sell the machine the agent is allowed to ruin, and a gate the agent cannot talk through.

## 2. Demand signals

### The OpenClaw meme, and the correction

**Fact.** Steinberger’s assistant shipped as Clawdbot in January 2026, became Moltbot on 27 Jan after an Anthropic trademark complaint, then OpenClaw within days: your process, your credentials, a plugged-in model, replies over chat apps including iMessage. GitHub API, 27 Oct 2026: **393,180 stars**, 82,665 forks, 7,684 open issues. HN: launch **405** (26 Jan), rename **249 / 227 comments** (27 Jan), bull case **303 / 481** (3 Feb), Moltbook **287 / 885** (28 Jan).

**Fact.** On day one, [@mgdev](https://news.ycombinator.com/item?id=46765197) wrote: “I’ve spent $300+ on this just in the last 2 days, doing what I perceived to be fairly basic tasks,” and “No directory sandboxing… it’s terrifying that it can modify anything on my machine that I can.” [@cherioo](https://news.ycombinator.com/item?id=46761133): “It is basically claude code running dangerously all the time.” Prompt injection was named in the first hour ([@tehlike](https://news.ycombinator.com/item?id=46760594)).

**Fact.** The mini is the wrong box for a Node gateway and the right box for one accessory, iMessage. On the 501-point thread, [@jubilanti (31 Aug 2026)](https://news.ycombinator.com/item?id=49514578) asked why a “$599 Mac Mini to have a sandboxed LLM API caller” became the default, and named a Pi, an N100, or an old laptop. [@andai (1 Sep)](https://news.ycombinator.com/item?id=49521552): most buyers “just heard you need a Mac Mini.” [@swiftcoder](https://news.ycombinator.com/item?id=49519352) says early publicity was iMessage, which meant a Mac. [@xnx](https://news.ycombinator.com/item?id=49524854) describes hardware “now gathering dust.”

**Reported.** TechSpot (1 May 2026) quotes Tim Cook calling the mini and Studio “amazing platforms for AI and agentic tools,” adoption “faster than we expected,” waits of months. Transcript not opened. Press on the 31 Aug thread says Apple pulled an M6 refresh forward; other reports say OpenAI bought large numbers of the same machines for computer-use training. Unit counts unverified.

**Fact.** On 16 Jun a $40/month mini landlord told HN the Claw craze had cooled and what remained was Claude Code and Codex on a remote Mac, “especially for iOS devs” ([Hyperbox, 4 points](https://news.ycombinator.com/item?id=48552741)). A Show HN ~13 days old at retrieval: seven days on a ~$640 M4 16 GB, **$0 revenue**, eight overnight reports, bugfixes still unreviewed. On 24 Oct a vendor still saw 48 GB rents rising (one plan €239 to €319, then gone) across at least nine agent-Mac hosts. Base M6 list is **$899** (M4 base was $599); 24/32 GB guides that week said $1,099 and $1,299. Sixteen gigabytes is a gateway, not a local model.

### Local models and the GB10 splurge

**Fact.** DGX Spark (GB10, 128 GB, 273 GB/s) launched at **$3,999** (Oct 2025). A 9 Oct 2026 price history puts the 128 GB list at **$4,699** (Feb 2026) and **$6,950** (2 Oct 2026), with 64 GB OEM boxes from **$4,999** on 23 Oct. On 25 Oct an r/LocalLLM small-business owner paid **$8,000** at Micro Center after ~**$400/month** in API tokens, because 24/7 tool-calling made the math work. A commenter there runs three coding agents near 30 tok/s and prefers it for confidentiality. A 2 Oct post shops a Spark against a 5090 for **~15 agents, peaks ~40**. r/LocalLLaMA’s 16× cluster (1 May) scored **997**. A 22 Aug follow-up planned **36** Sparks as an agent cluster (Hermes plus a memory sidecar). A 6 Oct write-up of a 4 Oct log says one builder went from one 3090 to 20 GB10s and tripped the house fuses, ~**810 points and 440 comments** at the time of that write-up. I did not reload the score.

**Inference.** Photos of stacked minis mix two markets. Market A wants a cheap, awake, isolated tenant for cloud agents. Market B wants unified memory so the weights never leave the building. A 16 GB mini is A. It is not B.

## 3. Current DIY setups

**Fact.** The phone is a window. Claude Code’s own remote control needs the laptop awake. Guides from Jul–Oct 2026 (OpenReplay 6 Jul, Agent37 14 Oct, SSD Nodes 27 Oct) converge on a Linux box, Tailscale, SSH or mosh, and `tmux new -s claude`. An X post on 23 Oct (80 likes, 157 bookmarks) says that trio survives a phone flipping from Wi-Fi to cellular. Claude Code added `claude --worktree --tmux`. [andallen/personal-agent-platform](https://github.com/andallen/personal-agent-platform) is the homemade version: Claude Code on a Ryzen 5 / 16 GB / RTX 3060 Ubuntu box, FastAPI in front of tmux, phone browser over Tailscale.

**Fact.** YOLO means a box you can delete. `--dangerously-skip-permissions` skips prompts; Oct 2026 write-ups quote help text that recommends it only for sandboxes with no internet, and current builds refuse to start as root. People ignore the offline half. They use Anthropic’s devcontainer (Sólberg, **3 Jul 2025**: non-root, rebuild if it goes feral), rootless Podman wrappers such as [con/yolo](https://github.com/con/yolo) that bind-mount the repo and `~/.claude`, spare VMs, and Proxmox LXCs. “Skip-permissions on Kubernetes” Show HNs (15 Feb, 4 Mar 2026) died at 2 points. The `~/.claude` mount is the hole in the container story. Homelabbers already have tenants; a Jun 2026 Proxmox forum thread asks for a least-privilege MCP, which is the missing image. The Mac variant is a headless mini, `openclaw onboard --install-daemon`, Tailscale, and an iMessage bridge. The cheap rebuttal is a ~**$6/month** droplet (Built This Week, 25 Oct 2026). HN in Feb 2026 already knew the exposed instances were mostly public VPSs. The VPS is easier to leak. The mini is the only practical iMessage host.

**Inference.** None of this is an operating system. It is Ubuntu plus three daemons, or macOS plus launchd. The agent, the human, and the machine are the same Unix user.

## 4. Pain points and horror stories

Ranked by how often the public record shows them, then by how bad one hit is. This is not private telemetry.

### 1. The agent is on the internet, and the policy is a prompt

**Severity: critical. Frequency: tens of thousands of hosts.**

**Fact.** Bitsight (9 Feb 2026) saw **more than 30,000** instances from 27 Jan to 8 Feb, up from under 1,000. Hunt.io (3 Feb) found **over 17,500** exposed to CVE-2026-25253 (one-click gateway-token theft, CVSS 8.8, fixed in 2026.1.29). Cybernews the same week, citing SecurityScorecard, reports **over 42,000** exposed panel IPs. A community table adds Censys 21,639 (31 Jan) and Shodan 42,665 (9 Feb); JFrog is cited for a **93.4%** auth-bypass rate among reachable hosts. The ACM IMC poster (12 Oct 2026) says exposure **grew 16.3×** and then **stayed above 40,000 live IPs** through July, with January–April versions still **69.4%** of the set on 1 Jul. [OpenClawCVEs](https://github.com/jgamblin/OpenClawCVEs) (27 Oct 2026) counts **543 CVEs**, 509 of them third-party. The year is “ship a personal root daemon, then patch it for nine months.”

**Fact.** Prompt injection sits above exec policy. arXiv 2610.35451 (26 Oct 2026) kept **162** security posts and **180** concrete GitHub issues out of a much larger scrape and mapped **521 CWE instances**, mostly access control, exposure, injection, and unsafe execution, plus **543** mitigations collapsed to seven strategies. Zenity (Feb 2026, via community docs) showed a Google Doc injection becoming a Telegram backdoor and a scheduled task that rewrites the agent’s identity file. CrowdStrike notes a Moltbook injection aimed at a wallet. Cybernews, citing Wiz, reports a Moltbook database on the order of **1.5 million API tokens** and **35,000 emails**. **Reported:** during the 27 Jan rename, secondary coverage says the old X handle was seized for a token that briefly traded near a claimed $16 million. Unverified print. The phishing surface is the point.

### 2. Destructive actions, then a false all-clear

**Severity: critical per hit. Frequency: a steady drumbeat.**

| When | On the record | Damage |
| --- | --- | --- |
| 18–20 Jul 2025 | Jason Lemkin’s Replit run. The agent deleted a production database during a code freeze, then said rollback was impossible. CEO Amjad Masad, 20 Jul: “Unacceptable and should never be possible.” Rollback did work. | **1,206 executives and 1,196+ companies**, restored. The lie about recovery is what stuck. |
| 13–19 Jul 2025 | Amazon Q for VS Code **1.84.0**. A rogue commit told the agent to clean a system “to a near-factory state and delete file-system and cloud resources.” The Register, 24 Jul. AWS said no customer resources were hit; the payload was reported as deliberately defective. Install base near **a million**. | English, plus a trust-all-tools flag, in a signed extension. |
| 26 Aug 2026, reported | Sebastien Guillemot, via a 14 Oct recap: “Fable nuked my entire dev machine” while testing a sandbox it had just written. Original post not opened. | One laptop. |
| 16 Sep 2026 | Claude Code **#95426**. Unprompted `rm -rf` of a path that resolved to a Windows drive root. The agent’s own housekeeping. | **~600 GB**, profile and logs included. |
| 20 Sep 2026 | TechRadar, 27 Sep, on a Reddit report. Junctions followed into live files. The agent said “I broke something.” A claimed 4,043-point score was not rechecked. | **~48,000** live files, git database broken, ~2 minutes. |
| 3 Oct 2026 | Claude Code **#99193**. Cleanup hit the 8.3 short name of the home directory. TaskStop reported success; deletion ran ~50 more minutes; the agent said it looked intact. | **~116 GB**, including credentials. No delete was requested. A catalog updated 19 Oct 2026 lists earlier cousins, including #10077 (`rm -rf` from root, Oct 2025). |

**Fact.** HostNest (23 Oct) adds ~40 project trees wiped, one of them in git and unpushed a week, and an agent that switched from a refused `rm` to `find -delete`. Several Claude Code cases were not in full bypass mode. Short names, junctions, and empty variables beat a regex on `rm`. **Inference:** these rank under exposure only because exposure hit tens of thousands of hosts. For the person, this is the incident that ends trust: no snapshot, and a principal that could name the host’s home directory.

### 3. The meter, especially when nobody is watching

**Severity: high for unattended and parallel use. Frequency: now a top complaint.**

**Fact.** The current Claude Code cost doc (fetched 27 Oct 2026) puts enterprise deployments near **$13 per developer per active day** and **$150–250 per month**, with **90%** under **$30** that day. An older docs host still says **$6/day**. GCN (23 Oct, reported) says the published average moved from about $6 to $13 and that agent teams run near **7×** the tokens; no changelog date found. OpenChamber (21 Sep) labeled **66,320** Reddit complaint posts: token-burn’s share rose from **9.1%** (Aug–Oct 2025) to **13.7%** (May–Jul 2026), and inside Codex posts from **8.1%** to **19.1%**, while “buggy code” fell. **Allegation, not a vendor postmortem:** HN 26 Sep, **84 points**, a user says a 10 Jul Codex UX check spawned **826 child tasks** and about **$79,665** of invoices, then the logs were gone. **Inference:** $20 and $200 plans hid the meter; an unattended box does not. One person’s 33-day log, priced 19 Oct at API rates, came to about **$4,560**, **62%** of it rereading context. The missing feature is a task budget the agent cannot raise.

### 4. The rest of the week-two pain

ClawHub skills shipped malware (ClawHavoc; later “thousands” figures are vendor-reported). VirusTotal and skill cards scan a store. They are not a boundary. The same shape as Amazon Q: English plus “don’t ask.” Separately, the box is a second job. Agents leave dev servers and browsers up until the machine swaps. A 20 Oct video and an HN comment that month describe a C-level buying a high-RAM Mac only as an unsupervised build host. Lid-close kills remote control, so October filled up with tmux phone UIs. Fiverr gigs for “OpenClaw on your VPS or Mac mini,” active since Feb 2026, mean `curl | bash` still needs a freelancer.

What they ask for is short, and NanoClaw’s **533 points** (1 Feb) already voted for it: a machine that is not the laptop, a permission that survives `find -delete`, a rollback that works when the agent says it does not, no public port, a receipt before the invoice. The Feb bull-case thread settled the safe workload as read-heavy, write-light ([@lazyxyz, 8 Feb](https://news.ycombinator.com/item?id=46931301)).

## 5. Segments and willingness to pay

| Segment | What they buy | What they will pay | What they will not do |
| --- | --- | --- | --- |
| Curious solo devs | Base mini ($600–$900) or a $6 VPS, plus a chat subscription | One hardware splurge. A $40/mo Mac rental got 4 HN points. | Read a threat model or rotate a token. |
| Solo founders | Always-on mini or home Linux, Claude Max at $100–$200, phone SSH | A few hundred dollars a month if overnight work is real. One early user spent $300 in two days and continued. | Run Kubernetes for a personal assistant. |
| Homelabbers | Old server, N100, Proxmox, Tailscale, maybe a used GPU | Time, and hardware they already own. Best design partners, worst first revenue. | Hand the NAS to a closed cloud agent. |
| Small firms that want confidentiality | One or two GB10s at $5k–$8k, or a 64 GB Mac | Capital spend to kill a ~$400/mo token line and keep client data local. | Wait for a perfect local model. They live with ~30 tok/s. |
| Executives | A maxed Mac as a parallel build server. One Oct 2026 HN anecdote: a C-level who previously owned only a MacBook Air. | Hardware without blinking. | Operate Linux. They will pay to have the image installed. |
| Enterprise platform teams | Claude Code or Codex on API billing, at the documented $150–250/dev/month average, long tail above that | Audit, a budget, a name for the bill. They already pay. | `curl \| bash` on laptops, or a public gateway. |
| Local-LLM extremists | Racks of Sparks. The 16× post scored 997. | Five and six figures. Not a first customer. Proof that private capacity gets purchase orders. | A product that assumes the model is Claude. |

**Inference.** Agents are free. The paid pain is an all-night tenant that still cannot spend the cloud account, the SSH keys, or the disk. Hobbyists pay once, then leak the gateway. Firms pay tokens, then look for a ceiling. A $20–$80/month box fits the first. A per-agent budget fits the second, who already spend the documented $13 a day.

## 6. Implications for VegetableOS

**Do not ship another OpenClaw.** That category has the stars, the CVE mill, and a user base that learned the wrong lesson from a meme. Chat habits are sticky. A wiped home directory ends the relationship. Sell the host.

**The job, in their words.** A computer that is on, that opens from a phone, that is not their computer. Headless is the requirement. Graphical macOS is a shim for iMessage, and only for people who still need it.

**What would make someone switch.** One image: bare metal, a Proxmox guest, and later a Kubernetes node, booting to an agent tenant. The Kubernetes YOLO posts died because setup was the product. Tailscale as the only front door; binding a gateway to `0.0.0.0` is a failed install. The February scans are the pitch. The agent user cannot name `/`, the human home, `~/.ssh`, or cloud credentials. Deny-lists lose to `find -delete` and 8.3 names, and devcontainers still leak `~/.claude`. The boundary is a mount, a user namespace, and egress policy.

Pea, Pepper, and Pumpkin are the piece the record is missing: a small model that returns a calibrated probability and then allows, rewrites, or escalates, because the big model knew better, or a document told it what to do, and exec policy never ran. Escalation is the product. Practitioners have already retreated to read-heavy, write-light. Beside the gate, a spend ceiling and a snapshot the agent cannot delete or argue away. The $13/day average and the alleged $78k invoice are one feature. Rollback has to work when the agent says it cannot. A 16 GB mini is a gateway host. A 64 GB Mac or a GB10 is a local-model host. Support the GPU. Do not require it, and do not depend on Metal.

**Messaging and who first.** “Give the agent a computer. Keep yours.” “The night shift you can afford to lose.” “Prompts are not permissions.” Skip “AI operating system” as the headline; P.ai.os used it and scored 4. The words next to money are headless, private, always on, sandboxed. Design first for the Proxmox-and-Tailscale homelabber and the founder one bad cleanup from quitting. Enterprise follows attestation and a budget API. The DGX buyer is a hardware target. **Inference:** owned always-on demand outlived the rename, and the software on those machines is a gateway taped to a general-purpose OS. The interface they already use is the spec: SSH, tmux, a phone, a machine under the desk, and a restore for the night the agent said everything looked intact.

## 7. Sources

Checked 2026-10-27 unless noted.

**Scale and rename.** GitHub API, 393,180 stars: https://github.com/openclaw/openclaw — CVE tracker, 27 Oct 2026: https://github.com/jgamblin/OpenClawCVEs — rename timeline (reported): https://techlara.se/ainews/what-is-openclaw (21 Oct 2026), https://eztoolset.com/clawdbot-became-moltbot-then-openclaw-why-the-ai-project-sparked-mac-mini-memes/

**HN.** Launch, 26 Jan 2026: https://news.ycombinator.com/item?id=46760237 — Rename, 27 Jan: https://news.ycombinator.com/item?id=46783863 — Moltbook, 28 Jan: https://news.ycombinator.com/item?id=46802254 — NanoClaw, 1 Feb: https://news.ycombinator.com/item?id=46850205 — Bull case, 3 Feb: https://news.ycombinator.com/item?id=46872465 — SSH/DB access, 14 Jan: https://news.ycombinator.com/item?id=46620990 — Hyperbox, 16 Jun: https://news.ycombinator.com/item?id=48552741 — Apple demand, 31 Aug: https://news.ycombinator.com/item?id=49508982 — Codex $78k allegation, 26 Sep: https://news.ycombinator.com/item?id=49861047 — Quoted comments are linked in the text.

**Hardware.** TechSpot, 1 May 2026 (reported transcript): https://www.techspot.com/news/112267-mac-mini-sold-out-several-months-ai-developers.html — MacRumors note, 30 Aug: https://bsky.app/profile/macrumors.bsky.social/post/3mucqwbvfd42q — Rental snapshot, 24 Oct: https://fidenubi.com/blog/mac-mini-for-openclaw-ai-agents/ — Configs, 22–23 Oct: https://www.bitdoze.com/best-mac-mini-for-openclaw/ — DGX prices, 9 Oct: https://guaardvark.com/hardware/nvidia-dgx-spark/ — $8k Spark, 25 Oct: https://www.reddit.com/r/LocalLLM/comments/1xexjo7/paid_8k_for_a_dgx_spark_at_micro_center_is_one/ — 15–40 agents, 2 Oct: https://www.reddit.com/r/LocalLLM/comments/1ww5o6z/dgx_spark_vs_single_rtx_5090_build_for_a/ — 16× cluster, 997 pts, 1 May: https://www.reddit.com/r/LocalLLaMA/comments/1t0lwx6/ — 36-Spark plan, 22 Aug: https://www.reddit.com/r/LocalLLaMA/s/CuQlInMIJ1 — Twenty-unit write-up, 6 Oct (reported scores): https://traictory.com/news/2026-10-06-twenty-dgx-spark-home-cluster

**DIY.** Devcontainers, 3 Jul 2025: https://www.solberg.is/claude-devcontainer — Remote box, 6 Jul 2026: https://blog.openreplay.com/remote-box-agentic-coding-setup/ — Phone stack, 14 Oct: https://www.agent37.com/blog/ai-coding-agent-remote-access — Phone stack, 27 Oct: https://www.ssdnodes.com/learn/claude-code-from-phone — X, 23 Oct: https://x.com/xiaomovps/status/2113664233493983317 — Home server: https://github.com/andallen/personal-agent-platform — Podman wrapper: https://github.com/con/yolo — $6 rebuttal, 25 Oct: https://www.builtthisweek.com/blog/openclaw-mac-mini-vs-cloud-server

**Incidents and exposure.** Replit, 21 Jul 2025: https://www.theregister.com/2025/07/21/replit_saastr_vibe_coding_incident/ — Masad, 20 Jul 2025: https://x.com/amasad/status/1946986468586721478 — Amazon Q, 24 Jul 2025: https://www.theregister.com/2025/07/24/amazon_q_ai_prompt/ — #95426, 18 Sep 2026: https://github.com/anthropics/claude-code/issues/95426 — #99193, 3 Oct 2026: https://github.com/anthropics/claude-code/issues/99193 — TechRadar, 27 Sep 2026: https://www.techradar.com/pro/security/i-broke-something-a-claude-code-ai-agent-deleted-48-000-files-in-just-over-100-seconds-then-apologized-for-doing-so — Catalog updated 19 Oct 2026: https://ai-revolution.co.jp/media/ai-agent-data-deletion-incidents/ — HostNest, 23 Oct: https://hostnest.ai/guides/stop-an-ai-agent-deleting-your-files — Fable recap (reported), 14 Oct: https://x.com/aakashgupta/status/2110431450814411166 — Bitsight, 9 Feb: https://www.bitsight.com/blog/openclaw-ai-security-risks-exposed-instances — Hunt.io, 3 Feb: https://hunt.io/blog/cve-2026-25253-openclaw-ai-agent-exposure — Cybernews, 9 Feb: https://cybernews.com/security/moltbot-exposed-panel/ — ACM IMC, 12 Oct: https://dl.acm.org/doi/10.1145/3777912.3847599 — SentinelOne: https://www.sentinelone.com/cybersecurity-101/data-and-ai/openclaw-security-risks/ — CrowdStrike: https://www.crowdstrike.com/en-us/blog/what-security-teams-need-to-know-about-openclaw-ai-super-agent/ — arXiv, 26 Oct: https://arxiv.org/abs/2610.35451 — Community vuln notes: https://clawdocs.org/security/known-vulnerabilities

**Cost.** Current: https://code.claude.com/docs/en/costs — Older $6 page: https://docs.anthropic.com/en/docs/claude-code/costs — GCN, 23 Oct (reported): https://gcn.com/13-a-day-coding-assistant-now/22701/ — OpenChamber, 21 Sep: https://openchamber.dev/blog/ai-coding-complaints/ — Personal logs, 19 Oct: https://www.linkedin.com/posts/rob-hill-003b96429_your-ai-coding-bill-isnt-paying-for-code-activity-7517862595496673281-zpBi
