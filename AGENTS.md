# VegetableOS: agent and contributor guide

VegetableOS gives agents a fleet of spare computers you own. The beta's source of truth is
[`research/council/beta-conclusion.md`](research/council/beta-conclusion.md), and the execution plan is
[`plans/beta-phased-plan.md`](plans/beta-phased-plan.md) (plan reference `VOB`).

## Current founder direction (2026-11-17; decision 79)

Decision 79 and the first-stable section at the top of the plan override conflicting historical rules below. These are implementation targets, not claims about deployed behavior:

- Use ordinary workspace CLI installs and native updates. Remove custom updater blocks and competing executable ownership; do not build another managed agent updater. Keep proprietary binaries out of redistributed releases and keep existing hub provider secrets on the hub.
- Make Global instructions obvious, with workspace additions and preserved repository-owned files.
- Keep whole-machine allocation and make it the default; retain custom sizing and safe host headroom.
- Open internet, LAN and ordinary peer SSH by default, including reachable cross-node workspaces. Replace tenant peer execution with SSH. Remove per-host approvals and download windows; keep basic owner authentication and host/control separation.
- Retire the publisher without losing retained data. Defer GARM/CI, Vej, general catalog/custom MCP UX and browser installation from first stable. Keep joining, shared subscriptions, VMs, checkpoints and signed system releases.
- Consolidate T3 setup and recovery. Validate with narrow existing checks and a short real-workflow smoke check; no extensive new testing or security-drill program.

Recording this direction does not deploy changes, publish the repository or authorize destructive migration of existing data.

## Invariants (never break these)

1. **The model is never the security boundary.** Isolation and deterministic policy enforce. Vej (Pea) only
   shadow-scores and routes attention. It never authorises.
2. **Credentials stay on the host**, except the explicit guest exceptions in decisions 51 (SSH-mode T3 pairing), 58 (owner T3 sign-in), 66 (MCP secrets entered through T3 Code, never stored, transmitted or supplied by VegetableOS), the restricted CI job token in row 17, decision 75's shared workspace Git SSH identity, and decision 78's owner-authorized GitHub CLI credentials. The broker injects model credentials on the host.
3. **Anything that widens the envelope needs the owner's passkey.** Decision 73 delegates all model selection and request limits to CLIProxyAPI after the initial host connection; models need no further approval. Decision 75 authorizes the shared Git SSH identity and exact GitHub CONNECT-443 route by default without per-workspace approval. The node verifies the pinned key, exact `rpIdHash`, origin, operation digest, single use and expiry. Decision 65 explicitly permits signed-in owner-session workspace setup (skills, AGENTS.md, MCP servers, T3 Code and egress checkboxes) without a passkey. Fleet MCP, guests and tenant MCP cannot change those settings or approve operations.
4. **Guests reach the broker and allowlisting proxy**, plus decisions 58/68’s T3 Connect exceptions, decision 65's owner-checked egress and decision 67's default same-node tenant-MCP peer path, and decision 72's T3 Connect GitHub release-download hosts and decision 75's default `ssh.github.com` route on CONNECT 443. Incus's own per-VM vsock channel keeps its guest API off (decision 44). Hub node API, host ports, Incus admin, Cloudflare tunnel and broker admin surfaces remain unreachable even with all boxes checked. Cross-node workspace-peer access stays disabled. Decision 78 permits owner-selected public internet and LAN device access, including SSH, while known appliance/control addresses remain blocked. Decision 73 delegates provider-hosted tools and URL inputs to CLIProxyAPI; provider-side fetches can reach outside the workspace packet allowlist.
5. **Restore covers the local disk only.** Never claim it undoes pushes, messages or spend.
6. **The garden vocabulary is for UI and docs only.** Code, APIs, MCP tool names and AGENTS.md use plain
   words (workspace, snapshot, ledger).

## Beta scope decisions (do not work around these)

These come from beta-conclusion §8. Change them only with a founder decision.

- **Multi-provider subscriptions** (decision 57 supersedes decisions 23–25 and 47's provider restriction).
  All providers supported by the pinned CLIProxyAPI are permitted through one hub adapter.
  Provider credentials and sign-ins stay on the hub; guests use workspace broker capabilities.
  Owner-session account sign-in/sign-out needs no passkey. Decision 73 makes every served model automatic without broker request limits; only initial host-connection setup retains its passkey.
  No automatic metered fallback. CI selects Codex by job configuration; the broker does not restrict model selection (decision 73).
  Proprietary CLIs are fetched upstream on the node by reviewed digest at runtime, never baked
  into redistributed templates or releases (decision 52, extended by decision 57).
- **Fleet identities** (decisions 21 and 27, row 4).
  - `veg-xps-01` and `veg-probook-01` are appliances: no fleet apply, and no offloading builds to them.
  - Until week 8 the ProBook runs its normal OS (`lk-db-probook-01`) as the **dev bench**. Image builds and
    the dev VM run there. From week 8 it boots VegetableOS as `veg-probook-01`, an appliance.
- **Workspaces are the unit of work** (decisions 64–67). Fleet MCP `start_work` names an existing workspace and may record an untrusted prompt. There are no task templates, budget ceilings, spend reservations or budget approvals. Usage is read-only. The fleet MCP never approves, edits policy or workspace setup, restores or thaws.
- **Remote access is Cloudflare Tunnel plus Access** (decision 15, row 18). There is no Tailscale and no Access-bypass exception (decision 70).
- **Recipe licences** (decision 52, extended by decision 57 for proprietary runtime-only vendor CLIs): upstream software fetched by digest into the owner's VM may use other OSI-approved licences if declared; never redistribute it, and never relax repository licence gates.
- **No operator assistant or always-on bot** (decisions 69–70). Agents run in T3 Code workspaces.
  Rakazo, the Canopy Assistant and the OpenClaw fallback are removed.
- **Nodes run Fedora's kernel** (decision 29; CachyOS was measured and rejected) and **boot with systemd-boot
  on bootc's composefs backend from #VOBP1T11** (decision 31). Do not swap the kernel without a founder
  decision; kill test 11 is the only pre-registered GRUB fallback.
- **The host stays slim** (decision 32): only the operator kit. The agent toolkit
  (`plans/agent-toolkit.md`) belongs in the **workspace template**, never in the host image (decision 33).
- **Owner access** (decision 55): installed nodes use the non-root owner account, fish and passwordless sudo; root SSH is disabled after provisioning or explicit migration.
- **Install media** (decisions 34–36, 39–41): the default ISO stays generic and secret-free. Per-fleet settings,
  including any secrets, go only into the `VEGCONFIG` partition of a personalised copy, built by
  `veg iso personalize` or the in-browser configurator; never build per-machine images or add a hosted build
  service. One personalised stick installs many machines: the first one installed claims the hub role by erasing
  the hub block (Cloudflare values) from the stick, verified, or aborts. Headless installs erase a disk only when
  the config names it by serial, or matches it by an explicit `rule` or selects the single largest internal SSD
  (decision 46) with `wipe = true`. Joining the fleet always
  ends in a node-verified passkey approval (batch approval is allowed, decision 40). Cloudflare setup runs only in
  `veg iso personalize` (inline) or `veg cloudflare setup` on the owner's computer.
- **T3 Code** (decisions 37, 42, 51 and 58): SSH mode uses the hub jump host and guest-local
  loopback pairing. Decisions 58/68 make T3 Connect the default for new workspaces, with a checked option the owner can uncheck.
  The creation passkey approval binds the flag and policy; existing workspaces retain their state
  and need the separate node-verified passkey flow to enable it. Any process in an enabled workspace
  can open its own TCP 7844 tunnel, effectively ending its egress-allowlist protection. The founder accepts the guest-local T3 account OAuth/refresh token and its
  account environment-management risk; use a dedicated T3 account for the fleet. Install media never
  carry T3 credentials. Decision 75 additionally permits the shared Git SSH identity in every workspace. Decision 78 permits owner-authorized GitHub CLI tokens in workspaces for repository and PR operations. Other guest model, SSH, cloud and production credentials remain forbidden.

## Layout

| Path                                          | What                                                                |
| --------------------------------------------- | ------------------------------------------------------------------- |
| `crates/veg-common`                           | Shared types, config, ledger, crypto                                |
| `crates/veg-node`                             | Node agent: Incus, LVM-thin, nftables, snapshots, adoption, metrics |
| `crates/veg-broker`                           | Model broker, usage accounting, egress coordination, tenant MCP   |
| `crates/veg-publisher`                        | Host git remote and bound GitHub publisher                          |
| `crates/veg-hub`                              | Owner API, fleet MCP, relays, push, rollups                         |
| `crates/veg-cli`                              | The `veg` CLI                                                       |
| `xtask/`                                      | `cargo xtask` automation: iso, devvm, itest                         |
| `apps/ui`                                     | The PWA (React, Vite, TanStack, Tailwind)                           |
| `packages/`                                   | Shared TS packages (generated API client, when it exists)           |
| `image/`, `templates/`, `recipes/`, `deploy/` | OS image, guest templates, catalog recipes, service configs         |
| `reviews/`                                    | Durable review records (see `reviews/README.md`)                    |

## Toolchain and commands

The tools are pinned: `rust-toolchain.toml` (rustup), `mise.toml` (node), and `package.json#packageManager`
(pnpm). Use mise tasks:

- `mise run install`: install JS dependencies
- `mise run check`: the full gate, the same one CI runs (fmt, lint, typecheck, test, build, `cargo-deny`,
  JS licences, Markdown links, script tests)
- `mise run fmt`: format everything
- `mise run deny`: the licence and advisory check on its own (also part of `check`)

Image and ISO builds use **Docker** on the ProBook dev bench. The custom live ISO builder runs in a
privileged, digest-pinned Fedora container. GitHub Actions builds images only on tags or manual dispatch.

## Workflow

- Every task in the plan has an ID `#VOBPnTm`. Commit with exactly `#VOBPnTm: <imperative message>`, one
  commit per task.
- Each phase is a new stack of PRs on `master`. There is one PR per task, merged bottom-to-top. Branches
  are named `vob/p<n>/t<m>-<slug>`.
- Every PR has a technical description with a task-specific Mermaid diagram. It also has a clean Opus
  review (`claude -p "..." --model opus` with the named review skills), recorded in
  `reviews/p<n>/<task>.md`.
- Keep scope to the task. Licences must be Apache-2.0-compatible (`deny.toml`).

## CI budget (GitHub free tier)

GitHub Actions minutes are scarce, so the **local gate is the default**:

- Run `mise run check` before every PR. The pre-commit hook runs the fast part.
- **CI is opt-in.** It runs only for a non-draft PR with the `ci` label (any base, so the stacked gate PR
  works), or on manual dispatch. Add the label **once per phase**, on the gate PR, never on every stacked PR.
- Image and ISO builds run locally on the ProBook dev bench through Docker. Never add scheduled or
  per-push workflows.
- From Phase 7, workflows move to the fleet's own GARM runners, which do not use Actions minutes.
