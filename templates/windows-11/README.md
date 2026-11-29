# Windows workspace provisioning

VegetableOS runs Windows 11 Pro x64 as a guest on an existing VegetableOS
node. Bring your own Windows installation media and licence. Keep the ISO
and any resulting images in your own infrastructure.

[Create a Windows workspace in Canopy](#create-a-windows-workspace-in-canopy) ·
[Show an existing pilot VM](#show-an-existing-pilot-vm) ·
[Install guest tools](#install-tools)

## Create a Windows workspace in Canopy

Use an x86-64 node running a VegetableOS build with the Windows guest
firmware and Windows workspace pilot. For an already installed node that
needs the firmware, see [Settings → Updates](../../docs/updates.md). The
node needs space in its Incus `workspaces` pool for the image cache and each
workspace's 72 GiB system disk and data disk. Leave space on the node's
system filesystem for Incus to store and publish the image. A Windows
workspace needs at least 2 vCPUs, 4 GiB of memory and a 1 GiB data disk.

### 1. Prepare a private Windows image

On the selected node, make a disposable builder VM. In the example commands,
replace `/path/to/windows-11-x64.iso` with the path to your installer. Use fresh
builder and media names. Keep its system disk at 72 GiB to match the size
Canopy uses for clones.

```sh
sudo incus init win11-image-builder --empty --vm --no-profiles --storage workspaces \
  -c image.os=Windows -c security.secureboot=true -c security.guestapi=false \
  -c limits.cpu=2 -c limits.memory=4GiB -d root,size=72GiB &&
sudo incus config device set win11-image-builder root io.bus=nvme &&
sudo incus config device add win11-image-builder vtpm tpm &&
sudo incus storage volume import workspaces /path/to/windows-11-x64.iso win11-setup --type=iso &&
sudo incus config device add win11-image-builder setup disk \
  pool=workspaces source=win11-setup io.bus=usb boot.priority=10 &&
sudo incus start win11-image-builder
```

The installer uses the USB bus so Windows Setup can read it with its USB
storage driver. Open the builder's graphical console using a trusted Incus client connected
to the node and a SPICE viewer. With a local graphical session, run
`sudo incus console win11-image-builder --type=vga`. Install **Windows 11 Pro**
on the VM system disk. Prepare the image in Audit Mode. Use English
Windows 11 Pro x64 media for this recipe. Keep personal accounts, files and
credentials out of the image. [Incus ISO boot guide](https://linuxcontainers.org/incus/docs/main/howto/instances_create/#launch-a-vm-that-boots-from-an-iso) ·
[Microsoft Audit Mode](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/boot-windows-to-audit-mode-or-oobe?view=windows-11) ·
[Microsoft first-run setup settings](https://learn.microsoft.com/en-us/windows-hardware/customize/desktop/automate-oobe?view=windows-11)

Copy [reference-unattend.xml](reference-unattend.xml) to
`C:\Windows\System32\Sysprep\reference-unattend.xml` in the builder. This file
loads the network configuration and Windows account settings from the setup
disc Canopy creates for each workspace. In elevated PowerShell, check
`manage-bde -status C:` before
capture. The reference system disk needs to be fully decrypted so a clone
can boot using its own TPM. Run Sysprep to generalise and shut down the VM.
[Microsoft Sysprep options](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/sysprep-command-line-options?view=windows-11)

```powershell
$answerFile = "$env:WINDIR\System32\Sysprep\reference-unattend.xml"
& "$env:WINDIR\System32\Sysprep\Sysprep.exe" /generalize /oobe /shutdown "/unattend:$answerFile"
```

Once it stops, remove the installer and any separate data or driver disks
you attached. Publish the stopped VM to the local Incus image store. Verify
that the image is private and has the `windows-11-pro` alias, `os=Windows`,
`release=11-Pro` and `vegetableos_setup=desktop-v1`. The setup property opts
new workspaces into automated desktop setup. The commands assume
the alias is free. If it already exists, inspect the image before making changes.
When preparing a template for an existing node, publish it under a separate
alias such as `windows-11-pro-unattended` until the node supports automated
setup. After the update, keep the old image under a backup alias and point
`windows-11-pro` to the new fingerprint. Workspaces already created from the
old image keep their original setup flow.

```sh
sudo incus config device remove win11-image-builder setup &&
sudo incus publish win11-image-builder --alias windows-11-pro os=Windows release=11-Pro vegetableos_setup=desktop-v1 &&
sudo incus image info windows-11-pro
```

Once you've verified the published image, remove the disposable VM and ISO
volume created above to free capacity. Substitute the names you chose.

```sh
sudo incus delete win11-image-builder &&
sudo incus storage volume delete workspaces win11-setup
```

### 2. Prepare the node's image cache

The first clone unpacks the image and can outlast the dashboard request.
Initialise a temporary VM with a fresh name to warm the node's image cache.
The second command removes that temporary VM only if its creation succeeded.

```sh
sudo incus init windows-11-pro win11-cache-check --vm --no-profiles \
  --storage workspaces -c limits.cpu=2 -c limits.memory=4GiB -d root,size=72GiB &&
sudo incus delete win11-cache-check
```

Repeat image preparation on each node where you want the option. Canopy
reads the image from the selected node's local store.

### 3. Create and start the workspace

1. In Canopy, open **Workspaces → New workspace** and select the node with
   the private image. Set **Operating system** to **Windows 11 Pro**.
2. Name the workspace and choose its CPU, memory and data disk size. Review
   and accept the Windows license terms for an unattended workspace. Canopy
   creates the VM stopped, with its own system disk, data disk and virtual TPM.
3. Open the Windows workspace and choose **Start**. The first boot installs
   the driver if needed and configures the reserved IPv4 address. Open the
   Incus console from **Set up**. Windows signs in to the desktop once as
   `veg` when the license terms have been accepted in Canopy. Use **Show
   initial password** for later sign-ins. Activate Windows with your own
   licence.

4. Open **Set up → Open this workspace in T3 Code** and choose **Sign in to
   T3 Connect** once Windows has finished its first sign-in. Canopy installs
   Git and T3 Code from pinned upstream releases in the `veg` profile over the
   workspace's SSH connection, shows the T3 sign-in link and code, and starts
   T3's service. Keep internet access on in Canopy. Open the workspace from the
   T3 app using the same account. Canopy's hub-backed model accounts are
   available in Ubuntu workspaces.

   T3's service keeps running when nobody is signed in to Windows, including
   after a restart. `t3 up` registers T3's own scheduled task,
   `t3code-<computer>-veg`, for a signed-in desktop. Canopy changes that task's
   unit file, `%LOCALAPPDATA%\t3code\t3code-task.xml`, to an S4U logon with a
   boot trigger, then runs `t3 service restart` so T3 registers and starts it.
   S4U runs as `veg` with T3's least-privilege token. Windows stores no
   password for it and the task gets no network share credentials. T3 still
   binds only to loopback and is reached through T3 Connect. The task starts
   30 seconds after boot and T3 starts it again each minute if it stops. Canopy
   finishes only when `t3 connect status` reports the relay can reach T3.

   T3's launcher keeps this logon when an in-app update changes the runtime
   version. Running `t3 up`, `t3 update` or `t3 service install` yourself
   restores T3's desktop-session task; choose **Sign in to T3 Connect** again to
   change it back. A repeat sign-in that finds the service healthy leaves it
   running. If Windows refuses the S4U task, Canopy restores the previous task
   definition and reports that setup failed.

Canopy generates a separate password for each workspace on its node.
Windows signals its first sign-in over the private VM console. The node then
removes the setup disc and keeps the password in a root-only file for Canopy.
Create workspaces from the sealed template. Keep any setup disc and live
workspace disks out of template exports.

### Instructions, skills and SSH

The **Instructions** tab applies Global instructions, workspace additions and
managed skills. The node supplies a private read-only drive named VEGINSTR. On
first sign-in, new workspaces register a task that applies changes while the
Windows user is signed in. For an existing workspace, start it and run
`enable-context.ps1` from that drive as the account you use for T3 Code.
Managed instructions extend the user-level files for Codex, Claude Code,
OpenCode and Pi. Repository instructions and local skills stay in place.
Some skills require tools or scripts specific to Linux.

Workspaces schedule Windows OpenSSH setup at first sign-in and retry after
temporary failures. OpenSSH installation needs access to Windows Features on
Demand if the capability is absent. Installing OpenSSH Server in the private
reference image before generalising makes first sign-in independent of that
download. The node generates the workspace's Ed25519 SSH host key before the
first start, pins its public half in
`/var/lib/vegetableos/windows-credentials/<uuid>.host.pub` and ships the pair
on the setup disc only. First sign-in hands the pair to the elevated SSH
setup task before reporting completion, and the task deletes its copy once
OpenSSH uses the key. The Canopy terminal and T3 sign-in then connect with
strict host-key checking and no paste.

To run SSH setup again, run `enable-ssh.ps1 -Background` once in
administrator PowerShell from the VEGINSTR drive. For foreground setup or after
rotating owner keys, run `enable-ssh.ps1`. It selects the node owner's Ed25519
public keys and prints the workspace host key. If Windows gets a new host key,
verify it in the graphical console and paste it once under **Terminal →
Windows SSH recovery**.

The node keeps a separate Ed25519 key for each Windows workspace's browser
terminal in `/var/lib/vegetableos/windows-credentials/<uuid>.ssh`, readable
only by root. VEGINSTR carries only its public half. Windows accepts that key
only for the `veg` account, with `restrict,pty`: it opens a terminal and
cannot forward ports. Owner keys keep their own account and the Remote Desktop
tunnel. Without owner Ed25519 keys, only the browser terminal can sign in.
Follow **Connect over SSH** in Canopy to pin that host key and connect through
your existing node SSH account with passwordless sudo for the proxy command.
The SSH proxy connects only to the named Windows workspace's port 22.

In Canopy, open the Windows workspace and choose **Settings → Delete**,
type its name, and approve the permanent deletion with your passkey under
**Approvals**. This removes the VM, its data disk and their snapshots. If
deletion stops partway through, open **Settings** again to prepare a fresh
approval for the remaining cleanup.

If you retire a Windows VM using Incus, record its `volatile.uuid` before
deleting it. Once the VM is gone, delete its `win-setup-<uuid>` and
`win-context-<uuid>` custom volumes if present and remove
`/var/lib/vegetableos/windows-credentials/<uuid>` and its `<uuid>.ssh`
directory and `<uuid>.host.pub` file on the node.

Canopy attaches a filtered adapter and reserves a private IPv4 address when
the Windows workspace starts. **The first start after a host upgrade also
enables outbound internet and other-workspace access on older Windows VMs.
LAN access starts enabled when the node has its protected appliance address
list.** An already running Windows workspace needs a stop and start to attach
its adapter. With an older image, open **Network** and follow
**Configure IPv4 inside Windows** in the Incus console to set the reserved
address, gateway and DNS. Canopy uses the same outbound internet, LAN and
workspace policy controls as Ubuntu. Allowing LAN traffic requires the
protected appliance address list. The guest has no dedicated public IP.

The template can have the signed VirtIO NetKVM driver preinstalled. On a
node where the reference image lacks the driver, import a trusted
VirtIO driver ISO into the `workspaces` pool as `win11-netkvm`.
Before retiring the driver disc, stop each VM using it and remove its
`netkvm` device in Incus. Canopy attaches this ISO read-only at startup. Select
`NetKVM\w11\amd64` from the driver disc when Windows asks for a driver.
[VirtIO driver installation guide](https://virtio-win.github.io/Knowledge-Base/Driver-installation.html)

```sh
sudo incus storage volume import workspaces /path/to/virtio-driver.iso win11-netkvm --type=iso
```
Use Incus for snapshot management.

## Show an existing pilot VM

On its node, opt an existing Windows VM into the Windows pilot listing. Replace
`win11-pilot` with that VM's name. Its `image.os` must be `Windows`.

```sh
sudo incus config set win11-pilot user.vegetableos.windows-pilot=true
```

The card shows power state and links to its setup page. Canopy checks the VM's
device and storage layout again before starting it. On a stopped pilot with
the supported offline layout, Start attaches the managed network adapter.

## Guest provisioning and remote access

Run guest provisioning scripts from elevated PowerShell. The Canopy-managed
Windows pilot uses the Incus console for access.

Keep the scripts and manifest in an administrator-owned directory. Stage only the ZIP files in the optional assets directory.

If the default execution policy blocks the reviewed local scripts, start a one-time PowerShell process with `-ExecutionPolicy Bypass` and `-File`. The VM's persistent policy can stay in place.

## Install tools

New Windows workspaces install the pinned native toolkit for `veg` through a
separate scheduled task after first sign-in. The task retries missing releases
and picks up new pins from the read-only VEGINSTR drive. Open a new shell after
installing tools so it loads the updated user PATH.

T3 Connect includes the toolkit directories when it starts its service. Tools
become available to the running service as their installers finish. If a T3
service from an earlier release is already running with the old PATH, run
`t3 service restart` after toolkit setup to refresh its environment.

For existing workspaces, run `enable-context.ps1` from VEGINSTR once to update
the scheduled task. Run `install-tools.ps1 -CurrentUser` from the same drive
for a foreground install. The manifest lists the coding agents, Git and GitHub
CLI, search and shell utilities, mise, language runtimes, and infrastructure
clients. Each pinned archive or executable is downloaded in the guest and
checked against its SHA-256. Claude Code, Grok, Antigravity, and Muse use their
native Windows installers and keep their vendor update mechanisms. These
installers run only when the command is missing. [Windows toolkit manifest](tools.json)

The managed first sign-in installs the x64 Visual C++ Redistributable if the
guest needs it. The per-user online installation also uses rustup to install Rust, Cargo,
Clippy, rustfmt, and rust-analyzer. Linking MSVC binaries requires the Microsoft
C++ Build Tools. Docker includes native clients for an owner-configured engine
and registers the Buildx and Compose plugins in Docker's plugin directory.
The Linux container engine, Linux system utilities, and Ubuntu template-specific
services remain available in Ubuntu workspaces. Provider authentication is
configured per workspace.

Run `check-tools.ps1` as the workspace user to see which executables a fresh
shell selects. If an existing workspace needs the C++ runtime or its Program
Files install shadows the user toolkit, run `enable-context.ps1 -PrepareToolkit`
from elevated PowerShell as `veg`. This moves the old toolkit directories to the
end of the user's PATH and keeps their binaries available during installation.
For offline use, install the Visual C++ Redistributable and provide the pinned
files with `-AssetsDirectory` and their original filenames. Run
`check-tools.ps1 -PortableOnly` for the Program Files or offline install.
[Microsoft Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/)

## Configure access on a manually networked VM

Use this procedure on a separately managed VM with owner-approved guest networking.

First create the Windows owner login and assign the guest's reserved IPv4 address. Run `configure-access.ps1` with that account, the reserved guest and node addresses, and an owner Ed25519 public-key file. Pass `-BrowserPublicKey` with a file holding one bare Ed25519 key to also allow a restricted terminal as `veg`; the owner key file may then be empty. Run the script from the VM console or node guest-management channel because it restarts OpenSSH. If the server capability is absent, Windows needs access to its Features on Demand source.

```powershell
.\configure-access.ps1 -GuestAddress $GuestIPv4 -NodeAddress $NodeIPv4 `
    -OwnerUser $WindowsLogin -OwnerPublicKeys $OwnerKeyFile
```

The guest accepts the owner's public-key SSH login from the node. A manually managed VM needs an owner-authorized route to the guest's SSH port before you can set up a client alias. Have the owner verify the SSH host key using the public key printed by the trusted setup path. Replace `workspace-alias` with your configured SSH alias. For a shell, run `ssh workspace-alias powershell.exe`. For Remote Desktop, keep the following tunnel running and open `127.0.0.1:13389` in an RDP client. Authenticate with the Windows workspace account.

```sh
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:13389:127.0.0.1:3389 workspace-alias
```

The guest blocks inbound RDP on its VM network adapters and allows only local SSH forwarding to its loopback RDP listener. This pilot limits SSH to the owner and the node address. Peer SSH and forwarding to the T3 server are future integration work. Keep the node's jump policy on guest SSH and retain Network Level Authentication. Run `check-access.ps1 -GuestAddress <reserved-ip>` after provisioning and require `VEGETABLEOS WINDOWS ACCESS READY`. Verify the desktop sign-in through the owner tunnel and confirm that TCP 3389 is unreachable directly from the workspace network.
