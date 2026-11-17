<p align="center">
  <img src="assets/readme-banner.svg" width="960" alt="VegetableOS — Give your agents a fleet of computers you own.">
</p>

<p align="center">
  <strong>Private beta · In development</strong><br>
  <a href="research/council/beta-conclusion.md">Beta scope</a> ·
  <a href="plans/beta-phased-plan.md">Roadmap</a> ·
  <a href="docs/personalised-install.md">Installation</a> ·
  <a href="AGENTS.md">Contributing</a>
</p>

# VegetableOS

Put your spare computers to work. VegetableOS turns machines you own into persistent coding
workspaces you open through T3 Code. Model subscriptions are connected once on the hub;
workspace disks have checkpoints for local recovery.

## First stable scope

- **One workspace can use a whole machine by default.** Custom resource limits remain available.
- **Ordinary tools.** Install and update coding CLIs through their normal upstream commands.
- **Open networking.** Workspaces have internet, LAN and peer SSH access by default. Host
  administration stays separate from guest access.
- **One place for instructions.** Global instructions apply across the fleet; workspace additions
  and repository instructions cover local needs.
- **T3 Connect.** One primary setup/reconnect flow, with owner SSH available for recovery.
- **Local recovery.** Checkpoints restore workspace disk contents. They cannot undo pushes,
  messages, copied credentials or money already spent. Replacing a workspace's system disk is
  a separate maintenance operation, not an ordinary CLI update.

Workspaces are intended for one owner's trusted fleet. Code running inside a workspace can
reach the internet, LAN devices and other workspaces, and can read credentials available there.
Model-provider subscription credentials stay on the hub. The model is never an authorization
boundary; basic owner authentication and VM/host separation remain.

Fleet CI/GARM, the host GitHub publisher, Vej scoring, generalized catalogs, custom MCP management
and browser installation are deferred from first stable. Existing legacy repositories, VM disks
and state are retained when services are retired; use normal authorized Git and `gh` commands
for repository work. Optional MCP servers belong in T3 Code or the agent's native configuration.

This repository remains **private beta in development**. The current contract is founder decision
79 in the [decision record](research/council/beta-conclusion.md); the
[phase 11 plan](plans/beta-phased-plan.md) tracks implementation. Historical beta requirements
in those documents are superseded where they conflict with that contract.

## Find your way

| I want to… | Start here |
| --- | --- |
| Understand the beta | [Scope and decisions](research/council/beta-conclusion.md) |
| See what's planned | [Phased execution plan](plans/beta-phased-plan.md) |
| Prepare install media | [Personalised installer](docs/personalised-install.md) |
| Work in a VM | [Workspaces, worktrees and snapshots](docs/workspaces.md) |
| Connect T3 Code | [T3 Code access runbook](docs/runbooks/t3-code.md) |
| Build and test the OS | [Development bench](docs/dev-bench.md) · [Image pipeline](image/README.md) |
| Explore the guest toolkit | [Ubuntu 26.04 LTS template](templates/ubuntu-26.04/README.md) |
| Contribute | [Agent and contributor guide](AGENTS.md) |

## Develop locally

Tool versions are pinned in `rust-toolchain.toml`, `mise.toml` and `package.json`.
With rustup, mise and the pinned pnpm available:

```sh
mise install
mise run install
mise run check
```

`mise run check` is the full local gate: formatting, linting, type checks, tests, builds,
dependency licences and advisories, Markdown links and script tests. Image and ISO builds run
through Docker on the ProBook development bench; see the [bench guide](docs/dev-bench.md).

## Licence and identity

Licensed under [Apache-2.0](LICENSE). Repository publication remains a separate owner action after the documented scrub and licence checks.

VegetableOS uses the founder's Vej Open Pod mark. See [brand assets](assets/README.md) for
provenance and usage; the software licence does not grant trademark rights.
