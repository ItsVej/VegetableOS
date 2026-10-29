# Make a personal installer

The generic VegetableOS ISO is secret-free. A personal ISO is a copy for **one
machine**, with a `vegos.toml` inside its `VEGCONFIG` partition. It can hold a
Wi-Fi password, a revocable tunnel credential and a single-use pairing secret.
**Treat the ISO, saved config and USB stick like a password until installed.** Keep
copies on a trusted, encrypted disk; do not upload them or commit them to Git.
Only SSH public keys belong here. Never supply a private SSH key or API token.

Write the stick raw with `dd` or the `veg iso` workflow, not Ventoy or an
"ISO mode" file-copy tool. The installer needs the original hybrid GPT even
without a personal config.

The live installer reads the config through the whole boot device's GPT, including
optical and virtual-CD boots. Empty media and the generic README use the usual
blank-disk flow. An invalid config aborts visibly; it never falls back to a
blank-disk install. Selection by serial or rule can erase existing data, requires
one exact match (rules accept internal disks only; external USB disks need a serial), always excludes the boot medium, and is checked again immediately
before writing. The selected disk and reason appear on the screen and serial console.

After bootc finishes, the installer writes the config mode 0600 into the new
system's mutable `/var/lib/vegetableos/firstboot.toml`, labelled `var_lib_t`.
It is never part of the image, kernel command line or logs. It then zeroes the
entire 16 MiB VEGCONFIG partition, drops the kernel's cached copy and reads it
back. A counterfeit stick that fakes writes from its own cache can still pass, so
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

## Guided setup

Build a generic ISO on the dev bench with `cargo xtask iso`, then run the CLI on
your own trusted machine:

```sh
cargo run -p veg-cli -- iso personalize
```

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
disk before selecting it. On `veg-xps-01`, use
the external SSD's serial; never match its internal CachyOS disk.

Ethernet uses DHCP. Wi-Fi asks for the SSID and a hidden passphrase. For a hub,
you can set up Cloudflare later, or use the credentials JSON from your own
`cloudflared tunnel create`, a routed SSH hostname such as
`ssh.example.com`, your Access team name (the prefix of
`<team>.cloudflareaccess.com`) and the application's AUD tag (Zero Trust → Access
→ application → Overview). No configurator call contacts Cloudflare. The
credentials file supplies the tunnel UUID. A node instead asks for its hub
address and a hidden single-use pairing secret.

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
stick, then boot the target in UEFI mode. For `dd`, use the owner procedure in
[hub bootstrap](runbooks/hub-bootstrap.md); the output device is destroyed.

## Non-interactive use

```sh
veg iso personalize --iso target/iso/vegetableos-live.iso \
  --config vegos.toml --out veg-xps-01-personal.iso
veg iso inspect veg-xps-01-personal.iso
```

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

You can mount the USB's FAT partition labelled `VEGCONFIG` on your trusted
machine and edit `vegos.toml`, then unmount cleanly. Validate by making a new
personal ISO with `--config` before reusing edited settings. FAT has no Unix
permissions: file mode 0600 protects the ISO on disk, not a mounted USB. A text
editor may leave backup copies; keep the media physically secure. Never put
secrets in command-line arguments or diagnostics.

If media are lost, revoke the tunnel credential using your Cloudflare owner
account: delete the locally managed tunnel and create a replacement with a new
UUID/credentials, then update its route and Access settings. Do not assume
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
El Torito metadata. No root access, mounts, loop devices or external tools are
used by the personaliser.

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
