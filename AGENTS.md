# VegetableOS contributor guide

VegetableOS runs persistent coding-agent workspaces on an owner's spare machines.
Read [Start work from Canopy](docs/start-work.md) for the supported workflow.
Use [Contributing](CONTRIBUTING.md) for the toolchain and submission steps.

## Project constraints

- Enforce authorization with deterministic policy and isolation. Preserve owner
  authentication, node-verified passkey requirements, and host/guest separation.
  Keep host administration endpoints off workspace networks. Remote access
  uses Cloudflare Tunnel plus Access. Keep Access mandatory.
- Reserve policy and setup changes, approvals, restore and thaw for the owner
  through the supported owner interfaces. Fleet MCP, tenant MCP and guests
  have no authority for these operations.
- Keep model credentials on the hub. Workspaces may hold the owner-authorized
  T3, Git and GitHub credentials documented in [Workspaces](docs/workspaces.md).
  Keep personal installer settings and credentials out of source and releases.
- Default to whole-machine allocation with host headroom and offer custom size.
  Workspaces have internet, LAN and peer SSH by default. Preserve explicit owner
  network settings, workspace files and repository-owned instructions.
- Use upstream coding CLI installation and update paths. Keep the operator kit on
  the Fedora bootc host and the [agent toolkit](templates/ubuntu-26.04/agent-toolkit.md)
  in the VM. Use the Fedora kernel and systemd-boot with bootc composefs.
  Keep proprietary binaries out of redistributed release artifacts and preserve
  the recipe and dependency licence gates.
- Keep install media generic and secret-free. Personalise a copy with VEGCONFIG.
  A fleet stick must verify hub secret erasure before claiming the hub. Require
  explicit destructive target selection and node-verified approval for fleet joins.
  See the [installer reference](docs/personalised-install-reference.md).
- Checkpoints restore local workspace disks only. Use ordinary authorized Git and
  peer SSH. The legacy publisher and fleet CI are outside the supported first-stable
  workflow. Run agents in workspaces and preserve retained data when retiring
  services.
- Use plain terms such as workspace, snapshot and ledger in code and APIs.

## Code map

| Path | Responsibility |
| --- | --- |
| `crates/veg-common` | Shared types, configuration, cryptography |
| `crates/veg-node` | VM lifecycle, storage, networking, adoption |
| `crates/veg-broker` | Model routing and usage |
| `crates/veg-hub` | Owner API, fleet MCP, node relay |
| `crates/veg-cli` | Owner CLI |
| `apps/ui` | Canopy dashboard |
| `image/`, `templates/`, `deploy/` | OS image, guests, service configuration |
| `xtask/` | Image, ISO, development VM and test entrypoints |

## Maintainer workflow

Run `mise run check` before opening a PR. Run relevant smaller checks while
editing. For numbered tasks use `#VOBPnTm: <imperative message>`, one commit per
task. Include a task-specific Mermaid diagram in PRs and obtain an independent
Opus review before merging. Keep private review records and raw evidence outside
the tracked tree.

Hosted CI is opt-in for a non-draft PR with the `ci` label or manual dispatch.
Use the local gate by default. Image builds run on tags or manual dispatch.
See the [GitHub workflow policy](docs/runbooks/github-org.md) when changing
release or CI configuration.
