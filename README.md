![VegetableOS. Coding agents on computers you own. A Vej project.](assets/readme-banner.svg)

# VegetableOS

VegetableOS turns spare PCs into persistent virtual machines for coding agents.
Install it on one machine or join several into a fleet. Create workspaces from
the Canopy dashboard and open them in T3 Code.

[Installation](docs/install.md) · [Start a workspace](docs/start-work.md) · [Build from source](docs/dev-bench.md#build-the-installer-yourself) · [Contribute](CONTRIBUTING.md)

## Who it's for

VegetableOS is for developers and homelab owners with a spare x86-64 PC who want
a dedicated place for agents to build, test and work across sessions. It assumes
one owner and trusted workloads. Workspaces have internet, LAN and peer SSH
access by default. Code running in a workspace can use credentials available to
that workspace. Model-provider credentials connected through Canopy stay on the
hub.

## What you can do

- **Use the whole machine.** A workspace can take the available resources on
  an empty node. Set CPU, memory and disk limits to share a node.
- **Pick up where you left off.** Stop a workspace and start it later with its
  files and tools intact. Linux workspaces include an upstream-tracked
  [t3os](https://github.com/pingdotgg/t3os) guest layer (per-session virtual X11
  displays, `desktop` MCP and Brave browser) with hub-brokered model
  credentials. Connect through T3 Code or use owner SSH for recovery.
- **Set up the fleet once.** Connect supported model accounts on the hub and set
  global instructions. Add workspace-specific instructions and use ordinary
  upstream coding CLI updates.
- **Recover local work.** Checkpoint a workspace and restore its disks. Pushes,
  messages and provider usage are external effects.

## Get started

VegetableOS is in beta. You need one spare PC, a USB stick and a domain on
Cloudflare. [Install VegetableOS](docs/install.md) takes you from there to an agent
working in a workspace, and shows how to add more PCs later.

Read the [workspace guide](docs/workspaces.md) for storage, networking and
checkpoints, or [run Windows in a workspace](templates/windows-11/README.md#create-a-windows-workspace-in-canopy)
with your own Windows media.

## Licence

VegetableOS is a Vej project, licensed under [Apache-2.0](LICENSE). See the
[third-party notices](THIRD_PARTY_NOTICES.md) and [brand assets](assets/README.md)
for attribution. The software licence grants no trademark rights.
