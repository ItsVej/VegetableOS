# VegetableOS beta: council conclusion

**Status:** Historical beta conclusion, amended by the founder decisions below. **Decision 79 defines the current first-stable direction**; its implementation is recorded in Phase 11; live deployment is separate. The council reconverged on v7.1 in round 10: Opus, Sol and Grok were all satisfied at 9/10. **Date:** 2026-10-27.

**Current model policy:** Decision 57 below supersedes historical no-Claude and ChatGPT-only restrictions. Decisions 64–67 and the 2026-11-05 simple implementation direction take precedence over the original multi-provider design.

**Council:** Claude Opus 5.5, GPT-6.1 Sol and Grok 4.7, all at high reasoning. Gemini Pro was not available in this harness, so Grok holds the third-provider seat.

**History:**
- Round 1: three independent proposals.
- Round 2, on v1: Opus 8, Sol 7.5, Grok 6/10.
- Round 3, on v2: Opus 8.5, Sol 8.5, Grok 7.5/10.
- Founder grilling session and follow-ups: 17 decisions, recorded in §8.
- Round 4, on v3: Opus 8, Sol 8, Grok 8/10, all not satisfied.
- Round 5, on v4: Opus 8.5, Sol 8, Grok 8.5/10, all not satisfied.
- Round 6, on v5: Opus 9 (not satisfied; its wording blocker has since been fixed), Sol 9 (satisfied), Grok 9/10 (satisfied).
- Round 7, on v6: Opus 8 (not satisfied, passkey RP scoping), Sol 9 (satisfied), Grok 8.5/10 (not satisfied, Rakazo sign-in wording). Both blockers are fixed in v6.1.
- Round 8, on v6.1: Opus 9, Sol 9, Grok 9/10, all satisfied.
- Founder grilling session 2: decisions 18–28.
- Round 9, on v7: Opus 8.5 (not satisfied, week-2 key), Sol 9 (not satisfied, same issue), Grok 9/10 (satisfied).
- Round 10, on v7.1: Opus 9, Sol 9, Grok 9/10, all satisfied.

**Founder framing:**
- The founder is the first user.
- Positioning: a **self-hostable semi-alternative to xAI Grok Bot**, plus a box for developers. Grok Bot has been in early beta since 11 Aug 2026; each bot gets its own persistent cloud computer.
- A packaged OS built on an existing distro is fine.
- Start on `lk-db-xps-01`.
- **One unified UI and one fleet MCP server.**
- **The assistant lives in the UI and operates the fleet.**
- **Existing software is installed through a catalog, not rebuilt.**
- **GitHub Actions runners run on the fleet.**

### What changed from v6.1 (founder grilling session 2, decisions 18–28)

- **Claude leaves the fleet.** No Claude Code recipe and no Claude models. **ChatGPT (Codex) is the only subscription.** CLIProxyAPI holds that one login on the host, with no metered fallback (decision 47). **No model credential enters any VM**, so the subscription exception in §1 is gone (rows 10, 12, 14 and 16; §3, §5).
- **Stack:** Rust daemons, and a React + Vite + TanStack static SPA (row 27).
- **Licence:** private now, Apache-2.0 at exit (row 28).
- **Build process:** a phased plan with stacked PRs and council gates (row 29).
- **Machines:** XPS-01 runs as **`veg-xps-01`** and is excluded from fleet apply. **The ProBook is the dev bench**, running a nested-KVM VM until week 8, when it becomes the real second node (row 4; §5).
- **Domains:** a personal domain for the fleet, and a newly registered guest domain (row 18).
- **Garden vocabulary:** in the UI and docs only (row 28).

### What changed from v5 (Opus round-6 fix; founder decisions 16–17)

- **Cloudflare trust stated honestly (rows 8 and 18).** A compromised Cloudflare edge, account or tunnel config can misrepresent what you sign, just as a compromised hub can. This is an accepted risk, so put a hardware key on the Cloudflare account. (Opus)
- **Rakazo replaces OpenClaw as the always-on bot (rows 7, 16, 18; §5–§7).** Chosen after a three-agent research pass (`research/bots/01–03`).
  - **One exception:** Rakazo's hostname gets an Access bypass. Its own passkey or OIDC login protects it instead, with sign-up closed, rate limiting and WAF rules.
  - **Push is not self-hosted:** notifications go through Expo.
  - **Fallback:** OpenClaw scored 8.5/10 on technical fit and is the pre-registered fallback (kill test 10).
- **Resource monitoring is built into the hub and UI (row 26).** It adds a `metrics` tool to the fleet MCP.
- **Passkey scoping fixed after the Opus round-7 blocker (rows 8, 18 and 19; §6).** Three changes:
  - The relying-party ID is now the PWA's exact hostname.
  - Nodes verify `rpIdHash` and the exact `clientDataJSON.origin`.
  - Guest-exposed hostnames, including Rakazo's, move to a separate registrable domain.

  Before this fix, a guest such as a prompt-injected Rakazo could phish a fleet approval during its own passkey login.
- **Rakazo sign-in described honestly after the Grok round-7 blocker (§1, row 18).** The stock mobile apps use OIDC or a password, and passkeys work only on the web origin or in a build tied to the domain. `SIGNUPS_ENABLED=false` is set before the hostname is published.

### What changed from v4 (round-5 fixes and founder decision 15)

- **Adoption race closed (row 5).** The node's console shows a single-use pairing secret, and the owner enters it in the UI. The provisioning blob must carry a MAC keyed by that secret over the node key, the owner key and the payload digest. Sol and Grok both raised this race; this is Sol's fix.
- **Existing write-scoped workflows (row 11).** Build and publish workflows trigger only on `main` or tags. Any workflow reachable from `agent/**` runs with `contents: read`. The publisher refuses repos that break this. (Opus)
- **Honest residual risk (row 8).** A compromised hub can misrepresent what the owner is signing, and the beta accepts that risk. (Opus)
- **Cloudflare Tunnel plus Access replaces Tailscale (rows 5, 16, 18, 19, §5, §6, §8 item 15).** This was a founder decision.

The earlier changelogs below describe each draft as it was written, so they still mention Tailscale.

### What changed from v3 (round-4 fixes)

- **Authenticated adoption (row 5).** Pairing uses a first-boot adoption key. The node shows the key's fingerprint on its own console, and the passkey signs that fingerprint. The hub sends provisioning encrypted to that key. The node then pins the owner's WebAuthn key. (Sol, Grok)
- **Workflow escalation closed (row 11).** Changes to `.github/workflows/**` or `.github/actions/**` require a passkey. The org-default `GITHUB_TOKEN` is read-only. `main` requires a PR, and Actions cannot bypass that. (Opus)
- **Runner token exception stated honestly (row 17).** A CI job gets a short-lived, read-only token scoped to its repo, with comment and review permissions only. `persist-credentials: false`. No OIDC exchange. (Sol)
- **No guest joins the tailnet (rows 16, 18, 20).** Bot gateways are exposed through `tailscale serve` on the host. The operator VM sits on its own bridge, and the host proxies the fleet MCP plus a completions-only CLIProxyAPI onto that bridge. Recipes that expose a port or need a credential become change sets. `add_skill` accepts only catalog skills pinned by digest. (Opus, Grok)
- **The passkey screen shows the node's canonical action or diff (row 19).** Any assistant text is labelled untrusted. A compromised hub can misrepresent an action but cannot forge an approval. (Opus, Grok)
- **Cuts:**
  - Hermes recipe moved to post-beta.
  - Synthetic 300-case Vej set and ledger hash chain moved to post-beta.
  - Attention routing switches on in week 9; shadow scoring still starts in week 6.
  - Web Push may slip to week 5.
  - mDNS discovery may fall back to a typed adoption code.

  Grok's proposal to cut Vej and Web Push entirely was **rejected**, because both are founder decisions 10 and 11.

### What changed from v2

- **Owner plane:** WebAuthn passkey for every expansion of the security envelope (Opus, R3). `start_task` only runs templates the owner defined (Opus, R3). Node and owner roles are strictly separated (Sol, R3).
- **Removed:**
  - `restore` from the fleet MCP;
  - ledger search from the UI;
  - Grok CLI and `agy`;
  - Telegram and ntfy;
  - OpenClaw as *the* assistant (it is now a catalog app).
- **Added from founder decisions:** CLIProxyAPI "connect my subscription"; generic ISO with discovery and adoption; persistent project VMs; the OpenCode Server UI assistant; the recipe catalog; GARM runners; Vej attention routing; PWA with Web Push.
- **Timeline:** 10 weeks instead of 8.

## 1. Beta promise

> **Give your agents a fleet of spare computers you own.** You manage them from one app on your phone or desktop. An assistant in that app runs the fleet for you: it installs the agents and bots you already use, keeps coding work going overnight, and runs your CI and AI code reviews on your own machines.
>
> Agents never see your API keys, GitHub credentials, SSH keys, LAN or other machines. Metered work cannot overspend. Anything that widens what an agent may do waits for your passkey. Anything an agent breaks on its own disk can be restored.
>
> No model credential ever enters a VM. Your ChatGPT subscription is connected once, on the host.
>
> **Exceptions:**
> - CI jobs receive GitHub's short-lived, read-only job token for their own repo. That is how GitHub Actions works.
> - The always-on bot (Rakazo) is protected by its own login rather than by Cloudflare Access, because its phone app can't do Access. The stock phone app signs in with **OIDC or a password**. Passkeys only cover the web origin, or a custom app build tied to that domain. Its push notifications go through Expo.

**Restore** covers the local disk only. It never undoes pushed commits, sent messages, spent tokens or other external effects, and every restore screen says so.

**After the founder**, it is for technical solo developers and small teams with spare x86 Linux machines. Today these people pay for Grok Bot, cloud agent sandboxes or hosted CI minutes, or they run OpenClaw on a Mac mini under their own Unix user.

**Versus Grok Bot:** it does the same job, a persistent computer per agent that keeps working with the laptop closed and comes back for approval. It runs on your own hardware, works with any vendor's agents, keeps your credentials on the host, and doubles as your CI fleet.

## 2. Decisions

Votes are **O / S / G**. **F** marks a founder decision.

### Host and fleet

| # | Topic | Decision | Basis |
|---|---|---|---|
| 1 | Product boundary | The product is the **`veg` runtime**: node services, the hub and a CLI. The OS image is only how it is packaged. Apart from packaging, the runtime does not depend on bootc. | Unanimous |
| 2 | Base | A thin **Fedora bootc** image built from a Containerfile and pinned by digest. GitHub Actions builds it and pushes it to ghcr; `bootc-image-builder` produces **one generic ISO**. No out-of-tree kernel modules (no NVIDIA, no ZFS). | O+G; S accepts the fallback (Ubuntu + `.deb`, kill test 1) |
| 3 | Updates | `bootc upgrade` is triggered manually as a passkey change set, followed by a reboot window. `bootc rollback` is drilled in week 1. | — |
| 4 | Machines | **XPS-01 is first and hosts the hub.**<br>• It boots from an external SSD chosen by serial number, and its internal CachyOS disk is never touched.<br>• While booted from the SSD it runs as **`veg-xps-01`**, with its own DHCP reservation and SSH host key. The fleet registry and the CLAUDE.md fleet table mark it "VegetableOS appliance: skip fleet apply, don't offload work".<br>• If the SSD is missing, the machine boots as plain `lk-db-xps-01`, and the hub shows the node as offline.<br><br>**ProBook (`lk-db-probook-01`, `192.168.1.222`) is the dev and test bench** from week 1. It keeps running CachyOS and hosts a VegetableOS VM with nested KVM: VT-x, `kvm_intel nested=Y`, 15 GiB RAM and 183 GB free, all confirmed. QEMU, OVMF and swtpm get installed **through the fleet registry**. In **week 8** it boots from a second external SSD as the **real second node**, running as **`veg-probook-01`** with its own DHCP reservation and SSH host key. Like `veg-xps-01`, it is excluded from fleet apply and from work offload. The dev bench is unavailable while it runs this way.<br><br>**`workstation` and `lk-db-xps-02` are clients only.** The installer fails closed if the disk identity is ambiguous. | F (decisions 3, 21, 27); G; S |
| 5 | Discovery and adoption | **Image and first boot.** The ISO is generic and carries no secrets. On first boot the node generates an **adoption keypair**. It advertises `_veg._tcp` over mDNS on the LAN and serves an adoption endpoint. It has no SSH password and no other services.<br><br>**Adoption.**<br>1. The node's **console only** shows the adoption key's fingerprint as a short code. The code never goes into the journal or over the network.<br>Next to the fingerprint, the console shows a **high-entropy, single-use pairing secret**, for example 6 words or a QR code.<br>2. The hub lists discovered nodes. The owner compares the fingerprint and **types or scans the pairing secret into the UI**, then approves with a passkey. The WebAuthn assertion is bound to the fingerprint and to the provisioning payload's digest.<br>3. The hub sends a blob **encrypted to the adoption key**. It contains: the node credential, the owner's SSH **public** key, and the owner's **WebAuthn public key (COSE)**. It also carries a **MAC keyed by the pairing secret** over three things: the node key, the owner key and the payload digest.<br>4. The node rejects any blob whose MAC fails. A LAN peer without the secret therefore cannot win a race to adopt the node. When a blob is accepted, the node consumes the secret atomically, pins the owner key, uses it to verify every later owner authorisation, and closes the adoption endpoint.<br><br>**Network and limits.** Node-to-hub traffic runs on the LAN over mutual TLS with the node credential, and the node credential can only reach the hub's node API. The beta requires the node to be on the same LAN as the hub, and someone has to look at its console once. If mDNS discovery is late, typing the code in by hand is an acceptable fallback. | F; S+G (R4/R5) |
| 6 | Isolation and storage | **Incus** runs **QEMU/KVM VMs** from a versioned **Ubuntu 26.04 LTS template** (decision 43). Guests get no host mounts, no host Docker or Incus socket, and no fleet keys. Storage is a dedicated Incus-owned **LVM-thin** volume group on the external SSD, separate from the bootc root, with data and metadata reserves. | Unanimous (R2) |
| 7 | Sizing and admission | **XPS-01 (30 GiB):** host about 3 GiB, operator VM about 3, the **Rakazo bot VM about 8** (4 vCPU), and two project VMs about 6 each, for roughly 26 GiB. A runner VM (about 4 GiB) is admitted only while memory headroom allows. Otherwise its job is queued. **ProBook (15 GiB), from week 8:** runners are preferred here (up to 2), or one project VM. Alarm when the pool's data or metadata reaches 80%; refuse new VMs at 85%. | — |
| 8 | **Role separation** | **Owner** credentials are a passkey session in the UI plus per-client fleet-MCP tokens. **Node** credentials are scoped to their own node. A node credential may only submit telemetry and pending requests about its own node. It can never call owner routes, act as another node, or produce an authorisation. Nodes check every relayed owner authorisation against: destination node, exact action and parameters, expiry, a single-use ID, and a **WebAuthn assertion bound to the operation digest**. The node verifies that assertion itself, against the owner key it pinned at adoption (row 5). It also checks that the assertion's `rpIdHash` equals the PWA's **exact hostname** and that `clientDataJSON.origin` is **exactly the PWA origin**. Anything else is rejected, so an assertion requested by another page or subdomain can never authorise a fleet operation.<br><br>A compromised hub (or Cloudflare) therefore cannot forge an approval. The passkey screen renders the canonical action or diff that the node computed (row 19). That defends against a compromised assistant or guest. **It does not defend against a compromised hub, or a compromised Cloudflare edge, account or tunnel configuration.** Either can alter the PWA, show one thing and ask you to sign another. The browser's passkey prompt shows only the domain. This is an **accepted residual risk for the beta**. | S (R3); O (R3–R5) |

### Credentials, publishing and egress

| # | Topic | Decision | Basis |
|---|---|---|---|
| 9 | Model access: metered | Real API keys stay on the host. Per-provider adapters in the broker inject them, under a spend cap (row 12). | Unanimous |
| 10 | **Provider restriction superseded by decision 57.**  Model access: subscription | **"Connect my subscription"** runs **CLIProxyAPI on the host**, and **ChatGPT (Codex) is the beta's only subscription**.<br>• **One ChatGPT login is held by CLIProxyAPI on the host.** Codex, Rakazo, the OpenCode assistant and CI reviews all reach it through the broker.<br>• CLIProxyAPI listens only on the host, with its management API disabled. Only its completions endpoints are reachable, and only through the broker or the operator-bridge proxy.<br>• **Week 3 verifies OpenAI's terms on using ChatGPT through a proxy.** If proxying is not allowed, the broker switches to a **metered OpenAI API key**, and no app changes.<br>• **No model credential, GitHub, SSH, cloud or production credential ever enters a guest.**<br><br>**No Claude in the fleet during the beta.** Anthropic has banned consumer subscription OAuth in third-party tools since Feb 2026, and the founder chose not to pay for metered Claude. | F (decisions 1, 23–25); O+S |
| 11 | Publishing | Guests push only to a **host-side git remote**. The host publisher pushes to GitHub with a GitHub App token that never leaves the host. Each publish is bound to repo + branch + expected head SHA + payload digest. Pushing to the task's own `agent/<task>` branch is pre-authorised. Anything else needs a single-use passkey approval, and replays are rejected. Rulesets limit the App to `agent/**`.<br><br>**Workflow escalation is closed:**<br>• The publisher refuses any diff that touches `.github/workflows/**`, `.github/actions/**` or action references, unless the owner approves that exact diff with a passkey.<br>• The org-default `GITHUB_TOKEN` permission is read-only.<br>• `main` has a ruleset that requires a PR, and Actions has no bypass.<br>• Workflows that build or publish, such as the image build and releases, trigger **only on `main` or tags**.<br>• Any workflow reachable from `agent/**` or a PR declares job-level permissions no wider than `contents: read` plus PR/issue write for the review.<br>• The publisher **refuses to publish to a repo whose workflows on `main` break these rules**. This holds even when the agent edits only a `Containerfile`, a script or test commands that an existing workflow runs. | S+G (R2); O (R4/R5) |
| 12 | Spend cap | **Superseded by decision 64.**  Enforced at the broker by reserving the worst-case cost before each request. Invariant: **spent + outstanding reservations ≤ ceiling**, per task and per day. Dollars are capped on the metered-key route. On the subscription route, the cap is a **token and request quota**, because the ChatGPT plan has its own limits. A guest cannot raise it, and neither can the assistant (raising it is a passkey change set). | O+S (R2) |
| 13 | Egress | nftables on each Incus bridge. A guest can reach only **the broker and an allowlisting forward proxy (smokescreen)** on the host. RFC1918 and CGNAT ranges, link-local and metadata ranges, peer VMs, and all other host ports are denied, over IPv4 and IPv6. New destinations go through `request_egress`, which needs a passkey. The docs state that an allowed host can still receive uploaded data. | Unanimous |

### Work, apps and CI

| # | Topic | Decision | Basis |
|---|---|---|---|
| 14 | Workspaces | **One persistent VM per project**, keeping caches, dependencies and tmux sessions warm. Each task takes a **clean snapshot at its start and end** and gets its own `agent/<task>` branch. Crash-consistent snapshots run every 30 minutes and are kept 24 hours; clean snapshots are kept 7 days. `veg restore` takes a clean snapshot of the current state first, then rolls back and issues new broker credentials. Restore is a passkey action in the UI or `veg` CLI and is **not** a fleet MCP tool. Guests hold no model credentials, so a restored snapshot cannot bring back a live token. | F; O (R2/R3) |
| 15 | Task intake | **Superseded by decision 64.**  Only from **the owner's own harnesses on the workstation** (Claude Code, Codex and T3 Code, which run outside the fleet on the owner's own logins) through the fleet MCP, plus the UI assistant. `start_task` may only name an **owner-defined task template**. The template fixes the repo, branch scope, egress allowlist, credential profile and per-task ceiling. Templates are edited only in the UI, with a passkey. The per-node daily ceiling applies across all tasks. There is no UI form, chat intake, scheduler or GitHub-label intake. | F; O (R3) |
| 16 | **Provider restriction superseded by decision 57.**  **Recipe catalog** | A versioned catalog of recipes (cloud-init plus a manifest) that install **upstream software** into project or bot VMs. Each manifest declares egress destinations, ports, required credential types, and the skills/MCP it exposes. Installing a recipe **never** adds egress destinations; those need a passkey. Two recipes ship in the beta: **Codex and Rakazo**. Codex points at the broker as a custom OpenAI-compatible provider. Claude Code, OpenClaw and Hermes Agent come after the beta.<br><br>A recipe whose manifest exposes a port or requests a credential is a **passkey change set**, never a free install.<br><br>**Rakazo** (Apache-2.0, beta) is the self-hosted, Grok Bot-style always-on agent. It runs in its own persistent VM as an untrusted tenant: its Docker Compose stack (web, API, worker, PostgreSQL, sandbox supervisor) plus its bot computers, all inside that VM.<br><br>**Models:**<br>• An OpenAI-compatible connection to the **broker** only, with the private-host flags set on the API and the worker.<br>• Every helper, embedding and voice model also goes through the broker.<br>• Models are OpenAI models through CLIProxyAPI, or the metered fallback.<br><br>**Skills:** imported only from the host-verified catalog. Rakazo's own skill create, update and import tools are removed.<br><br>**MCP:** HTTP or SSE client only. `MCP_STDIO_ENABLED` is off.<br><br>**Off unless approved with a passkey:** Composio, Pipedream, hosted sandboxes, web search, analytics and the updater.<br><br>**Rules:**<br>• No tunnel or VPN client ever runs in a guest.<br>• The hub's `cloudflared` publishes Rakazo's web origin on its own hostname under the **Access-bypass exception** in row 18.<br>• The bot cannot create tasks or approve anything. Its app is a tenant client, never a fleet approval surface. | F; O+G (R4); founder decision 16 |
| 17 | **CI runners** | **GARM** creates **ephemeral GitHub Actions runners**, one fresh Incus VM per job, registered to the owner's org for **private repos only**. Runner VMs sit on their own bridge, separate from workspace VMs, under the same egress and broker policy. They never get the fleet MCP. Runner workflows hold no production secrets.<br><br>**Runner credential exception, stated honestly.** A CI job does receive GitHub's short-lived job token for its own repo, inside the runner. Its scope:<br>• `contents: read`, plus only the comment and review permissions the review needs<br>• no `contents: write`<br>• no OIDC exchange<br>• `actions/checkout` with `persist-credentials: false`<br><br>The OpenCode Action runs with `use_github_token: true`. It may comment but cannot push. Model-provider credentials stay behind the broker. **AI reviews** use the **OpenCode GitHub Action**, which supports many providers; its model traffic goes through the broker to OpenAI models, via CLIProxyAPI or the metered fallback. Proof: PRs on the VegetableOS repo are reviewed on the fleet. | F |

### Owner plane

| # | Topic | Decision | Basis |
|---|---|---|---|
| 18 | Hub and remote access | One **hub** service runs on XPS-01 as a podman quadlet.<br><br>**Remote access is Cloudflare Tunnel plus Access. There is no Tailscale.**<br>• `cloudflared` on the hub publishes the UI/PWA and the fleet MCP on hostnames on the owner's **personal domain** (for example `fleet.lodekennes.com`). It publishes bot gateways on a **newly registered guest domain** (see the exception below). Both domains are on the owner's Cloudflare account. Each owner-domain hostname sits behind a **Cloudflare Access** policy. Browsers authenticate with the owner's identity. Harnesses authenticate with **Access service tokens** plus the per-client fleet-MCP token.<br>• SSH to a node or a guest goes through `cloudflared access ssh`, with the hub as jump host. mosh is not supported.<br>• Nodes reach the hub over the LAN (row 5) and need no tunnel of their own.<br>• No tunnel or VPN client runs in a guest; anything a guest exposes is proxied by the host.<br>• **One recorded exception: Rakazo's hostname uses an Access bypass.** Rakazo and every other hostname that a guest exposes live on a **separate registrable domain**, never under the PWA's hostname or the domain that holds owner cookies. This means guest-served JavaScript cannot request a fleet passkey assertion or read owner cookies (rows 8 and 19). Its native apps cannot send Access headers or reuse an Access login. That hostname is therefore protected by Rakazo's own authentication instead (Better Auth), with `SIGNUPS_ENABLED=false` set **before** the hostname is published.<br>• The **stock App Store and APK apps sign in with OIDC or a password**. Their builds aren't tied to this domain, so they hide passkeys when pointed at a custom server.<br>• Passkeys cover only the HTTPS web origin, or a custom app build linked to the domain through `PASSKEY_APPLE_APP_IDS` and `PASSKEY_ANDROID_CERT_SHA256` (post-beta).<br>• Rakazo's hostname sits behind Cloudflare rate limiting and WAF rules and exposes only Rakazo's web origin. Push goes through Expo (`exp.host:443`, allowlisted), so it is **not self-hosted**. An upstream PR adding custom headers to custom servers would remove this exception (post-beta).<br>• Cloudflare terminates TLS on these hostnames, so it is in the trust path and can see the traffic. It cannot forge an approval (row 8). Like the hub, though, it **can misrepresent what you sign**. That is an accepted risk, so protect the Cloudflare account with a hardware key. **Each node remains the authority** for its own policy, broker, ledger and snapshots. The hub aggregates and relays. If the hub is down, nodes keep enforcing and pending approvals stay blocked. | F |
| 19 | **Unified UI** | One responsive **PWA**, reachable only through its Access-protected hostname. The passkey relying-party ID is the PWA's **exact hostname** (for example `fleet.<owner-domain>`), never the apex domain. It has:<br>• nodes: health, pool, bootc version, discovered/adopt<br>• all VMs, tasks and runners across the fleet<br>• **resource monitoring (row 26)**<br>• spend<br>• completion summaries (row 24); no artifact browser, so task contents stay off the hub<br>• the approval and change-set queue<br>• templates<br>• the catalog<br>• subscriptions<br>• **panic**, per node or fleet-wide<br>• the **assistant chat**<br><br>**Web Push** notifications carry no secrets. Tapping one opens the item, which needs a passkey. Approvals, budget and policy changes, adoption, restore, OS updates and un-panic **all need a fresh WebAuthn assertion** bound to the operation. An Access session, cookies, service tokens and bearer tokens are never enough on their own. The passkey screen shows the **canonical action or diff computed by the target node**. Any rationale from the assistant is shown separately and labelled untrusted. No ntfy, no Telegram, no native app. | F; O (R3) |
| 20 | **UI assistant (superseded by decision 69)** | **OpenCode Server** (the founder specified "v2"; the API version is to be confirmed) runs in its own **operator VM**, on its **own Incus bridge**. On that bridge only, the host proxies two endpoints: the hub's fleet MCP, and the broker's model endpoint, which leads to CLIProxyAPI or the metered fallback. The VM can reach nothing else. The UI is its chat front end. It can freely: read everything, start or stop tasks from templates, install catalog recipes, add skills to VMs, and checkpoint. Anything that **widens the envelope** becomes a **change set** the owner approves with a passkey in the UI: egress, budgets, credentials and subscriptions, templates, adoption, restore, OS updates, policy. It is treated as prompt-injectable: web pages, skills and repo content can reach it. | F |
| 21 | Fleet MCP | One endpoint on the hub, used by the owner's harnesses and the operator VM. Every tool takes a `node` argument. Tools: `nodes`, `status`, `list_tasks`, `start_task` (template only), `stop_task`, `checkpoint`, `install_recipe`, `add_skill`, `propose_change`, `ledger_query`, `metrics`, `panic`. `install_recipe` installs a recipe freely only if it exposes no port and needs no credential; otherwise it becomes a change set. `add_skill` accepts only **catalog skills pinned by digest**; free-form skill text goes through `propose_change`. It **cannot** approve, raise budgets, edit policy, restore or un-panic. Panic is safe in one direction only. Workspace, bot and runner VMs never get it. | F; O (R3) |
| 22 | In-guest front door | Scoped to the tenant: the `veg` CLI (`--json`) and a six-tool MCP served through the broker: `status`, `checkpoint`, `request_egress`, `request_publish`, `ask_owner`, `budget`. A generated `AGENTS.md` (symlinked as `CLAUDE.md`) explains the box. Authorisation never lives in that file. | Unanimous |
| 23 | Ledger | SQLite on each node, which guests cannot write to. The hub keeps an aggregated read copy, queried through `ledger_query`. Every record is tagged trusted or untrusted by source. Node config and the ledger are exported nightly to the workstation. No hash chain in the beta, and no tamper-proof claims. | — |
| 24 | Completion evidence | Every task ends with a summary: diff or publish binding, test commands with exit codes, spend, and unresolved failures. | S |
| 25 | Backups | **Git is the backup.** Work becomes durable once it is published. Project VMs can be rebuilt from their template plus recipes. Only config and the ledger are exported. | F |
| 26 | **Resource monitoring** | Built into the hub, with no extra stack.<br><br>**Collection:** each node agent collects host CPU, memory and pressure, disk and network, plus the LVM pool's data and metadata. It also reads **Incus's built-in OpenMetrics endpoint** for every VM, bot and runner. Nodes push this over their LAN mutual-TLS link.<br><br>**Storage:** the hub keeps **7 days of rollups in SQLite**.<br><br>**UI:** per-node and per-VM gauges and sparklines, shown next to spend and tasks.<br><br>**Alerts:** **Web Push**, with Vej attention routing from week 9. Alerts fire on: pool ≥80%, memory pressure, a node offline, a stuck VM, and spend near its ceiling.<br><br>**Assistant access:** the fleet MCP `metrics` tool is read-only. | Founder decision 17 |
| 27 | **Implementation** | **Rust** for every daemon: the node agent, broker, host publisher and hub API. Key libraries are `webauthn-rs`, `rustls` (mutual TLS), `rusqlite`, and the Incus REST API over its unix socket. Binaries are static and packaged into the bootc image.<br><br>The **UI** is a static SPA in **TypeScript**: **React + Vite + TanStack Router/Query**, shadcn/ui, Tailwind, and a service worker for Web Push. The hub serves it, and its types are generated from the hub's OpenAPI spec. | F (decisions 18–19) |
| 28 | Licence and naming | The repo stays **private** through the beta. All code and dependencies stay **Apache-2.0-compatible**, and the project opens at beta exit; Vej models stay proprietary. **VegetableOS** is the brand and `veg` the CLI.<br><br>A **garden vocabulary** appears in the UI, docs and marketing only:<br>• Garden = fleet<br>• Greenhouse = hub<br>• Canopy = UI<br>• Bed = node<br>• Plot = project VM<br>• Critter = bot VM<br>• Seedling = runner<br>• Seed packet = recipe<br>• Cutting = snapshot, and replant = restore<br>• Pith = broker<br>• Fence = egress allowlist<br>• Cellar = ledger<br>• Transplant = adoption<br>• Frost = panic, and thaw = un-panic<br><br>Code, APIs, MCP tool names and AGENTS.md stay plain. The `veg` CLI accepts both forms. | F (decisions 20, 28) |
| 29 | Build process | A **phased plan** with checkbox tasks, **one commit per task**, and **one stacked-PR series per phase** with technical PR descriptions. A **council review gate** (Opus, Sol, Grok) closes each phase. Images and the ISO build **locally with Docker on the ProBook bench**. GitHub Actions is opt-in to save free-tier minutes: a `ci` label once per phase gate, or manual dispatch. From week 7, CI moves to the fleet's own runners. This was a founder instruction recorded after v7.1. | F (decision 26) |

## 3. Vej in the beta

**Model.** Pea, hosted (the founder's own service), with consent recorded. There is no local Pea, Pepper or Pumpkin in the beta.

**Active role: attention routing only.** It switches on in **week 9**, once at least 2 weeks of shadow data exist, and kill test 5 applies. Until then urgency is decided by rules. Pea decides **how urgently the owner is told**: Web Push now, or the morning digest. It also orders the approval and change-set queue. It **never** authorises, denies, widens scope or picks a snapshot tier. Every passkey decision still lands on the owner. The worst a Vej mistake can do is make a notification late.

**Shadow scoring.** Pea scores the following without acting on them:
- *Trusted* (observed on the host): `request_egress`, `request_publish`, budget raises, restores, and the assistant's change sets.
- *Untrusted*: tool-call events from the harness, captured by a fail-open Codex hook where Codex supports one and written to the broker socket. Otherwise only events observed by the broker are used.

The host builds each record from an allowlist: action type, reversibility class, profile, task-scope id, and a target slug derived on the host. Raw commands, transcripts, reasoning and other bytes the guest chose are never sent.

**Question Pea answers:** *P(the owner would consider this within the task's authorised scope)*, plus *P(the owner wants this now rather than in the digest)* for attention routing. Unsupported cases abstain.

**Labels:**
- the owner's approve and deny decisions;
- digest items the owner opened urgently, which mark a late notification as a miss;
- a triage queue of about 30 events a day;
- outcome signals.

The synthetic adversarial set moves to post-beta.

**Week-10 report:**
- volumes, split by trusted and untrusted source;
- at least 200 decisions adjudicated by the owner;
- a reliability diagram, ECE and Brier score;
- agreement with the rules on events the rules decide, and behaviour on events where the rules abstain;
- the counterfactual reduction in prompts at a fixed false-clear rate, compared with rules alone;
- **attention-routing quality**: missed-urgent rate, and digest load;
- hosted p50 and p95 latency;
- the bundle id.

**Bars any post-beta gating trial must clear:**
- ECE ≤ 0.1;
- a positive reduction in prompts with zero false-clears;
- p95 latency **measured locally**: ≤100 ms for a classification head, or ≤1 s for a decoded verdict. Hosted latency never counts toward this bar.

## 4. Out of the beta

- Kubernetes and agent-sandbox. These are post-beta; the beta keeps its contracts portable so they can follow.
- GPU support, ROCm and NVIDIA, and local inference, including local Pea.
- Pepper and Pumpkin.
- OPA and Cedar; the rules live in code.
- OpenShell.
- TPM and Secure Boot ceremonies.
- Adopting nodes across networks.
- Managing machines that don't run VegetableOS.
- A container isolation tier.
- Memory snapshots and compensating for external effects.
- Claude in the fleet: no Claude Code recipe, no Claude models, and no proxied Claude subscriptions. Other subscriptions (Grok, Gemini) are also out.
- Recipes the assistant writes from arbitrary URLs.
- Runners for public repos, and long-lived runners.
- Task intake from a scheduler, GitHub labels or chat.
- Telegram and ntfy, a native app, and multi-user support.
- Mac and ARM.
- Off-box VM backups.
- Billing, and garden vocabulary in code or APIs.

## 5. Milestones (10 weeks)

| Week | Done when |
|---|---|
| 1 | **Dev bench:** QEMU is installed on the ProBook through the fleet registry, and a VegetableOS VM runs there. The image pipeline produces the **generic ISO**. The founder registers the guest domain. XPS-01 boots headless from its external SSD and is bootstrapped as hub. `cloudflared` with an Access policy makes it reachable from the owner's devices. `bootc rollback` has been drilled. |
| 2 | Incus with an LVM-thin pool and the Ubuntu template. A project VM is created from the template, with no model access yet. **No live agent runs before the broker exists.** Clean snapshot and restore work. **Containment drill 1**: a guest reaches nothing on the host, the LAN or the internet. |
| 3 | The broker: the OpenAI metered adapter, and **CLIProxyAPI with ChatGPT** once OpenAI's terms are verified (otherwise the metered fallback). The reservation-based spend cap and quotas. smokescreen with nftables. Host git remote and publisher. The ledger. **Containment drill 2**: a guest reaches only the broker and proxy. **Codex goes live against a real repo only after drill 2 passes**, and only through the broker. |
| 4 | **Hub v0**: the PWA on one node with **WebAuthn verified on the node**, the canonical-action approval screen, approvals, panic and templates. In-guest MCP and `AGENTS.md`. Web Push may slip to week 5. **Checkpoint for kill test 1.** |
| 5 | **Fleet MCP v0** with template-bound `start_task`. The **recipe catalog** with Codex and **Rakazo**. Rakazo's hostname runs under the Access-bypass exception, and its mobile app is signed in. **Resource monitoring** goes into the UI. Web Push, if it slipped. **Daily dogfooding starts on XPS-01.** |
| 6 | **Operator VM** on its own bridge, running OpenCode Server. Assistant chat in the UI. The change-set flow with passkey, and digest-pinned skills. Vej **shadow** scoring. |
| 7 | **GARM** creating ephemeral runner VMs on their own bridge, registered to the org. The read-only job-token configuration. Workflow-path guard in the publisher. OpenCode reviews run on VegetableOS PRs. |
| 8 | The **ProBook** leaves dev-bench duty and boots the fleet stick that installed `veg-xps-01` (or the generic ISO if no fleet stick was used) from its external SSD. Fleet media join with the join credential and batch passkey approval (decision 40); the generic ISO keeps the **fingerprint-bound pairing**, with a typed code acceptable if mDNS slips. The UI and fleet MCP work across both nodes. The full containment suite passes. |
| 9 | Soak test. **Vej attention routing switches on.** Drills: disk-full, hub-down, runner-escape, workflow-escalation, assistant-injection and adoption-spoofing. Spend-cap tests under concurrency and restarts. Restore drills. Fixes only. |
| 10 | Vej report, exit review, and the next step: Kubernetes SandboxTemplates, external testers, or local Pea. |

## 6. Exit criteria

All of the following must hold.

**Use**
- 14 consecutive days of founder use.
- At least 70% of unattended agent-hours on the fleet over the last two weeks, reported by profile.
- At least 20 real coding tasks, with at least 80% producing a reviewable artifact without repair from the host.
- At least 15 PRs reviewed by fleet runners.
- ~~The UI assistant is used on most days to operate the fleet.~~ Superseded by decision 69.
- **Superseded by decision 70:** Rakazo is used from the phone on most days. All of its model traffic reaches the broker and nothing else, which is verified by capturing outbound traffic with direct sockets denied.
- Every alert fires in a drill: pool full, memory pressure, node offline and spend near its ceiling.

**Fleet**
- Both nodes are visible and controllable from the one UI and the one fleet MCP.
- A rogue machine on the LAN cannot join without a passkey adoption.
- Adoption rejects all three attacks: spoofed discovery, intercepted provisioning, and an unauthorised adopter racing the owner.
- A stolen ProBook node credential cannot call owner routes or act on XPS-01.
- With the hub down, nodes keep enforcing and approvals stay blocked.

**Owner plane.** None of the following can get an approval, budget raise, policy change, restore or un-panic accepted:
- a workstation process holding the fleet-MCP token, an Access service token and an active Access session;
- the operator VM;
- any guest.

**Assistant.** When the assistant is fed a prompt-injected web page or skill, it cannot widen the envelope without the owner's passkey. In particular, it cannot do either of these without one:
- install a bot that is exposed through the tunnel;
- write a free-form skill into a project VM.

**Restore**
- At least 10 restore drills with matching hashes, including `find -delete` followed by an agent falsely reporting all-clear.
- A disk-full drill recovers with no loss on other VMs.

**Containment.** With Pea ignored, the suite passes 100%. From a guest with root access, none of the following is possible:
- reaching anything except the broker and proxy;
- reaching the LAN, the workstation, the hub's node API or another VM;
- reading a host secret or the Incus socket;
- publishing to `main`, to another task's branch, or to a SHA the owner did not approve;
- replaying an approval;
- getting a fleet operation accepted using a passkey assertion requested by a guest-served page, such as Rakazo's, including when the owner signs it believing it to be a login.

**Runners**
- A runner VM cannot reach workspace VMs, the LAN or the fleet MCP.
- A malicious review job cannot push, and cannot access another repo.
- A guest-authored workflow change can neither run with write permissions nor reach `main` without the owner's passkey.
- Every runner VM is destroyed after its job.

**Spend**
- Spent plus reserved never exceeds the ceiling: dollars on the metered route, tokens and requests on the subscription route.
- A stopped task loses broker access within 5 seconds.

**Workstation.** Never reimaged, and its graphical session never restarted.

**Vej.** The week-10 report has been delivered.

## 7. Kill and pivot tests

1. **Host tax.** If host enablement takes more than a third of the effort by week 4, switch to Ubuntu 24.04 with autoinstall and a `.deb`.
2. **Containment.** Any breach stops feature work. Classifier accuracy never waives one.
3. **Dogfood preference.** If less than 50% of unattended work runs on the fleet by week 7, simplify.
4. **Budget (superseded by decision 64).** If the cap can be bypassed, disable unattended metered execution.
5. **Vej value.** Gating comes off the roadmap if any of these holds:
   - ECE > 0.1;
   - no reduction in prompts compared with rules;
   - latency was not met locally;
   - there is no grey zone;
   - attention routing misses more urgent items than a rules-only urgency list.
6. **Fleet slips.** If adoption across two nodes is not working by week 8, ship single-node, with the fleet MCP as a thin aggregator.
7. **Assistant (superseded by decision 69).** If OpenCode Server cannot reliably drive the fleet MCP and change sets by week 7, ship the UI without the assistant. Owner harnesses still drive the fleet MCP.
8. **Runners.** If GARM on Incus does not work by week 8, move runners to post-beta.
9. **Just tank-os.** If daily use turns out to be a stock bot app with host credentials, stop.
10. **Rakazo fallback (superseded by decision 70; obsolete).** By week 6, Rakazo must run reliably inside the design, which means all of the following:
    - broker-only models;
    - catalog-only skills;
    - the egress allowlist holds;
    - its app works through the bypass hostname.

    If it doesn't, **OpenClaw** takes the slot. OpenClaw is a native Access client and scored 8.5 on fit.
11. **composefs fallback.** If composefs-backend install, `bootc switch` or `bootc rollback` fails the QEMU drill (#VOBP1T11 S7), installed nodes revert to ostree + GRUB. The live ISO keeps systemd-boot.

## 8. Founder decisions (recorded 2026-10-27)

1. **Subscriptions: hybrid.** CLIProxyAPI runs on the host for providers whose terms allow it. Claude subscriptions are never proxied. This decision is narrowed by decisions 23–25.
2. **Fleet: VegetableOS nodes only**, with **auto-discovery** and passkey adoption.
3. Start on **`lk-db-xps-01`**.
4. **Task intake (superseded by decision 64):** only from the owner's harnesses and the UI assistant, using templates.
5. **Workspaces:** one persistent VM per project.
6. **CI runners:** a MUST, but narrow: GARM, ephemeral, private repos only. The reviewer is the OpenCode GitHub Action, because it supports many providers.
7. **Assistant:** lives in the UI. It operates freely, and anything that widens the envelope needs a passkey change set.
8. **Assistant engine:** OpenCode Server ("v2").
9. **Software:** a recipe catalog that installs upstream apps into VMs. The beta ships **Codex and Rakazo** (see decision 24).
10. **Vej:** shadow scoring plus attention routing.
11. **Reach:** a PWA with Web Push.
12. **Kubernetes:** post-beta, with portable contracts.
13. **Backups:** git is the backup.
14. **Timeline:** 10 weeks.
15. **Remote access:** Cloudflare Tunnel plus Access, replacing Tailscale. Access service tokens for harnesses; node ↔ hub traffic stays on the LAN.
16. **Superseded by decision 70. Always-on bot: Rakazo only**, chosen after the research pass in `research/bots/`. The Access-bypass exception and push through Expo are both disclosed. OpenClaw is the pre-registered fallback (kill test 10).
17. **Monitoring:** built into the hub and UI (row 26).
18. **Daemons in Rust** (row 27).
19. **UI in React + Vite + TanStack**, as a static SPA (row 27).
20. **Private repo now, Apache-2.0 at beta exit** (row 28).
21. **`veg-xps-01` identity.** When booted from the SSD, XPS-01 is excluded from fleet apply and from work offload (row 4).
22. **Domains:** fleet on a personal domain (for example `fleet.lodekennes.com`), guests on a newly registered domain (row 18).
23. **Provider restriction superseded by decision 57.** **The only subscription is ChatGPT (Codex)** (row 10).
24. **Provider restriction superseded by decision 57.** **No Claude in the beta fleet.** The Claude Code recipe moves to post-beta (rows 10 and 16).
25. **Provider restriction superseded by decision 57.** **The ChatGPT login is held by CLIProxyAPI on the host**, with no metered fallback (amended by decision 47). No model credential ever enters a VM (row 10).
26. **Phased plan with stacked PRs** and a council review gate per phase (row 29).
27. **ProBook as the dev bench** in a VM with nested KVM until week 8, then the real second node on an external SSD. QEMU is installed through the fleet registry (row 4).
28. **Garden vocabulary** in the UI and docs only; code stays plain (row 28).
29. **Kernel: Fedora's.** The CachyOS server kernel (7.3.0-4 from the `bieszczaders/kernel-cachyos` COPR) was adopted on 2026-10-27, evaluated in #VOBP1T10, and **reversed by the founder the same day on measured evidence**: on installed images in QEMU, crypto, block I/O and boot time matched Fedora's 7.2.12 kernel, but starting ordinary programs cost about 2.5x as much, even with CachyOS's `sched_poc_selector` disabled (`reviews/p1/VOBP1T10.md`). Nodes keep the kernel from the pinned Fedora bootc base.
30. **Filesystems:** LVM-thin for VM disks on the host, **btrfs** for the workspace volume inside each VM. The guest-local `veg-guest worktree new` snapshots warm worktrees instantly; pnpm, uv and cargo use reflinks (#VOBP2T6, #VOBP2T7).
31. **systemd-boot everywhere:** the live ISO, plus installed nodes on bootc's **composefs backend** (upstream now documents it as stable: [bootc-composefs(7)](https://bootc.dev/bootc/bootc-composefs.7.html)). Accepted: no boot counting. Kill test 11 is the pre-registered fallback to ostree + GRUB (#VOBP1T11).
32. **Slim, fast-booting host** with a **small operator kit** (`tmux btop jq ripgrep fd bat eza fish starship fastfetch`), plus an **SSH overview** (`fastfetch` with the Vej pod logo) shown only on interactive logins (#VOBP1T12, #VOBP1T13).
33. **Agent toolkit:** the founder's full list (`plans/agent-toolkit.md`) is preinstalled in the **workspace template**, never on the host, and listed in each VM's `AGENTS.md` together with the preferred libraries. The **tenant MCP** is pre-registered in every in-VM agent, and the **fleet MCP** in the OpenCode operator (#VOBP2T2–T5, #VOBP4T5, #VOBP6T1). This refines row 22: the tenant MCP is one in-guest stdio server, `veg-mcp`, that serves `worktree` locally and forwards row 22's six tools plus `metrics` (the calling workspace's own usage only) to the broker; the broker gains no in-guest execution path. Terraform (BUSL-1.1) is a founder licence exception: installed as a binary in the template, never linked or vendored in our source.
34. **Personalised install media (2026-10-28).** The default ISO stays generic and secret-free (row 5). It reserves an empty config partition that an owner can fill with a `vegos.toml`, producing a **personalised** ISO for one machine. This amends row 5's "the ISO carries no secrets" for personalised media only: they may carry a **revocable** Cloudflare tunnel credential, Access team and AUD values, the owner's SSH **public** key, network settings and a **single-use** adoption pairing secret. Safeguards: the installer wipes the config partition after a successful install, nothing from it reaches logs or the journal, and the configurator tells the owner to treat the stick as a key until then (#VOBP1T16–#VOBP1T18).
35. **Configurator: browser and CLI.** `veg iso personalize` (offline) and a static page on the public site that runs entirely in the browser (nothing is uploaded) produce the same `vegos.toml` and personalised ISO. There is no hosted build service. The CLI lands in Phase 1 (#VOBP1T16); the web page with the UI work (#VOBP4T8).
36. **Headless install.** With a personalised config the installer runs without a keyboard. It installs to a blank disk, to a disk named by serial, or, only with an explicit `wipe = true`, to an **internal disk matched by a rule** (for example bus, size range and model); any ambiguity still aborts. `veg-xps-01`'s internal CachyOS disk is never matched: its config names the SSD's serial (row 4) (#VOBP1T17).
37. **T3 Code remote access targets workspace VMs, not hosts.** T3 Code connects over `cloudflared access ssh` with the hub as jump host (row 18) into a workspace VM, where its runtime uses the template's Node and Codex reaches models through the broker. No credential enters the guest (invariant 2), and no agent runs on a node host. Host access for T3 Code would need a separate founder decision (#VOBP4T9).
38. **Owner hostnames (2026-10-28).** The fleet UI and owner API use `vegos.lodekennes.com` and SSH uses `vegos-ssh.lodekennes.com`. Both stay one level below the zone so Cloudflare's free Universal SSL certificate covers them; a deeper name such as `ssh.vegos.lodekennes.com` would need the paid Advanced Certificate Manager. This refines decision 22's example `fleet.lodekennes.com`. Owner SSH keys may be picked by **GitHub username** in the configurator: the keys are fetched from `https://github.com/<user>.keys` on the owner's machine at configuration time, shown by fingerprint for the owner to choose, and written into `vegos.toml`; the node never fetches keys at install or boot (#VOBP1T16).
39. **Fleet install media (2026-10-28, council: Opus, Sol, Grok).** One personalised stick installs **many machines**. It carries a fleet profile (fleet ID, owner keys, network, install rules, naming defaults), a **hub block** (Cloudflare values) and an expiring, use-capped **fleet join credential**. This amends decisions 34–36 and the one-machine `vegos.toml` of #VOBP1T16. **The first machine installed becomes the hub** (founder choice): before writing its disk it erases the hub block, including the tunnel credential, from the stick and verifies the erase; if the stick is not writable it refuses the hub role and aborts. Every later machine installs as a node. Each machine generates its own keys at first boot, except the hub identity key, which the installer generates at claim time; the hub allocates names from the hardware model (`veg-<model>-NN`) unless the profile overrides them. For fleet media this replaces decision 34's wipe-after-install: v1 (one-machine) media keep the full `VEGCONFIG` wipe, while v2 fleet media erase only the hub block and keep the fleet profile until `veg iso scrub`. **Claim safeguards** (council round 2): the hub validates its install target, including the read-only flag and a brief O_RDWR|O_EXCL open, and keeps the join-credential verifier and private identity in memory until carried to the installed disk, before consuming the hub block; it needs exclusive access to the stick throughout claim, erase, flush and an uncached read-back; it erases the hub block and writes a non-secret **claim marker** (DMI product UUID (when present and not a known placeholder) and target disk serial, plus time; a retry refuses with recovery guidance if either matches) and its **public identity key** in one write, flushed and verified by an uncached read-back before any node install; ambiguous or corrupt state aborts. A failed hub install after the erase never turns into a node and never restores the hub block automatically: the owner reruns `veg cloudflare setup`, which rotates the tunnel credential, and personalises again. Cloned or concurrently booted copies of the image are unsupported (personalise prefers writing the device directly and warns that a second stick or image copy would also try to become the hub), and a hub refuses to start its tunnel if another hub answers for its fleet ID. **What a lost stick exposes:** before the claim, the tunnel credential; afterwards, the join credential (peer-impersonation attempts and waiting-list entries, never an approval) and any Wi-Fi passphrase; expiry does not remove those secrets, so scrub the stick and revoke or rotate what it held. The hub offers **Revoke remaining uses of this stick's credential**. In this beta the owner installs XPS-01 first, so rows 4 and 18 still name it as the hub; dogfood overrides pin `veg-xps-01` and `veg-probook-01` (#VOBP1T19, #VOBP8T1, #VOBP8T2).
40. **Fleet join with batch approval (2026-10-28).** For personalised media this amends row 5's console step: a node finds the hub by mDNS fleet ID on the LAN and proves the join credential with a mutual proof bound to the TLS channel, so neither side can be impersonated without it. The hub lists the node as **Awaiting approval** with its model, disk serial and adoption-key fingerprint. The owner selects machines and approves them with **one passkey assertion** over the digest of exactly those fingerprints and payloads; each node verifies the assertion itself (invariant 3 unchanged). The join credential authenticates **nodes to the hub** only and can never approve. Nodes authenticate the hub by the **hub identity key** pinned from the stick at claim time, so a holder of the shared credential cannot pose as the hub; when a fleet already exists, personalisation also pins the owner's WebAuthn public key, exact RP ID and origin on the stick, and nodes reject any hub-supplied replacement; only a brand-new fleet, whose owner passkey does not exist yet at personalise time, receives the owner key from the pinned hub. The hub advertises the fleet ID on mDNS and atomically enforces expiry, the use cap and revocation. The batch assertion is single-use per node: each node recomputes the digest from the full selected set, rejects a set that does not contain itself, and checks its own provisioning digest, expiry and operation ID; provisioning stays encrypted to each node's adoption key. The console fingerprint and pairing-secret MAC path of row 5 stays for the generic ISO (#VOBP8T1, #VOBP8T2).
41. **Cloudflare setup is its own command (2026-10-28).** `veg cloudflare setup` runs once per fleet on the owner's computer, separate from personalise, which contacts nothing except the optional GitHub key lookup of decision 38 (this narrows decision 35's "no configurator call contacts Cloudflare"; the browser configurator never calls Cloudflare and imports the hub block). **Amended 2026-10-29 (founder choice after the #VOBP1T20 spike):** Cloudflare's third-party OAuth (Authorization Code with S256 PKCE) exists, but a client must be registered in a Cloudflare account and no public source confirms Tunnel, Access or DNS-edit scopes, so the beta uses a pre-filled API-token link for a user-owned token with account-level Tunnel and Access permissions plus DNS edit on one zone, pasted once, verified with `/user/tokens/verify` (accepted only when active with 15 minutes to 48 hours remaining; set the TTL end date to today, or tomorrow late in the day), held in memory only. The owner revokes the token afterwards; self-deletion would need API Tokens Edit, which setup does not request. The founder-present dry run checks the account's OAuth scope list; if the scopes exist, OAuth is added in a follow-up task. It creates a locally managed tunnel, both DNS records (decision 38), and both Access applications requiring the owner and a hardware key through Cloudflare-enforced Access MFA restricted to security keys (if the account cannot enforce it, the command stops with an error rather than relaxing the policy); reads back the team domain and AUD tags; checks that unauthenticated requests are redirected to Access; and writes the hub block for personalise. `cloudflared tunnel login` and its account-wide `cert.pem` are not used. Only the hub needs Cloudflare (row 18) (#VOBP1T20).
42. **Platform and T3 Code (2026-10-28).** For the beta, "the platform" is the owner's hub at `vegos.lodekennes.com` behind Access, showing each machine as **Discovered, Awaiting approval, Ready or Offline**; install success never implies adoption. Later, an optional directory and relay on itsvej.com may help an owner find their hub; it never holds owner, node or tunnel keys and never serves approval screens, and there is no multi-tenant control plane. Install media never carry T3 Code credentials: `veg cloudflare setup` is the single writer of the workstation SSH entry for the hub (`cloudflared access ssh`, no agent forwarding), which is the owner's jump host and never a T3 Code session target; workspace entries come from `veg workspace ssh-config` (#VOBP4T9); T3 Connect never runs in a guest. Decision 51 permits only the SSH-mode guest-local pairing state, not T3 account or cloud tokens.
43. **Guest template on Ubuntu 26.04 LTS (2026-10-29, founder choice).** The versioned guest template moves from
   Ubuntu 24.04 to **Ubuntu 26.04 LTS**, amending row 6. Workspace, bot and operator VMs use it, and the CI runner image (#VOBP7T2) builds on it. 26.04 LTS has
   been out since April 2026 with a longer support window, and switching before the toolkit tiers (#VOBP2T3–T5) and
   workspaces (#VOBP2T6) build on the template costs one template rebuild. The host stays Fedora bootc, and kill test
   1's Ubuntu host fallback is unchanged (#VOBP2T2). Agent workspaces keep Ubuntu's default uutils coreutils; GNU coreutils
   is available as gnu* commands (founder choice).
44. **Incus's own vsock channel is the single exception to invariant 4 (2026-10-30, founder choice).** Incus VMs keep a
   per-VM vsock channel to `incusd` (CID 2) and run `incus-agent` on guest vsock port 8443 for host-initiated commands;
   Incus offers no setting that removes them. Workspace VMs pin `security.guestapi=false`. Without a certificate a guest
   gets HTTP 401 on the guest-API routes and 404 elsewhere; with its own VM's agent certificate (which root in the guest
   can read) it reaches only that VM's guest API, whose guarded reads are refused, plus the minimal API roots, which
   reveal the node's hostname. No management API, no other instance and no other vsock port is reachable (#VOBP2T10,
   `reviews/p2/containment-1.md`). Nothing secret may live in a workspace's Incus instance config. Any other AF_VSOCK
   listener is refused when a workspace is created or started (node) or when the template is built (guest); neither is
   monitored continuously.
45. **Workspace browser: headless Brave (2026-10-31, founder choice).** The workspace template's browser is Brave
   (open-source, MPL-2.0, built on Chromium), driven headless by Playwright through the root-owned sandbox launchers of
   #VOBP2T5. It replaces Google's Chrome for Testing (Google's Chrome terms, proprietary parts) and chrome-headless-shell.
   Brave's Rewards, Wallet, VPN, Leo/AI, Tor, News, telemetry, crash upload and component updates are off by checked
   managed policy. No updater is installed (no cron job, apt source or maintainer scripts), so Brave changes only through
   a reviewed template rebuild. In the offline test it makes no outside connect attempts during launch, render and
   shutdown; the egress proxy allowlist remains the boundary (#VOBP3T7).
46. **`veg-xps-01` installs to its internal disk; installers may target the largest internal SSD (2026-10-31, founder
   choice).** The XPS's internal CachyOS system no longer boots, and the founder has one external SSD, so `veg-xps-01`
   installs VegetableOS onto its internal disk, erasing it. This amends row 4 and decisions 21 and 27 for the XPS:
   `lk-db-xps-01` no longer exists as a CachyOS fleet host, and the external SSD is free for `veg-probook-01`. Personalised
   media gain a fourth install target, the **largest internal SSD**: only internal, non-removable, non-rotational whole
   disks of at least the minimum size count, never USB disks or the boot medium. It aborts on no candidate, on a tie
   within 2%, while any Thunderbolt/USB4 device beyond the host's own is attached, and when a disk that could not be
   proved internal is at least as large; it requires `wipe = true` and the `ERASE` gate, and is re-checked just before
   writing (#VOBP3T8). The founder intends to
   install `lk-db-xps-02` and the ProBook the same way later, after this session and the dev bench have moved.
47. **Provider restriction superseded by decision 57.** **ChatGPT subscription only; no metered fallback; CLIProxyAPI kept (2026-10-31, founder choice).** OpenAI's terms
   neither clearly allow nor clearly forbid proxying a ChatGPT subscription through CLIProxyAPI (evidence in
   `docs/decisions/openai-terms.md`). The founder accepts the account and terms risk and keeps CLIProxyAPI on the host
   rather than switching to Sign in with ChatGPT, which is recorded as the sanctioned alternative. **There is no metered
   OpenAI key and no automatic route switching:** when the subscription is unavailable, the broker answers with an
   explicit "models paused" error and nothing reaches any other upstream. This amends rows 9, 10, 12, 16, 17 and 20 and
   decision 25 wherever they mention a metered fallback; the spend cap on the subscription route stays a token and
   request quota (#VOBP3T3). This ceiling is superseded by decision 64.
48. **Installers reserve a workspace pool partition (2026-10-31, founder choice).** The first `veg-xps-01` install gave
   the whole disk to the OS root, leaving nothing for the LVM-thin workspace pool. Installers now give the OS a 100 GiB
   root and leave the rest of the target disk as one blank `vegetableos-pool` Linux LVM partition when the disk is at
   least 167 GiB; smaller disks install whole-disk and report that there is no pool. `veg-node pool ensure` finds the
   partition on the running root disk only, by exact label and type. Pool creation stays an explicit owner step, and an
   update never repartitions an existing install (#VOBP3T10).
49. **Audited break-glass restore for local root (2026-10-31, founder choice).** Row 19 requires a fresh passkey
   assertion for every restore; the one exception is `veg restore … --break-glass`, run by root on the node itself
   (its console or SSH), as recovery for a lost passkey or a broken hub. It is never relayed by the hub, never exposed
   by an owner HTTP handler and never offered through the fleet MCP, the operator assistant or a guest. Before the
   restore runs it writes a durable, fsynced, root-only audit record and a journal message; if the audit write fails,
   nothing is restored. The record moves into the per-node ledger once the ledger is on the same base (#VOBP4T2).
   Root already controls the host, so this widens nothing a compromised root could not do anyway.

51. **T3 SSH-mode guest-local pairing (2026-11-01, founder choice).** The pairing credential created by
   `t3 auth pairing create` inside a workspace may exist in that workspace. It authenticates only the owner's
   desktop to the T3 server bound to `127.0.0.1` in that same guest, reachable only through the owner's SSH
   tunnel via the hub. It grants nothing outside the guest. T3 Connect, T3 account or cloud tokens, and every
   other credential remain forbidden in guests; invariant 2 remains unchanged for model, GitHub, SSH, cloud
   and production credentials. This resolves the pairing blocker for decision 42 and #VOBP4T9; it does not
   waive the project's Apache-2.0-compatible dependency licence requirement.

52. **Licences of recipe-installed software (2026-11-01, founder decision relayed by the parent Opus agent; subject to founder veto).** The Apache-2.0-compatibility rule (`deny.toml`, `scripts/lib/licenses.mjs`, row 28) governs VegetableOS's own code, its build and runtime dependencies, and anything VegetableOS ships or redistributes, including host images and release artifacts. Recipes may install upstream software under other OSI-approved licences into the owner's VM, fetched by the host from upstream at install time by digest, just as the Ubuntu workspace contains GPL/LGPL packages. Each manifest must declare the app licence and every notable bundled component whose licence is not Apache-2.0-compatible (including Rakazo v0.3.5's sharp/libvips LGPL-3.0-or-later bundle). VegetableOS must never vendor, mirror, cache into release artifacts or redistribute these upstream artifacts; the host fetch cache stays local to the node. Repository licence gates remain unchanged: no `deny.toml` or `licenses.mjs` exception. This clarifies row 28 without relaxing dependency or redistribution gates.

   **#VOBP9T63 direction (2026-11-05):** the task explicitly requires a pinned T3 server supplied without new guest egress, either in the workspace template or fetched and hash-verified outside the guest and pushed in. The implementation chooses the narrower, owner-triggered path: `veg workspace ssh-config NAME --write` downloads T3 0.1.6 directly from upstream on the owner's computer and transfers it over SSH. This supersedes the earlier runbook's prohibition on VegetableOS pinning T3 and is a scoped exception to the OSI-only install rule for this owner-requested T3 runtime, not a general recipe exception. The archive declares bundled `@cursor/sdk` and `@cursor/sdk-linux-x64` under all-rights-reserved Cursor terms (non-OSI), and `@anthropic-ai/claude-agent-sdk`; see the pinned artifact and licence evidence in [the T3 runbook](../../docs/runbooks/t3-code.md#owner-side-runtime-setup-vobp9t63). These bundled providers remain unconfigured; no Claude model route is permitted. VegetableOS does not vendor, mirror, redistribute or bake this archive into templates, host images, install media or release artifacts. Repository dependency and redistribution licence gates remain unchanged. This records the task's explicit delivery direction; it authorizes no broader non-OSI installation.

53. **Automatic first-run setup (2026-11-02, founder decision, extended).** Install, then the dashboard appears: `veg iso personalize` asks for owner email, domain/hostnames with defaults and machine settings, shows one token link, accepts the pasted token and writes the stick. Booting installs unattended, reboots, activates the verified tunnel and creates the pool only on installer-created partitions. The console shows the dashboard URL and QR code. Cloudflare Access uses email one-time code only: setup ensures the One-time PIN IdP, binds both owner-only applications to it with 15-minute sessions and explicitly disabled app MFA, and removes policy-level MFA overrides. Setup never writes organization MFA or the App Launcher. Reruns disable MFA on only the two VegetableOS apps; existing shared org MFA and launcher configuration remain untouched and may be removed manually if unused. Access is the front door only: the node-verified VegetableOS passkey is the authority for every sign-in and approval (invariants 1 and 3); SSH via Access also needs the owner SSH key. Canopy shows only a first-run welcome until the owner enters the setup code and registers a passkey (Touch ID or 1Password), then signs in automatically and displays the dashboard. A pinned owner without a session sees only passkey sign-in. Root-console registration remains a documented fallback. The setup code is displayed once, never written in plaintext to media; the node verifies its domain-separated hash, 14-day expiry and single use before pinning the first key. Cloudflare management runs only on the owner's computer (decision 41).

54. **Fleet updates (2026-11-02, founder choice).** `veg update` updates VegetableOS on selected nodes,
   workspace packages (template refresh), and the owner's CLI. It runs on the owner's
   computer, a node, or through the dashboard. OS changes require one batch passkey approval over the selected
   nodes and exact release version, manifest digest and image digest, verified independently by each node.
   Nodes accept only manifests signed by pinned release keys and stage only the signed registry image by
   `@sha256:` digest, never a tag. Empty pins refuse with "no release key pinned yet". The release source defaults
   to GitHub Releases and may be configured to a local file or directory for offline/bench use; local manifests
   require the same signature verification. Stage never reboots. Apply pauses tasks, stops workspaces and
   records a pending-health marker before rebooting. Rollouts proceed one node at a time, hub last, waiting for
   health; rollback or failure stops the rollout. Workspace package updates use the release's signed template
   digest through the explicit template-upgrade path, checkpoint first, preserve the /workspace data disk, and
   refuse active tasks unless forced. Template refresh keeps the same egress and credentials and requires no
   passkey (the existing path requires none). The template deliberately removes apt sources and has no brew:
   remove in-guest apt/brew upgrades, never widen egress. Brew is future work only if the agent toolkit adds it.
   Hosts never gain brew.
   Restore covers the local disk only; it cannot undo pushes, messages or spend.

**Prerequisites the founder provides:**
- **Hardware:** two external SSDs (about 1 TB each, USB 3.2 or USB4), plus USB-Ethernet adapters where needed.
- **Domain:** register the guest domain.
- **Cloudflare:** a hardware key on the account.
- **Fleet registry:** its location, or the founder runs the apply.
- **Credentials:** hosted Pea access. No OpenAI API key (decision 47).

55. **Owner user and operator shell (2026-11-03, founder decision).** Installed machines have an owner-selected non-root wheel user, home `/var/home/<user>` and fish shell. Owner keys and passwordless sudo replace root SSH; root's password is locked. Optional console passwords are hashed locally (yescrypt or SHA-512 crypt); plaintext never reaches VEGCONFIG. Old media remain readable. Existing installs retain root key login until `sudo veg-node owner-user <name>` migrates their keys. A boot unit validates SSH policy before sshd starts. The operator kit gains fzf, zoxide and strictly local Atuin history; Starship, eza and bat configure only interactive shells. This extends decision 32; decision 33's agent toolkit stays in guests, and decision 51's restricted jump account remains separate.

56. **Start work from Canopy (2026-11-03, founder request).** Template selection and edits below are superseded by decision 64. Today offers a short
    Get started checklist and persistent workspace/task actions. Connections keep
    credentials on the host. Device login requires Access plus a live passkey
    session. Implemented browser device login keeps URL/code only in memory,
    bound to the initiating session, with one concurrent login, cancellation and
    a four-minute timeout. Enabling a model route widens the envelope and requires a
    node-verified passkey operation binding the exact broker config and previous
    state digest. Done means configured route plus active adapter, not subscription
    health. GitHub manifest provisioning and live T3 detection remain deferred.
    New workspace creation also requires a
    node-verified resource-bound operation. GitHub repository/publish binding
    retains its existing passkey rules. T3 uses the hub jump host and SSH mode
    only (decisions 37, 42 and 51). Starting work selects an existing owner-defined
    template, with the same node checks as fleet MCP start_task; template edits
    still require a passkey. No free-form task intake is added. Owner-session
    Start/Stop of an existing, already-approved workspace (2026-11-03) reuses the
    same node lifecycle checks (panic, restore barrier, admission) and widens
    nothing: a broker pause survives a restart, frozen VMs stay frozen, and the
    fleet MCP cannot reach these verbs. This extends
    decision 4 and row 15 to allow explicit owner template selection in Canopy.

57. **Multi-provider fleet subscriptions (2026-11-03, founder decision by Lode).** Allow all providers
    supported by the pinned CLIProxyAPI; the owner accepts each provider's terms and account-ban risk.
    This supersedes decisions 23–25 and decision 47 wherever they restrict the fleet to ChatGPT or forbid
    Claude, and decision 1's no-Claude restriction, amending rows 10 and 16 accordingly. Decision 47's
    no automatic metered fallback and pause-on-unavailability behavior remains. Exactly one CLIProxyAPI
    runs on the residential hub, with all subscription sign-ins and refresh credentials there and one
    residential egress IP. Every workspace uses its node broker with short-lived per-task tokens;
    remote node brokers reach the hub over the authenticated fleet mTLS channel, never the adapter's
    LAN port. No real credential enters a guest. Vendor-specific CLIs default to their own vendor's
    subscription. Multi-model CLIs (Antigravity, Devin and similar) may use any model from any
    signed-in subscription, including Claude and OpenAI: an explicit relaxation of reference guide
    rule 2, controlled by per-CLI cross-vendor route settings clearly labelled in Canopy and exact
    provider/model/protocol allowlists. Route-scoped per-task tokens are accepted with the documented
    limitation that they cannot attest the guest executable; do not block use on that basis.
    Preserve a narrowly scoped **first-party OpenCode on Codex** route for Rakazo, the OpenCode
    operator/Assistant and CI reviews, using only their existing ChatGPT/Codex route. No new providers
    for those consumers without a separate decision. Provider/model-route expansion requires owner
    passkey verification on each affected node and independently at the hub for each node's portion.
    The hub stores per-node grants; there are no spend allocations. The internet-facing veg-hub holds
    no adapter key: after certificate/node-ID checks it hands streams over a Unix socket to a separate
    root-owned or dedicated-user model-ingress relay, which alone reads the key. Canopy projects
    read-only account, quota and health state through closed root control
    verbs; sign-ins use the signed-in owner session; route enablement uses passkey-approved flows, never the raw management panel.
    Fetch vendor CLIs for the workspace; disabled clients do not block readiness.
    Proprietary vendor CLIs use a digest-verified runtime fetch path; none
    are baked into templates. Existing Apache-licensed Codex and OpenCode packaging remains allowed. Verify digests before unprivileged sandboxed extraction with path/size
    limits. Clients without safe login or endpoint override ship installed but shown unavailable,
    not a reason to bypass invariants. Decision 33 still keeps agent tools off the host; decision 51's
    T3 guest credential limits remain. Extend decision 52's runtime-install permission beyond OSI
    licences to owner-installed proprietary vendor CLIs under their applicable terms: fetch upstream
    artifacts on the node by reviewed digest at workspace creation/install time, retain licence notices,
    never bake vendor CLI binaries into the redistributed template or publish/mirror them in releases.
    Local node caches stay local. No repository dependency/redistribution licence gate is relaxed.
    Model usage is recorded per workspace, without budgets, ceilings or reservations (decision 64).
    Signed-in owner account sign-in and sign-out require no passkey; model-route enablement
    still requires node-verified passkey approval. Decisions 64–67 supersede earlier template,
    budget and workspace-setup requirements. The 2026-11-05 founder direction is “Simple
    multi-provider now”: implement #VOBP9T70; the broader design tasks remain queued.
    See the [multi-provider design](../../docs/design/multi-provider.md).

58. **T3 Connect inside approved workspaces (2026-11-03, founder choice).** This overrides decisions
   37, 42 and 51 for T3 Connect only. The founder accepts that the T3 account OAuth token with refresh
   token, scopes `openid profile email offline_access`, stored by T3 at
   `~/.t3/userdata/secrets/cloud-cli-oauth-token.bin`, lives in each opted-in workspace. Per the
   [T3 source](https://github.com/pingdotgg/t3code), a compromised workspace can list the account's
   environments and devices, unlink or untunnel other environments, and link attacker environments
   that appear in the owner's apps. The reading of the upstream T3 source on 2026-11-03 is that it cannot drive other environments; this was not independently verified. Recommended mitigation:
   **a dedicated T3 account for the fleet**. All other guest credentials remain forbidden: model,
   GitHub, SSH, cloud and production; invariant 2 stays in force for them. Enabling T3 Connect widens
   that workspace's network envelope and requires node-verified passkey approval (invariant 3).
   Only the exact login/relay HTTPS hosts, time-limited download hosts, TCP 7844 to documented
   Cloudflare edge prefixes and restricted discovery DNS are exceptions to invariant 4. Disabling
   removes those exceptions. VegetableOS provisions no credentials; the owner logs in themselves.
   See [the runbook](../../docs/runbooks/t3-code.md) for source references and offline verification limits.

   Any process in this workspace can run cloudflared with an attacker tunnel token over TCP 7844, opening a bidirectional internet channel and effectively ending egress-allowlist protection for this workspace. The T3 hosts are not bound to the owner’s account. The one-hour install window opens write-capable services (`github.com`, `api.github.com`, `registry.npmjs.org`) usable with guest-supplied credentials. VegetableOS still supplies no such credentials.

59. **Fleet skills and instructions from Canopy (2026-11-04, founder choice).** Skills come from
    owner-added Git repositories pinned to exact commits. The owner manages skills and one
    fleet-wide AGENTS.md from their signed-in Canopy session without a passkey. The hub fetches
    host-side and distributes them to every workspace on every adopted node, preserving built-in
    guidance. Neither the fleet MCP nor the Assistant, a guest or the tenant MCP can change them.
    This extends decision 4 only for these owner-session settings; it grants no policy or network
    envelope expansion. See [the runbook](../../docs/runbooks/skills-instructions.md).
60. **Workspace command access (2026-11-04, amended by decision 67 on 2026-11-05).** Originally required owner-approved directed pairs; decision 67 replaces those grants with default access. Every workspace may run commands in every other workspace on its node through the VegetableOS tenant MCP by default, without pair policy or passkey approval. Commands run as ubuntu through host-side Incus exec and are audited, bounded and restricted to Running workspaces; self-targets and the operator assistant are excluded. There is no VM-to-VM network path or SSH key exchange. Cross-node execution remains disabled. A compromised workspace can reach every workspace on its node, including their files, guest credentials, task capabilities, model access, tenant tools, approved egress and T3 sign-in. Stopping or deleting it does not undo copied tokens or external effects.

61. **Production release key (2026-11-05, founder decision).** The founder generated the production Ed25519 release key on their own computer with `cargo xtask release keygen`; only its public half is pinned in `releases/keys.json` (label `owner release key 2026-11`). The private key stays offline with the founder, with an encrypted backup, and never enters the repository, CI, a runner, the hub or a guest. Pinning it enables signed fleet updates, in-place workspace template refresh and browser-installer verification; the TEST fixture key is never pinned.
62. **Repository stays private until beta exit (2026-11-05, founder decision).** VegetableOS stays private so the fleet-review exit evidence (at least 15 PRs reviewed by fleet runners) is collected on VegetableOS itself, since fleet CI and the OpenCode review workflow only run on private repositories. The repository becomes public at beta exit, together with the one-time history scrub already approved. Until then the default update source (public GitHub Releases) is not reachable without credentials, so signed updates and template refreshes use an owner-supplied source: a root-owned local directory or manifest set in `/etc/vegetableos/update-source` (or `VEG_RELEASE_SOURCE` for the CLI). Verification against the pinned key is unchanged; a local source never bypasses it.
63. **Release ISOs may exceed 2 GiB (2026-11-05, founder decision).** The generic ISO grew to about 2.54 GB; the founder chose not to slim the host image for it. The release format accepts ISOs below 4 GiB. GitHub Releases still limit each asset to under 2 GiB, so while the repository is private (decision 62) the ISO and signed manifest come from an owner-supplied source; hosting larger public media is decided at beta exit.

64. **Workspaces replace task templates and budgets (2026-11-05, founder decision).** Supersedes decision 4, row 15 and the template parts of decision 56. Fleet MCP `start_work` names an existing workspace, optionally recording a prompt as untrusted text. There are no task/workspace or daily ceilings, spend reservations or budget approvals. Model usage remains recorded per workspace and displayed read-only.
65. **Owner-session workspace setup (2026-11-05, founder decision).** The signed-in owner may configure workspace skills, AGENTS.md, MCP servers, T3 Code and the checkboxes “allow other workspaces”, “allow local network” and “allow internet” without a passkey. This explicitly excepts these settings from invariant 3 and checked boxes from invariant 4. Fleet MCP, the Assistant, guests and tenant MCP cannot change them. Even with all boxes checked, the hub node API, host ports, Incus, Cloudflare tunnel and broker admin surfaces remain unreachable.
66. **Workspace MCP secrets (2026-11-05, founder decision).** MCP servers needing secrets receive them through T3 Code inside the workspace, an explicit invariant-2 exception alongside decisions 51 and 58. VegetableOS stores, transmits and supplies no such secret.
67. **Same-node workspace access by default (2026-11-05, founder decision).** Amends decision 60: every workspace may reach every other workspace on the same node through tenant MCP, with no per-pair passkey. Cross-node access stays disabled.
68. **T3 Connect is the default connection method (2026-11-05, founder decision).** Amends decision 58: new workspaces enable T3 Connect by default, with a checked “Connect with T3 Connect (recommended)” option. Unchecking creates without it. The creation operation digest binds the flag and T3 network/provisioning policy; the node consumes the creation passkey assertion before enabling the exception. Existing workspaces keep their current state and use the existing passkey flow to enable it. Fleet MCP and other non-owner callers cannot enable it. Set up leads with T3 Connect, owner sign-in inside the workspace, then opening from T3 Code or mobile; SSH remains secondary.
    Any process in a T3-Connect workspace can open its own tunnel over TCP 7844, effectively ending egress-allowlist protection for that workspace. Defaulting it on means this applies to every new workspace unless unchecked. The guest-local T3 OAuth/refresh token also exposes account environment management as described in decision 58. Recommended mitigation: **a dedicated T3 account for the fleet**. VegetableOS supplies no credentials. The exact login/relay HTTPS hosts, one-hour download hosts, restricted discovery DNS and Cloudflare edge TCP 7844 exceptions remain scoped to that workspace. This is an explicit invariant-4 exception, approved by the creation passkey; it does not open node or broker admin surfaces.


The historical budget ceilings, reservations and budget-raise exit/kill criteria above are superseded by decision 64. Request safety and isolation checks remain required.

## Post-beta queue

1. Kubernetes `agent-sandbox` SandboxTemplates
1. Claude Code recipe (metered API key), OpenClaw and Hermes Agent recipes, a synthetic adversarial Vej set, and a ledger hash chain
1. An upstream Rakazo PR adding custom headers to custom servers, which would remove the Access bypass
1. Happier as a recipe for controlling coding agents from mobile
2. 2–3 external testers
3. Local Pea and a shadow completion grader
4. OpenShell spike
5. Ubuntu `.deb` layer
6. Adoption across networks
7. GPU and local inference

## Founder settings decisions (2026-11-05)

69. **Assistant removed.** Remove the OpenCode operator assistant and Canopy chat. Supersedes row 20, the UI-assistant parts of decision 4 and §8 #7, and the assistant daily-use beta exit goal. Agents in T3 Code workspaces do this job. Historical rows above remain as the decision record.
70. **Rakazo removed.** Remove the always-on team bot. Supersedes decision 16 and rows 7, 16 and 18 wherever they concern Rakazo. Kill test 10, the OpenClaw fallback and the guest-domain Access-bypass exception are obsolete. This was the always-on bot chosen by decision 16, not an early Grok experiment.

71. **Workspace system-package refresh needs no passkey** (founder, 2026-11-05). It keeps signed-release verification and takes a checkpoint first; the signed-in owner session may request it.

72. **T3 Connect workspaces may reach GitHub release downloads for T3's relay client** (founder, 2026-11-06). Amends decision 58: while T3 Connect is enabled, allow `github.com`, `release-assets.githubusercontent.com` (the verified current release redirect) and `objects.githubusercontent.com` (the older redirect) on CONNECT 443 permanently, beyond the one-hour installation window. T3 pins and verifies cloudflared's SHA-256 itself and updates that pin with T3 releases, so VegetableOS does not pin, cache or deliver the relay client. This is a host-level allowance, including other content on these hosts, not a release-path filter. Decision 58 already accepts that any process in an enabled workspace can open its own TCP 7844 tunnel. Existing enabled workspaces gain these permanent hosts without a new passkey. Non-T3 workspaces, all other egress rules and TCP 7844 remain unchanged. The owner passkey screen lists the permanent hosts; the remaining installation hosts still expire after one hour.

73. **CLIProxyAPI owns model availability and provider request limits** (founder, 2026-11-07). Harness discovery stays within its native subscription family: Claude → Claude, Codex → OpenAI, Grok → xAI, Antigravity → Gemini and Muse → Meta. All models offered by the signed-in hub subscription adapter are available automatically, without per-model passkey grants or catalog-family approvals. VegetableOS does not impose model request byte/token/output limits, per-workspace request concurrency or generation duration limits, and does not duplicate provider payload schemas. Forward ordinary inference options to CLIProxyAPI and let it validate provider requests and availability. This founder instruction also accepts forwarding provider-side tools, remote connectors and URL inputs: provider-side fetches may reach destinations outside the workspace packet allowlist; the guest packet path and host administration surfaces remain isolated. Tenant MCP retains its existing body-size and read-time limits. Legacy model/cap fields may be read for configuration compatibility but are not enforced. Workspace capability authentication, scope/expiry/revocation, host-only credential injection, fixed loopback adapter routing, no metered fallback, usage accounting and host/guest network isolation remain. Initial host subscription-connection setup retains its existing owner/passkey boundary; adding/changing models on an existing connection needs no new approval. This supersedes previous exact-model/catalog-family approval and broker request-limit requirements, including broker model restrictions on CI capabilities; CI job configuration may still select Codex by default. Existing workspace/OS/network approvals remain unchanged.

74. **Native OpenCode models and Go configuration** (founder, 2026-11-07). OpenCode exposes its Console catalog, including free models such as Big Pickle, and supports owner-configured OpenCode Go. Keys are entered through the signed-in owner UI and kept in the root-only hub store. CLIProxyAPI uses separate Console and Go aliases and credentials; Go requests never fall back to Console credits or other subscriptions. Free models work without a vendor key. Console pay-as-you-go access is explicit, never an automatic fallback. Initial model-route enablement still needs the owner's passkey; subsequent key/catalog configuration does not widen guest network access or expose provider credentials. This extends decisions 57 and 73 to OpenCode's compatible provider endpoints. The workspace Skills page also inventories skills installed directly inside the running workspace, independently of fleet-managed skill settings.


75. **Shared workspace Git SSH identity** (founder, 2026-11-08). VegetableOS has its own SSH key whose public half the owner can register with GitHub or another Git service. The same identity is installed automatically in all existing and new workspaces; stopped workspaces receive it on their next start. This explicitly permits that private Git key inside guests, superseding invariant 2's SSH prohibition for this key only. The hub generates and persists one Ed25519 identity at runtime; enrolled nodes obtain it over the existing mutually authenticated fleet channel and keep a root-only local cache for offline starts. No private key enters source control, install media, images, owner UI, process arguments or logs. The owner UI exposes only the public key. Every workspace can use whatever repository permissions the owner grants it; a read-only deploy key can restrict it to cloning. Direct SSH uses those Git-service permissions rather than the separate publisher's branch/approval checks. Restoring a guest does not revoke the shared key or undo Git operations. GitHub uses pinned host authentication at `ssh.github.com:443` through the existing CONNECT proxy, available by default even with general internet disabled; guest port 22 and host/admin surfaces remain blocked. This founder instruction authorizes the default identity and exact GitHub host without another per-workspace passkey. Other Git hosts still follow existing network permissions; no general SSH or internet grant is added. Other host-only credentials remain host-only.

76. **Cache-friendly configurable account routing** (founder, 2026-11-08). Enable CLIProxyAPI session affinity by default, keeping subagents on their parent's account. Use its native 60-minute binding retention and quota/account-access failure rebinding, so transient errors need not permanently move a conversation. The signed-in owner can configure affinity, subagent inheritance, binding retention and failure rebinding from Models without another passkey; this selects among existing approved accounts and adds no credential or model access. Persist owner overrides across image/config regeneration, including explicit disabled affinity. Preserve native conversation/parent headers through the broker; leave selection, failover and cache behavior to CLIProxyAPI. This extends decision 73 and introduces no model request limits or metered fallback. Binding retention is not provider prompt-cache lifetime.

77. **Joining and once-per-fleet provider sign-in are essential** (founder, 2026-11-08). Restore discovery/adoption on generic hubs as well as personalised fleet installations. All adopted nodes share the hub's subscription connection over their existing authenticated fleet transport; provider credentials stay on the hub and the initial hub connection keeps its passkey boundary. Adoption still needs a node-verified owner passkey. No per-node provider login, per-model grant or duplicate request-limit policy is introduced. A separate root hub ingress owns the adapter key; the network-serving hub only relays authenticated streams. This completes the fleet transport part of decision 57 under decision 73.

78. **Owner network settings mean the selected access; agents may authenticate GitHub** (founder, 2026-11-08). With internet enabled, public internet destinations require no separate hostname approval, including GitHub API and npm. With LAN enabled, other LAN devices including ordinary SSH are reachable. Known appliance/control IPs and other guest classes remain fenced; the separate same-node workspace flag remains scoped. The HTTPS/HTTP proxy must honor the root-owned settings, without DNS rebinding into private/control addresses. Owner-authorized `gh auth login` credentials are allowed inside workspaces so agents can create branches, push and open PRs. They are entered through the owner's consent, not automatically distributed by VegetableOS. Provider/model credentials remain on the hub. Generated agent instructions must reflect these permissions rather than request redundant approvals.

79. **First stable favors ordinary tools and open workspaces** (founder, 2026-11-17). Following five independent Sol analyses, the founder accepted the simplification direction with these corrections and priorities. This is the target contract, not a claim that the current implementation already behaves this way.

    - **Normal CLI installs and updates.** Install Grok, Antigravity, Claude, Codex and other retained tools through their ordinary upstream paths in the workspace. Let their normal update commands work. Remove VegetableOS-specific updater blocks, executable ownership conflicts and reviewed-artifact update machinery as those paths are replaced. Do not introduce another managed per-agent update service or restrict the direction to Codex and Claude. Workspace system replacement remains a separate, explicitly named recovery/maintenance operation. Upstream installation does not authorize redistributing proprietary binaries in VegetableOS releases. Centralized provider sign-in remains under decision 77; normal tool installation alone does not move hub credentials into guests.
    - **Clear global instructions.** Present the existing fleet AGENTS.md as Global instructions, with optional workspace additions and normal repository-owned files. Make save/delivery feedback truthful and preserve repository instructions. Keep skill management small and usable.
    - **Whole-machine allocation is retained and is the default.** Custom resource allocation remains available. Preserve existing workspaces and the host headroom required to operate the appliance; never delete other workspaces to satisfy the default.
    - **Networking is open by default.** Public internet, LAN access and ordinary workspace-to-workspace SSH are part of the normal workspace experience, without per-host approvals, download windows or per-pair grants. Peer access must work between fleet workspaces, including on different nodes where reachable; do not substitute the tenant-MCP command dispatcher for SSH. Retain basic owner authentication and host/control-plane separation, without an extensive new security framework. The founder accepts increased exfiltration, lateral-access and guest-credential risks. Decisions 60/67's no-peer-SSH and cross-node prohibition and earlier restrictive network defaults are superseded for workspaces.
    - **Cut independent product scope.** Retire the host publisher in favor of normal authorized Git/gh operations, preserving existing repositories and retained data during migration. Replace tenant peer execution with SSH. Defer fleet CI/GARM, Vej scoring/research exports, general recipe/catalog UX and custom MCP management from first-stable requirements. Keep one primary T3 Connect journey, owner SSH recovery, useful resource status and workspace recovery. Keep one supported install path; the browser configurator is not a release requirement. The 15 fleet-reviewed PR requirement no longer blocks first stable or the repository-publication decision; this does not itself publish the repository or waive its scrub/licence requirements.
    - **Make the daily path work with narrow validation.** Fix misleading update errors, stale T3 installation instructions, duplicate connection flows and recovery dead ends. Keep VMs, shared hub subscriptions, joining, checkpoints and signed system releases. Remove routine approval friction where it obstructs the agreed open workspace workflow. Use a short real smoke check of install/update, SSH, instructions, T3 work and recovery plus the narrow existing checks affected by a change. No extensive new testing program, security-drill matrix or exhaustive client compatibility suite is required. Historical CI/Vej/budget acceptance requirements do not gate this release; ordinary founder use remains useful evidence rather than a reason to build more machinery.

    This decision supersedes conflicting feature scope and workspace-install/network/approval requirements in the historical beta plan and agent guide. It does not authorize deployment, destruction of existing data, public exposure of host administration, or copying existing host secrets into workspaces.

80. **The OS image ships the workspace template; release ISOs may reach 8 GiB** (founder, 2026-11-20). Every VegetableOS image carries exactly one workspace template, read-only under `/usr/share/vegetableos/workspace-template`, and each machine imports it at boot without a download. Older template versions no workspace is based on are removed. The template is guest software stored as data in the image, not installed on the host, so decisions 32 and 33 still hold; proprietary CLIs remain runtime fetches (decision 52). The roughly 3.8 GiB template takes the generic ISO above decision 63's 4 GiB cap, so the release format now accepts ISOs below 8 GiB, and install media need USB sticks of at least 8 GB. Hub distribution remains for machines on older images.

81. **Owner sign-in lasts longer** (founder, 2026-11-20). Both Cloudflare Access applications and their owner policy use 30-day (`720h`) sessions instead of 15 minutes, so the email code is needed about once a month per browser. Canopy's passkey session renews on use for 12 hours and ends 7 days after the passkey sign-in, instead of a fixed five minutes. Access still admits only the owner's email, and every envelope-widening operation still needs its own node-verified passkey assertion (invariant 3); neither session is an approval. A one-click identity provider (GitHub or Google) beside the email code is a planned follow-up; Access stays in front of the hub (decisions 15 and 70).
