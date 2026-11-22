# Install VegetableOS

Build the generic installer and the `veg` CLI, personalise one USB stick, and
boot the PC you want to use as your hub. The same stick can add more PCs later.

## Before you begin

- **Build computer.** Use an x86-64 Linux host with Git, Rustup, a C compiler
  and linker, Python 3, Docker and OpenSSH. Check the [build host requirements](dev-bench.md#prerequisites)
  for Docker, KVM and disk space.
- **Target computer.** Use a spare x86-64 PC with hardware virtualisation and
  UEFI boot enabled. For this installer, boot with Secure Boot off. Use an
  internal drive of at least **167 GiB** for the default workspace storage
  layout. Smaller supported drives can install the OS without a workspace
  pool. See the [storage sizing reference](personalised-install-reference.md#root-and-workspace-pool-sizing).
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
you already have a Git checkout in the supported location, use it for the rest
of the guide.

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
installer. This runs the Docker image pipeline and can take a while.

```sh
cargo xtask template
cargo xtask iso
veg iso inspect target/iso/vegetableos-live.iso
```

The output is `target/iso/vegetableos-live.iso`. Keep this generic ISO as your
reusable base. It carries no fleet credentials. See the [image build guide](../image/README.md)
for details.

## 3. Create your personalised installer

Use fleet mode even if you are starting with one PC. The wizard asks how many
machines you expect to install, including the hub. It also asks for your
owner account and SSH key, install disk selection, Ethernet or Wi-Fi, and
Cloudflare settings. It shows the target disk rule and whether that rule can
erase an existing installation. Review both before creating the installer.
Save the one-time Canopy setup code the wizard displays after writing the
installer. You need it for your first sign-in. It expires in 14 days.

### Write directly to a USB stick on Linux

Insert the USB stick and find its **whole-disk** path. Compare its size, model
and transport with the stick in your hand. Unmount its partitions before writing.

```sh
lsblk -o PATH,SIZE,MODEL,TRAN,TYPE,MOUNTPOINTS
```

Replace `/dev/sdX` below with the whole USB device you identified, such as
`/dev/sdb`. The CLI asks you to confirm the device by typing `ERASE` and
verifies the write before reporting success.

```sh
sudo "$HOME/.local/bin/veg" iso personalize --fleet \
  --iso target/iso/vegetableos-live.iso --device /dev/sdX
```

If you are running the checkout binary directly, substitute `"$PWD/target/release/veg"`.
When run with `sudo`, Cloudflare setup prints an SSH config block. Add that
block to your normal user's `~/.ssh/config` for owner SSH access.

### Save a personalised ISO file

Use this path if you want an image file or are preparing media on macOS.
Build the generic ISO on Linux first. On macOS, build the CLI using step 1
and supply the local path to your copy of the generic ISO. Writing an image
file requires no `sudo`.

```sh
mkdir -p -m 700 "$HOME/vegetableos-media"
veg iso personalize --fleet --iso target/iso/vegetableos-live.iso \
  --out "$HOME/vegetableos-media/vegetableos-fleet.iso"
veg iso inspect "$HOME/vegetableos-media/vegetableos-fleet.iso"
```

The output must be a new filename. Use a local disk imager to write the
**whole image** to **one** USB stick. Choose a fresh stick, or fully scrub a
previously used one first. Booting a second copy of a fleet image can attempt
a second hub claim. See the [fleet media reference](personalised-install-reference.md#one-stick-for-the-fleet-version-2)
for reuse and scrub instructions. The browser configurator requires a signed
release manifest, as described in the [installer reference](personalised-install-reference.md).

### Save your settings for a retry

The wizard can save its answers as a private TOML file. Before the first hub
claim, you can use that file to recreate an interrupted write. The example
assumes you saved a complete fleet config to the indicated path.

```sh
veg iso personalize --fleet --iso target/iso/vegetableos-live.iso \
  --config "$HOME/vegetableos-media/vegos.toml" \
  --out "$HOME/vegetableos-media/vegetableos-retry.iso"
```

For per-machine overrides, single-machine media and a separately saved
`hub.toml`, see the [installer reference](personalised-install-reference.md#non-interactive-use).
Keep personalised ISOs, answer files and USB sticks private. They can hold
tunnel, join and Wi-Fi credentials. Revoke the short-lived Cloudflare API token
after setup. [Cloudflare setup and token permissions](runbooks/hub-bootstrap.md)

## 4. Boot the hub and open Canopy

1. Insert the stick into your hub and select the USB device from its UEFI boot
   menu. Check the install target on the console. The installer claims the hub
   role and verifies that it erased the hub block from the stick before
   installing. Keep the hub on AC power.
2. After installation, let the hub boot from its internal disk. Wait for the
   console to show the dashboard URL. If setup fails, read the console status
   before trying to install again.
3. Open the dashboard URL, sign in with the emailed Cloudflare code, and enter
   the Canopy setup code. Choose **Create your passkey**.
4. Follow [Start work from Canopy](start-work.md) to create a workspace and
   open it in T3 Code.

## 5. Add machines and retire the media

Boot each additional machine from the **same** stick while the hub is online
and reachable on the LAN. Install before the join credential expires.
In Canopy, open **Machines → Welcome a machine**. Select the new machine,
compare its fingerprint with the one on its console, and review the selection.
Choose **Approve with passkey**. [Fleet adoption](adoption.md)

After the final installation, scrub the stick and each saved ISO. On Linux,
check the USB path again before running the scrub. These commands clear the
personalised settings and require the media files to exist.

```sh
sudo "$HOME/.local/bin/veg" iso scrub /dev/sdX
veg iso scrub "$HOME/vegetableos-media/vegetableos-fleet.iso"
```

Use the [media recovery guidance](personalised-install-reference.md#one-stick-for-the-fleet-version-2)
for older or lost media. For an expired setup code or inaccessible dashboard,
see [owner recovery](owner-authorisation.md) and the [Access runbook](runbooks/access.md).
