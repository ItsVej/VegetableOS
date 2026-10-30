# Ubuntu 26.04 workspace template

Version **2.0.0**, x86-64, core CLI tier only. No harnesses, model clients,
language managers or later toolkit tiers are installed by this task.

```sh
cargo xtask template
cargo xtask itest template
```

The builder requires the repository toolchain (including pnpm/Biome), Python
3.11+, curl, Docker, and the existing installer suite
image `vegetableos-itest:t14` (build its pinned-base Dockerfile through the dev
bench setup). Assembly is privileged **inside Docker**, with networking disabled,
no Docker socket, no home mount, and only the template output directory writable.
The suite image supplies QEMU, filesystem tools and GnuPG. Its installed package
versions are an external build-tool input; record its image ID with evidence.

## Pins and updates

`template.json` is the editable template identity and tool definition. The Rust
xtask generates `tools.json`, including every T2 tool's name, upstream version, exact distro package revision,
purpose, argv version command and Python regular expression. Never edit
`tools.json` directly. `cargo xtask template --manifest-only` regenerates it.
The typed schema unit test rejects unknown fields, duplicate names, unsupported
schema versions and empty required fields, and compares the generated file with
the definition. Later tiers extend this definition and the install step;
#VOBP4T5 consumes `tools.json` for its tool documentation.

`downloads.json` locks every build download by HTTPS URL and SHA-256:

- Ubuntu resolute cloud serial **20261016**. The complete image hash pins the base
  system, including packages already present in that image. `SHA256SUMS` and its
  detached signature are themselves hash-locked. GnuPG verifies the signature
  with the cloud-image key extracted from the checksum-locked Ubuntu keyring
  package, and requires signer fingerprint
  `D2EB44626FDDC30B513D5BB71A5D6C4C7DB87C81`. The image hash must also match the
  signed checksum entry for the exact amd64 image filename.
- All 38 distro tool packages (including reinstalls of base tools) and the
  additional dependency closure come from snapshot
  **20261029T000000Z**, with exact Debian versions and SHA-256 hashes. Pin
  resolution used Ubuntu's signed snapshot indexes; `resolution-metadata.json`
  records their canonical URLs and SHA-256 hashes for audit (not build inputs).
  Builds install only these
  local debs marked `kind: deb` with `dpkg`; the keyring is build-only. Any
  unlocked `.deb` in the cache or install staging directory aborts before dpkg.
  The locked `libsystemd-shared` pre-dependency is configured in a first dpkg
  batch before systemd; all other locked debs follow. No apt update or online
  dependency resolution occurs.
- ast-grep, Mike Farah yq, DuckDB and watchexec use versioned
  upstream release URLs and SHA-256 hashes. These hashes pin the downloaded
  public artifacts; they are not a claim of upstream signature verification.

All 42 inventory entries (the 41 T2 tools plus the default uutils implementation) are pinned.
On Ubuntu 26.04 the unprefixed coreutils are uutils (Ubuntu's default, founder decision 2026-10-29), and GNU coreutils is installed as gnu* commands.
The inventory checks uutils **0.10.0** through unprefixed `ls`, pins
`coreutils-from-uutils` **0.0.0~ubuntu25**, and verifies `/usr/bin/ls` resolves
to `/usr/lib/cargo/bin/coreutils/ls`. GNU coreutils is checked through `gnuls`; util-linux
through `flock`; procps through `ps`; systemd through `systemctl`. OpenSSH, tmux
and unzip use their native `-V`, `-V` and `-v` version flags. CA certificates
has no executable or `--version`: its exact package revision is queried with
`dpkg-query`. Every distro tool's exact package revision is asserted separately. Debian's `fdfind` and `batcat` have `fd` and `bat` aliases.

### 26.04 package differences

- Starship **1.22.1** and Atuin **18.8.0** now use Ubuntu packages. The distro
  Starship version is older than the former upstream pin; using the signed,
  snapshot-pinned package is preferred over another release binary.
- ast-grep, DuckDB and watchexec have no package in this snapshot. Ubuntu's `yq`
  is the Python jq wrapper, not Mike Farah's v4 CLI. These four retain their
  checksum-pinned upstream releases; no T2 tool is unavailable.
- Ubuntu now supplies uutils as the default unprefixed coreutils commands.
  GNU coreutils remains installed as `gnu-coreutils`, with `gnu*` commands
  (`gnuls`, `gnucp`, `gnutimeout`, etc.). The inventory records both the default uutils **0.10.0**
  and GNU **9.7** through `ls` and `gnuls`, respectively; both package revisions
  are checked. The snapshot also locks `rust-coreutils` **0.10.0-1ubuntu2~26.04.1**.
- Ubuntu's tmux `3.6a-2ubuntu0.2` package reports **3.6** from `tmux -V`;
  its exact package revision remains checked separately.
- Bash's package revision starts with `5.3`, while its compiled version reports
  **5.3.9**. Both are checked. CA certificates remains a package-only version check.
- 26.04 includes `apt-news.service` and both update-notifier service/timer pairs;
  these are covered by the shared updater list. Pollinate is masked if installed.
  Both legacy `.list` and deb822 `.sources` apt entries are removed.

To update, bump the template version for **any template content change**; choose
an explicit cloud serial/snapshot/release tag; verify the cloud signature;
resolve the full package closure against signed snapshot indexes; replace URLs,
versions and hashes together; regenerate the inventory; run the full local gate,
two builds and the offline Incus suite. Never use `latest`, install scripts,
credentials, unchecked archives, automatic tool updates or unpinned apt sources
in the build. Cached files are rehashed on every build; corruption is fatal,
not silently repaired. Remove a known corrupt cache entry deliberately to retry.

## Artifacts and reproducibility

Outputs are `target/template/ubuntu-26.04-2.0.0.qcow2` and the corresponding
`.metadata.tar.xz`. Import both, with metadata first:

```sh
incus image import target/template/ubuntu-26.04-2.0.0.metadata.tar.xz \
  target/template/ubuntu-26.04-2.0.0.qcow2 --alias ubuntu-26.04-2.0.0
```

Incus metadata records the version, architecture and fixed creation epoch.
`target/template/artifacts.json` records exact byte sizes, SHA-256 hashes and the
inventory hash. `packages.txt` records the installed distro package inventory;
`units.txt` records unit states, including every masked updater.
The metadata archive is deterministic. The qcow2 is a fresh conversion of the
pinned image on each build, not a reused result: ext4 mount/journal times, package
installation times and account metadata make its hash nondeterministic. Tools
and package inputs remain identical; reproducible contents do not imply identical
disk bytes or exactly equal compressed sizes. The virtual disk grows from Ubuntu's 3.5 GiB to **6 GiB** before assembly; only
the final root partition/ext4 filesystem grows, preserving firmware partitions
and UUIDs. `partitions-before.json` and `partitions-after.json` retain the
`sfdisk --json` evidence; assembly asserts only partition 1 grows and remains
last on disk. Exact sizes are recorded in the task evidence. The size/hash record is authoritative
for each build.

## Isolation and credentials

Cloud-init only selects the `None` datasource, disables SSH key generation and
keeps root login disabled. The `ubuntu` account has a locked password and Fish.
No keys, tokens, model/GitHub credentials or Claude tooling are installed. SSH
server units are masked, image host keys and machine IDs are cleared, and Atuin
sync/update checks are disabled for root, the workspace account and future
accounts created from the skeleton. No build networking
configuration or host resolver is copied into the image. Apt daily/upgrade,
MOTD and apt news, Ubuntu Pro/ESM, fwupd, snapd, update-notifier and pollinate
services/timers/sockets, plus unattended-upgrades, are masked when present.
`updater-pattern.txt` is the single list used by assembly and the booted smoke test;
assembly fails if any matching installed unit is unmasked. Snapd's service and socket cannot auto-refresh.
Archive apt sources are removed; cloud-init preserves that empty source list
and explicitly disables package updates/upgrades. The smoke test requires all these units to be
masked and inactive, even after boot; package changes require a new locked build.

The integration test boots a fresh VegetableOS dev VM using the pool profile,
creates/admission-checks the dedicated LVM-thin pool, and imports the split image
through a read-only virtual input disk. The nested workspace has a root disk
only, no NIC and no host-path mounts. Tests use `incus exec` over the guest agent,
not SSH. Incus's ephemeral vsock agent identity is runtime platform transport,
not a provisioned owner/model/cloud credential; it is not baked into the image.
All inventory commands run offline; literal IPv4/IPv6 SSH probes must fail,
only loopback may exist, and account/configuration/state trees (including `/opt`
and `/usr/local`) are scanned for
private keys and common token formats without printing their contents. The
checksum-locked upstream ELF executables are excluded from this configuration
scan because they embed token examples and PEM parser constants.
These no-NIC probes establish offline operation only; they do not replace
**containment drill 1** (#VOBP2T9), which must test production networking policy.
The node image replaces `/usr/lib/systemd/system-generators/systemd-ssh-generator`
with a `/dev/null` symlink in image-owned, read-only `/usr`, and keeps the visible
empty `/etc` generator override. This prevents automatic and credential-requested
AF_VSOCK and AF_UNIX SSH sockets. Image checks require both masks, and installer S6 checks an installed system for
zero AF_VSOCK listeners and no loaded or active `sshd-vsock` units. This suite
checks the node again before Incus starts, attributes every post-start listener
to Incus's actual process, and requires guest-to-host vsock port 22
`ECONNREFUSED` or `ECONNRESET` (printing the errno) without any test-only SSH masking. A failed `ss` or any diagnostic error fails the suite. No physical-host services are changed.

The suite force-stops its disposable nested instance after the assertions, then
deletes its instance, image, profile and pool before shutdown. The cloud guest's
ACPI shutdown did not complete within 60 seconds on this bench; graceful workspace
lifecycle/shutdown validation belongs to T6/T8. The
outer harness removes disposable disks/firmware/input files after QEMU exits,
retaining logs under `target/itest/template/`. No other dev VM is reused.
