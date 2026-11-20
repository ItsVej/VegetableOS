# Windows workspace provisioning

Run these scripts in elevated Windows PowerShell on an owner-supplied Windows 11 Pro x64 VM. The image preparation and workspace admission workflow is described in the [Windows workspace plan](../../plans/windows-11-workspace-plan.md).

If the default execution policy blocks the reviewed local scripts, start a one-time PowerShell process with `-ExecutionPolicy Bypass` and `-File`. The VM's persistent policy can stay in place.

## Install tools

Run `install-tools.ps1` to install Git for Windows (MinGit), Codex, OpenCode, Pi, and T3 Code from the pinned upstream releases. For an offline guest, stage the ZIPs named in [tools.json](tools.json) and pass `-AssetsDirectory`. The installer verifies each SHA-256 before extraction and puts the executables on the machine PATH. Sign out and back in if an existing session still has the old PATH.

Run `check-tools.ps1` in a new PowerShell session as the workspace user. Configure provider authentication for each workspace separately.

## Give the owner remote access

First create the Windows owner login and assign the guest's reserved IPv4 address. Run `configure-access.ps1` with that account, the reserved guest and node addresses, and an owner Ed25519 public-key file. Run the script from the VM console or node guest-management channel because it restarts OpenSSH. If the server capability is absent, Windows needs access to its Features on Demand source.

The guest accepts the owner's public-key SSH login through the existing node jump path. Have the owner verify the SSH host key using the public key printed by the trusted setup path. For a shell, connect with `ssh <workspace-alias> powershell.exe`. For Remote Desktop, keep the following tunnel running and open `127.0.0.1:13389` in an RDP client. Authenticate with the Windows workspace account.

```sh
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:13389:127.0.0.1:3389 <workspace-alias>
```

The guest blocks inbound RDP on its VM network adapters and allows only local SSH forwarding to its loopback RDP listener. Keep the node's jump policy on guest SSH and retain Network Level Authentication. Run `check-access.ps1 -GuestAddress <reserved-ip>` after provisioning. Verify the desktop sign-in through the owner tunnel and confirm that TCP 3389 is unreachable directly from the workspace network.

These scripts provision an existing Windows VM. The Windows template selector and automatic node creation workflow are tracked in the workspace plan.

## Existing VegetableOS nodes

Install a signed VegetableOS release that contains the updated Secure Boot firmware using [Settings → Updates](../../docs/updates.md). The node update installs the firmware. Windows media and images stay local to the owner.

For a pilot, prepare a private Windows 11 Pro VM on a node from your own installation media. Use Secure Boot and a virtual TPM, finish Windows setup, then run the provisioning scripts above through the VM console or a trusted guest-management connection. This is a manually managed Incus VM. The managed workspace picker, fleet SSH registration and checkpoint orchestration still require the Windows workspace integration.
