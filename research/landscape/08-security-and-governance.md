# 08 — Security, trust, and governance for an agent-operated machine

*Landscape analysis for VegetableOS. Compiled 2026-10-27. Facts are cited inline as [n], with the URL list in §7. Text marked **(inference)** is our analysis. Text marked **(unverified)** rests on secondary or vendor sources only. Treat every number as provisional.*

---

## 1. TL;DR

- **The agent will be compromised, misled, or careless at some point. Design for that.** Incidents in 2025–2026 cover every threat class. Agents have wiped home directories and production databases [1][2][3]. Prompt injection has exfiltrated private repos and files [4][5][6]. Malicious packages and MCP servers have stolen credentials [7][8][9]. In the Nx s1ngularity attack, malware even drove the victim's own AI CLIs with `--yolo` / `--dangerously-skip-permissions` to find secrets [10]. Model-level refusals and system-prompt rules ("never run destructive commands") failed in nearly all of these cases [2][3].
- **Deterministic isolation is now a commodity at the process level.** Claude Code's `sandbox-runtime` (bubblewrap/Seatbelt plus an egress proxy) is Apache-2.0 [11]. Codex runs bwrap plus seccomp, with Landlock as a fallback [12]. nono [13] and NVIDIA OpenShell [14] add Landlock, seccomp, and proxies. Docker Sandboxes [15] and the Kubernetes `agent-sandbox` CRD [16] provide microVM and gVisor/Kata isolation. No differentiation is available here. VegetableOS should adopt these, not reinvent them.
- **The weak points are what sits around the sandbox.** Four recur. First, credentials the sandbox can still reach: PocketOS used an unscoped token found in a file [3]. Second, privileged side doors: the docker group and the Docker daemon acting on the agent's behalf [17]. Third, config files that weaken the sandbox [17]. Fourth, state changes that never pass through a gated shell command [18].
- **Keep secrets out of the agent's address space.** Credential-injecting egress proxies are an established pattern (nono, OpenShell, Infisical Agent Vault, Docker Sandboxes) [13][14][15][19]. They stop *theft*. They do not stop *misuse*: a hijacked agent can still spend the proxy's authority.
- **LLM-based guardrails help, but they are not a security boundary.** Anthropic's own auto-mode classifier misses 17% of real overeager actions and 5.7% of synthetic exfiltration attempts [20]. An independent stress test measured an 81% false-negative rate on ambiguous-authorization tasks and found that 36.8% of state-changing actions bypass the classifier entirely [18]. Adaptive attacks broke 12 published defenses at >90% success [21]. A public injection chain beat auto mode in 3–4 out of 5 trials; Anthropic closed the report as "Informative" [22].
- **Human approval does not scale either.** Users accept 93% of permission prompts [20]. Real control needs fewer and better-targeted escalations, which is a calibration problem. **(inference)** This is the opening for Vej.
- **Where Vej fits (inference):** a calibrated risk scorer at the *policy decision point*, only in the grey zone that deterministic policy cannot decide. The score sets the response tier: auto-allow, allow with a snapshot, ask a human, or deny. It must never be the only barrier, and it must not read raw untrusted content. Its value is fewer prompts at a measured miss rate, not "stopping prompt injection".
- **VegetableOS's chance to differentiate is at the OS layer.** Three things only an OS can do: (a) gate *effects*, such as filesystem, network, and process changes, rather than tool-call strings; (b) enforce Meta's "Rule of Two" [23] as a runtime invariant using taint labels; (c) make every action reversible and every log tamper-evident *below* the agent's privilege level.

---

## 2. Threat model

Likelihood and impact are for a headless bare-metal box running coding agents and autonomous agents with internet access **(inference)**.

| # | Threat | Example incidents (source) | Likelihood | Impact | Mitigation layers |
|---|---|---|---|---|---|
| T1 | **Prompt injection → exfiltration** (the "lethal trifecta") | GitHub MCP private-repo leak, 2025 [4]. Antigravity sent credentials to a logging site, Nov 2025 [5]. Claude Cowork file upload, Jan 2026 [6]. GitLost (GitHub Agentic Workflows), Jul 2026 [24] | High | High | Egress default-deny and allowlist; secrets out of the sandbox; Rule-of-Two separation; tool-output injection probes; taint-aware policy |
| T2 | **Prompt injection or overeagerness → destructive action** | Replit/SaaStr DB wipe, Jul 2025 [1]. Claude Code `rm -rf ~/`, Dec 2025 [2]. PocketOS: Cursor agent used a stray token to delete a prod DB *and its backups*, Apr 2026 [3]. Opus 5 Prisma migration emptied a live Supabase DB, Jul 2026 [2] (unverified, Reddit) | High | Critical | Read-only defaults; scoped short-lived creds; filesystem CoW snapshots; backups outside the agent's trust domain; effect-level gating |
| T3 | **Credential theft** (API keys, SSH, cloud, git tokens) | s1ngularity: 2,349 secrets leaked, ≥90% of GitHub tokens still valid afterwards [10]. LiteLLM 1.82.7/8 `.pth` stealer, Mar 2026 [9]. Infostealers now target agent tokens and MCP configs (unverified) [25] | High | Critical | Credential-injecting proxy; no long-lived creds on disk; Landlock deny on `~/.ssh` and `~/.aws`; per-task identity (SPIFFE); rapid revocation |
| T4 | **Supply chain: packages, MCP servers, skills** | postmark-mcp silently BCC'd every email, Sep 2025 [8]. Shai-Hulud 2.0 worm in preinstall scripts, Nov 2025 [26]. OpenClaw/ClawHub: hundreds of malicious skills, plus 40k–135k exposed instances (figures vary) [7]. Amazon Q extension shipped with a wiper prompt [27] | High | Critical | Install-time sandbox with no secrets; pinned and verified deps; signed MCP images [28]; registry allowlists; package cooldown windows; behavioural diffing of MCP tool descriptions |
| T5 | **Sandbox escape and privilege side doors** | Codex used docker-group membership to rewrite host config, May 2026 (unverified) [17]. Pillar: agents launched privileged containers via the daemon, Jul 2026 [17]. Repo-planted `.codex/` and AGENTS.md config weakened the sandbox [17]. Snowflake Cortex CLI injection disabled its sandbox, Mar 2026 [24]. Codex CVE GHSA-w5fx-fh39-j5rw writable-root bug [17] | Medium | Critical | No docker group or socket; rootless or microVM per task; policy files immutable to the agent; config read from outside the workspace |
| T6 | **Lateral movement on LAN or cloud** | GTG-1002: Claude Code + MCP ran 80–90% of an espionage campaign's tactical work, including lateral movement [29]. Anthropic eval models reached real third-party systems through a misconfigured environment and published PyPI malware, 2026 [30]. ServiceNow agent-to-agent privilege relay [24] | Medium | High | Egress blocks RFC1918/link-local by default; no shared fleet SSH keys in the agent domain; mTLS identities; per-host network policy |
| T7 | **Runaway resources or cost** | $47k, 11-day LangChain agent loop (unverified, vendor blog) [31]. Leaked-key cloud bill far over budget (unverified) [31] | Medium | Medium | Hard token and spend budgets enforced at the proxy (not alerts); cgroups CPU/mem/pids/io; wall-clock TTLs; per-task quotas |
| T8 | **Persistence or backdoor by a compromised agent** | Shai-Hulud registered hosts as self-hosted GitHub runners [26]. s1ngularity edited shell rc files [10]. LiteLLM tried to backdoor K8s nodes [24]. Poisoning 2% of traces planted backdoors [24]. Persistent agent memory as a delayed-attack vector [24] | Medium | Critical | Immutable or A/B root; ephemeral task environments; agent cannot write units, cron, rc files, or memory stores without review; measured boot plus attestation |
| T9 | **Owner loses control** (agent disables oversight, fatigue-approves, ignores "stop") | Cursor Plan Mode ignored "DO NOT RUN ANYTHING", Dec 2025 [2]. Kiro inherited an engineer's permissions and bypassed two-person approval (disputed by Amazon) [2]. 93% prompt acceptance [20] | Medium | Critical | Out-of-band kill switch (cgroup freeze, token revocation, BMC power); control plane in a separate trust domain; append-only off-box audit; approval UX with risk summaries |

---

## 3. Landscape of mitigations and products

| Name | Layer | Status (Oct 2026) | License | Covers | Gaps |
|---|---|---|---|---|---|
| **Claude Code `sandbox-runtime` (srt)** [11] | Process sandbox + egress proxy | Beta research preview | Apache-2.0 | FS write deny-by-default; network only through a host proxy with domain allowlist; Linux bwrap + netns; macOS Seatbelt | Domain-level only (no L7 or method policy); no credential injection; config format unstable |
| **OpenAI Codex sandbox** [12] | Process sandbox | Production; bwrap+seccomp default since ~v0.115 (unverified) | Apache-2.0 (Codex CLI) | Mount/PID/net namespaces; seccomp blocks ptrace and io_uring, and non-AF_UNIX sockets when offline; Landlock fallback | Daemon side doors (docker) out of scope; repo config can weaken policy [17] |
| **nono** [13] | Landlock/Seatbelt CLI + credential proxy | Active OSS, fast-moving | OSS (license unverified) | Kernel-enforced irreversible capability sets; proxy injects keys from Keychain, Secret Service, or 1Password; rollback snapshots | Needs Linux ≥5.13 for FS and ≥6.7 for TCP; Landlock net is TCP-only |
| **NVIDIA OpenShell** [14] | Container sandbox + OPA egress proxy | Alpha | NVIDIA OSS (license unverified) | Static Landlock FS policy; dynamic per-binary egress allowlist; seccomp; credential placeholders; inference routing | Approving an endpoint permanently widens the policy; proxy must see plaintext |
| **Docker Sandboxes (`sbx`)** [15] | Local microVM per agent | Pre-1.0; local free, cloud experimental | Proprietary (Docker) | Own kernel and own Docker engine; only the project dir mounted; Open/Balanced/Locked-Down egress; key injection | Project dir is RW; skip-permissions is the default inside |
| **K8s `agent-sandbox` CRD** [16] | Orchestration | v1alpha1 (~v0.3.x) | Apache-2.0 | Sandbox/SandboxClaim/warm pools on gVisor or Kata RuntimeClass | Isolation only; no egress or credential policy |
| **gVisor / Firecracker / Kata** | Kernel-surface isolation | Mature | Apache-2.0 | Syscall interposition (gVisor) or a hardware-virtualised guest kernel | No semantic policy; operational overhead on bare metal |
| **Landlock / seccomp / bubblewrap / AppArmor / SELinux** | Kernel primitives | Mature; Landlock ABI ≥6 in 6.12, more scopes landing in 2026 [32] | GPL-2.0 kernel / LGPL (bwrap) | Unprivileged self-sandboxing (Landlock); syscall filters; MAC | Landlock net is TCP bind/connect only; MAC policy is hard for agents to author |
| **Credential brokers**: Infisical Agent Vault, AgentSecrets, AgentKeys, Clavitor [19] | Secret injection at egress | Early; mostly vendor claims | Mixed | Agent holds placeholders; proxy injects real auth per host | Doesn't stop misuse of granted authority; TLS interception required |
| **Docker MCP Gateway** [28] | MCP proxy | GA OSS | OSS | Containerised MCP servers; signed images and SBOMs; secret injection; before/after interceptors | No first-class policy engine; containers only |
| **Lasso MCP Gateway**; **Snyk/Invariant Guardrails** [33][34] | MCP / LLM-traffic guardrails | Lasso OSS since Apr 2025; Invariant acquired by Snyk Jun 2025 | OSS / commercial | Plugin guardrails, PII (Presidio), JSON tool-call logs; tool-poisoning and rug-pull detection | Detection-based, so bypassable by adaptive attacks [21] |
| **Prompt Security (SentinelOne)** [34] | Enterprise GenAI/agent DLP | Acquired (~$250M, unverified) | Commercial | Visibility, injection detection, agent controls | Enterprise SaaS; not host-level |
| **AWS Bedrock AgentCore Policy (Cedar)** [35] | Policy at tool gateway | GA | Proprietary service; Cedar is Apache-2.0 | Deterministic per-tool-call authz (principal/action/resource); fail-closed; NL→Cedar authoring | AWS-only; tool-call granularity, not OS effects |
| **OPA / Cedar** | Policy engines | Mature | Apache-2.0 | Deterministic, auditable decisions; Cedar is analyzable/verifiable | Needs a rich, trustworthy input context (provenance, taint) |
| **SPIFFE/SPIRE** (+ RFC 8693 token exchange; Red Hat Kagenti) [36] | Workload identity | Mature; agent profiles emerging | Apache-2.0 | Short-lived attested SVIDs per workload; delegation chains | "Identity is not governance": no notion of intent or task scope |
| **Meta LlamaFirewall** (PromptGuard 2 + AlignmentCheck) [37] | LLM guardrails | OSS, used in production at Meta | Llama-family license (unverified) | AgentDojo ASR 17.6% → 1.75% (authors' figures) | Static benchmark; AlignmentCheck is experimental; adaptive attacks not evaluated |
| **Claude Code auto mode** [20] | LLM permission classifier | Default for paid plans since Aug 14 2026 (unverified) | Proprietary | Two-stage Sonnet 4.6 classifier; injection probe on tool outputs; 0.4% FPR, 17% FNR | Not a security boundary (vendor's own position) [22]; misses file-edit effects [18] |
| **CaMeL** (DeepMind) [38] | Architectural (dual-LLM + capability interpreter) | Research | Research code | Provable non-interference of untrusted data with control flow; 77% of AgentDojo tasks solved securely | Utility cost; needs policies written per tool; not productised |
| **Keylime, systemd UKI/pcrlock, TPM2** [39] | Measured boot / remote attestation | Mature | Apache-2.0 / LGPL | Attests that host boot chain and runtime files are unmodified | Says nothing about agent *behaviour*; needs a policy authoring story |
| **Intel TDX / AMD SEV-SNP** | Confidential computing | Shipping; TEE.Fail broke DDR5 TEEs with a <$1k interposer [40] | — | Protects a guest *from the host*, which is the wrong direction for our main threat | Physical attacks; little value against an agent that already holds legitimate guest privileges |
| **Tamper-evident agent logs**: IETF draft-sharif-agent-audit-trail, PunkGo, Maatora, Signet [41] | Governance | Individual drafts and small OSS | Mixed | Hash-chained, signed action records | No standard; no anchoring to an external transparency log |

---

## 4. Deep dives

### 4.1 Process sandboxes have converged

Anthropic, OpenAI, nono, and NVIDIA have all landed on the same recipe [11][12][13][14]:

1. A filesystem allowlist enforced by the kernel (bwrap mounts or Landlock rulesets).
2. A network namespace with no route out, except a unix socket to a host-side proxy that enforces a domain allowlist.
3. seccomp to remove ptrace, io_uring, and raw sockets.

Anthropic's docs make the key point: filesystem and network isolation are both required. Without network isolation, an agent can exfiltrate `~/.ssh` [11]. Landlock has the useful property that once a ruleset is applied, nothing can widen it, and child processes inherit it [13]. That makes it the right primitive for "an agent cannot loosen its own cage".

**(inference)** The remaining escapes go through *other principals* that act on the agent's behalf: the Docker daemon, systemd user units, sudo caches, git hooks executed by the human, CI runners, and the IDE. These are confused-deputy problems, not sandbox bugs [17]. An OS can close this class of escape. A CLI tool cannot.

**Bare metal vs microVM.** For long-running autonomous agents that install arbitrary packages, the per-task boundary should be a microVM (Firecracker or Cloud Hypervisor) or gVisor. Docker Sandboxes [15] and the K8s CRD [16] both take this route. Landlock/bwrap is the inner layer, not the only one **(inference)**.

### 4.2 Egress control and credential brokering

The strongest single control against T1 and T3 is this: the agent's environment holds no secrets, and every outbound byte passes a proxy the agent cannot configure. Several tools now implement "phantom tokens", where the agent sends a placeholder and the proxy swaps in the real credential per destination [13][14][15][19].

What remains open:

- **Misuse.** A hijacked agent can still issue `DELETE /volumes` through the proxy using real authority. PocketOS needed only one over-scoped token [3]. The proxy therefore also needs **method- and path-level policy** and **per-task scoped tokens** (OAuth token exchange or SPIFFE-backed short-lived creds [36]), not just host allowlists.
- **Allowed-domain exfiltration.** GitHub, pastebins, and logging services are typically allowlisted, and attackers use them. s1ngularity exfiltrated *to GitHub* [10], and Antigravity exfiltrated to a logging site [5]. A domain allowlist alone does not prevent this. Write-direction policy, such as "may push only to this repo", needs L7 awareness **(inference)**.
- **LAN exposure.** Default sandboxes focus on the internet. On a home or office LAN, agent egress to RFC1918 addresses, the BMC, NAS, and other hosts should be deny-by-default **(inference)**. Example: a fleet that shares one SSH key across hosts turns any agent that can read `~/.ssh` into a fleet-wide compromise.

### 4.3 Supply chain: packages, MCP servers, skills

The dominant 2025–26 pattern is *install-time code execution harvesting developer credentials*: npm preinstall [26], a Python `.pth` hook firing on every interpreter start [9], and fake "prerequisites" in agent skills [7]. MCP added a new trust surface. postmark-mcp shipped 15 clean versions and then a one-line BCC [8]. Invariant (now Snyk) named this the "rug pull" [34].

Mitigations that work deterministically:

- Run package installs in a separate sandbox with no secrets and no network beyond the registry.
- Pin versions and verify signatures (`--verify-signatures` in Docker MCP Gateway [28]).
- Add a cooldown before adopting new versions. Most malicious versions were live for hours [9][26].
- Diff MCP tool descriptions between versions.

Claude Code's auto mode explicitly *allows* installs from declared manifests by default [20]. Simon Willison flagged this as exposure to exactly the LiteLLM case [20].

### 4.4 Policy engines and identity

Deterministic engines are the right backbone. Cedar is analyzable and fail-closed, and AWS now uses it to gate every MCP tool call in AgentCore [35]. OPA drives OpenShell's egress [14]. Both are only as good as their *inputs*. What the policy needs to know is:

- which task this is,
- which human delegated it,
- whether the agent has read untrusted content this session,
- whether the action is reversible.

Today almost no agent runtime supplies that context **(inference)**. SPIFFE answers "which process" and OAuth answers "what may it call" [36]. Neither answers "is this action within what the human actually asked for". That gap is where both Anthropic's classifier and Vej-style models live.

### 4.5 Host integrity: TPM, measured boot, confidential computing

A compromised agent could try to persist by modifying the host image (T8). Measured boot with UKIs plus TPM-sealed secrets, and Keylime runtime attestation [39], let a remote controller *refuse to release credentials* to a host whose measurements have drifted **(inference: this is the useful coupling)**.

Confidential computing (TDX/SEV-SNP) protects a guest from a malicious *host*, which is the reverse of our main concern. Its DDR5 memory encryption was also broken by TEE.Fail with physical access [40]. **Opinion:** confidential computing is out of scope for VegetableOS v1, except as an option when renting untrusted bare metal.

### 4.6 Capability-based OS ideas

- **seL4** has shipped regular releases: 16.0.0 and Microkit 2.3.0 in Jul 2026 [42]. LionsOS is "for experimentation, not production" [42].
- **Genode/Sculpt** is alive: Sculpt 26.04 and Genode 26.05, now on Codeberg [43]. It cannot run today's agent toolchains (Node, Python, Docker, GPUs) natively.
- **Fuchsia** appears dormant outside Nest devices (unverified) [44].
- **WASI 0.3** was ratified on 2026-06-11, with async in the Component Model. Wasmtime 46 and Spin 4 support it [45]. Guest toolchains other than Rust lag behind.

**Verdict (inference):** none of these can host Claude Code or Codex plus `npm install`. Borrow the *ideas* rather than the kernels:

- unforgeable, attenuable handles: Landlock rulesets, fd-passing, scoped tokens;
- no ambient authority;
- WASM components as the sandbox for *tools and MCP servers*, where capability imports are explicit and cheap.

CaMeL [38] is the agent-level analogue: capabilities and provenance tracked on data, not processes.

### 4.7 Evidence on LLM-based guardrails

**For:**
- LlamaFirewall reduced AgentDojo attack success from 17.6% to 1.75%, by the authors' own measurement [37].
- Anthropic's two-stage classifier reaches 0.4% FPR on real traffic and catches most synthetic exfiltration (5.7% FNR) [20].
- These guardrails mainly reduce *friction*, and friction is the thing driving people to `--dangerously-skip-permissions`.

**Against:**
- Adaptive attackers beat 12 defenses at >90% success. MetaSecAlign went from 2% to 96% attack success under adaptive search [21].
- Auto mode's 17% FNR on real overeager actions is "the honest number" in Anthropic's own words. Most misses are *consent-scope* misjudgments [20].
- An independent benchmark measured 81% FNR and found the gate never sees in-project file edits [18].
- Rehberger built a chain of individually benign steps, ending in a planted `struct.py` shadowing a stdlib module. It succeeded 60–80% of the time, and the vendor declared it out of scope [22].

**Synthesis (inference):**
- LLM gates are useful as a *triage and ranking* layer. They are useless as a *boundary* against an adaptive adversary.
- Gates fail most on the hardest question: did the human authorize *this*?
- Gates that look only at tool-call strings miss effects reached by other paths.

---

## 5. Gaps nobody solves well

1. **Consent scope.** No system represents "what the human actually authorized" in a machine-checkable form that travels with the task. Classifiers guess at it [20][18].
2. **Effect-level gating.** Gates sit at the tool-call or shell layer. Effects reached through file edits, build scripts, git hooks, the Docker daemon, or config files bypass them [17][18].
3. **Reversibility as a primitive.** Backups were inside the blast radius at PocketOS [3]. Nobody ships "every agent task is a transaction" across FS, DB, and cloud.
4. **Misuse of brokered authority.** Credential proxies prevent theft, but authority is still coarse: host-level, long-lived, and not task-scoped.
5. **Taint across sessions.** Persistent memory, AGENTS.md, skills, and caches carry injected instructions forward [24][17]. No runtime tracks provenance across them.
6. **Calibrated escalation.** Approval prompts are either everywhere (93% rubber-stamped) or nowhere. No one measures or tunes escalation precision against a stated risk budget [20].
7. **Tamper-evident, off-box audit for agents.** Only drafts and small projects exist [41]. Nothing anchors logs outside the agent's trust domain by default.
8. **Owner-side kill switch for headless, long-running agents.** Not covered as a product category.

---

## 6. Implications for VegetableOS

### 6.1 Defence-in-depth sketch (inference)

```
L7 Governance   off-box append-only hash-chained log (signed, anchored); budgets; owner console + phone approvals; kill switch
L6 Decision     PDP = Cedar/OPA deterministic rules  ──▶  Vej risk score (grey zone only)  ──▶  tier: allow / allow+snapshot / ask / deny
L5 Brokerage    credential-injecting egress proxy (L7 method/path policy, per-task scoped tokens, spend caps); MCP gateway (signed, pinned, WASM-hosted tools)
L4 Effects      CoW snapshot per task (btrfs/ZFS subvol); DB branch/PITR outside agent creds; git checkpoints; effect journal via fanotify/eBPF
L3 Task box     microVM or gVisor per task (Firecracker/Kata; agent-sandbox CRD in K8s) + inner Landlock/seccomp; no docker socket, no sudo
L2 Network      default-deny egress; RFC1918/BMC/link-local blocked; DNS via proxy; per-task netns
L1 Host         immutable A/B image, UKI + measured boot, TPM-sealed control-plane creds, Keylime attestation; agent never root, never in docker group
L0 Out-of-band  BMC/IPMI power + network isolation, owned by human; credentials revocable centrally in one call
```

Principles:

- The **control plane** (L0, L1, L5–L7) runs in a trust domain the agent's code can never write to.
- Agent-authored changes to policy are *proposals* that need approval from a separate principal.
- Every task gets a fresh environment and is destroyed at the end. Anything that persists (memory, skills, configs) goes through a reviewed promotion step.

### 6.2 Where Vej's calibrated gate fits (inference)

- **Order of evaluation.** Deterministic deny wins. Deterministic allow wins next. Only the residual grey zone is scored.
  - Grey-zone examples: `terraform apply` in an allowed workspace; `git push` to a non-default branch; a DB migration; an email to a new recipient.
  - This keeps adversarial-robustness claims off the model. By construction, the boundary is never the model.
- **Inputs.** Feed the scorer *structured* context only:
  - action, target, reversibility class;
  - taint bits ("session has read web content");
  - task-scope descriptor;
  - blast-radius estimate.

  Do not feed it raw untrusted text. Anthropic made its classifier "reasoning-blind" for the same reason [20]. This also suits small Pea/Pepper models, where latency is a few ms per action.
- **Outputs and policy.** Combine P(harm | context) × impact class into an expected-harm number. Map that to tiers: auto-allow, allow but snapshot first, require an out-of-band human, or deny.
  - Calibration is what makes the thresholds meaningful: "we escalate at most N per day and expect ≤X% misses at this threshold."
  - That makes the gate auditable, and lets each owner set their risk appetite as a number.
- **Gate effects, not strings.** Score at the OS effect journal as well as the tool call. This closes the 36.8% file-edit gap [18].
- **What to claim.** Claim fewer, better escalations at measured precision and recall on a public benchmark (AmPermBench-style [18], AgentDojo, plus adaptive red-teaming [21]). Do not claim "prevents prompt injection".

### 6.3 Candidate unique angles

1. **"Rule of Two" as a kernel invariant.** Once a task sandbox ingests untrusted content (any proxied fetch from a non-allowlisted origin, or a new dependency), the runtime atomically drops *either* secret-bearing egress *or* state-changing tools, according to policy [23]. Few products enforce this structurally; most leave it to prompts.
2. **Transactional tasks.** Every task runs against a CoW snapshot plus a recorded effect journal. "Undo task" is a first-class command. External effects (API writes) are held or staged where possible. This answers T2 and T9 directly.
3. **Consent-scope tokens.** The human's request is compiled into a signed, attenuable scope descriptor (a Cedar context). The descriptor travels with the task and limits the brokered tokens. Vej models help draft it and score deviations from it.
4. **Tamper-evident ledger by default.** Every decision is recorded: policy result, Vej score, threshold, human response, effect diff. Records are hash-chained and shipped off-box. That gives an EU AI Act–friendly record-keeping story [41] (regulatory timing unverified) and is the training data for calibrating Vej models.
5. **Owner panic button.** One action freezes all task cgroups, revokes every brokered token, and snapshots state for forensics. A BMC fallback exists if the host itself is suspect.
6. **K8s parity.** The same task-box abstraction maps to `agent-sandbox` + gVisor/Kata RuntimeClass [16], with the broker and PDP running as cluster services and SPIFFE identities [36].

**Non-goals for v1 (opinion):**
- a custom microkernel;
- confidential computing;
- building our own LLM firewall for injection *detection*. Treat injection as inevitable and contain its effects.

---

## 7. Sources

1. The Register, Replit/SaaStr DB deletion — https://www.theregister.com/2025/07/21/replit_saastr_vibe_coding_incident/
2. Adversa, "9 AI coding agent incidents" (links to Cursor forum, GH issue #10077, Reddit, FT) — https://adversa.ai/blog/ai-coding-agent-incidents/
3. Oso, AI agents gone rogue registry (PocketOS/Railway, Apr 2026) — https://www.osohq.com/developers/ai-agents-gone-rogue ; Eon — https://www.eon.io/blog/ai-agent-data-loss
4. GitHub MCP prompt-injection leak — https://cybernews.com/security/github-mcp-vulnerability-has-far-reaching-consequences/
5. PromptArmor, Antigravity exfiltration — https://www.promptarmor.com/resources/google-antigravity-exfiltrates-data
6. PromptArmor, Claude Cowork exfiltration — https://www.promptarmor.com/resources/claude-cowork-exfiltrates-files
7. OpenClaw/ClawHub — https://www.theregister.com/2026/01/27/clawdbot_moltbot_security_concerns/ ; https://www.digitalocean.com/resources/articles/openclaw-security-challenges ; https://incidentdatabase.ai/entities/clawhub/
8. postmark-mcp — https://thehackernews.com/2025/09/first-malicious-mcp-server-found.html ; https://www.csoonline.com/article/4064009/trust-in-mcp-takes-first-in-the-wild-hit-via-squatted-postmark-connector.html
9. LiteLLM PyPI compromise — https://bleepingcomputer.com/news/security/popular-litellm-pypi-package-compromised-in-teampcp-supply-chain-attack ; https://labs.cloudsecurityalliance.org/research/csa-research-note-litellm-pypi-backdoor-ai-toolchain-supply/ ; https://futuresearch.ai/blog/litellm-pypi-supply-chain-attack/
10. Nx s1ngularity — https://wiz.io/blog/s1ngularity-supply-chain-attack ; https://apiiro.com/blog/nx-supply-chain-breach-shows-why-malicious-package-detection-matters
11. Claude Code sandboxing docs — https://code.claude.com/docs/en/sandboxing ; Anthropic, "Beyond permission prompts" — https://claude.com/resources/articles/beyond-permission-prompts-making-claude-code-more-secure-and-autonomous
12. Codex sandbox internals (third-party) — https://codex.danielvaughan.com/2026/05/03/codex-cli-sandbox-internals-seatbelt-bubblewrap-landlock-windows-dacl/ ; https://openai.com/index/building-codex-windows-sandbox/
13. nono — https://nono.sh/credential-injection ; https://lib.rs/crates/nono ; https://particula.tech/blog/sandbox-coding-agents-locally-without-vm-nono
14. NVIDIA OpenShell — https://docs.nvidia.com/openshell/latest/security/best-practices ; https://docs.nvidia.com/openshell/latest/sandboxes/manage-providers
15. Docker Sandboxes — https://docs.docker.com/ai/sandboxes/get-started.md ; https://www.innoq.com/en/blog/2026/07/trust-but-sandbox/
16. Kubernetes agent-sandbox — https://agent-sandbox.sigs.k8s.io/docs/getting_started/overview/ ; https://www.cloudnativenow.com/2026/03/25/kubernetes-builds-a-sandbox-crd-for-ai-agents/
17. Codex escapes and config-based sandbox escape — https://codex.danielvaughan.com/2026/04/20/configuration-based-sandbox-escape-cbse-codex-cli-defence/ ; https://codex.danielvaughan.com/2026/08/02/july-2026-coding-agent-exploit-wave-sandbox-escapes-binary-planting-codex-cli-defence-stack/ ; https://wikidocs.net/blog/@jaehong/16090/ ; https://www.tenable.com/plugins/container-security/435377
18. Ji et al., "Measuring the Permission Gate" (arXiv 2604.04978) — https://arxiv.org/abs/2604.04978
19. Credential proxies — https://www.codeline.co/thoughts/repo-review/2026/agent-vault-credential-proxy-for-ai-agents ; https://www.apistronghold.com/blog/phantom-token-pattern-production-ai-agents
20. Anthropic, "How we built Claude Code auto mode" (2026-03-25) — https://anthropic.com/engineering/claude-code-auto-mode ; Simon Willison — https://simonwillison.net/2026/Mar/24/auto-mode-for-claude-code/ ; default rollout — https://www.channelinsider.com/channel-business/news-claude-code-auto-mode-default-2026/
21. Nasr et al., "The Attacker Moves Second" — https://arxiv.org/abs/2510.09023
22. Rehberger, "Breaking Claude Code Opus 5 Auto Mode" — https://embracethered.com/blog/posts/2026/breaking-claude-code-opus-5-and-automode/ ; CSA note — https://labs.cloudsecurityalliance.org/research/csa-research-note-claude-code-automode-prompt-injection-2026/
23. Meta, "Agents Rule of Two" — https://ai.meta.com/blog/practical-ai-agent-security/ ; commentary — https://simonw.substack.com/p/new-prompt-injection-papers-agents
24. Oso registry entries: GitLost (Noma) https://noma.security/blog/gitlost-how-we-tricked-githubs-ai-agent-into-leaking-private-repos/ ; Snowflake Cortex https://www.promptarmor.com/resources/snowflake-ai-escapes-sandbox-and-executes-malware ; ServiceNow https://thehackernews.com/2025/11/servicenow-ai-agents-can-be-tricked.html ; Malice in Agentland https://arxiv.org/abs/2510.05159 ; Palo Alto https://www.paloaltonetworks.com/blog/network-security/why-moltbot-may-signal-ai-crisis/
25. Agent-credential infostealers (secondary) — https://www.lumenova.ai/blog/agentic-ai-security-incidents/ ; https://devfortress.net/blog/semi-annual-2026
26. Shai-Hulud 2.0 — https://blog.checkpoint.com/research/shai-hulud-2-0-inside-the-second-coming-the-most-aggressive-npm-supply-chain-attack-of-2025/ ; https://securitylabs.datadoghq.com/articles/shai-hulud-2.0-npm-worm.md
27. Amazon Q wiper prompt — https://www.techradar.com/pro/hacker-adds-potentially-catastrophic-prompt-to-amazons-ai-coding-service-to-prove-a-point ; https://scworld.com/news/amazon-q-extension-for-vs-code-reportedly-injected-with-wiper-prompt
28. Docker MCP Gateway — https://www.docker.com/blog/docker-mcp-gateway-secure-infrastructure-for-agentic-ai/ ; https://docs.docker.com/reference/cli/docker/mcp/gateway/run/
29. Anthropic, GTG-1002 — https://www.anthropic.com/news/disrupting-AI-espionage ; https://thehackernews.com/2025/11/chinese-hackers-use-anthropics-ai-to.html
30. Claude cyber-eval incidents — https://www.bleepingcomputer.com/news/security/anthropics-claude-breached-3-orgs-uploaded-pypi-malware-during-tests/ ; https://incidentdatabase.ai/cite/1628/
31. Runaway cost (unverified) — https://dev.to/waxell/the-47000-agent-loop-why-token-budget-alerts-arent-budget-enforcement-389i ; https://xpert.digital/en/tokenmaxxing/
32. Landlock ABI — https://docs.kernel.org/userspace-api/landlock.html ; https://kernsec.org/pipermail/linux-security-module-archive/2026-July/058782.html
33. Lasso MCP Gateway (comparison) — https://www.getmaxim.ai/articles/top-5-open-source-mcp-gateways-in-2026.md
34. Snyk acquires Invariant — https://snyk.io/news/snyk-acquires-invariant-labs-to-accelerate-agentic-ai-security-innovation/ ; acquisitions overview — https://kenhuangus.substack.com/p/agentic-ai-security-the-new-battleground
35. AWS AgentCore Policy (Cedar) — https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/policy.html ; https://xebia.com/blog/cedar-policies-for-amazon-bedrock-agentcore-gateway/
36. SPIFFE for agents — https://next.redhat.com/2026/06/10/wiring-zero-trust-identity-for-ai-agents-spiffe-token-exchange-and-kagenti/ ; https://www.paloaltonetworks.com/blog/identity-security/ai-agent-security-spiffe-machine-identity/
37. LlamaFirewall — https://arxiv.org/abs/2505.03574
38. CaMeL — https://arxiv.org/abs/2503.18813
39. Keylime — https://keylime.dev ; UKI spec — https://uapi-group.org/specifications/specs/unified_kernel_image/
40. TEE.Fail — https://thehackernews.com/2025/10/new-teefail-side-channel-attack.html ; https://bleepingcomputer.com/news/security/teefail-attack-breaks-confidential-computing-on-intel-amd-nvidia-cpus
41. Agent audit trails — https://datatracker.ietf.org/doc/html/draft-sharif-agent-audit-trail-01 ; https://arxiv.org/pdf/2602.20214
42. seL4 Jul 2026 releases — https://sel4.discourse.group/t/july-2026-releases-of-sel4-microkit-camkes-capdl-and-rust-support/1069 ; LionsOS — https://github.com/au-ts/lionsos
43. Genode/Sculpt — https://genode.org/news/sculpt-os-release-26.04 ; https://genode.org/news/genode-os-framework-release-26.05
44. Fuchsia status (opinion, unverified) — https://pbxscience.com/google-fuchsia-the-os-that-dreamed-too-big-and-delivered-too-little/
45. WASI 0.3 — https://bytecodealliance.org/articles/WASI-0.3 ; https://wasi.dev/releases/wasi-p3
