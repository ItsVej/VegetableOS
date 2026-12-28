# Start work from Canopy

1. Sign into Canopy as the owner. Connect subscriptions on the hub from **Models**;
   initial host connection still uses its existing approval. Every enrolled node
   shares that connection; provider credentials stay on the hub.
2. Choose a machine and create a workspace. **Whole machine** is the default on an
   empty machine, keeping host headroom. **Custom size** remains available, including
   on machines with existing workspaces. Creation uses the signed-in owner session.
   It never removes existing workspaces to make room.
3. Start the workspace. Internet, LAN and workspace peer access are on by default
   when no explicit network settings have been saved. Host/control addresses remain
   separate. Existing saved network choices are preserved.
4. Complete the managed T3 Connect sign-in, then open the environment in T3 Code.
   A completed sign-in confirms setup, not live tunnel health: confirm the
   environment in T3. Use **Sign in again** to reconnect. T3 Connect changes use
   the owner session and stop the workspace; start it afterwards.
5. Work normally. Coding CLIs use their upstream installation and update paths.
   The first start installs missing clients; installed clients are not reinstalled
   or downgraded on later starts. Use normal vendor maintenance commands for updates.

## Workspace desktop

Open **Desktop** on a running Windows or Ubuntu workspace and select **Connect
desktop** to view the VM console, type, and click. Canopy sends only the parts of
the screen that changed and lowers their quality while they move, so it stays
usable over a mobile connection. A connection that drops is opened again.

Copy and paste text between your computer and Windows with your usual shortcuts.
On a Mac, ⌘ with a letter or digit acts as Ctrl. What you copy in Windows goes to
your computer at once. **Copy text from the workspace** appears instead when your
browser does not allow that, or when a program copied something by itself. Files and
pictures stay in Windows.

The first connection to a Windows workspace sets up copy and paste, which takes a
few minutes and needs internet in the workspace. It installs two signed packages:
the VirtIO serial driver and the SPICE guest agent. Until then, click the screen
once to capture the mouse and press Esc to release it. Windows also has a **Send
Ctrl+Alt+Delete** action.

The screen, keyboard and mouse work independently of guest SSH. Ubuntu workspaces
without a desktop environment show their console instead. Only a signed-in owner can
connect, and each machine supports one desktop session at a time: opening another
one ends the first. Close an open Incus graphical viewer before connecting.

## Instructions and skills

Open **Settings → Instructions** for text applied across the fleet. Each
workspace's **Instructions** tab links there and accepts an optional local addition.
Repository-owned AGENTS.md and CLAUDE.md files, including their symlinks, are preserved.

Saving on the hub and delivering files to machines are distinct states shown in
Canopy. Start a new agent session to load changed instructions. Global skills have
Add, Update and Remove actions; an update resolves the chosen source to a commit.
Optional MCP configuration belongs in T3 Code or the agent's native settings.

## SSH between workspaces

Use `ssh ws-NAME`, `scp` or `rsync` inside a workspace. The destination must be
running. For duplicate names use `ws-NAME.hub` or `ws-NAME.NODE-ID`. These aliases
use the fleet workspace identity and the peer relay, including between nodes that
share overlapping guest subnets. They do not grant a shell on the host.

Use normal authorized `git` and `gh` commands for repository work. The host publisher
and fleet CI are retired from this workflow; their existing data is retained.

## A workspace that hangs

Canopy tells you when a running workspace has written and sent nothing for an hour. Open
it, stop it and start it again. A workspace that hangs may not hear the request to shut
down. Then choose **Turn off now** under **More actions**: it cuts the power, so anything
not yet saved is lost. Files on its disk stay.

## Maintenance and recovery

A CLI update is separate from **Replace system disk**. System replacement takes a
checkpoint, stops the VM and replaces its system disk; only `/workspace` is retained.
Files and sign-ins elsewhere need restoring or setting up again. Start the workspace
when replacement finishes.

Use the workspace's **Recovery** panel to list or save checkpoints and prepare a
restore. Approve restore with your passkey in **Approvals**. A frosted machine links
to its thaw action. A restore barrier or interrupted system replacement requires
inspection; repeatedly starting it is not recovery.

Checkpoints cover local disks only. They cannot undo Git pushes, messages, copied
credentials or spend. For machine-level signed updates and the staged-deployment
limitations, see [updates](updates.md). For owner SSH recovery, see the
[T3 runbook](runbooks/t3-code.md).
