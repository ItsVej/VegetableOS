# Make a personal installer

The generic VegetableOS ISO is secret-free. A personal ISO carries a `vegos.toml` in its `VEGCONFIG` partition: version 1
installs one machine; version 2 installs a fleet from one writable stick. It can hold a
Wi-Fi password, a revocable tunnel credential and a single-use pairing secret.
**Treat the ISO, saved config and USB stick like a password. Fleet sticks stay
sensitive until scrubbed, including after credential expiry.** Keep
copies on a trusted, encrypted disk; do not upload them or commit them to Git.
Only SSH public keys belong here. Never supply a private SSH key or API token.

Write the stick raw with `dd` or the `veg iso` workflow, not Ventoy or an
"ISO mode" file-copy tool. The installer needs the original hybrid GPT even
without a personal config.

The live installer reads the config through the whole boot device's GPT, including
optical and virtual-CD boots. Empty media and the generic README use the usual
blank-disk flow. An invalid config aborts visibly; it never falls back to a
blank-disk install. Selection by serial, rule or largest internal SSD can erase
existing data. Serial and rule targets require one exact match (rules accept
internal disks only; external USB disks need a serial). Every target excludes
the boot medium and is checked again immediately before writing. The selected
disk and reason appear on the screen and serial console.

For version 1, after bootc finishes, the installer writes the config mode 0600 into the new
system's mutable `/var/lib/vegetableos/firstboot.toml`, labelled `var_lib_t`.
It is never part of the image, kernel command line or logs. It then zeroes the
entire 16 MiB VEGCONFIG partition, flushes it and verifies it with `O_DIRECT`
read-back (or aborts if direct block-device I/O is unavailable). A counterfeit stick that fakes writes from its own cache can still pass, so
scrub or destroy a stick you do not trust. **Read-only optical
media still hold secrets:** the console warns you to secure or destroy them.
An erase error aborts visibly; do not assume the stick is clean after an abort.
Erasing local config cannot undo pushes, messages or spend.

On the installed system's first boot, a static conditional oneshot applies the
hostname, role, owner public keys and optional Wi-Fi keyfile (0600). Ethernet
keeps DHCP. Hubs use the same `veg-node init --hub` hardening as manual setup;
nodes retain a 0600 adoption JSON for Phase 8, without performing adoption.
The carried config is deleted on both success and handled failure. A durable
result records `firstboot: ok` or `firstboot: failed:<step>` in the console and
overview. Interrupted runs retain `failed:interrupted`; configuration steps never
retry automatically. SSH and the tunnel refuse to start while setup is incomplete
or failed, including after reboot. Repair a failed installation from the local
console or rebuild the personal media; changing the result file is an owner
operation, not an automated retry. Power loss during the installer's handoff or
first boot can leave a private copy until the next boot, which deletes it; keep
the installed disk physically secure too.

**Tunnel acknowledgement:** the personalised config is not the owner's T15
acknowledgement. First boot stores the credentials at
`/etc/cloudflared/<id>.json` (0600) and renders the origin Access policy through
`veg-node init --hub`, but never writes `ACCESS-POLICY-VERIFIED` or enables the
tunnel. `firstboot: ok` means local setup succeeded. The console and overview say
that the disabled tunnel awaits the owner's Access check.

Follow [T15 step 6](runbooks/hub-bootstrap.md): verify the exact SSH hostname,
owner identity, required hardware key, short session, no bypass and no broad
allow/service-token policy, including denied unauthenticated and other-identity
requests. Then, as root at the console or over firstboot's key-only LAN SSH, run
the exact acknowledgement command:

```sh
install -o root -g root -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED
```

Then run `systemctl enable --now vegetableos-cloudflared.service`. Without a
Cloudflare block, firstboot never enables a tunnel either. No setup step contacts
Cloudflare to create or inspect policy. #VOBP1T20 (`veg cloudflare setup`) is
expected to verify policy by API read-back and may carry a verified
acknowledgement later.

## Root and workspace pool sizing

The default layout is a **100 GiB ext4 root**, bootc's BIOS partition and 2 GiB ESP, and all remaining
space in a blank GPT Linux LVM partition with PARTLABEL `vegetableos-pool`.
A pool is reserved only when the disk is at least **167 GiB**: root + a minimum
**64 GiB** pool + **3 GiB** for the BIOS partition, ESP, GPT and alignment.
Otherwise bootc uses the whole disk for the OS, with **no workspace pool**. The 64 GiB minimum for
install-target selection still applies, including largest internal SSD. This
keeps small host-only installations working without promising workspace capacity.
The live screen, wizard review and `veg iso inspect` explain the rule.

Old configs use the default. Optional strict, versioned overrides accept root
sizes from 32 through 1024 GiB. In v1:

```toml
[install.storage]
version = 1
root_gib = 100
```

For v2 use `[fleet.install.storage]`. A machine override may contain
`[fleet.overrides.storage]` with the same two fields, alongside its existing
`serial` or `dmi` selector; it replaces the fleet storage setting for that machine.
The pool threshold is always `root_gib + 67` GiB (for example 115 GiB with a
48 GiB root). Unknown fields/versions, missing fields and out-of-range sizes abort.
The wizard uses the default; edit a saved config for an override and pass `--config`.

After boot, as root, start Incus with `systemctl start incus.service`, then run
**`veg-node pool ensure`**. The node discovers only the reserved partition on
its own root disk and still verifies it is unused before creation. Hub init and
first boot do not provision storage automatically. See [storage pool](storage-pool.md)
for idempotency, separate storage and conflict recovery. An OS update does not
shrink or repartition an existing whole-disk root; reinstalling erases its data.

## One stick for the fleet (version 2)

### What you do

1. Run `veg iso personalize --fleet --iso generic.iso --device /dev/sdX` on
   your trusted computer. Replace `/dev/sdX` with the unmounted whole USB device.
   Check its model, size, transport and serial, then type `ERASE`. Everything on
   that device is lost. The image is prepared and verified before this prompt.
2. If you use `--out veg-fleet.iso` instead, write it to **ONE** stick with a disk
   imager or `dd`. If you saved your answers, the wizard prints a ready
   `veg iso personalize … --device /dev/sdX` command after it closes; the
   automation form below adds `--erase ERASE` to skip the prompt.
   Keep the image private too. A disk imager or `dd` may leave an earlier config
   beyond the new image's end: if the stick was used before, run
   `veg iso scrub --full` on it first.
3. Boot the machine you want as the hub first, in UEFI mode. It takes the
   Cloudflare settings off the stick. Then boot every other machine from the
   same stick. A second stick or image copy would also try to become the hub.
   The second hub refuses to start its tunnel and you must rotate the tunnel
   credential with `veg cloudflare setup`.
4. Nodes wait in the hub until you approve them with your passkey (Phase 8).
   Joining authenticates a node; it never approves it.
5. Check the expiry shown in Review, Next steps and `veg iso inspect`. The
   seven days start when you answer the wizard, not at first boot. A node
   booted after that is refused; make a new stick.
6. After the last install, run `veg iso scrub /dev/sdX`. Scrub saved image copies
   too: `veg iso scrub veg-fleet.iso`. Until scrubbed, they hold the join
   credential and any Wi-Fi passphrase, even after expiry. USB flash may retain
   physical copies through wear levelling: revoking or rotating what the stick
   held is the real remedy for exposure, even after a successful logical scrub.

**Wizard notes:** the two fleet questions ask for machines, including the hub,
and days. The use cap defaults to nodes (machines minus one, minimum one);
edit it through Change an answer. Nodes use one each; the hub uses none. A cap
below the node count warns that the rest will be refused. Change preserves
answers; Quit can save private v2 answers. Use `--plain`, `VEG_PLAIN=1` or
`NO_COLOR=1` as needed. Phase 8 enforces the join lifetime and cap.

Automation can use an already prepared v2 config:

```sh
veg iso personalize --iso generic.iso --config fleet.toml --device /dev/sdX --erase ERASE
```

Personalisation never contacts Cloudflare. Import its settings from the separate
`veg cloudflare setup` workflow (#VOBP1T20), or enter the wizard's existing fields.
Only optional GitHub key lookup uses the network. Exact disk-serial targets apply
on one machine; use a blank-disk target, largest internal SSD, or explicit per-machine overrides for a
fleet. Every owner key grants SSH access to every machine.

Direct writes refuse partitions and devices with mounted descendants, take a
kernel-exclusive open, and probe again before writing. Unmounted whole loop
backing devices are also supported for local offline verification. Every byte
written is flushed and verified. Regular ISO-file scrub can use buffered
read-back when direct I/O is unsupported; block devices require O_DIRECT. On any error or caught interrupt after writing
starts, the writer zeros the known VEGCONFIG extent and reports whether the
cleanup verified. If cleanup fails, keep the device private and scrub it before
reuse. Scrub validates the primary GPT's checksums, bounds and overlaps even if
an interrupted write never reached the backup GPT. Erasure cannot complete when
the hardware has failed or been unplugged; rotate exposed credentials.

### How the claim works

Before consuming Cloudflare settings, the installer validates the selected disk,
checks its read-only flag, and briefly opens it with `O_RDWR | O_EXCL`. The
verifier and generated private hub identity stay **in memory until carried** to
the installed disk after bootc; a blank target has no filesystem to receive them
before installation. No unused RAM handoff file is written.

The installer takes a kernel-exclusive `O_EXCL` open on the unmounted config
partition (the live ISO partition remains mounted), rechecks the original GPT
and config, then replaces all 16 MiB in one write. The hub block is absent,
including old clusters and slack. The claim marker records DMI product UUID
(when present and not a known placeholder) **and** target disk serial, plus time
and public hub identity. A retry refuses if **either** recorded identity
matches, including a replacement disk in the same machine. Empty,
all-zero, all-ones and the known AMI placeholder UUID are ignored. Firmware UUIDs
can also be duplicated or misleading. For per-machine `dmi` overrides only,
verify the UUID on each machine and prefer disk-serial overrides if it is
unreliable. Claim matching always checks both recorded identities. A UUID-only
match refuses with guidance for both cases, in this order:

- If the hub is already running: this is a different machine with a duplicate
  firmware UUID. Keep that hub and its tunnel credential. This stick will refuse
  this machine on every boot; compare `/sys/class/dmi/id/product_uuid` on the hub
  to confirm.
- If no hub is running because the hub install failed: rerun
  `veg cloudflare setup` and personalise again.

A serial match gives hub recovery guidance.

The write is flushed and every byte compared through aligned `O_DIRECT`
read-back before bootc may run. Read-only media refuse the hub role. The config
partition stays exclusively open through durable target handoff. A failed
post-claim install never restores the settings: rerun `veg cloudflare setup` to
rotate the tunnel credential, then personalise again. Incomplete or mixed claims,
corrupt FAT and invalid TOML abort.

Every other machine installs as a node. Its root-only `fleet.json` stores the
fleet ID, join credential, expiry, cap and any existing-owner authority;
`hub-identity.pub` pins the claim key (also root-only). The hub stores a SHA-256
verifier of the credential's lowercase hex text, expiry and cap in `fleet.json`,
and its hex PKCS#8 identity in `hub-identity.pkcs8`. Names use overrides or
`veg-<model>-01` for the hub. Nodes use a provisional model/serial-derived name
until the hub allocates their `veg-<model>-NN` names in Phase 8. Each installed
machine generates its own SSH host keys and machine ID.

**Install success is not adoption.** Phase 1 nodes wait. The join protocol,
credential expiry/use/revocation enforcement, batch passkey approval and final
name allocation belong to #VOBP8T1/#VOBP8T2. The identity primitive verifies a
signature over a fresh, single-use challenge against the pinned hub key; a shared
join credential cannot substitute for it. Joining never approves anything.

The hub advertises `_veg._tcp.local.` with public fleet ID, role, identity and a
per-boot instance ID. The service uses an unprivileged dynamic user, empty
capabilities and systemd sandboxing. It reads only root-owned 0644
`/etc/vegetableos/fleet-public.json` (fleet ID and public key), published readable
only after firstboot succeeds; private verifier/owner state remains root-only.
Both announcement and tunnel preflight restrict mDNS to the default-route LAN
uplink, never guest bridges. When the IPv4 default route is missing or ambiguous,
discovery polls once a second without advertising until a single uplink is
available. Tunnel preflight instead fails closed immediately. A selected bridge
or loopback uplink immediately fails both paths; IPv6-only routing is not yet supported. A VPN default route
(such as `wg0`) can select a link without multicast: preflight may see no hub
and pass. The uplink is chosen once, when a single default route first appears;
restart discovery after an uplink change. A bridge LAN uplink refuses the tunnel rather than choosing a
bridge member. These limits need revisiting before Phase 2 networking.
Each tunnel start checks for another hub answering for the same fleet and
refuses even if it has the same public key. The existing Access
acknowledgement remains required and the tunnel stays disabled after install.
mDNS is a LAN safety check: a spoof can cause refusal, and a disconnected or
multicast-filtered LAN cannot reveal another hub. It is never approval authority.

V2 retains the profile, join credential and Wi-Fi secret on the stick after every
install. `veg iso scrub` zeroes all 16 MiB, flushes, evicts the kernel cache and
verifies the zeros. Scrub each saved image too. Expiry does not erase secrets.
If the stick is lost, rotate its Wi-Fi secret and tunnel credential if present;
revoking remaining join uses lands in #VOBP8T2.

The v2 schema is strict at every level. See the deliberately fake
[shared fixture](../crates/veg-common/tests/fixtures/fleet-v2.toml). Its fields are:

- `version = 2`; `fleet.id` is a lowercase UUID.
- `fleet.owner`, `fleet.install` and `fleet.network` reuse the v1 schemas.
- `fleet.naming.prefix` defaults to `veg` (one lowercase DNS label, ≤16 bytes).
- `fleet.overrides` is a list, each with exactly one `serial` (target disk serial)
  or `dmi` (exact product UUID), and optional `hostname` and `target`. No patterns;
  more than one matching selector aborts. Each target obeys normal erase rules.
- Optional `fleet.owner_passkey` carries hex public `cose_key`, exact `rp_id` and
  exact HTTPS `origin` for an existing fleet. Phase 8 validates the COSE authority
  and rejects replacement by a hub. A new fleet omits this block.
- `join.secret` is 64 lowercase hex digits (32 random bytes); `expires_at` is an
  absolute UTC Unix timestamp; `use_cap` is 1–1,000,000. Live installer clocks do
  not consume or extend this credential. Enforcement belongs to the hub in Phase 8.
- An unclaimed stick has `hub` with all the v1 Cloudflare fields. A claimed stick
  has `claim.serial`, positive `claim.claimed_at` and 64-hex `claim.hub_public_key`
  instead. Having both or neither, or a missing key, aborts.

For example, identify a machine by its verified DMI UUID and select its largest internal SSD:

```toml
[[fleet.overrides]]
dmi = "00000000-0000-4000-8000-000000000008" # replace with the verified machine UUID
hostname = "veg-xps-01"
target = { version = 1, largest = "internal-ssd", wipe = true }
```

## Guided setup

Build a generic ISO on the dev bench with `cargo xtask iso`, then run the CLI on
your own trusted machine:

```sh
cargo run -p veg-cli -- iso personalize
```

Add `--fleet` for one stick that installs every machine. Fleet Step 1 explains
hub-first installation and asks machine count, join days and the fleet ID (reuse the UUID from setup). The single-machine
path retains its explicit role and hostname.

The seven steps explain your choices: machine role and hostname; owner keys;
installation target; Ethernet or Wi-Fi; hub remote access or node adoption;
input/output files; and a final review with secrets redacted. Hub is the first
machine managing owner access; nodes join an existing hub. The latest locally
built generic ISO is suggested. Arrow keys select, space toggles multiple keys,
and Enter continues. Invalid fields explain how to fix them. Ctrl-C, SIGTERM and SIGHUP cancel copying and
remove any incomplete ISO. `NO_COLOR=1` disables colour. A terminal is required;
automation must pass `--config`.

Owner keys can come from:

- A **GitHub username**: the owner's machine fetches
  `https://github.com/<username>.keys` using HTTPS, a 10-second timeout and a
  128 KiB limit, with no redirects. Select 1–8 keys by type and SHA-256 fingerprint,
  with comments in the hint. Check fingerprints against your trusted keys. A GitHub
  account name alone does not prove key ownership. The node never fetches keys;
  optional `owner.github` records provenance only.
- One picker for `~/.ssh/*.pub` keys, showing filename and fingerprint, with key
  type and comment in the hint.
- Pasting one public key at a time. Options, certificates, private keys and
  malformed wire formats are rejected. RSA keys must have 2048–16384 bits, and ECDSA points must be on curve.
  Duplicate key material is stored once,
  even if comments differ.

Blank disk is the safest target. More than one match aborts the install. Serial
names one exact disk whose existing data will be erased. The wizard warns and
requires typing `ERASE`. Leave the gate empty to choose another target. Use `lsblk -b -o NAME,MODEL,SERIAL,SIZE,TRAN` on
the target to identify its exact serial, size, model and bus.
An internal-disk rule requires bus, inclusive size bounds, exact model and
`wipe = true`. The wizard warns about permanent data loss and requires typing
`ERASE`. Leave the gate empty to choose another target. Positively identify the
disk before selecting it.

**Largest internal SSD** selects from the live disk snapshot at installation time.
It permanently erases the single largest eligible internal SSD, including its OS and files;
the wizard requires `ERASE`. `veg-xps-01` uses this target for its internal disk.
**Unplug all external storage before installing with this target.** Any attached
Thunderbolt/USB4 device beyond the host routers and their own on-board retimers
(`N-0:P.I`) aborts the target entirely, even if its storage appears to be an
ordinary PCIe NVMe disk. An unreadable topology also aborts. Sysfs USB/Thunderbolt/USB4 ancestry, downstream ports and PCI ancestor
`removable`/`external_facing` flags exclude external disks. Removable, hotplug,
rotational and mounted disks and any disk holding live media are excluded, as are
loop, RAM and optical devices. **eMMC disks (including MMC boot devices) are always
rejected** because their internal/non-hotplug status cannot be proved reliably.
**Native NVMe multipath devices are always rejected** because their virtual
`nvme-subsystem` path cannot prove physical internal ancestry. Missing safety facts
exclude a candidate. The disk must be at least **64 GiB**, the installer's existing
minimum for the host OS. A default workspace pool requires **167 GiB** total;
smaller disks install with **no workspace pool**.

No candidate or a near-tie aborts visibly; there is no fallback. **A disk that is
excluded only because a safety fact could not be proved also aborts the target when
it is at least 98% of the best candidate's size**, because it might be the real
largest internal SSD (for example a larger eMMC or multipath NVMe next to a smaller
SATA SSD). Disks excluded for a known reason (USB, removable, rotational, mounted,
too small) never block. Select the disk by serial on such machines. **If the next
candidate is within 2% of the largest disk's byte size (inclusive), both count as
a tie**, covering same-nominal-capacity SSDs from different vendors. Selection and
the Thunderbolt/USB4 guard run again immediately before writing. Model, serial,
byte size, bus and selection reason appear on screen and serial console. Abort
output lists every disk with its internal, rotational, removable and hotplug
facts, byte size, bus and exclusion reason.

The target has its own required `version = 1`, independent of media version.
It works in v1 `[install]`, v2 `[fleet.install]`, and per-machine override targets:

```toml
target = { version = 1, largest = "internal-ssd", wipe = true }
```

Older installers reject this unfamiliar target through their strict schema;
existing blank, serial and rule configs keep their v1/v2 media versions.
Unknown target versions, missing/false `wipe`, unknown largest policies and extra
fields are rejected. Fleet claim, retry refusal and passkey adoption rules remain
in force. A serial override still requires the selected disk to match its serial;
use a verified DMI override when the disk serial is unknown.

Ethernet uses DHCP. Wi-Fi asks for the SSID and a hidden passphrase. For a hub,
run `veg cloudflare setup` separately on your own computer, then import its
private `hub.toml` at Step 5. Paste setup's fleet ID at Step 1; the hub file
records it next to `[cloudflare]`, and a different fleet ID is refused before
media is written. Fleet media require the block; single-machine hub
media may defer remote access. The import supplies the tunnel credentials, SSH
hostname, Access team and AUD without hand copying. Personalise never contacts
Cloudflare. A node instead asks for its hub address and a hidden pairing secret.
See [hub bootstrap](runbooks/hub-bootstrap.md) for token permissions, immediate
revocation and the founder-present hardware check. Setup uses no account-wide
certificate. Rerunning setup with the same fleet ID rotates the tunnel credential;
use the new block and do not recreate consumed media from an old one.

Review every setting, then choose **Create the installer** to confirm, **Change
an answer** to edit, or **Quit**. **Change an answer** keeps the current values
as defaults and returns to the review; Role and Hostname are separate edits, a
hostname change re-offers a derived output filename, and Files keeps the chosen
paths and save choice. Quit saves directly to the config path chosen
in Files. If no path was chosen, it offers to save with No as the default and
warns that the file holds the same secrets. Saying No quits without saving.
The CLI writes and verifies a new private ISO (mode 0600); it refuses to overwrite existing
files. Optionally save the same answers as `vegos.toml` (also 0600) for reuse.
The config is saved before copying the ISO, so it remains available for retry
if copying is cancelled. Hidden Wi-Fi passphrases must be entered twice.
Use a disk imager to write the **whole ISO** to the positively identified USB
stick, then boot the target in UEFI mode. If you saved your answers, the wizard
also prints a ready `veg iso personalize … --device /dev/sdX` command after it
closes. For `dd`, use the owner procedure in
[hub bootstrap](runbooks/hub-bootstrap.md); the output device is destroyed.

## Non-interactive use

```sh
veg iso personalize --iso target/iso/vegetableos-live.iso \
  --config vegos.toml --hub-block hub.toml --out veg-xps-01-personal.iso
veg iso inspect veg-xps-01-personal.iso
```

`--hub-block` optionally imports setup's private output into a v1 hub config or
an unclaimed v2 fleet profile (the hub section may be absent in the input). It
validates the complete merged config before any write, refuses claimed profiles
and node configs, and stores the merged canonical TOML. Without this option,
`--config` needs no terminal or network. It uses the identical validation and
writer as the wizard. The exact UTF-8 config bytes are stored; whitespace and duplicate key entries
are preserved on media. Parsing validates at most 1024 raw key entries, removes
duplicates by key material (keeping the first comment), and requires 1–8 unique
keys. The wizard writes only those unique keys. Browser implementations must
apply this same validation rule and preserve supplied config bytes. Given the same input ISO and config bytes, both paths produce
byte-identical output. `inspect` prints the partition byte range and an
allowlisted summary; it never displays credential contents, passwords, pairing
secrets or untrusted free-text values. Parse errors never quote input.

## Annotated configuration

Version 1 rejects unknown fields at every level. These are deliberately fake
public fixture values; replace them on your own machine.

```toml
version = 1

[machine]
hostname = "veg-xps-01" # lowercase DNS labels; at most 64 bytes
role = "hub"           # hub or node

[owner]
ssh_keys = ["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA FAKE-public-key"]
github = "fake-owner" # optional provenance, never fetched by the node

[install]
target = "blank"
# Alternatives (choose exactly one):
# target = { version = 1, largest = "internal-ssd", wipe = true }
# target = { serial = "FAKE-EXTERNAL-SSD" }
# target = { rule = { bus = "nvme", min_size = 68719476736, max_size = 1099511627776, model = "FAKE MODEL" }, wipe = true }
# Size bounds are bytes: 1 GiB through 1 PiB, inclusive. No model globbing.

# Omit network for Ethernet DHCP.
# [network.wifi]
# ssid = "FAKE-NETWORK"
# passphrase = "FAKE-passphrase"

# Hub only: supply every Cloudflare field or omit the entire block.
# [cloudflare]
# tunnel_id = "00000000-0000-0000-0000-000000000000"
# credentials_json = '{"AccountTag":"00000000000000000000000000000000","TunnelID":"00000000-0000-0000-0000-000000000000","TunnelSecret":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}'
# ssh_hostname = "vegos-ssh.example.invalid"
# access_team = "fake-team"
# access_aud = "0000000000000000000000000000000000000000000000000000000000000000"

# Nodes must supply adoption instead of Cloudflare. Hubs cannot use adoption.
# [adoption]
# hub = "192.0.2.1:443"
# pairing_secret = "FAKE-single-use-pairing-secret"
```

`veg-node init --hub --owner-ssh-key first.pub --owner-ssh-key second.pub`
also accepts 1–8 public keys across repeated file arguments or multiple lines
in one file. All keys use the same validator and are deduplicated by material.
It performs no GitHub request.

## Editing and revoking

For v1, you can mount the USB's FAT partition labelled `VEGCONFIG` on your trusted
machine and edit `vegos.toml`, then unmount cleanly. Validate by making a new
personal ISO with `--config` before reusing edited settings. FAT has no Unix
permissions: file mode 0600 protects the ISO on disk, not a mounted USB. A text
editor may leave backup copies; keep the media physically secure. Never put
secrets in command-line arguments or diagnostics. V2 requires canonical FAT
bytes and a checksum; regenerate the full partition with personalise instead of
editing it in place. Never recreate a consumed hub block from an old saved copy.

If media are lost, rerun `veg cloudflare setup` with the same fleet ID and
`--force` to rotate the tunnel credential, DNS routes and Access settings. Do not assume
removing the DNS route alone revokes the credential. Invalidate any unused
pairing secret on the hub and change the Wi-Fi password if exposed. Rebuild
personal media with the replacement values. The generic ISO needs no change.

## Partition and browser byte contract

The ISO has GPT partition 1 (ISO data), 2 (ESP/El Torito payload), and 3 (16 MiB
Microsoft basic-data FAT labelled `VEGCONFIG`). xorriso can also expose its
trailing padding as GPT partition 4 (`Gap1`); that range remains unchanged. The generic partition contains
only `README.txt`. Its position is fixed in each generic ISO's GPT; discover it
from the validated GPT rather than assuming a release-wide numeric offset
(the compressed OS and ESP sizes can change). Personalisation preserves ISO
length and every byte before and after partition 3, including both GPTs and
El Torito metadata. The `--out` personaliser needs no root access, mounts or loop devices. Direct
`--device` and device scrub need device permissions and use `lsblk` for safety.

Version 1 replaces the entire config partition with zero-initialized FAT16:
512-byte sectors, 32768 sectors, 4 sectors per cluster, 1 reserved sector,
2 FATs of 32 sectors, 512 root entries (32 sectors). Root starts at byte 33280;
data at 49664. Geometry is 32 sectors/track and 64 heads; media byte `f8`,
drive `80`, extended signature `29`, volume ID `0x56454731`, OEM `VEGOS1  `,
label `VEGCONFIG  ` and type `FAT16   `. Boot signature is `55 aa`.
FAT entries 0/1 are `fff8`/`ffff`; file clusters start at 2, contiguous,
terminated by `ffff`. Both FAT copies are identical. The root contains a
volume-label entry, one LFN entry for `vegos.toml` (checksum of `VEGOS~1 TOM`),
then that 8.3 alias, archive attribute `20`. File creation/access/write dates
are 1980-01-01 (`0021`); all times and subseconds are zero. LFN unused slots
are zero-terminated and padded `ffff`. No README is retained in personal media.
The config is at most 1 MiB.

Shared browser vectors are
[`vegos.toml`](../crates/veg-common/tests/fixtures/vegos.toml) and its expected
[partition SHA-256](../crates/veg-common/tests/fixtures/vegos-fat16.sha256).
The Rust tests verify the bytes using an independent FAT reader. Browser work
in #VOBP4T8 must reproduce these bytes, including padding and timestamps.

The wizard accepts `--plain` (or `VEG_PLAIN=1`) for a frameless ASCII theme suitable
for screen readers. `NO_COLOR` disables colour; the active key row has a visible
`>` marker in both themes. Validation runs when you press Enter. Ctrl-C prints “Setup cancelled. No partial
ISO was kept.” If a config was already saved, its retry path is shown.
Plain mode prints one start and result line, with occasional write/verify
percentages and no animated spinner.

Wi-Fi passphrases must contain 8–63 printable ASCII characters (space through `~`),
or exactly 64 hexadecimal digits for a raw PSK.

The shared parser rejection contract is
[`iso-rejections.v1.txt`](../crates/veg-common/tests/fixtures/iso-rejections.v1.txt).
Build its baseline as in `crates/veg-cli/src/iso/tests.rs::fixture`: 40,000 sectors
of 512 bytes; GPT headers at LBA 1 and 39,999, 128 entries of 128 bytes in tables
at LBA 2 and 39,967, usable LBAs 34–39,966, basic-data partition 3 at LBA 2,048
with 32,768 sectors, and the deterministic FAT image of the shared `vegos.toml`.
Other entries and the disk GUID are zero. Each vector applies absolute-offset
little-endian integer patches, optionally repairs each table checksum and then
each header checksum, and optionally truncates the file. Every vector must reject
with the specified diagnostic and leave neither output nor staging file. Header
checksum repair uses the declared size capped at 512 (including malformed sizes).
This compact contract avoids storing many 20 MiB malformed media images.

### V2 browser byte contract

V1 bytes and its 39 GPT rejection vectors are unchanged. V2 uses the same GPT,
FAT geometry, directory layout, padding, timestamps and contiguous clusters, with
OEM `VEGOS2  ` instead of `VEGOS1  `. Bytes 62–93 of the boot sector contain the
raw SHA-256 of the exact UTF-8 `vegos.toml` bytes. After independent FAT reading,
the reader reconstructs the entire canonical 16 MiB image and requires byte
identity: nonzero slack, mismatched FAT copies, a missing file, a checksum change
or an OEM downgrade is rejected. All 39 GPT rejection vectors run on both versions.
The additional [v2 FAT vectors](../crates/veg-common/tests/fixtures/fat-rejections.v2.txt)
patch one partition-relative byte; every vector must reject with its listed static
diagnostic. The [v2 SHA-256](../crates/veg-common/tests/fixtures/fleet-fat16.sha256)
is generated from the shared v2 fixture and checked by Rust tests. #VOBP4T8 must
reproduce these bytes and validation, preserve supplied config bytes and render
all sensitive values hidden. Claiming/scrubbing runs on the local installer or
owner CLI, never on a hosted service.

### Reusing installer media

`veg iso personalize --device` validates the previous config extent before
replacing the GPT. It zeroes and verifies every validated previous config extent
with `O_DIRECT` before writing any of the new image, even when the extent lies
inside the new image’s range. The scan reports progress and can be cancelled
with Ctrl-C before anything is written. A damaged primary GPT
falls back to validated, sector-aligned backup GPT headers, including an old
image's backup before the physical end of the stick. No unvalidated extent is
erased. Both single-machine and fleet device writes use this path.
Only the immediately preceding image’s config is searched for when its primary
GPT is valid; older history requires `--full`.

A stick written by another tool (including `dd` or a disk imager), by a `veg`
build older than #VOBP1T21, or of unknown history, **must** be scrubbed with
`veg iso scrub --full /dev/sdX` before reuse. This command requires the
same `ERASE` confirmation as normal device scrub, reports progress, and zeroes
and verifies every logical sector with uncached read-back. It destroys the
installer too; write a generic installer afterwards. Normal `veg iso scrub`
clears only the current validated config partition. Neither operation promises
to erase inaccessible flash cells hidden by a device's wear levelling.

The single-machine installer wipe and fleet claim both require `O_DIRECT`
read-back on block devices and abort if unavailable. Regular ISO files may use
the buffered fallback on filesystems that do not support direct I/O.

## Browser configurator (#VOBP4T8)

`apps/configurator` is a standalone static Vite/React page. Run
`pnpm --filter configurator dev` for local development; deploy its `dist/`
with no analytics, injected scripts, remote fonts or service workers. The normal
recursive workspace tasks include its lint, typecheck, tests and build; no new
mise task is needed. The shared TypeScript encoder is `packages/install-config`.

The form covers single-machine and unclaimed fleet profiles, public owner keys,
network, targets, exact overrides and existing-owner authority. Import the private
hub block made by `veg cloudflare setup`; the page never calls Cloudflare.
For automation parity, importing `vegos.toml` uses its exact UTF-8 bytes rather
than reserializing. Form-generated TOML uses the encoder's insertion order;
pass that same TOML to the CLI for identical output. Comments and ordering affect
the embedded file and the v2 digest, so semantically equivalent TOML need not
produce the same bytes. The shared manifest is
[`browser-parity.json`](../crates/veg-common/tests/fixtures/browser-parity.json);
Rust and JS both consume the original TOML and expected partition digest. Tests
cover the full 16 MiB partition, preserved ISO regions and streamed/Blob equality.
The FAT writer follows the byte contract above, including fixed 1980 timestamps.

**Integration limitation:** authenticated release downloads remain disabled.
The CLI has no published release URL, checksum manifest, signature format or pinned
release key. Its ISO checks are GPT header/table CRC32, backup agreement, bounds,
non-overlap and the FAT identity, not publisher authentication. The browser mirrors
those checks for a local ISO and explicitly disables published downloads. There
is no invented trust root or user-supplied checksum presented as authentication.
Before enabling downloads, define the shared release source and signing contract
in the CLI, pin its key in the browser, implement the same signature verification
with WebCrypto and streaming hashing, and add signed release rejection vectors.
This requirement remains unfinished until that upstream contract exists.

The largest-internal-SSD target is supported by the base CLI and installer,
including fleet overrides. Shared schema acceptance/rejection vectors in
`crates/veg-common/tests/fixtures/schema-vectors.json` run in Rust and TypeScript.
A form-generated TOML fixture is checked against the form encoder and parsed by Rust.

The browser refuses combining an existing config file with a separate hub block.
Use the CLI's `--config` plus `--hub-block` merge, then import the complete config
alone. This avoids changing config bytes through a different TOML serializer.

The page's CSP is `default-src 'self'; connect-src 'self'; script-src 'self';
style-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'none';
form-action 'none'`. It permits no third-party origin, because no release origin
exists in the base. The committed `apps/configurator/public/_headers` supplies static-host HTTP headers
`frame-ancestors 'none'` in CSP and `X-Content-Type-Options: nosniff` (frame-ancestors
cannot be enforced by a meta policy). Built entry script and CSS carry SHA-384
SRI, inserted by the Vite build plugin; inline scripts are absent. SRI does not
protect a compromised HTML document. No secrets enter URLs, logs or web storage.
Errors from parsers are suppressed. Successful writes reset form and file inputs
and release the config string; binary working buffers are zeroed. JavaScript
strings, browser file buffers and garbage collection do not offer guaranteed
physical erasure. The Blob fallback deliberately retains the resulting private
image until the owner clears its download URL or closes the page.

Validation runs before any destination dialog. Click Save after validation to
open the picker with a fresh user gesture. Nonempty destinations are refused;
the API cannot distinguish new files from existing empty files. The view/export
controls display and download the exact generated TOML as a private config file.

The File System Access path copies the source in 1 MiB chunks and holds one fixed
16 MiB replacement partition. Its progress bar reports copied bytes. Cancel aborts the stream; removal of partial
output is attempted where the handle exposes removal, otherwise the page tells
the owner to remove it manually. After close, the saved file is reopened, GPT is
validated again and the partition SHA-256 is compared. A failed verification
also triggers cleanup. Blob output receives the same layout and hash verification. The Blob
fallback uses source slices and the partition, avoiding an explicit full-image
ArrayBuffer, but the browser may still materialize a large download internally.
Keep enough free disk/memory. Browsers cannot write a raw USB device here: save a
private ISO and use a raw disk imager. The browser relies on the file API's write
success and does not provide the CLI's uncached block-device read-back guarantees.

Before publishing, perform a real-browser keyboard and screen-reader pass,
check contrast and mobile wrapping, and exercise File System Access save/cancel,
write failure and the Blob fallback with a multi-GiB ISO. Capture the network
with secret canaries: expect only static assets, no upload, Cloudflare, analytics,
or other third-party requests. Check enforced CSP and built SRI in that browser.
Axe runs for both form modes in jsdom; its contrast rule is disabled because jsdom
has no layout engine. These manual checks and authenticated release downloads are
not claimed as completed by the local gate.
