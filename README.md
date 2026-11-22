![VegetableOS. Coding agents on computers you own. A Vej project.](assets/readme-banner.svg)

# VegetableOS

VegetableOS turns spare PCs into persistent virtual machines for coding agents.
Install it on one machine or join several into a fleet. Create workspaces from
the Canopy dashboard and open them in T3 Code.

[Installation](docs/personalised-install.md) · [Start a workspace](docs/start-work.md) · [Build from source](docs/dev-bench.md) · [Contribute](CONTRIBUTING.md)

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
  files and tools intact. Connect through T3 Code or use owner SSH for recovery.
- **Set up the fleet once.** Connect supported model accounts on the hub and set
  global instructions. Add workspace-specific instructions and use ordinary
  upstream coding CLI updates.
- **Recover local work.** Checkpoint a workspace and restore its disks. Pushes,
  messages and provider usage are external effects.

## Get started

VegetableOS is in beta. Signed installer downloads are pending. Building and
installing from source is the current path for early adopters.

1. Prepare a dedicated x86-64 PC with UEFI, a USB drive of at least 8 GB, and
   a Cloudflare-managed domain with an API token for DNS and Tunnel setup.
   Back up the target disk. Installation erases it.
2. Build the generic ISO and the `veg` CLI, then personalise the USB drive
   using the [installation guide](docs/personalised-install.md).
3. Boot the first machine as your hub. Sign in to Canopy, then
   [create an Ubuntu workspace and connect T3 Code](docs/start-work.md).

Read the [workspace guide](docs/workspaces.md) for storage, networking and
checkpoints. The [Windows provisioning pilot](templates/windows-11/README.md)
covers private Windows images, offline workspaces and owner remote access.

## Licence

VegetableOS is a Vej project, licensed under [Apache-2.0](LICENSE). See the
[third-party notices](THIRD_PARTY_NOTICES.md) and [brand assets](assets/README.md)
for attribution. The software licence grants no trademark rights.
