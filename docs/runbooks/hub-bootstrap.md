# Bootstrap veg-xps-01 (owner at the console)

For guided personal media and reusable `vegos.toml`, see
[personalised installation](../personalised-install.md). Config consumption lands
in #VOBP1T17; the procedure below uses the current generic installer.

Every numbered step below needs the **owner**. This is a hardware procedure;
software/QEMU evidence does not complete it. Keep the console and local key SSH
available until Access SSH has been verified. No agent should create a tunnel,
request account tokens, copy credentials, or change this machine remotely.

1. **Owner — identify disks and write the generic ISO to a USB stick.** Build on
   the ProBook dev bench with `cargo xtask iso`. On a trusted machine inspect
   `lsblk -o NAME,MODEL,SERIAL,SIZE,TRAN,MOUNTPOINTS` and positively identify the
   disposable USB stick. Unmount its partitions, then write the whole device:
   `sudo dd if=target/iso/vegetableos-live.iso of=/dev/disk/by-id/<USB-ID> bs=4M conv=fsync status=progress`.
   This destroys that USB stick. Never select the internal CachyOS disk or the
   external target SSD as the `dd` output. Record the ISO hash.
2. **Owner — attach the external SSD to XPS-01 and identify its serial.** Record
   the internal disk's identity and partition layout before installation. The
   internal CachyOS disk must never be selected. For the strongest protection,
   disconnect/disable the internal disk during installation. Boot the USB in
   UEFI mode. The installer automatically installs when exactly one blank disk
   exists; identify the SSD beforehand or disconnect other disks first. If it
   aborts (ambiguous or already populated disks), its screen lists each disk's
   model, serial, size and data status. Copy the SSD's exact serial from that
   table; do not guess from `/dev/sdX` ordering. Reboot the USB, press `e` on the
   live install menu and append `veg.disk=<SSD serial>`. That explicitly permits
   erasing the named disk, including existing data. This is the **live** menu;
   the installed hub's editor will be disabled. Keep the abort-screen photo.
3. **Owner — first installed boot.** Remove the USB after installation powers
   off, then select the external SSD's UEFI removable-media fallback
   `EFI/BOOT/BOOTX64.EFI`. Root is locked in the generic image: there is no
   initial password or automatic root login. For this one trusted physical
   bootstrap boot, press `e` in the installed systemd-boot menu (before init
   disables it), append `systemd.debug_shell=1`, and boot. Switch to tty9 with
   Ctrl+Alt+F9 for the temporary root console. This per-boot edit must not be
   added to the persistent BLS entry. Verify `lsblk -o NAME,MODEL,SERIAL,SIZE,MOUNTPOINTS`,
   `/` and `/boot` are on the SSD and the CachyOS disk is untouched. Installed
   nodes have their own SSH host keys; record the Ed25519 host-key fingerprint
   with `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`. Reserve the new
   `veg-xps-01` DHCP identity separately from `lk-db-xps-01`.
4. **Owner — install only the owner's public key from removable media.** Never
   copy its private key. A file can contain several public keys, or repeat
   `--owner-ssh-key` for multiple files (1–8 keys, deduplicated). At the console run:

   ```sh
   veg-node init --hub --owner-ssh-key /path/to/owner.pub --dry-run
   veg-node init --hub --owner-ssh-key /path/to/owner.pub
   hostnamectl --static
   sshd -t
   bootctl --print-esp-path
   cat /boot/loader/loader.conf
   ```

   Verify owner-key SSH locally against the recorded host fingerprint, then reboot
   before publishing anything. The temporary debug shell must disappear:
   `systemctl is-active debug-shell.service` must report `inactive`, and
   `/proc/cmdline` must not contain `systemd.debug_shell`. Continue the remaining
   hub commands over that verified local owner-key connection (or remain at the
   first console until ready to reboot, keeping the tunnel stopped).
   Default hostname is `veg-xps-01`; `/etc/vegetableos/role` becomes `hub`.
   Bootstrap replaces root's authorized keys with exactly this one key (Ed25519,
   RSA, ECDSA or their supported OpenSSH security-key variants; no certificates,
   options, private keys or multiple lines). Run from the console: SSH is stopped
   while configuration changes and stays stopped on validation failure. Existing
   `Match` policies and arbitrary `Include` paths are refused; bootstrap supports
   the reviewed Fedora configuration. A managed systemd drop-in fixes the sshd
   executable/config path instead of inheriting Fedora's `$OPTIONS`; init verifies
   effective `ExecStart` and refuses conflicting later overrides before startup.
   A rerun is byte- and metadata-identical.
5. **Owner — on a trusted machine, create a named tunnel and DNS route.** Use
   an already authenticated Cloudflare account protected with a hardware key:

   ```sh
   cloudflared tunnel create vegetableos-owner-ssh
   cloudflared tunnel route dns <TUNNEL-UUID> <SSH-FQDN>
   ```

   Use an owner-domain hostname, never the separate registrable guest domain.
   Keep account credentials (`cert.pem`, API tokens) on the trusted machine.
   Create the exact-hostname Access application as described in step 6 before
   rendering its configuration. In Zero Trust, find the team name under
   **Settings → Custom Pages → Team domain** (the label before
   `.cloudflareaccess.com`). Find the application's **Application Audience (AUD)**
   tag under **Access → Applications → your SSH application → Overview**.
   Use the 64-character lowercase hex AUD tag, not an account ID or a token.
   At the hub console rerun init with **all four** tunnel arguments:

   ```sh
   veg-node init --hub --owner-ssh-key /path/to/owner.pub \
     --tunnel-id <TUNNEL-UUID> --ssh-hostname <SSH-FQDN> \
     --access-team <TEAM-NAME> --access-aud <AUD-TAG>
   ```

   This renders `/etc/cloudflared/config.yml` and a disabled
   `vegetableos-cloudflared.service`. It never starts or enables the tunnel.
6. **Owner — create and verify Access before placing credentials or publishing.**
   Create one self-hosted Access application for the **exact SSH hostname**.
   Allow only the owner's email/identity **and** require a hardware security key
   (WebAuthn) through the IdP's enforced authentication policy or supported Access
   authentication-method requirement. An email OTP or ordinary MFA alone does
   not satisfy this. Set a short session (15 minutes), no bypass, no broad
   allow/service-token policy on this SSH hostname. Check Access denies an
   unauthenticated user and a different identity. Record evidence without tokens.
   The local bootstrap cannot verify a remote Access policy. Only after verifying
   it, create the acknowledgement at the hub console:
   `install -o root -g root -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED`.
   The acknowledgement must be a regular file containing this exact config;
   UUID, hostname, team name or AUD changes invalidate it. The SSH ingress
   requires origin-side Access JWT validation (`required: true` with the pinned
   team and AUD); the acknowledgement covers those exact values too. A changed bootstrap disables an existing
   tunnel unit, so verify the new application before explicitly re-enabling it.
7. **Owner — copy only this tunnel's credentials JSON to the hub.** Use removable
   media or previously verified key-only local SSH; verify the hub host key.
   Install it as root at `/etc/cloudflared/<TUNNEL-UUID>.json`, mode `0600`:
   `install -o root -g root -m 0600 /path/to/<TUNNEL-UUID>.json /etc/cloudflared/<TUNNEL-UUID>.json`.
   Run `restorecon -RF /etc/cloudflared`, then
   `systemctl enable --now vegetableos-cloudflared.service`.
   The unit's credential-path condition skips startup without the JSON; preflight
   also requires root ownership, mode 0600 and the root-owned 0600 Access acknowledgement matching the exact config. Nothing
   containing a tunnel credential belongs in Git, evidence logs or a workspace VM.
8. **Owner — configure the workstation's `~/.ssh/config`.** Use the matching
   private key already on the workstation and its installed `cloudflared`:

   ```sshconfig
   Host veg-xps-01-access
       HostName <SSH-FQDN>
       User root
       IdentityFile ~/.ssh/<OWNER-PRIVATE-KEY>
       IdentitiesOnly yes
       ProxyCommand cloudflared access ssh --hostname %h
       ForwardAgent no
   ```

   Run `ssh veg-xps-01-access`, complete Access identity/hardware-key login and
   compare the SSH host fingerprint with step 3. Confirm this succeeds with
   `originRequest.access.required: true` still present in the rendered config:
   cloudflared on the hub must validate the Access JWT before reaching sshd.
   If `cloudflared access ssh` cannot connect with origin validation enabled,
   stop the tunnel, record the client/server versions and non-secret failure
   output as a failed hardware check, and investigate the supported Access SSH
   transport before proceeding. Do not remove or disable origin validation to
   make the test pass. Cloudflared provides the SSH
   byte stream to localhost:22; this ProxyCommand needs no sshd TCP forwarding.
   All agent, TCP, Unix-socket, X11 and tunnel forwarding is disabled. A future
   `ProxyJump`/`ssh -W` through the hub to another node **does** need a separately
   reviewed, destination-restricted forwarding policy; it is not enabled here.
   Access is an outer gate, never a fleet-operation approval. Nodes will verify
   owner passkeys themselves; this bootstrap adds no approval API or guest tunnel.
9. **Owner — complete and record hardware evidence.** Follow the
   [rollback runbook](rollback.md) and record these plan requirements:

   - [ ] XPS-01 boots headless from the external SSD as `veg-xps-01`.
   - [ ] `cloudflared access ssh` through the workstation ProxyCommand works with
     origin-side JWT validation enabled (record failure if it does not);
     unauthorized identity and unauthenticated access are denied.
   - [ ] Hardware `bootc upgrade`, reboot and `bootc rollback`, reboot are recorded
     in `reviews/p1/rollback-drill.md` with image identities and health checks.
   - [ ] Before/after `lsblk` evidence identifies the untouched internal CachyOS disk.
   - [ ] External SSD fallback boot works across a full power cycle and after a
     `bootc switch` (record exact approved image and `bootctl status`).
   - [ ] Installed ESP has `editor no` before and after switch/rollback, and pressing
     `e` on the installed systemd-boot menu refuses editing.

If init fails, remain at the console, inspect the error and correct it before
rerunning. Never weaken SSH or publish the tunnel to recover access. The unit
stays disabled until the owner's explicit activation; keep it stopped while
changing the Access application. No node credentials or private owner keys are
provisioned by this task.
