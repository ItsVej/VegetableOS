# Install VegetableOS

Build the generic installer and the `veg` CLI, personalise one USB stick, and
boot the PC you want to use as your hub. The same stick can add more PCs later.

## Before you begin

- **Build computer.** Use an x86-64 Linux host with Git, Rustup, a C compiler
  and linker, Python 3.11 or later, curl, Docker, OpenSSH, mise and pnpm.
  The checkout pins Node 24 in mise and pnpm in `package.json`. Check the
  [build host requirements](dev-bench.md#prerequisites)
  for Docker, KVM and disk space.
- **Target computer.** Use a spare x86-64 PC with hardware virtualisation and
  UEFI boot enabled. For this installer, boot with Secure Boot off. Use an
  internal drive of at least **167 GiB** for the default workspace storage
  layout. Drives from **64 GiB** up to that threshold can install the OS
  without the default workspace pool. See the [storage sizing reference](personalised-install-reference.md#root-and-workspace-pool-sizing).
- **USB stick.** Use at least **8 GB**, with enough room for the ISO you build.
  Back it up. Writing the installer erases it.
- **Owner access.** Have a Cloudflare-managed domain and access to its account
  dashboard. The wizard opens a link for creating a short-lived API token
  with the required DNS, Tunnel and Access permissions. Bring an OpenSSH
  public key or let the wizard generate a dedicated key pair. Keep the private
  key on your preparation computer.

Back up the target PC and disconnect any external storage you want to keep.
Installation erases the disk you select. Prefer wired Ethernet for the first boot.

## 1. Get the source and install the CLI

Signed downloads are pending. Clone the repository on your build computer. If
you already have a Git checkout below `~/Projects/_agent-work/`, use it. The
template builder checks that path before starting a privileged Docker build.

```sh
mkdir -p "$HOME/Projects/_agent-work"
git clone https://github.com/ItsVej/VegetableOS.git "$HOME/Projects/_agent-work/VegetableOS"
cd "$HOME/Projects/_agent-work/VegetableOS"

cargo build --locked --release -p veg-cli
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/veg "$HOME/.local/bin/veg"
export PATH="$HOME/.local/bin:$PATH"
veg --version
```

The checkout pins the Rust toolchain. Add `$HOME/.local/bin` to your shell's
PATH if you want to use `veg` in later terminal sessions. You can also run
`target/release/veg` directly without installing it.

## 2. Build the generic ISO

From the repository root, build the Ubuntu workspace template before the
installer. Install the pinned Node runtime and JavaScript dependencies first.
The template builder uses Biome from those dependencies. The Docker build can
take a while.

```sh
mise install
mise run install
mise exec -- cargo xtask template
mise exec -- cargo xtask iso
veg iso inspect target/iso/vegetableos-live.iso
```

The output is `target/iso/vegetableos-live.iso`. Keep this generic ISO as your
reusable base. It carries no fleet credentials. See the [image build guide](../image/README.md)
for details.

## 3. Create your personalised installer

### Run the wizard as your normal user

Use fleet mode even if you are starting with one PC. The wizard asks for the
machine count, including the hub, and how many days the join credential should
last. The clock starts when you answer the wizard. The expiry appears in the
wizard review and in `veg iso inspect`.

The wizard also asks for your owner account and SSH key, install disk rule,
network settings and Cloudflare access. Review the disk rule and whether it
allows overwriting an existing installation before creating the installer.

```sh
mkdir -p -m 700 "$HOME/vegetableos-media"
veg iso personalize --fleet --iso target/iso/vegetableos-live.iso \
  --out "$HOME/vegetableos-media/vegetableos-fleet.iso"
veg iso inspect "$HOME/vegetableos-media/vegetableos-fleet.iso"
```

On macOS, install the CLI from source as in step 1, copy the generic ISO
from the Linux build host, and substitute its local path for `--iso`. Use
a new output filename. If you plan to write with `veg` on Linux or want to
reuse your answers before the first boot, tell the wizard to save the answers
to `$HOME/vegetableos-media/vegos.toml`, using the full path in the prompt.

Two codes appear after creating the media, once. Keep the **setup code** until you
have signed in; it expires in 14 days. Write down the **recovery code** and keep
it with your important papers or in your password manager: it brings the fleet
back [if the hub's disk dies](when-the-hub-is-down.md#its-disk-died). Revoke the short-lived Cloudflare API token after setup.
[Cloudflare setup and token permissions](runbooks/hub-bootstrap.md)

### Put the installer on one USB stick

Use a local disk imager to write the **whole saved ISO** to **one** stick.
On Linux, you can instead use the verified CLI writer below with your saved
TOML. In both cases, choose a fresh stick or fully scrub one with older or
unknown history before reuse. The ISO, TOML and USB stick contain private
fleet settings.

On Linux, list the connected drives and identify the USB stick by size,
model and transport.

```sh
lsblk -o PATH,SIZE,MODEL,TRAN,TYPE,MOUNTPOINTS
```

Unmount each of its mounted partitions using your file manager or
`udisksctl unmount -b /dev/sdX1` with the actual partition path.

For a stick previously written by a disk imager, `dd`, or an older `veg`,
or one with unknown history, run the full scrub first. Replace `/dev/sdX`
with the whole USB device you identified. This erases that whole device.

```sh
sudo "$HOME/.local/bin/veg" iso scrub --full /dev/sdX
```

To use the **Linux CLI writer**, use the generic ISO and the saved TOML.
Replace `/dev/sdX` with the whole USB device, such as `/dev/sdb`. Check the
device shown by `veg`, then type `ERASE`. The CLI verifies the write.

```sh
sudo "$HOME/.local/bin/veg" iso personalize --fleet \
  --iso target/iso/vegetableos-live.iso \
  --config "$HOME/vegetableos-media/vegos.toml" --device /dev/sdX
```

If you are running the checkout binary directly, substitute
`"$PWD/target/release/veg"` for `"$HOME/.local/bin/veg"`. This command creates
fresh media and prints new codes. Use the codes for the stick you actually
boot. If you used a disk imager to copy the saved ISO, keep the codes from the
original wizard.

### Retry before installing the hub

If a write was interrupted before any machine booted the media, reuse
the saved TOML with the Linux CLI writer or create a fresh file.

```sh
veg iso personalize --fleet --iso target/iso/vegetableos-live.iso \
  --config "$HOME/vegetableos-media/vegos.toml" \
  --out "$HOME/vegetableos-media/vegetableos-retry.iso"
```

Scrub the earlier copy and keep the codes from the successful retry.
After the hub claims the stick, reuse that physical stick for additional
machines. Recreating media from the unclaimed file could attempt another
hub claim. See the [installer reference](personalised-install-reference.md#non-interactive-use)
for single-machine media, overrides and a separately saved `hub.toml`. The
browser configurator requires a signed release manifest.

## 4. Boot the hub and open Canopy

1. Boot the hub from the USB device in its UEFI boot menu. The first machine
   to boot the stick becomes the hub. The installer verifies erasure of the
   hub block, displays the selected disk and starts installation automatically.
   Review the disk rule in the wizard before booting.
2. Wait for the installation-complete message and for the machine to power
   off. Remove the USB stick, keep it for any additional machines, and power
   the hub on from its internal disk. Wait for the dashboard URL on its console.
   Read the console error if installation or first boot fails.
3. Open the dashboard URL, sign in with the emailed Cloudflare code, and enter
   the Canopy setup code. Choose **Create your passkey**.
4. Follow [Start work from Canopy](start-work.md) to create a workspace and
   open it in T3 Code.

## 5. Add machines and retire the media

Boot each additional machine from the **same** stick while the hub is online
and reachable on the LAN. Install before the join credential expires. When
each machine powers off after installing, remove the stick and power it on.
In Canopy, open **Machines → Welcome a machine**. Select the new machine,
compare its fingerprint with the one on its console, and review the selection.
Choose **Approve with passkey**. [Fleet adoption](adoption.md) explains the
checks. You can [remove a machine](remove-a-machine.md) later.

After the final installation, scrub the stick and each saved ISO. On Linux,
check the USB path again before running the scrub. These commands clear the
personalised settings. Repeat the file command for every copy you saved,
including any retry ISO.

```sh
sudo "$HOME/.local/bin/veg" iso scrub /dev/sdX
veg iso scrub "$HOME/vegetableos-media/vegetableos-fleet.iso"
```

Use the [media recovery guidance](personalised-install-reference.md#one-stick-for-the-fleet-version-2)
for older or lost media. For an expired setup code or inaccessible dashboard,
see [owner recovery](owner-authorisation.md) and the [Access runbook](runbooks/access.md).

## Add a Windows 11 Pro workspace

Install VegetableOS on the physical machine first. For Windows workloads,
use the [Windows workspace guide](../templates/windows-11/README.md#create-a-windows-workspace-in-canopy)
to install Windows from your own ISO into an Incus builder VM, publish a
private image on the node, and select **Windows 11 Pro** when creating a
workspace in Canopy. The Windows pilot uses the Incus console for its
offline setup.
