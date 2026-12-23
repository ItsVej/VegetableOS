# VegetableOS bootc image

The image extends Fedora 44 bootc, pinned by OCI digest. Fedora packages provide
Incus and its client, LVM2, nftables, Podman (for future quadlets), OpenSSH server,
jq, dracut-live and systemd-boot-unsigned. cloudflared 2026.10.5-1 is the GitHub release RPM, pinned by SHA-256 and checked
against Cloudflare's signed RPM (see [Pinned trust](#pinned-trust)). Smokescreen is built statically from commit
`68e7b8218e226bc47d09ce705fdb8fed82145ceb` in a separate pinned Go builder.
Rust binaries `veg-install` and `veg-node` are built in the pinned Rust stage.
The installer remains inactive on installed nodes; `veg-node init --hub` is the
root-only console bootstrap. No out-of-tree kernel modules are added.

The reviewed enabled units, including SSH, audit and systemd-boot updates, are listed in
`image/checks/enabled-units.txt` (enforced at build time). Incus and cloudflared are initially unconfigured and inactive. Hub bootstrap
renders a conditional, disabled tunnel unit; the owner verifies Access, places
tunnel-only credentials and explicitly activates it. No login users, passwords, SSH keys or credentials are added.

From the repository root on the development bench, using Docker without sudo
and with `type=image` mount support:

```sh
cargo xtask image
cargo xtask image --tag veg:dev --template target/template
```

The image ships exactly one workspace template. `--template` (default
`target/template`, where `cargo xtask template` writes) names a directory holding `artifacts.json`,
`ubuntu-26.04-<version>.metadata.tar.xz` and `ubuntu-26.04-<version>.qcow2`:
a template build, or `incus image export` of the verified alias
with the files renamed to those names and `artifacts.json` recording their
sizes and SHA-256 hashes. `image/checks/template.sh` fails the build unless the
version matches `veg-node` and both hashes match.

The command builds, rechunks, verifies and lints the image, equivalent to:

```sh
docker build -f image/Containerfile --build-context workspace-template=target/template -t veg:dev-unrechunked .
bash image/rechunk.sh veg:dev-unrechunked veg:dev
bash image/verify-rechunk.sh veg:dev-unrechunked veg:dev
docker run --rm veg:dev bootc container lint --fatal-warnings
```

The Containerfile also runs lint as its last build step. Building requires network
access to the pinned images, GitHub and Fedora repositories.
Fedora RPM dependencies follow the release repositories; the base, Rust and Go builders,
Smokescreen commit and cloudflared version are pinned. `systemd-boot-unsigned` follows
the Fedora release repositories like the other Fedora RPMs; it has no separate version pin. To update the base, resolve
`docker buildx imagetools inspect quay.io/fedora/fedora-bootc:44` and review the new
digest before replacing it. Fedora deletes base images after some weeks, so a build
that stops with `fedora-bootc … not found` needs exactly that. A new base brings a
new kernel, bootc and boot loader: before releasing it, run `cargo xtask itest installer`
and the fleet drills, including `update` from the last release.

The image workflow builds, lints and publishes to `ghcr.io/itsvej/vegetableos:<tag>` only on `v*` tag
pushes, or on a manual dispatch **from `master` or a `v*` tag**. The job refuses every other ref. Dispatches
from `master` publish `sha-<full commit SHA>`. It is never triggered by branch pushes or pull requests.
Local builds do not publish anything.
The tag/manual publishing workflow runs the same rechunk helper before its final
verification, lint and publish, so tag builds ship the verified optimized layers too.

## Pinned trust

- **cloudflared 2026.10.5** comes from its GitHub release
  (`cloudflared-linux-x86_64.rpm`, sha256 `75404fd81031536d17a894f3a4cd3a3aa1c97d865107fbe4b7fd37a1f87c13aa`),
  fetched with `ADD --checksum` into a separate build stage and bind-mounted for the install, so the file
  never lands in a shipped layer. The first pin (`2026.10.4-1` from pkg.cloudflare.com, #VOBP1T8) stopped
  resolving the day 2026.10.5 shipped: that repo serves only the latest build under a single filename.
  The GitHub RPM is unsigned, so provenance was checked on 2026-10-27 (rpm 6.0.2):
  - the pkg.cloudflare.com copy's header signature verifies against a keyring holding **only** the key
    below (`rpmkeys --dbpath "$tmp" --import`, then `rpm --dbpath "$tmp" -Kv`);
  - both copies have the same `%{SHA256HEADER}`
    (`de1c9f04bd90fc851f2270b9438e0c82432b65eb19aaacd0c5d0e472ee6bc6e5`), so the signed header is
    byte-identical;
  - that header carries `%{PAYLOADSHA256}`
    (`c4c6be665c6ca7a3ab93bdf63c7f7c331a6bd1bde15aa0117356cb4fbf1eecb4`, equal in both), and `rpm -Kv` on
    the GitHub copy reports `Payload SHA256 digest: OK`, so its payload is the one Cloudflare signed.

  **Bump procedure**, in one reviewed diff: while the new version is still the repo's latest, download
  both RPMs; verify the repo copy against a clean keyring holding only the committed key; require equal
  `%{SHA256HEADER}` and `%{PAYLOADSHA256}` and `Payload SHA256 digest: OK` on the GitHub copy; then commit
  the GitHub file's SHA-256. If the window is missed, skip to the next release rather than pin unchecked.
- **Cloudflare packaging key** (`image/keys/cloudflare-packaging-2025.asc`), used for that check. Fetched 2026-10-27 from
  `https://pkg.cloudflare.com/cloudflare-ascii-pubkey.gpg`. It is "CloudFlare Software Packaging 2025", rsa4096,
  created 2025-10-23, fingerprint `CC94 B39C 77AE 7342 A68B 8962 8A68 2D30 8D4E 5E73`, sha256
  `13cd7aecdf37b445eb5135e967c7913c7fd66f3bd7408a97630e2db257b86281`. No independent publication of this
  fingerprint was found, so it is trust-on-first-use. Any key rotation must arrive as a reviewed diff.
- **smokescreen** commit `68e7b82` was verified on 2026-10-27 as the tip of `stripe/smokescreen` `master`
  (GitHub compare: `identical`), not a fork-only commit.

## Kernel

Nodes run **Fedora's kernel** from the pinned base image. The CachyOS server kernel (decision 29) was built,
installed and benchmarked in #VOBP1T10 and **rejected by the founder on measured evidence** (2026-10-27).
With the installed image running in QEMU (4 vCPUs), crypto throughput, block I/O and boot time matched
Fedora's kernel, but starting ordinary programs (`head`, `mkdir`, `dd`) cost about 2.5x as much, even after
disabling CachyOS's wakeup CPU selector.

## Installed boot path

The image selects bootc's composefs backend with
`/usr/lib/composefs/setup-root-conf.toml` (`[etc] mount = "bind"`, the persistent
per-deployment default) and removes the base's ostree `prepare-root.conf`.
The generic initramfs is regenerated after that file is copied, so the `51bootc`
dracut module embeds it. `image/checks/boot.sh` checks both the image and initramfs
before fatal-warning container lint.

`veg-install` explicitly chooses `--bootloader systemd`. bootc writes Type 1 BLS
entries, kernels and initramfs files on the ESP. We retain `--filesystem ext4`:
it supports fs-verity and is covered by upstream composefs CI (btrfs is expected
to work but is not covered there). Verity stays mandatory; no
`--allow-missing-verity` is passed. The image selects the backend, so no redundant
`--composefs-backend` override is needed.

bootupd, all GRUB packages and shim are removed with DNF, along with their sole
extra dependent package, os-prober; bootc stays installed. Fedora protects GRUB
and shim, so only that image-build transaction clears `protected_packages`.
No host package policy changes. The reviewed enabled-unit list drops
`bootloader-update.service`, which belongs to bootupd, and adds
`systemd-boot-update.service`. bootc manages BLS entries and boot payloads, but
loader binary updates need a separate service (see the image's
`bootc-bootloaders(7)` and `bootc-composefs(7)`). The systemd unit runs
`bootctl --variables=no --graceful update` at boot to update systemd-boot on the ESP.
Our preset keeps it enabled on first boot, overriding Fedora's default that relies
on RPM update scriptlets; installed immutable nodes do not run those scriptlets.

Accepted bootc 1.17.1 limitations: no boot counting or automatic rollback on boot
failure; only the first ESP is used (no XBOOTLDR); no in-place ostree-to-composefs
transition. Install-config kernel arguments are silently ignored on the composefs
BLS path, so the required screen and serial console arguments stay on the
installer CLI. Secure Boot authentication and sealed UKIs remain future work;
fs-verity alone does not authenticate an unsigned BLS entry's root digest.

`veg-node init --hub` sets `editor no` on the ESP discovered by bootctl, retaining
bootc's default entry and other settings. S8 verifies it across a distinct-image
switch/reboot and rollback/reboot. There is no Secure Boot yet; physical access
still permits USB boot. Installed nodes use the removable-media fallback path
(`EFI/BOOT/BOOTX64.EFI`); `bootctl status` reports no EFI boot variables. The owner
must confirm fallback boot, full power-cycle boot and menu edit refusal on the target hardware. See the [hub bootstrap](../docs/runbooks/hub-bootstrap.md)
and [rollback](../docs/runbooks/rollback.md) runbooks. Hardware evidence remains
pending the owner.

Bootstrap validates exactly one public key, stops SSH while changing its policy,
checks `sshd -t`, effective settings and the actual fixed systemd command (so
`$OPTIONS` cannot bypass validation), installs a root-owned owner-key copy for the restricted jump account
with SELinux relabeling, and sets hostname and overview role. Dry-run writes
nothing and requires root too. Forwarding is disabled: a direct cloudflared SSH
ProxyCommand needs none; future node jumps need a separately scoped policy.
`deploy/cloudflared/fleet.yml` is compiled into veg-node and also shipped as
`/usr/share/vegetableos/cloudflared-fleet.yml`. No account credential or owner
private key is shipped. The local Access-verification marker is the owner's
acknowledgement of the exact rendered config, not a remote policy check or
operation authorization. Changed bootstrap settings disable any existing tunnel
unit; a changed UUID/hostname also invalidates an earlier acknowledgement.

## Unit invariants

`image/checks/units.sh` runs during the build. It fails the build if any of these hold:

- the bootc auto-update units, NetworkManager wait-online or homed services are not explicitly masked (row 3: updates are passkey change sets only);
- sleep, suspend, hibernate, hybrid-sleep or suspend-then-hibernate targets are not masked;
- the merged logind lid, suspend, hibernate and idle keys are not `ignore`;
- the merged sleep configuration does not set all four `Allow*` keys to `no`;
- serial-getty lacks the exact UART `ExecCondition` guard;
- an Incus unit is in any state other than `disabled`, `masked`, `not-found` or `indirect` (not enabled
  itself; `incus.service` is started explicitly by the fenced boot gate);
- the full set of enabled unit files differs from `image/checks/enabled-units.txt`, the reviewed Fedora base
  defaults after the headless audit, plus SSH, audit and systemd-boot updates. A package preset that enables something new fails until that list is updated in a
  reviewed diff.

NetworkManager-wait-online is masked, so `network-online.target` is reached immediately
without waiting for connectivity. Later cloudflared, hub, node API and GARM services
must retry network operations and must not rely on `After=network-online.target`
for readiness. Hub discovery polls once a second without advertising while the
IPv4 default route is missing or ambiguous; a selected bridge or loopback fails
immediately. Tunnel preflight does not wait: it refuses without a single safe
LAN uplink.

cloudflared ships no unit file. It is configured in a later task. `image/rootfs/usr/lib/systemd/system-preset/40-vegetableos.preset`
also keeps the Incus units disabled when the first-boot `preset-all` runs.

No Cloudflare repository is configured in the image: cloudflared is a single local RPM pinned by SHA-256,
so no Fedora package can resolve from a third-party Cloudflare repo.

## Slim headless host (#VOBP1T12)

Our DNF transactions use `install_weak_deps=False` and `tsflags=nodocs`. Removal
also disables automatic dependency cleanup: every explicit removal is reviewed,
and unrelated base packages stay installed. Native x86 VM support (`qemu-kvm-core`,
`qemu-img`, `edk2-ovmf`, `swtpm`, `incus-agent`, `xorriso`, and QEMU's SPICE/virtual
display/USB-redirection device packages) is explicit rather than relying on weak dependencies.
Some of these bring graphical libraries even on a headless host: they support
virtual devices, not a host desktop. Keep them until Incus VM provisioning has
its own integration coverage. Upstream's [packaging guidance](https://linuxcontainers.org/incus/docs/main/packaging/)
requires the agent in the daemon's PATH; its [installation guidance](https://linuxcontainers.org/incus/docs/main/installing/)
also lists the VM device dependencies.
The Canopy desktop input helper uses Fedora's `spice-glib` and
`python3-gobject-base` on the node. It connects to the VM's Unix socket.

The image rebuilds Fedora's Incus 6.23-3 source RPM with
[a patch](incus-windows-restart.patch) for managed Windows workspaces. When
Windows requests a restart, Incus starts a fresh QEMU process to avoid a hang
in Windows Boot Manager during a warm reset. The existing VM marker scopes
this behavior to VegetableOS Windows workspaces. Incus takes the workspace
lock and checks for panic containment and owner stop requests before resuming
the guest. The host image owns this behavior, so existing workspaces still
start after a host rollback. When updating Incus, update the source RPM pin
and boot check together and verify repeated guest restarts with Secure Boot
and TPM enabled.

The `pciutils` package is explicit for `lspci` in the operator overview and hardware
validation; it also brings back its required `pciutils-libs`. The `audit` package
is explicit too: T11 carried audit libraries and journald's audit
socket, but not auditd. Incus remains disabled until configured by later tasks.

| Candidate | T11 installed bytes | Decision and reason |
| --- | ---: | --- |
| `sssd*` | 8,089,290 | Remove directory/realm authentication; the image uses authselect's local profile |
| `udisks2` | 3,163,658 | Remove interactive desktop disk management; installation uses lsblk and bootc |
| `mdadm`, `libblockdev-mdraid` | 1,109,881 | Remove software RAID management and raid-check; nodes use local disks and LVM |
| `nfs-utils` | 619,234 | Remove NFS client services; workspace and host storage are local |
| `rpm-ostree` | 14,612,053 | Remove its CLI and countme timer; bootc does not depend on this package (retain `ostree`) |
| `toolbox`, `qemu-user-static*` | 191,639,347 | Remove interactive development containers and cross-architecture emulation; agent tools belong in workspace templates |
| `WALinuxAgent-udev`, `NetworkManager-cloud-setup`, `cloud-utils-growpart`, `python3-boto3`, `python3-botocore` | 127,469,796 | Remove cloud-guest provisioning and AWS SDKs from these owner-operated physical hosts |
| `edk2-shell-x64` | 1,216,512 | Omit the weak UEFI shell dependency; retain OVMF for native VMs |
| `python3-s3transfer` | 702,252 | Omit the weak AWS SDK transfer helper; no cloud provisioning |
| `qatlib-service` | 73,415 | Omit the weak accelerator service; no host QAT workload |
| `unbound-anchor` | 57,799 | Omit the weak DNSSEC anchor updater; NetworkManager manages DNS |
| `pciutils-libs` | 101,665 | Previously dropped as a weak dependency; now retained with explicit `pciutils` |
| Homed | part of systemd-udev | Its units/binary belong to required `systemd-udev`; disable and mask both homed services instead of removing the package |
| Plymouth | 0 | Already absent; omit the dracut module defensively |
| NetworkManager wait-online | part of NetworkManager | Mask; these nodes must reach local login without a network |

Installed bytes above are RPM metadata, not additive shipped-size savings. Weak
dependencies omitted from new installs account for additional reductions; the full
package-by-package comparison is in the task evidence.

The enabled-unit list shrinks; first-boot presets also disable the masked services.
Avahi and its socket, chrony, NetworkManager, systemd-oomd, SELinux, encryption,
Clevis/TPM2, firmware and early microcode remain. The build checks protect the KEEP
packages and executable files. Hardware validation belongs to #VOBP1T15; no firmware
or kernel drivers are trimmed here. Documentation, info pages and locales are
retained rather than deleting RPM-owned files; existing man pages stay available.
`tsflags=nodocs` only governs our package transactions.

The generic initramfs keeps `51bootc`, systemd, LVM, crypt, TPM2, Clevis and
NetworkManager networking (needed by Clevis/Tang). It omits splash, NFS/iSCSI/FCoE/
NVMe-oF network roots, mdraid, NVDIMM roots, hibernation and Azure guest provisioning.
`image/rootfs/usr/lib/dracut/dracut.conf.d/60-vegetableos.conf` records this policy;
both installed and live initramfs builds consume it. This is not a hostonly image.

### Rechunking and update deltas

`cargo xtask image` builds the derivation under an `-unrechunked` tag, then
`image/rechunk.sh` mounts that image directly, read-only, inside an ephemeral
Docker container. It never exports a container root: that would include Docker's
init layer and replace host configuration with empty runtime placeholders.
The tool image is parsed from the digest-pinned host `FROM` in the Containerfile;
a missing or ambiguous pin fails the command. Fedora's `chunkah` writes up to 64
RPM/content-based OCI layers, which Docker loads under the requested local tag.
The original initramfs and deleted files no longer ship in inherited layers.
Composefs does not consume the base's embedded `/sysroot/ostree` cache, so it is
removed too; rechunking prunes only `/sysroot/`.

This follows Fedora's documented
[`bootc-base-imagectl rechunk --chunkah`](https://forge.fedoraproject.org/iot/base-images/src/commit/8d8661523677009243b5cca90611f9e3c517c371/bootc-base-imagectl.md)
path, calling `chunkah` directly and applying the requested tag through Docker after load. The source
image's entire `.Config` is passed through (labels, environment, command and any
future configuration); only `ostree.commit` and `ostree.final-diffid` are dropped,
as Fedora requires for a plain OCI bootc image without the embedded OSTree store.
No host Podman store, Docker socket mount, host package installation or privileged
rechunk container is needed.

Unlike a single flattened layer, unchanged content can retain layer identities on
future updates. Repacking when component boundaries change can still invalidate
layers; this task does not promise a measured delta size for future releases.
Direct `docker build` produces the intermediate layered image; use the xtask or
run the rechunk and verification scripts before shipping it.
`image/verify-rechunk.sh` compares direct image mounts of both versions: the full
`/etc` and `/usr` file lists, types, modes, symlink targets and sizes must match.
Directory sizes are recorded as zero, as in tar: their filesystem storage size
changes with layer reconstruction; every directory and child is still compared.
It also requires identical hosts contents and resolver symlinks, absent Docker
hostname/console/container markers, and an empty pruned `/sysroot`. Both local
and CI builds run this comparison and repeat `boot.sh`, `units.sh` and
`selinux.sh` on the rechunked image. Fatal-warning bootc lint also runs before
and after rechunking; the installed composefs switch/rollback drill covers the
actual rechunked payload.

### Re-audit

```sh
docker run --rm veg:dev sh -c "rpm -qa --qf '%{SIZE} %{NAME}\\n' | sort -n"
docker run --rm veg:dev systemctl list-unit-files --state=enabled --no-legend --no-pager
docker run --rm veg:dev sh -c 'lsinitrd -m /usr/lib/modules/*/initramfs.img'
docker run --rm veg:dev dnf check
docker run --rm veg:dev rpmdb --verifydb
docker image inspect veg:dev
```

Recheck configuration preservation when bumping the base, and compare the reviewed
enabled-unit list rather than accepting package presets automatically. Keep
detailed compression and boot captures with the task review evidence.

The live squashfs omits only the generated, non-RPM-owned installed-system
initramfs after building its separate live initramfs on the ESP. An ownership
check refuses that omission if future packaging starts owning the file. The full
host image and its OCI payload retain the installed initramfs; bootc's explicit
source-image path imports the installation from that payload (see
[`prepare_install` and the composefs install path](https://github.com/bootc-dev/bootc/blob/v1.17.1/crates/lib/src/install.rs)).
The live root retains installation configuration and SELinux policy. A fresh
install, installed boot and switch/rollback must all pass with this arrangement.

The fixed, read-only ESP uses 5% plus 8 MiB of sizing margin (minimum 64 MiB),
instead of 25% plus 32 MiB. The ESP is read-only and sized for its fixed payload.
`mcopy` fails if files do not fit; the El Torito boundary check and real
CD-ROM/USB firmware boots verify the smaller ESP. The build logs report squashfs
and OCI compression times, component sizes and ESP payload/allocation bytes.

### Measured size

| Measurement | T11 before | T12 after |
| --- | ---: | ---: |
| Docker-reported image bytes | 4,242,134,330 | 3,297,168,075 |
| OCI layers | 71 | 64 |
| ISO bytes | 2,892,953,600 | 2,031,865,856 |
| ISO GiB | 2.694 | 1.892 |
| Installed generic initramfs bytes | 109,007,715 | 105,943,937 |
| Enabled unit files | 52 | 44 |

The measured ISO is 110.3 MiB under 2 GiB. Whether that meets the
plan's “well under” target is a founder decision. Repeat the image and ISO builds and the
full installer suite when changing packaging, compression or the boot path;
use the same QEMU profile and fresh installations for timing comparisons.

## Generic live installer ISO (Docker only)

Founder decision, 2026-10-27: a tiny Rust installer, **no Anaconda and no Python
in the installer path**. One identical, secret-free ISO boots VegetableOS itself
and installs the embedded image without registry access. UEFI x86-64 only;
Secure Boot is outside this task.

```sh
cargo xtask iso
cargo xtask iso --image veg:dev --out target/iso
cargo test -p veg-install
cargo run -p veg-install -- --dry-run --snapshot crates/veg-install/fixtures/two.json --cmdline 'veg.disk=TARGET'
```

The image compiles `veg-install` using Rust 1.98.0, matching
`rust-toolchain.toml`, in a digest-pinned builder. Only the binary enters the
image. The Docker context allow-list adds only the workspace manifest, lockfile,
toolchain file, and installer manifest/source; it excludes other crates, target
artifacts, Git state, credentials and the owner's home directory. Inside the
builder the workspace membership is narrowed to this crate, preserving its
workspace lints and locked dependencies.

`cargo xtask iso` reuses the image build/lint path, then:

1. `docker save` writes `source-image.tar`; `docker create` and
   `docker export` write `rootfs.tar`. The stopped container is removed even
   if export fails.
2. A privileged `fedora:44` container, pinned to digest
   `sha256:43b29f65a41eb9c35e1cd5323e3bdf3b655c2357a9f4f1ff2f9c2798e5045d80`,
   installs its build tools inside the container. It extracts the exported root,
   restores SELinux labels using the image's own policy, and builds an initramfs
   with `dracut --no-hostonly --add 'dmsquash-live qemu'` in that root.
   The kernel and modules come from the image, never the host. The live initramfs
   omits the installed-system `ostree` and `bootc` root setup modules.
3. `mksquashfs` compresses the root directly into `LiveOS/squashfs.img` (xz, 1 MiB blocks, x86 BCJ filter).
   Dracut recognizes the squashfs's `/usr` and supplies a writable tmpfs
   OverlayFS. Skopeo converts the saved image into an OCI image **directory** layout at `veg/image`
   (tag `veg`, zstd level 19 OCI blobs), so the installer reads blobs in place from the ISO. An `oci-archive` would first be
   untarred into the live system's RAM-backed temporary storage, which exhausted a 6 GiB machine during testing.
4. The image's systemd-boot EFI binary becomes `EFI/BOOT/BOOTX64.EFI` in a FAT
   `efiboot.img`, together with `loader/loader.conf` (10-second timeout),
   `loader/entries/veg-install.conf`, the kernel and live initramfs. systemd-boot
   reads only the ESP, so those boot files live there rather than on ISO9660.
   The FAT image is sized from their actual bytes plus 5% and 8 MiB of margin (at least 64 MiB),
   and built with `mformat`/`mcopy`, without build-time loop devices. Xorriso creates a UEFI hybrid ISO (El Torito plus a GPT-appended EFI system partition, so it boots from USB) labelled `VEGOS-LIVE`.

The systemd-boot entry passes:

```text
root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200
```

The output is `target/iso/vegetableos-live.iso`, alongside the Docker and
rootfs archives. Allow tens of GiB for intermediates. The builder mounts only
the output directory, never the Docker socket, host container storage or home.
Docker removes the privileged builder on exit; output ownership returns to the
caller even on failure. No host packages or configuration are changed. Run this
trusted privileged tooling on the development bench. The image workflow builds
and uploads the ISO only on manual dispatch, guarded to master or v* refs; tag
builds publish only the container image.

### Disk selection and destructive scope

The static (never enabled) `veg-install.service` runs only with
`ConditionKernelCommandLine=veg.install`. The live command line requests it
explicitly; installed disks have neither installer argument. Systemd also powers
off if the service crashes. The reviewed enabled-unit list is unchanged.
The image labels `/usr/bin/veg-install` as `install_exec_t`, like Fedora's bootc
binary, so systemd starts it in `install_t`. This grants the installation domain's
label-writing capability while keeping SELinux enforcing.

The installer settles udev and takes this snapshot:

```sh
lsblk --json --bytes --paths --tree --output NAME,TYPE,SIZE,SERIAL,FSTYPE,PTTYPE,MOUNTPOINTS
```

- An eligible target is a whole disk of at least 64 GiB, excluding zram, loop,
  RAM and optical devices. ISO9660/UDF filesystems and any mounted descendant
  exclude a disk. This also excludes the live medium.
- With `veg.disk=<serial>`, exactly one whole disk must match literally and
  case-sensitively. Duplicate serials count even on ineligible disks. The matched
  disk must pass all safety checks. There is no automatic fallback.
- Without a serial, exactly one eligible **blank** disk is required: no partition
  table (`PTTYPE`), no filesystem signature and no partitions. A disk that already
  holds data, such as an internal drive with an OS or a previous install, is **never** wiped
  automatically; name it with `veg.disk=<serial>` to choose it deliberately. This
  also stops a reboot loop: once installed, the new disk is no longer blank. Empty,
  bare or repeated serial parameters abort. Malformed/incomplete JSON, invalid device
  names, invalid byte sizes and missing descendant probe fields abort.
- The full snapshot and candidate list are logged to the console before any
  installation. Every error prints the diagnostic and candidates to
  the serial console (journal) and the screen (`tty0`), **keeps them on screen for 10 minutes** so the owner can read
  the serials (`veg.abort_wait=<seconds>` overrides this; the tests use 0), then
  requests `systemctl poweroff`.
- Immediately before writing, the installer probes and selects again. The disk must be
  the same device with the same serial and size. bootc then receives the stable
  `/dev/disk/by-id/...` path, so a USB bridge reset that renumbers `/dev/sdX`
  cannot redirect the wipe. If a disk has no by-id link, the validated `/dev/...` name is
  used after the same re-check. If poweroff itself
  fails, the installer stays stopped forever. Dry runs never write or power off.

After selection, the invocation on disks >= 167 GiB (default sizing) is:

```sh
bootc install to-disk --wipe --bootloader systemd --filesystem ext4 \
  --source-imgref oci:/run/initramfs/live/veg/image:veg \
  --target-transport oci \
  --target-imgref /run/initramfs/live/veg/image:veg \
  --skip-fetch-check --karg=console=tty0 --karg=console=ttyS0,115200 \
  --root-size 100G /dev/disk/by-id/SELECTED
```

We choose `--source-imgref` because bootc explicitly supports installation
outside Podman when the caller already runs in the source image's root. The
booted live root derives from that image; its unused, generated installed-system
initramfs is omitted after the live initramfs is copied to the ESP. The complete
installed-system initramfs remains in the OCI payload. This avoids loading a second copy into Podman's
storage and needing a privileged nested container. The installed reference uses
the local OCI directory transport rather than inventing a registry endpoint. After removal
of the ISO that reference is unavailable; adoption configures the approved update
source in a later task, and automatic updates remain masked. Consequence: `bootc upgrade` fails
closed on an installed node until adoption. Adoption must `bootc switch` to a
signature-verified image (`--enforce-container-sigpolicy`), never leave it on an
`ostree-unverified-*` origin. On success the installer **powers off** and asks the
owner to remove the installer medium. It never reboots back into the installer. It adds no users,
passwords, keys or secrets.

### Booting it and choosing a disk

The ISO is a hybrid image: the EFI system partition is appended as a GPT partition,
so it boots from a **USB stick** as well as optical media (write it with `dd`, or
any raw image writer). The outer ISO volume covers the appended ESP (partition
offset 16), so OVMF can determine the full size of the large El Torito EFI image.
systemd-boot waits 10 seconds. With exactly one blank disk attached
(the external SSD), just let it boot. To install onto a disk that already holds
data, or to pick one of several, press `e` on the menu entry, append
`veg.disk=<serial>` to the options, and press Enter. The serials are on the
abort screen, or in `lsblk -o NAME,SERIAL` on any Linux. Installation covers the local disk only and cannot undo external
writes, messages or spending.

The original 18 selector cases are ported to Rust tests with committed JSON
fixtures, with additional strict-schema, descendant, case-sensitivity and
ineligible-duplicate checks. More fixtures cover a disk holding data (automatic mode refuses
it; an explicit serial is accepted) and the real USB live-stick layout (whole-disk ISO9660 plus a
mounted partition, never selectable). `image/checks/selinux.sh` fails the image build if
the installer loses its `install_exec_t` label.

Upstream references: [bootc source-image installation](https://bootc-dev.github.io/bootc/bootc-install.html#using-bootc-install-to-filesystem---source-imgref-imgref),
[bootc 1.17.1 installation implementation](https://github.com/bootc-dev/bootc/blob/v1.17.1/crates/lib/src/install.rs),
and [dracut live module](https://github.com/dracut-ng/dracut-ng/tree/main/modules.d).

## Guest-to-node vsock SSH (#VOBP2T2)

The node replaces `/usr/lib/systemd/system-generators/systemd-ssh-generator`
with a `/dev/null` symlink in image-owned, read-only `/usr`, and retains the empty
`/etc/systemd/system-generators/systemd-ssh-generator` override. This disables
automatic and credential-requested AF_VSOCK/AF_UNIX SSH socket generation;
ordinary owner SSH remains behind its existing firstboot gate.
`image/checks/units.sh` requires both masks before and after rechunking. Installer
S6 requires working vsock diagnostics, zero AF_VSOCK listeners, no loaded/active
`sshd-vsock` unit and no generated SSH socket. A failed `ss` or diagnostic stderr
fails the check. The template itest attributes every listener after Incus starts
to Incus's actual PID and requires guest-to-node port 22 to return
`ECONNREFUSED` or `ECONNRESET`, printing the errno. Production networking
containment remains #VOBP2T9; the runtime listener gate is a #VOBP2T6 precondition.

## SSH overview and operator kit (#VOBP1T13)

The host includes Fedora 44’s `tmux btop jq ripgrep fd-find bat eza fish fastfetch
fzf zoxide atuin` (`fd-find` provides `fd`), plus pinned Starship and mise binaries.

Mise uses the same `2026.10.22` release as the Ubuntu toolkit and Windows guest
installer. The host build checks the official Linux x64 musl archive's SHA-256,
installs `mise` and its MIT licence, and checks the version during the image
build. Projects continue to select their own runtimes and tasks.
Packages use the same no-weak-dependencies/no-docs DNF options as the rest of the
host. The owner uses fish with system-wide interactive initialisation; root’s
login shell is unchanged. See the decision 55 operator-shell notes below.

Starship **v1.27.0**, `starship-x86_64-unknown-linux-musl.tar.gz`, SHA-256
`10c8eb4cb3b761d9bf59ea828444c2dab36c900b7d69a69e08814b286969df89`, is fetched
with `ADD --checksum` into a scratch stage and bind-mounted for extraction. Its
archive never enters a shipped layer. The hash was verified against the release’s
[published .sha256](https://github.com/starship/starship/releases/download/v1.27.0/starship-x86_64-unknown-linux-musl.tar.gz.sha256).
The tagged upstream [ISC licence](https://github.com/starship/starship/blob/v1.27.0/LICENSE)
is installed at `/usr/share/licenses/starship/LICENSE`. To bump: download the new
release archive and its `.sha256` from `starship/starship`, verify with
`printf '%s  %s\n' "$(cat "$archive.sha256")" "$archive" | sha256sum --check`
(the published file contains only a hash), recheck the tagged licence, and update
the URL, checksum, licence and this record together. Rebuild and run the image and SSH checks.

Interactive SSH shells show fastfetch using
`/usr/share/vegetableos/fastfetch/config.jsonc` and the build-rendered Vej pod ANSI
logo. See [brand provenance](brand/README.md). Only the text logo ships; `chafa`,
ImageMagick and `rsvg-convert` stay in a digest-pinned builder. Render tools follow
Fedora's repositories; the committed preview and SHA-256 checks fail the build on
any rendering change. Hardware probes are native
fastfetch modules. The custom fields read the facts cache without privileges.
No model or network request runs on login.

Both `/etc/profile.d/vegetableos-overview.sh` (bash/sh) and
`/etc/fish/conf.d/vegetableos-overview.fish` require an interactive shell, a nonempty `SSH_TTY`, a TTY on stdout,
and an **unset** `VEG_OVERVIEW_SHOWN`. `~/.hushlogin` opts out. Before rendering,
they export `VEG_OVERVIEW_SHOWN=1`; nested bash/fish shells and tmux windows inherit
it and stay quiet (including when an inherited guard is set to an empty value). Local
logins, remote commands (even `ssh -t host command`), non-TTY sessions and scp/sftp
print no overview. Missing facts suppress those fields without screen errors.
The build-time `image/checks/overview.sh` exercises gates, opt-out, projection,
missing probes and pool formatting; the QEMU evidence checks actual SSH and scp.

**Console (#VOBP3T9).** The console login banner reads "VegetableOS (based on Fedora
Linux 44)" (`/etc/issue`). Above the prompt, `vegetableos-console.service` (sandboxed,
every minute via its timer and on NetworkManager changes) renders a reduced overview
(`fastfetch/console.jsonc`: no boot-editor warning, image/update internals or shell) to
`/run/vegetableos/console.issue`, linked from `/etc/issue.d/50-vegetableos.issue`
because agetty ignores `/run/issue.d` while `/etc/issue` exists. Anyone at the keyboard
sees it: hostname, role, first-boot result, network state, LAN addresses, Wi-Fi network
and pool, never secrets. It leaves out uptime, memory and disk usage and repaints the
prompt only when the rendered content changes, so kernel messages on tty1 stay visible.
Both SSH and console show a Network section.

**Wi-Fi and storage (#VOBP3T9).** The image ships NetworkManager's Wi-Fi plugin,
`wpa_supplicant`, `wireless-regdb` and Intel, Atheros, Realtek, MediaTek and Broadcom
Wi-Fi firmware (Fedora's `linux-firmware` leaves these as weak dependencies). The
live initramfs adds Intel `vmd` for newer "RAID On" (VMD) platforms, and `boot.sh`
checks the installed initramfs carries it. Older Intel RST NVMe remapping is not
supported by Linux; when a non-VMD RAID-class controller exists and selection fails,
the installer tells the owner to switch the firmware to AHCI.

### Non-secret facts cache

`vegetableos-facts.service` runs once at boot; `vegetableos-facts.timer` refreshes
it every five minutes. The root process runs bounded `bootc status --json` and
reporting-only `lvs`, projects an explicit allow-list through jq, then atomically
renames a 0644 temporary file to `/run/vegetableos/facts.json`. Its parent directory
is root-owned 0755; no unprivileged writer can replace the cache. The unit uses
`ProtectSystem=strict`, `ReadWritePaths=/run/vegetableos`, `ProtectHome`, private
temporary files, no new privileges, kernel/control-group protections and AF_UNIX
only. `IPAddressDeny=any` also blocks IP traffic. Device visibility and only
`CAP_SYS_ADMIN` (LVM device-mapper status ioctls) and `CAP_SYS_PTRACE` (bootc’s
readlink of `/proc/1/ns/mnt`) are retained. `lvs` is a reporting command; its
`--readonly` flag is deliberately omitted because it suppresses live device-mapper
data/metadata usage percentages. Native system
calls are restricted to `@system-service` plus `@mount`: this bootc status
implementation remounts `/sysroot` in the mount namespace already established by
systemd’s filesystem sandbox. `RestrictNamespaces=yes` still prohibits new
namespaces and namespace entry; bootc status succeeds without either. Clock and hostname
changes are restricted. The installed VM verifies both bootc and real LVM thin-pool
probes under these restrictions; see the task evidence for before/after exposure.

| Field | Meaning |
| --- | --- |
| `bootc_ok`, `lvm_ok` | Whether each probe succeeded; failed probes display `unknown` for the corresponding deployment or VM pool fields |
| `booted_image.digest`, `.timestamp`, `.version` | Full content digest, image build timestamp and optional image version; null when unavailable |
| `staged_image_digest` | Staged image digest, or null |
| `staged_awaiting_approval` | Conservative attention flag when bootc reports a staged deployment; null on probe failure, never proof of authorization |
| `rollback_available` | Whether bootc reports a rollback deployment; null on probe failure |
| `install_time` | Unix seconds from the installed root filesystem’s birth time; null if unsupported |
| `pools` | Thin pools only: `name` (VG/LV), `size_bytes`, `data_percent`, `metadata_percent`; empty array means not configured only when `lvm_ok` is true |
| `pool_setup`, `tunnel_setup` | Allowlisted, secret-free automatic setup results, including refusal reasons |
| `firstboot` | `not-configured`, `ok`, or `failed:<step>`; steps are `interrupted`, `config`, `config-permissions`, `write`, `owner-keys`, `hostname`, `hub-init`, `adoption`, `cleanup`, `command`, `result`. An unrecognised result becomes `failed:result`; a pending config without a result is `failed:interrupted` |
| `tunnel_access` | Local state: `not-configured`, `awaiting-owner-access-check`, or `acknowledged`; never proof of remote policy or connectivity |
| `node_role` | First line of `/etc/vegetableos/role`, a maximum 48-character ASCII identifier (`A-Z a-z 0-9 _ -`), otherwise `unassigned` |

No raw bootc/LVM output, credentials, arbitrary configuration contents or network
addresses are persisted. Text fields have terminal control characters removed.
“Image built: YYYY-MM-DD HH:MM UTC” is the booted image’s build timestamp.
An “Updated” field is deliberately omitted: bootc status has no applied timestamp;
its numbered BLS entries are rewritten when staging/rolling back, and composefs
content can be reused on rollback. Their filesystem times cannot reliably name
when the currently booted deployment was applied. Installation age uses root
filesystem birth time and survives image switches; zero days displays as “today”.
The OCI version label is committed as `0.1.0-beta` in the Containerfile.
The rechunker derives the matching manifest annotation from that label because
[composefs bootc 1.17.1 reads the annotation](https://github.com/bootc-dev/bootc/blob/v1.17.1/crates/lib/src/bootc_composefs/status.rs#L631).
The ISO builder reads Docker save’s OCI layout via `oci-archive` rather than the
`docker-archive` conversion that discards manifest annotations, and asserts the
packaged label and annotation match. If bootc has no version, the display falls back to `/usr/lib/os-release`’s `VERSION_ID`.
Overview digests use `sha256:` plus 12 hex digits; facts and bootc status retain
full digests. Role and staged-update changes can be stale for up to five minutes
(plus the timer’s 30-second accuracy window); `systemctl start vegetableos-facts.service`
refreshes them immediately. Phase 1 has no passkey approval verifier: a staged
update has a separate “Approval: passkey required; approval not checked here” row.
The cache and fastfetch never approve or apply updates. Adoption
and the later passkey workflow must supply authorization; automatic updates stay
masked.

### Measured kit and image size

On a development bench, using the same pinned base and rechunker as T12:

| Measurement | Bytes | Delta from T12 |
| --- | ---: | ---: |
| T12 image baseline | 3,297,168,075 | — |
| T12 plus operator kit only | 3,386,615,034 | +89,446,959 |
| T13 full image | 3,389,276,768 | +92,108,693 |
| T12 ISO baseline | 2,031,865,856 | — |
| T13 ISO | 2,068,975,616 | +37,109,760 |

The isolated kit measurement adds only the requested Fedora packages (including
their dependencies) and pinned Starship binary to the preserved T12 image, then
rechunks it identically. It does not add the overview or regenerate the initramfs.
Added RPM installed-size metadata totals 50,090,346 bytes, separately from
Starship; that metric is not Docker image bytes. The full T13 delta also includes
facts/configuration and the regenerated initramfs. Builder render tools and the
Starship archive are absent from the shipped image.

### Measured SSH cost and protocol checks

On a fresh installation of this ISO in QEMU/KVM inside Docker on a development bench
(q35, four vCPUs, 6 GiB RAM), five warm fastfetch runs writing the complete overview
to an allocated SSH terminal, after one explicit warm-up, took **19 / 16 / 15 /
17 / 16 ms** (mean 16.6 ms; maximum 19 ms, target <25 ms). An earlier unwarmed
run took 44 ms; this is a warm-cache target, not a hard cold-start
bound. This measures the overview process, excluding SSH transport,
PAM and the shell’s own startup. Interactive bash and fish show the overview;
`~/.hushlogin` and non-TTY stdout suppress it. `ssh host true` produced zero stdout
and stderr bytes, `ssh host 'echo ok'` produced exactly `6f 6b 0a`, and an scp
upload/download was byte-identical. A forced TTY command session (`ssh -tt host
true`) was also silent. The installed facts service returned `Result=success`;
the cache was `644 root:root`. A valid node-role identifier refreshed correctly;
an invalid identifier fell back to `unassigned`. Nested `bash -i` and interactive
fish inherited the marker, and both initial and new tmux windows showed no
overview; captured panes confirmed `VEG_OVERVIEW_SHOWN=1`. The installed facts
unit’s `systemd-analyze security` exposure fell from **6.7 MEDIUM to 2.6 OK**
while bootc status and real LVM thin-pool usage queries remained functional.

“System disk” reports only `/var`, the node’s writable system filesystem; the
composefs root’s synthetic capacity is omitted. “Machine” uses the product name;
“Board” uses `name (vendor)`. Missing QEMU hardware fields stay silent. Every
field has its own coloured key; section headers are bold/underlined in the brand
colour, and the first line gives the hostname in bold brand colour. Green usage
percentages use the brand colour; yellow/red warning thresholds are retained.
The S1–S8 QEMU harness is now committed under `xtask/itest/installer/`; run it
with `cargo xtask itest installer` (see [bench commands](../docs/dev-bench.md)).
S8 additionally bootstraps the hub with a container-generated ephemeral test key,
checks owner-only SSH over container loopback (including disabled authentication
methods), overview role, the credential-gated inactive tunnel and byte/metadata
idempotency, then checks `editor no` through A→B→A. Guest outbound networking is
blocked for S8. All scratch disks and ephemeral private keys are removed on exit.
The earlier SSH overview captures remain task evidence outside Git.

The T13 ISO previously passed S1–S7: ambiguous/data-only aborts without disk changes,
automatic and explicit installs, real CD-ROM/USB firmware boots, installed
systemd-boot/composefs inspection, and A→B→A switch/rollback with distinct boot
digests. After the probe/display corrections, S6/S7 and the SSH checks passed
again; S1–S5 were not rerun because the installer was unchanged. The installed
service also exposed the staged digest and attention flag
during S7. The four T12 RPM file-capability mismatches are addressed by T14 below.

## RPM file capabilities (#VOBP1T14)

The pinned Fedora bootc base records capabilities for `newuidmap`, `newgidmap`,
`arping` and `clockdiff` in its RPM database, but its materialized Docker root has
none: the registry layers carry `security.capability` on the OSTree objects that
`/usr/bin` hardlinks to, and Docker drops those xattrs when it materializes
hardlinked layer entries. `image/restore-caps.sh` repairs this during the image
build for **all installed packages**, and changes nothing else:

- it applies only the `setcap` values recorded in each package's `%{FILECAPS}`;
  any `setcap` error fails the build, and so does a capability-bearing file that
  the RPM database lists but the image lacks;
- it captures `rpm -Va --nofiledigest` before and after, and fails unless the only
  difference is that `P` (capability) flags disappeared.

`image/checks/caps.sh` then checks the four exact `getcap` values
(`cap_setuid=ep`, `cap_setgid=ep`, `cap_net_raw=p` twice) as a positive check and
rejects **any** `P` mismatch in `rpm -Va`, before and after rechunking. Other RPM
differences, such as normalized timestamps, are not capability failures.

The installed-system assertion is S6 in the committed installer suite:
`rpm -Va` output and exit status are captured in `s6.drill.log`; any `P` mismatch
fails S6. The suite also checks actual bootc/systemd-boot state, updater success,
CD-ROM firmware boot/ISO boundaries, USB boot, and A→B→A with distinct boot
digests, BLS counts/defaults and no staged deployment after rollback. Scratch
disks are removed on exit and logs remain under `target/itest/installer/`.

Docker **export** is a separate path used for the live squashfs. Its tar retains
`security.capability` in PAX headers, but plain GNU tar extraction ignores those
xattrs by default. The ISO builder now explicitly extracts with `--xattrs
--xattrs-include=security.capability` and checks the same four exact capability
values. SELinux labels still require relabeling. The installed payload uses
Docker **save**, skopeo's
OCI transport and bootc, independently of the exported live root.

The registry layers contain the capabilities on regular OSTree object files;
`/usr/bin` entries hardlink to those objects. Extracting both entries with GNU
tar and xattrs retains all four capabilities. Docker's materialized base lacks
them on both paths (confirmed with a read-only image mount, independently of
container startup). The first observed loss is Docker layer materialization of
these hardlinks, before the VegetableOS build. An isolated Docker import of the
same files reproduces the loss with OSTree-style hardlinks; an otherwise
equivalent regular-file archive retains all four capabilities. Rechunking, Docker save, skopeo
conversion and bootc installation preserve the repaired capabilities, verified
separately in the task evidence.

## Personal config partition

The generic live ISO appends GPT partition 3: a 16 MiB FAT filesystem labelled
`VEGCONFIG`, containing only a secret-free `README.txt`. xorriso can expose its
trailing padding as an additional `Gap1` GPT entry; it is preserved too. Partition 2 remains the
ESP used for both El Torito and USB firmware boot. The ISO volume boundary
includes both appended partitions. `veg iso personalize` discovers partition 3
through the checksummed GPT and changes only that range; all boot metadata stays
byte-identical. See [personalised install media](../docs/personalised-install.md)
for the wizard, schema, security precautions and deterministic FAT byte contract.

## Personal install and first boot

Personal media use the same generic image. The live installer follows the whole
boot device's GPT to read a bounded VEGCONFIG partition, so optical drives work
without partition nodes. Invalid configs abort before writes. Config rules require
one internal-disk bus/size/model match plus `wipe = true`; serial targets may erase data. The
boot medium is always excluded and identity is rechecked before bootc writes.

After bootc finalizes its composefs deployment, the installer mounts only that
target's ext4 root and carries the private config into its stateroot's mutable
`var/lib/vegetableos/firstboot.toml` (0600, `var_lib_t`). It verifies zeroing the
stick's entire config partition; read-only media produce an explicit secrets
warning. The static, conditional `vegetableos-firstboot.service` runs before
NetworkManager, SSH, facts and network-online consumers. It consumes the config
once and publishes only an allowlisted result to the overview facts. An intent
marker prevents retries after interruption; remote entry points require successful
completion. The firstboot executable has its ordinary service label, separately
from the live installer's `install_exec_t` path. No new enabled-unit entry is needed.

Owner-side setup records a verification timestamp, results and SHA-256 of the
shared tunnel renderer's exact bytes. Firstboot stores credentials (0600), runs
hub init and compares the generated config. A match writes the byte-identical
`ACCESS-POLICY-VERIFIED` and enables the tunnel; absent or mismatched verification
leaves it off with a secret-free console reason. Later byte changes invalidate
the acknowledgement. No setup API token enters the hub. See
[personalised installation](../docs/personalised-install.md) for lifecycle,
recovery and read-only media limitations. Node adoption remains Phase 8 work.

## Installed root and workspace pool (#VOBP3T10)

The live installer uses bootc 1.17.1's supported `install to-disk --root-size
100G` on disks >= 167 GiB. After bootc finalizes and unmounts the target, it
verifies the BIOS/ESP/root GPT layout and ext4 root, then appends a Linux LVM partition
named `vegetableos-pool` using sfdisk. Read-back requires unchanged BIOS/ESP/root
entries, the exact root size, a pool of at least 64 GiB filling the free tail,
and no filesystem/PV signatures. Identity is checked against the selected disk;
an unexpected layout aborts rather than shrinking, formatting or repairing it.
The 3 GiB boot/alignment allowance makes the threshold conservative. The boot
path remains UEFI with systemd-boot; bootc also allocates its 1 MiB BIOS-type
GPT entry.

Supported disks from 64 GiB to below the threshold install with a whole-disk OS
root and **no workspace pool**, reported on screen and serial. Personal configs
can set a strict versioned root size; the threshold follows that size. Details:
[personalised installation](../docs/personalised-install-reference.md#root-and-workspace-pool-sizing).
The installer records the PARTUUID only after creating and verifying a blank
reservation. A static conditional oneshot after firstboot starts Incus, ensures
that exact pool and admits workspaces. Signature and conflicting-state checks
remain in the pool command. Failure is visible in the overview without blocking boot. Existing
whole-disk installs require a deliberate reinstall or separate storage, not an
update-time repartition.

Installer S18 boots a 200 GiB target (100 GiB root, roughly 98 GiB blank pool),
provisions twice without a device path and checks admission. S19 boots a 64 GiB
target and checks the no-pool report and refusal. S1–S17 remain in the suite.

### Owner account and operator shell (decision 55)

Personalisation selects the owner username (invoking `USER` when valid, otherwise
`owner`). Installed nodes accept SSH as that user with passwordless `sudo`; root
password login is locked and root SSH is disabled. Optional console passwords are
hashed locally before writing media. See [the owner migration runbook](../docs/owner-user.md).

Fedora 44 repository query on the development bench, 2026-11-03, using the pinned
`fedora:44` digest from this Containerfile: fish 4.6.0-1.fc44, fzf 0.74.5-1.fc44,
zoxide 0.9.8-2.fc44, eza 0.23.5-1.fc44, bat 0.26.1-4.fc44 and
atuin 18.12.1-6.fc44 are packaged. Starship was absent from `dnf info`; retain
our existing v1.27.0 musl archive, SHA-256
`10c8eb4cb3b761d9bf59ea828444c2dab36c900b7d69a69e08814b286969df89`,
ISC licence at `/usr/share/licenses/starship/LICENSE`. No new upstream binary is
introduced. These RPMs follow the existing distro-package licence policy; the
source/dependency allow-list is unchanged.

Interactive fish enables Starship, zoxide, fzf, eza shortcuts, bat paging and local
Atuin history. `/etc/atuin/config.toml` disables sync and update checking; its
sync endpoint is loopback. No account or login is configured. Noninteractive
shells do not initialise these tools. Fish supplies git/systemctl completions;
The same pinned-base `dnf repoquery --files incus-client fish` confirms Incus at
`/usr/share/fish/vendor_completions.d/incus.fish` and fish’s git/systemctl
completions at `/usr/share/fish/completions`. VegetableOS completions are static because
these CLIs use manual argument parsing rather than clap.

Atuin settings were checked against [the v18.12.1 example config](https://github.com/atuinsh/atuin/blob/v18.12.1/crates/atuin-client/config.toml) and its settings loader (`ATUIN_CONFIG_DIR`).

### Incus reboot gate

`vegetableos-incus-boot.service` is explicitly enabled, while Incus's service and
socket remain disabled. On configured workspace pools it installs and validates
the workspace, operator, runner and bot fences before starting Incus. It runs
before monitoring, snapshots, broker and update apply/health. Fence failures are
logged to journal and console and prevent the start. First-boot pool creation
uses the same pre-daemon fence gate. VM autostart remains disabled.

Reinstall live boots disable automatic storage activation with `rd.lvm=0 rd.md=0 rd.dm=0 rd.luks=0 rd.auto=0 noresume systemd.gpt_auto=0`. Storage release refuses unproved RAID/encryption dependencies before mutation. A command failure after release begins can leave target swap disabled; it cannot erase another disk.
