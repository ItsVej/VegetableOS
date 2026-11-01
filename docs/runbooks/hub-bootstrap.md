# Bootstrap the hub

Run `veg cloudflare setup` on the owner's trusted computer before personalising
fleet media. Only the hub needs Cloudflare; nodes and workspace VMs do not.

```sh
veg cloudflare setup --zone example.com \
  --owner-email owner@example.com --hub-out hub.toml
veg iso personalize --fleet
```

For a new fleet, press Enter at the fleet ID prompt to create one. Next steps
prints it, and `hub.toml` records it. Leave the fleet ID empty at personalise
Step 1 and choose that file at Step 5; check the ID in Review and keep it for
recovery. Rotation reuses the existing hub block's ID by default;
a mismatched import offers to correct Step 1 or choose another file.
Defaults are `vegos.<zone>` for the UI and `vegos-ssh.<zone>` for SSH. Both must
be one level below the zone for Universal SSL. The wizard prints a user-token
template link and the exact permissions to add/check by hand:

- Account: Cloudflare Tunnel Edit.
- Account: Access: Apps and Policies Edit.
- Account: Access: Organizations, Identity Providers, and Groups Read.
- Zone: DNS Edit and Zone: Zone Read, restricted to the one zone.
- Select the matching account. Under TTL, set the end date to tomorrow. Setup
  accepts 15 minutes to 48 hours remaining. The
  template cannot pre-fill Tunnel, the account/zone restriction or expiry. Its
  documented JSON permission keys pre-fill only part of the form: check all five
  rows against the numbered instructions, adding missing rows and removing extras.

Paste the token once into the hidden prompt. Automation passes one line on stdin
with `--non-interactive`; there is no token argument or environment variable.
An inactive token, missing/invalid expiry, less than 15 minutes remaining or more
than 48 hours remaining is refused before provisioning. The existing RFC 3339
parser validates the calendar date and UTC offset without running `date`.
Never put the token in shell history. `--plain` selects the existing
frameless ASCII wizard theme; `NO_COLOR` disables colour.

Setup creates a locally managed tunnel with 32 random secret bytes, proxied
CNAME records and two exact-hostname self-hosted Access applications. Each allows
only the owner email, uses a 15-minute session, and requires Cloudflare independent
MFA restricted to `security_key`. Before any changes, setup reads the Access
organisation and requires independent MFA enabled with security keys allowed.
Enable this yourself in Zero Trust if refused; setup never changes organisation
settings. An MFA rejection or read-back mismatch aborts;
it never falls back to OTP or ordinary IdP MFA. It reads the team domain and both
AUD tags back and checks unauthenticated redirects to the exact HTTPS Access team
domain without following them or sending credentials. DNS/Access propagation can
cause a safe refusal; inspect the account and retry instead of bypassing a check.
The redirect check retries connection failures and 5xx responses at most twice,
with short delays; a wrong status or redirect location is refused immediately.
Read-back accepts extra response metadata and missing empty require/exclude
arrays, but checks the exact owner, security-key-only MFA and 15-minute session.
Both the per-app policy list and reusable app attachments must describe the same
sole owner policy wherever returned; an additional policy is refused. Reusable
policies are always fetched individually, even when embedded in an app response.
A missing `app_count` or a count exceeding the managed apps refuses before changes.
An existing
DNS record is updated only if it is a CNAME to the previous managed tunnel. A
conflict names the record and stops before making changes.

The command shows a diff and asks before writing its managed `~/.ssh/config`
block. No skips the alias and continues setup. An unchanged managed block is
reported in one line. It configures `cloudflared access ssh`, the hub user
(default root), and
`ForwardAgent no`. The entry is a jump host, **never a T3 Code session target**;
workspace entries arrive in #VOBP4T9. Existing unrelated content and file mode
are preserved. Existing SSH options, especially an earlier matching Host or
Match, can affect effective SSH settings: inspect `ssh -G veg-hub-<FLEET-UUID>`.
A symlinked `~/.ssh/config` is refused when writing. For dotfile managers, use
`--ssh-config ~/.ssh/vegetableos.conf` with a regular file, then add
`Include ~/.ssh/vegetableos.conf` at the top of your own config. Inspect the
effective config after including it; keep your private keys on your workstation.

`hub.toml` is private (0600); import it at personalise Step 5 or use
`--config profile.toml --hub-block hub.toml`. It carries a sibling `fleet_id`
and a `[cloudflare]` block with the media schema's SSH tunnel ID, credentials
JSON, hostname, Access team and SSH AUD. Personalise refuses a mismatched fleet
ID before publishing media; a mismatch offers the imported ID or another file.
The binding is rechecked after review edits and before writing. The fleet ID is
import metadata, not a new media field.
Both Access
applications are checked, but UI origin provisioning is a later task; the current
media schema consumes SSH only. No node or image changes are needed here.

Setup asks for the output path before the fleet ID and checks the chosen file.
Existing output is refused unless `--force`. `--force` replaces only a hub
block from setup, valid or damaged; any other file, or one setup cannot read,
is refused. A valid existing hub block supplies the fleet ID; press Enter to
rotate that fleet. A different typed or explicit ID is refused; choose a new
`--hub-out` file for a new fleet.
If the block is damaged, setup cannot recover its fleet ID:
`--force` requires `--fleet-id`, or a typed ID at the interactive prompt, and
warns before replacing the block. For recovery, run setup with
`--force --hub-out <path> --fleet-id <the fleet's ID>`, or move the file away.
Non-interactive setup requires `--fleet-id` unless the existing block supplies it.
A rerun with the same fleet ID **rotates** the tunnel: a new name/UUID/secret,
existing Access apps and DNS updated in place, and the old tunnel deleted only
after checks and local outputs succeed.
**Before rotating a live hub, stop its `vegetableos-cloudflared.service`** over
verified local owner SSH or console, and wait for its tunnel connections to close.
This is an owner operation; setup never connects to or stops the hub. Rotation
replaces the credential; personalise and install again, or deliberately transfer the new credential to the existing hub. Do not
reuse a consumed hub block. Before all remote security read-backs pass, failure
rolls back creations and updates. After that checkpoint, setup keeps the remote
objects and a private `<hub-out>.resume` file: rerun the same command with a fresh
token to recheck and resume, or add `--restart` to restore/delete the saved changes
and start fresh. See [resume and secret handling](access.md). Cleanup errors are
reported explicitly for owner reconciliation.
A lost create response is reconciled by its unique managed name before cleanup.
An interrupted process or an unresolvable API outcome still needs manual
inspection; no local transaction can make a remote API atomic. Once the validated
new rotation and its local outputs are in place, an uncertain old-tunnel deletion
keeps the new rotation and reports the uncertainty. Restoring the old credential
at that point could restore one that has already been revoked. A deletion refused
because the old tunnel still has connections is deferred too: the new outputs
are kept. Stop the old hub's cloudflared, wait for the old connections to close,
then delete only the superseded tunnel in the dashboard. Do not rerun rotation
while multiple managed tunnels remain; reconcile them first. Update/reinstall
the hub with the new private block and repeat the explicit Access check below.

## Revocation

Revoke the setup token **now**, at the dashboard's API tokens page printed by the
command: <https://dash.cloudflare.com/profile/api-tokens>. The token is never
stored. The owner revokes it: self-deletion would require the broader API Tokens
Edit permission, which setup does not request. `Zeroizing` clears owned buffers;
it cannot clear copies in cliclack, stdin, HTTP headers, the allocator or OS
buffers, so complete in-memory erasure is not promised. Deleting the token does not revoke the separate tunnel credential.
Protect
Cloudflare's account itself with a hardware key. Keep hub blocks and personalised
media out of Git and logs; scrub media and rotate exposed credentials.

## Founder-present dry run

This is still required against the real account; loopback mocks do not prove
account support. Record only non-secret evidence:

- [ ] Save the redacted organisation response with independent MFA **on and off**.
      Confirm setup tells them apart and the off case stops before any mutation.
      Setup requires non-empty `allowed_authenticators` containing `security_key`
      and a non-empty `session_duration`; `mfa_disabled: true` refuses, while the
      absent or false field is accepted. `mfa_required_for_all_apps` is ignored,
      whether absent, false or true: each managed app requires MFA itself.
      Do not force MFA on unrelated apps.
      Confirm **Settings > Authentication** is the current Zero Trust menu path
      for enabling Access MFA, allowing Security key and setting an MFA session duration;
      that menu path is **to be confirmed at this dry run**. Setup never changes it.
- [ ] Open the token link and check the name and documented permission rows
      pre-fill as expected. Add Tunnel and any other missing row, remove extras,
      and select the correct account and specific zone.
- [ ] Verify the date-based TTL picker: tomorrow leaves
      15 minutes to 48 hours. Check the command's boundary refusals match the
      actual end-of-day expiry returned by token verification.
- [ ] Inspect both apps' attached policies: the per-app list and reusable app
      `policies` array, whichever are returned, match the sole owner policy. Save
      the redacted response shape, including extra fields/omitted empty arrays,
      and confirm setup's read-back accepts it without weakening the checks.
- [ ] Stop the existing hub tunnel, then rerun setup with `--force`, pressing Enter
      at Fleet ID to reuse `hub.toml`'s ID. Confirm the two apps retain their sole
      owner policy references, DNS rotates, old tunnel retires, and SSH is unchanged.
      Save redacted app/policy responses, including attachment and `app_count`
      fields. A policy shared with unmanaged apps must be refused before mutation.
- [ ] An unauthenticated request to each hostname redirects to the exact team.
      A different identity is denied. A **non-security-key login is denied for
      both UI and SSH hostnames**, and owner hardware-key login succeeds.
- [ ] Verify effective workstation SSH config and origin-side JWT validation.
- [ ] List the account's OAuth scopes (`GET /oauth/scopes` under `/client/v4`)
      with an appropriate owner-authorised credential. Record names/IDs for
      Tunnel, Access and zone-scoped DNS edit for the follow-up, never credentials.
      OAuth is a follow-up only if those scopes exist.
- [ ] Revoke the setup token, confirm revocation, and protect the private hub block.

## Install and explicitly activate

Install using the [personalised installation guide](../personalised-install.md).
The tunnel stays **disabled** after install: setup's cloud checks are not the
owner's acknowledgement. Keep verified console/key-only LAN SSH available.
Before activation, inspect `/etc/cloudflared/config.yml`. SSH ingress must retain
`originRequest.access` with `required: true`, the exact pinned team and SSH AUD.
After the owner verifies the live Access policy and denied identities, acknowledge
that exact config on the hub:

```sh
install -o root -g root -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED
restorecon -RF /etc/cloudflared
systemctl enable --now vegetableos-cloudflared.service
```

The root-owned 0600 acknowledgement must match the config byte for byte; changes
invalidate it. Compare the recorded SSH host fingerprint when testing through
Access. If origin-side JWT validation prevents connection, stop and investigate;
never disable it. Access login never approves a fleet operation: each node still
verifies the owner's passkey itself. Complete the hardware evidence below.

## Appendix: manual bootstrap and recovery

These manual steps support generic installs and recovery. Prefer setup and hub
block import. For manual Tunnel/DNS creation, use the same short-lived scoped API
token and locally generated credential described above, through the Cloudflare
API; never use `cloudflared tunnel login` or `cert.pem`. Setup is the
single writer of the workstation's managed SSH block.

To import manually prepared settings into personalise, write `hub.toml` by hand
on the owner's computer with mode 0600 (Step 1 can take its fleet ID from this file):

```toml
fleet_id = "<FLEET-UUID>"

[cloudflare]
tunnel_id = "<TUNNEL-UUID>"
credentials_json = '''{"AccountTag":"<ACCOUNT-ID>","TunnelID":"<TUNNEL-UUID>","TunnelSecret":"<BASE64-32-BYTE-SECRET>"}'''
ssh_hostname = "vegos-ssh.example.com"
access_team = "<TEAM-NAME>"
access_aud = "<SSH-APPLICATION-AUD>"
```

Create a **locally managed** tunnel via the API using a locally generated secret
of 32 random bytes, base64 encoded, with `config_src: local`. The dashboard makes
remotely managed tunnels and does not let you supply this local secret; its
connector token is not a credentials JSON file. Create both owner-only Access
apps/policies and verify organisation MFA and read-backs exactly as above before
publishing proxied CNAMEs. Fill the five Cloudflare fields from the resulting
local credential and verified Access app. Do not copy setup's API token into
this file. Run `veg iso personalize --fleet`, leave the fleet ID empty at Step 1,
then choose this private `hub.toml` at Step 5 and check the ID in Review
(or use `--config ... --hub-block ...`).
The wizard imports this format; it does not ask for a separate JSON file or AUD.
The remaining console steps support recovery of an already generic install.

For guided personal media and reusable `vegos.toml`, see
[personalised installation](../personalised-install.md). Personalised configurations are consumed by the installer; the procedure below
is the generic/manual recovery path.

Every numbered step below needs the **owner**. This is a hardware procedure;
software/QEMU evidence does not complete it. Keep the console and local key SSH
available until Access SSH has been verified. No agent should create a tunnel,
request account tokens, copy credentials, or change this machine remotely.

1. **Owner — identify disks and write the generic ISO to a USB stick.** Build on
   the ProBook dev bench with `cargo xtask iso`. On a trusted machine inspect
   `lsblk -o NAME,MODEL,SERIAL,SIZE,TRAN,MOUNTPOINTS` and positively identify the
   disposable USB stick. Unmount its partitions, then write the whole device:
   `sudo dd if=target/iso/vegetableos-live.iso of=/dev/disk/by-id/<USB-ID> bs=4M conv=fsync status=progress`.
   This overwrites the ISO's length of that USB stick; if the stick held a
   personalised image before, run `veg iso scrub --full` on it first. Never select
   the internal CachyOS disk or the external target SSD as the `dd` output. Record
   the ISO hash.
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

   Create a locally managed named tunnel with a locally generated 32-byte secret,
   and proxied CNAME records for both UI and SSH to
   `<TUNNEL-UUID>.cfargotunnel.com`, through the API. Create both
   Access applications before publishing routes. Write the private `hub.toml`
   above for personalise; keep only this tunnel's local JSON for console recovery.

   Use an owner-domain hostname, never the separate registrable guest domain.
   Keep the short-lived setup API token in memory on the trusted machine; revoke it afterwards.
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
   (WebAuthn) through Cloudflare independent MFA, with
   `mfa_config.allowed_authenticators = ["security_key"]`. Stop if unsupported. An email OTP or ordinary MFA alone does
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
8. **Owner — verify workstation SSH transport.** If setup wrote the managed
   block, inspect `ssh -G veg-hub-<FLEET-UUID>` and use that alias. Manual recovery
   can use a one-shot command without creating a competing managed entry:

   ```sh
   ssh -o 'ProxyCommand=cloudflared access ssh --hostname %h' \
     -o ForwardAgent=no root@<SSH-FQDN>
   ```

   Keep the owner's private key local. Complete Access identity/hardware-key
   login and compare the SSH host fingerprint with step 3. Confirm this succeeds
   with `originRequest.access.required: true` still present in the rendered
   config: cloudflared on the hub must validate the Access JWT before reaching sshd.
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

Access wildcard hostname matching uses complete labels (`*.example.com`), plus
`*` for an all-host scope. Mid-label patterns such as `vegos-*.example.com` are
not Access wildcard hostnames, so setup does not treat them as hostname globs.
Path scopes are checked by their hostname before the first slash. The live-account
wildcard behavior remains part of the founder-present API check, not an offline claim.
