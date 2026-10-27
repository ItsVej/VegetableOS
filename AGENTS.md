# VegetableOS: agent and contributor guide

VegetableOS gives agents a fleet of spare computers you own. The beta's source of truth is
[`research/council/beta-conclusion.md`](research/council/beta-conclusion.md), and the execution plan is
[`plans/beta-phased-plan.md`](plans/beta-phased-plan.md) (plan reference `VOB`).

## Invariants (never break these)

1. **The model is never the security boundary.** Isolation and deterministic policy enforce. Vej (Pea) only
   shadow-scores and routes attention. It never authorises.
2. **No credential ever enters a guest VM.** That covers model, GitHub, SSH, cloud and production credentials.
   The broker injects credentials on the host. The one exception is the GitHub Actions job token on CI runners
   (read-only, comment-only).
3. **Anything that widens the envelope needs the owner's passkey.** The node itself verifies the WebAuthn
   assertion: pinned key, exact `rpIdHash`, exact origin, operation digest, single-use, expiry. Bearer tokens,
   Access sessions and the fleet MCP can never approve.
4. **Guests reach only the broker and the allowlisting proxy.** They cannot reach the LAN, the tailnet, other
   VMs or host ports.
5. **Restore covers the local disk only.** Never claim it undoes pushes, messages or spend.
6. **The garden vocabulary is for UI and docs only.** Code, APIs, MCP tool names and AGENTS.md use plain
   words (workspace, snapshot, ledger).

## Layout

| Path                                          | What                                                                |
| --------------------------------------------- | ------------------------------------------------------------------- |
| `crates/veg-common`                           | Shared types, config, ledger, crypto                                |
| `crates/veg-node`                             | Node agent: Incus, LVM-thin, nftables, snapshots, adoption, metrics |
| `crates/veg-broker`                           | Model broker, spend reservations, egress coordination, tenant MCP   |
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
- `mise run check`: the full gate, the same one CI runs (fmt, lint, typecheck, test, build)
- `mise run fmt`: format everything
- `mise run deny`: licence and advisory check (CI runs `cargo-deny`)

Image builds use **Docker** locally. Podman is only used inside CI for `bootc-image-builder`.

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
- **CI is opt-in.** It runs only for a non-draft PR to `master` with the `ci` label, or on manual dispatch.
  Add the label **once per phase**, at the gate, never on every stacked PR.
- Image and ISO builds run locally on the ProBook dev bench through Docker. Never add scheduled or
  per-push workflows.
- From Phase 7, workflows move to the fleet's own GARM runners, which do not use Actions minutes.
