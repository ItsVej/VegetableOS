# Workspace access

Decision 79 replaces tenant peer-command execution with ordinary SSH. Internet,
LAN and peer access default on when no explicit workspace network settings exist.
Host/control services remain separate from guest access.

From a running workspace, use `ssh ws-NAME`, `scp` or `rsync`. The destination must
be running. For repeated names use `ws-NAME.hub` or `ws-NAME.NODE-ID`. The relay
handles overlapping guest subnets across enrolled nodes; the workspace's sshd
still authenticates the fleet workspace identity. Host keys are remembered on
first use in `~/.ssh/known_hosts_vegetableos`.

The source workspace's **Allow other workspaces** setting controls relay access.
No per-pair approval is required. The retained `list_workspace_peers` MCP tool is
read-only local discovery; `run_in_workspace` is retired. Coordinate work through
normal shell commands over SSH. Peers can access each other's files and guest
credentials; checkpoints cannot undo copied credentials or external changes.

## Agent helper registration

Starting a workspace registers `/usr/local/bin/veg-guest mcp` in installed agent
configurations, preserving unrelated servers and settings. Its local tools cover
worktrees, status, checkpoints, usage, metrics, owner questions and read-only peer
discovery. Optional custom MCP servers belong in T3 Code or the agent's native
configuration. No provider credential is delivered to a workspace by registration.

Registration problems are shown in setup and do not prevent workspace use. Fix
invalid agent configuration and start again. If veg-guest is missing, update the
workspace system through the separate signed system-replacement path. That replaces
the root disk and can remove home-directory sign-ins; it is not a CLI update.

## Retained audit data

On the node, `sudo veg-node workspace-access-audit` still shows retained command
and T3 setup events as JSON. Legacy databases and audit records are not deleted
when peer command dispatch is retired. Ordinary SSH commands are not converted
into those old command-dispatch audit records.

See [start work](../start-work.md) for the normal owner workflow and
[workspaces](../workspaces.md) for storage and recovery.
