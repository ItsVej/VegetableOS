# Install VegetableOS

## Before you begin

You need a spare 64-bit computer with UEFI boot, a USB drive (at least 4 GB) that can be erased, and another computer to prepare it. Back up the spare computer: installation erases the selected disk, including its existing operating system and files. Disconnect external storage you do not want the installer to consider.

### Supported-preparation-computer readiness checklist
Before starting, ensure your environment meets these readiness criteria:
- [ ] **Preparation computer**: A Linux or macOS workstation with terminal access, the Rust toolchain (for building CLI from source), OpenSSH, and a modern web browser. On macOS, `veg` personalises to a file (`--out`) and runs `veg workspace ssh-config`; writing the stick itself needs Linux or the in-browser configurator.
- [ ] **Target spare computer**: Dedicated 64-bit x86_64 hardware with UEFI boot enabled (CSM/legacy boot disabled). Connect to wired AC power and preferably wired Ethernet during installation.
- [ ] **USB flash drive**: At least 4 GB storage capacity. The entire drive will be wiped.
- [ ] **Cloudflare domain & token**: An active domain on Cloudflare and an API token with Zone DNS and Tunnel permissions for secure ingress.
- [ ] **Owner access credentials**: Your personal OpenSSH public key (`~/.ssh/id_ed25519.pub` or similar), OR choose to let the `veg` wizard generate a dedicated owner key pair automatically (bringing an existing public key is **not mandatory**).
- [ ] **Console recovery choice**: Decide whether to configure an optional console password (enabling physical monitor/keyboard login) or rely on SSH with your owner key for emergency recovery. If the console password is skipped, physical password login is locked (decision 55 disables root password login), and SSH with your owner key is the sole local recovery route.

### Technical beta preparation & release acquisition
Preparation currently relies on the `veg` command-line tool as a technical beta preparation workflow.

The authentic production release key is pinned in `releases/keys.json`:
- **Label**: `owner release key 2026-11`
- **Public key**: `b0afb1686c19ef502f045b788675707c23c81ac409e0a1a3d69d0c73dc183e4c`

> [!NOTE]
> **Pending founder release decision**: While the authentic production verification key is pinned, official signed release artifacts (generic release ISO, release manifest, and detached Ed25519 signature) are pending the founder's release decision. No signed production release download exists yet.
>
> Until authenticated release artifacts are published, installers cannot be verified through the browser configurator. Early adopters and developers must build the generic base ISO and CLI locally from source using the Rust toolchain:
> ```bash
> cargo build --release -p veg-cli
> # Executable will be located at target/release/veg
> ```
> Do not download binaries or ISOs from unverified third-party sources. The browser configurator strictly enforces cryptographic verification against the pinned production key before personalising, and offers no bypass.

## 1. Personalise your stick

Run `veg iso personalize --fleet` on your preparation computer. The CLI wizard guides you through the process interactively:
1. Enter your email, domain and hostnames (or accept recommended defaults).
2. Follow the guided link to generate your short-lived Cloudflare token and paste it when prompted.
3. The wizard will detect connected USB storage devices and allow you to select your target USB drive directly. It writes and verifies the personalized image safely without needing manual `dd` commands.
4. **Important**: Note the 14-day setup code displayed at the end of the process. It is shown exactly once and cannot be retrieved from the USB stick (only a cryptographic hash is stored on the media).

A version 1 config with `--config` is for a single-machine stick: drop `--fleet`. There is no automatic version 1 to version 2 upgrade. To create a fleet profile, run `veg iso personalize --fleet` without `--config`.

Under sudo, setup prints the SSH alias block. Add it to your normal user's `~/.ssh/config`; setup does not write any SSH config under sudo. New hub and resume files belong to the invoking user; replaced files keep their owner.

Keep the personal installer private: it contains Wi-Fi and tunnel settings. Choose the install disk carefully; unattended installation erases that disk.

## 2. Boot the stick & expected progress

Insert the USB stick into your spare machine and boot from UEFI USB:
1. **Unattended installation**: The installer boots the generic secret-free base image, locates the embedded personalized configuration partition, and writes the OS to the target disk.
2. **Hub claim and reboot**: Before installing the first hub, the installer erases its hub configuration block from the stick and verifies the erasure; failure aborts installation. After installation, the computer reboots. The same stick can then install additional machines awaiting your passkey approval.
3. **Hub initialization**: On first boot, the hub initializes its local storage pool, brings up network interfaces, and launches the Cloudflare tunnel.
4. **Ready state**: When ready, the physical console display shows **"Your garden is ready"**, displaying your public dashboard URL and a QR code to open it.

## 3. Open your garden

Open the dashboard URL. Enter the emailed Cloudflare code, then enter your setup code on Canopy’s welcome screen. Choose **Create your passkey** and use Touch ID, Windows Hello, or your password manager. Canopy signs you in and opens the dashboard. After that, Cloudflare asks for an email code about once a month per browser. Canopy asks for your passkey again after 12 hours without an open dashboard, 7 days after you signed in, or after the hub restarts.

Cloudflare is the front door. Your VegetableOS passkey authorises sign-in and approvals; SSH also requires your owner SSH key. No extra Cloudflare MFA or App Launcher enrollment is needed.

### Recovery and troubleshooting
- **Lost or expired setup code?** If the setup code expires or is misplaced before passkey enrollment, use the documented [local console recovery](owner-authorisation.md) via SSH with your owner key, or at the physical console if a console password was configured.
- **Unreachable network?** Verify Ethernet link lights or check Wi-Fi credentials in your config. The machine requires outbound HTTPS access to establish the Cloudflare tunnel.
- **Target disk errors?** Ensure the machine has an internal disk that meets the minimum size requirements, or specify an exact disk serial in the configuration wizard.

For media safety, automation, format contracts and browser configuration, see the [installer reference](personalised-install-reference.md) and [Access runbook](runbooks/access.md).
