# Windows workspace provisioning

Run these scripts in elevated Windows PowerShell on an owner-supplied Windows 11 Pro x64 VM. The image preparation and workspace admission workflow is described in the [Windows workspace plan](../../plans/windows-11-workspace-plan.md).

Keep the scripts and manifest in an administrator-owned directory. Stage only the ZIP files in the optional assets directory.

If the default execution policy blocks the reviewed local scripts, start a one-time PowerShell process with `-ExecutionPolicy Bypass` and `-File`. The VM's persistent policy can stay in place.

## Install tools

Run `install-tools.ps1` to install Git for Windows (MinGit), Codex, OpenCode, Pi, and T3 Code from the pinned upstream releases. For an offline guest, stage the ZIPs named in [tools.json](tools.json) and pass `-AssetsDirectory`. The installer verifies each SHA-256 before extraction and puts the executables on the machine PATH. Sign out and back in if an existing session still has the old PATH.

Wait for `VEGETABLEOS WINDOWS TOOLS INSTALLED` before checking tools. Run `check-tools.ps1` in a new PowerShell session as the workspace user. For this pilot the tools live in Program Files and updates require an administrator. Configure provider authentication for each workspace separately.

## Give the owner remote access

First create the Windows owner login and assign the guest's reserved IPv4 address. Run `configure-access.ps1` with that account, the reserved guest and node addresses, and an owner Ed25519 public-key file. Run the script from the VM console or node guest-management channel because it restarts OpenSSH. If the server capability is absent, Windows needs access to its Features on Demand source.

```powershell
.\configure-access.ps1 -GuestAddress $GuestIPv4 -NodeAddress $NodeIPv4 `
    -OwnerUser $WindowsLogin -OwnerPublicKeys $OwnerKeyFile
```

The guest accepts the owner's public-key SSH login from the node. A manually managed VM needs an owner-authorized route to the guest's SSH port before you can set up a client alias. Have the owner verify the SSH host key using the public key printed by the trusted setup path. For a shell, connect with `ssh <workspace-alias> powershell.exe`. For Remote Desktop, keep the following tunnel running and open `127.0.0.1:13389` in an RDP client. Authenticate with the Windows workspace account.

```sh
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:13389:127.0.0.1:3389 <workspace-alias>
```

The guest blocks inbound RDP on its VM network adapters and allows only local SSH forwarding to its loopback RDP listener. This pilot limits SSH to the owner and the node address. Peer SSH and forwarding to the T3 server are future integration work. Keep the node's jump policy on guest SSH and retain Network Level Authentication. Run `check-access.ps1 -GuestAddress <reserved-ip>` after provisioning and require `VEGETABLEOS WINDOWS ACCESS READY`. Verify the desktop sign-in through the owner tunnel and confirm that TCP 3389 is unreachable directly from the workspace network.

Canopy can start and stop an opted-in offline Windows VM. For a new Windows workspace,
Canopy clones a prepared, private Windows 11 Pro image stored in Incus on the selected node.
Each VM has its own system disk, data disk and virtual TPM. Use the Incus console to finish
Windows setup and activate your copy. Configure owner SSH and Remote Desktop separately
when approved Windows guest networking is available.

## Existing VegetableOS nodes

Install a signed VegetableOS release that contains the updated Secure Boot firmware using [Settings → Updates](../../docs/updates.md). The node update installs the firmware. Windows media and images stay local to the owner.

For a pilot, prepare a private Windows 11 Pro VM on a node from your own installation media. Select a node with enough spare CPU, RAM and disk alongside any existing workspaces. Use Secure Boot and a virtual TPM, finish Windows setup, then run the provisioning scripts above through the VM console or a trusted guest-management connection. This is a manually managed Incus VM. Fleet SSH registration and checkpoint orchestration require additional Windows integration.

To show an existing pilot under its machine in Canopy's **Workspaces** page, opt in from the node:

```sh
sudo incus config set win11-pilot user.vegetableos.windows-pilot=true
```

Use the VM's existing name and set `image.os=Windows` when creating it. The card shows the
power state, Start and Stop actions, and Incus console commands. Snapshot management uses Incus.

To enable **Windows 11 Pro** in Canopy's new-workspace form, prepare and generalize a
disposable guest using the owner-supplied ISO. Shut it down with Sysprep, detach installation
media and any separate data disks, and publish it privately on that node:

```sh
sudo incus publish win11-image-builder --alias windows-11-pro os=Windows release=11-Pro
```

On each node, prepare the local image volume before using the form. The first
clone unpacks the whole image and can take longer than the dashboard request
allows. Initialize a temporary VM to populate the pool's image cache, then
remove that temporary VM without starting it:

```sh
sudo incus init windows-11-pro win11-cache-check --vm --no-profiles --storage workspaces -d root,size=72GiB
sudo incus delete win11-cache-check
```

Use **Workspaces → New workspace → Operating system → Windows 11 Pro** on that machine.
The node checks space for the 72 GiB system disk and the selected data disk. Windows volumes
and images stay on that machine.
