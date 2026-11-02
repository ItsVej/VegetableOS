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

Put your spare computers to work. VegetableOS is a packaged, headless OS that turns machines you own
into a fleet for coding agents, an always-on assistant and CI. Work runs in isolated virtual machines;
the host handles credentials, network policy and owner approvals.

**Your hardware. Isolated workspaces. Your passkey has the final say.**

## What grows here

The beta is being built around three kinds of work:

- **Coding workspaces.** Ubuntu VMs with a ready-to-use agent toolkit, local disk snapshots and
  T3 Code access through the hub jump host.
- **An always-on assistant.** Rakazo runs in its own VM, separate from your development workspaces.
- **Fleet CI.** Disposable runner VMs put your own compute behind builds and PR reviews.

The owner UI brings the fleet, its workspaces and approval requests together. Tasks start from
owner-defined templates; expanding their permissions requires the owner's passkey.

This repository is **private beta in development**, not a general-availability release. The
[beta conclusion](research/council/beta-conclusion.md) defines the promise and exit criteria;
the [phased plan](plans/beta-phased-plan.md) tracks implementation and validation.

## Built around boundaries

- **Isolation enforces policy.** VMs and deterministic host controls are the security boundary.
  The model can suggest and prioritise; it cannot authorise.
- **Credentials stay on the host.** The broker and publisher handle model and GitHub access.
  Guests never receive your model, GitHub, SSH, cloud or production credentials. CI's restricted,
  short-lived job token and T3's guest-local SSH pairing state are the narrowly defined exceptions.
- **Your passkey approves more access.** The node verifies each approval. A login session, bearer
  token or fleet MCP call cannot widen permissions.
- **Guest networking is constrained.** Guests initiate traffic only to the broker and allowlisting
  proxy, with Incus's per-VM vsock channel for host management. LAN access and guest-to-guest traffic
  are blocked.
- **Restore means local disk.** Snapshots can restore a workspace's disk. They cannot undo a push,
  a message or money already spent.

See [owner authorisation](docs/owner-authorisation.md) and the [contributor invariants](AGENTS.md)
for the enforcement rules and exact exceptions.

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

Licensed under [Apache-2.0](LICENSE). The repository stays private until beta exit (decision 20).

VegetableOS uses the founder's Vej Open Pod mark. See [brand assets](assets/README.md) for
provenance and usage; the software licence does not grant trademark rights.
