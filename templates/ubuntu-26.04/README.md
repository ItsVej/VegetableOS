# Ubuntu 26.04 workspace template

Version **2.1.1**, x86-64, core CLI and language/runtime tiers (T2/T3).
Harnesses, model clients and the T4/T5 tiers remain separate tasks.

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
xtask generates `tools.json`, including every installed tool's name, upstream version, exact distro package revision,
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
- The T2 distro tool packages (including reinstalls of base tools) and the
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

All 60 inventory entries (42 from T2 and 18 runtime entries) are pinned.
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

## Languages and runtime selection

The signed **20261029T000000Z** snapshot supplies rustup **1.27.1-8**,
.NET SDK **10.0.113-0ubuntu1~26.04.1**, sccache **0.13.0+ds-3build1**,
Python **3.14.4** (already pinned by the cloud base image), the `python-is-python3` alias,
venv support and the native compiler dependency closure. The same signed
indexes recorded in `resolution-metadata.json` resolved the additional debs
offline. All exact package revisions and SHA-256 hashes are in `downloads.json`.

The snapshot has no uv, mise, Volta, pnpm, Bun or Ruff package. These use
checksum-locked official release binaries: uv/uvx **0.13.5**, mise **2026.10.22**,
Volta **2.0.2**, pnpm **12.15.0**, Bun **1.4.4** (baseline x64 build), and
Ruff **0.17.2**. Node's official **24.19.0** archive includes npm **11.17.0**;
Ubuntu's Node 22/npm 9 do not satisfy this repository's Node 24 pin. Rust's
verified **1.98.0** distribution supplies rustc, Cargo, Clippy, rustfmt and
rust-analyzer; distro rustc is not substituted for the rustup-managed toolchain.
`provides` records shared-archive inventory coverage, including component versions.
No installer script is downloaded or piped into a shell. Rust's local installer
comes from its verified archive and runs with selected components inside the
offline assembly container; docs and other targets are omitted.

The workspace account is `ubuntu`, with these defaults in clean Fish **and Bash**
login shells:

| Command | Selected path |
| --- | --- |
| node, npm, npx | `$HOME/.volta/bin/` shims, selecting the preloaded Node 24.19.0 image |
| pnpm | `/usr/local/bin/pnpm`, the standalone pinned release |
| python | `/usr/bin/python`, the distro Python 3 alias |
| uv, uvx, mise, bun, ruff | `/usr/local/bin/` |
| cargo, rustc, rustfmt, rust-analyzer | `/usr/bin/` rustup proxies, selecting the preloaded 1.98.0 toolchain |

`/usr/local/bin` precedes Volta's bin directory, so its pnpm shim cannot
intercept the standalone pnpm. A Volta Node shim runs once at build time to
complete shim repair before the template ships. No Node/npm binaries live in that global
directory, so their Volta shims retain precedence over distro tools.

Volta's tool image and platform inventory are populated from the checked Node
archive at build time. Volta upstream is unmaintained; it remains pinned at
**2.0.2** because the toolkit plan selects it. Moving Node ownership to mise
requires a founder decision. No `volta install` or first-login download runs. Mise is
available for explicit project tasks/version selection, with automatic installs
disabled; `MISE_OFFLINE=1` and `MISE_DISABLE_UPDATE_WARNING=1` suppress remote
checks and update warnings. Global mise activation and its shim directory are deliberately absent.
Projects selecting different versions must arrange permitted, verified inputs
explicitly: the template does not promise uncached project pins work offline.
Rustup's default toolchain and self-update opt-out are preconfigured; its
checksum-locked official channel manifest and installed-component records are
seeded alongside the compiler, preventing a first-use channel sync. uv uses the
installed Python by default and automatic Python downloads are disabled. .NET
telemetry, first-time setup, workload-update notification and development-certificate
generation are disabled for processes loading the runtime environment. Bun crash
reporting is opted out through `DO_NOT_TRACK=1`. The same literal values, including
`VOLTA_HOME=/home/ubuntu/.volta` and a fixed runtime-first PATH, are written to
`/etc/environment` for PAM and `/etc/environment.d/60-vegetableos-runtimes.conf`
for systemd **user** managers. Fish uses `fish_add_path -g -p` to avoid duplicates.
Direct Incus execs bypass PAM; arbitrary system services also do not inherit
these files automatically. The launcher must explicitly import the environment
(e.g. a system service with `EnvironmentFile=/etc/environment`). The no-shell
Incus test starts just such a service as `ubuntu` and checks the inherited
variables, PATH and clean version output. T6/P4 launchers must preserve this
contract. No runtime manager is invoked at boot.

Pnpm 12's own `~/.config/pnpm/config.yaml` sets `packageImportMethod: clone`,
`pmOnFail: ignore` and `updateNotifier: false`. Pnpm 12 replaces the old
`manage-package-manager-versions` file key with `pmOnFail`;
`PNPM_CONFIG_MANAGE_PACKAGE_MANAGER_VERSIONS=false` also disables automatic
version switching in the shared environment. `~/.npmrc`
contains only npm's `update-notifier=false`, so npm does not warn about pnpm keys; `~/.config/uv/uv.toml` sets
`link-mode = "clone"`. These apply to caches/worktrees on the future btrfs
workspace volume (T6/T7). Cache and destination must share a reflink-capable
filesystem; T6/T7 must place dependency caches on that volume for clone imports.
The ext4 template smoke tests establish configuration and offline operation,
not reflink performance. Cargo has no stable package-import
reflink setting. Keep its default per-project `target/`, incremental artifacts
and `.venv`/`node_modules` in the warm worktree so a btrfs subvolume snapshot
shares their blocks. Do not set a global target directory or disable incremental
builds. **sccache is installed conditionally for use:** enable it as a project
wrapper only after measurements show value for repeated Rust/native builds; no
`RUSTC_WRAPPER`, remote cache or credential is configured. Its inventory purpose
preserves this condition for the later workspace AGENTS.md generator (P4T5).

The offline suite checks all 60 version entries as the workspace user, twelve
PATH resolutions across fresh Fish/Bash login shells, exact npm/pnpm version
stdout with empty stderr in both shells, the no-shell system service environment, Volta's actual image
selection, pnpm/uv configuration, Python venv creation and a dependency-free
Rust compile/run. No T4/T5 packages or project-local libraries are added.

The release snapshot is **2026-10-29**: uv, Bun and Ruff versions were selected
from the bench's cached distro release metadata; mise's cached upstream release
list supplies 2026.10.22. Only explicit public release artifacts were downloaded.
This records the available snapshot evidence, not an online latest-release query.
The versioned pnpm source archive used to confirm its release packaging and
configuration format is also hash-locked in `resolution-metadata.json`; it is
a read-only provenance input and is not installed in the template.
Pnpm deliberately matches this repository's exact **12.15.0** pin. Volta is held
as explained above; the signed distro SDK pins and Node/Rust pins are unchanged.

**#VOBP2T6:** every workspace profile must allow a root disk of at least **12 GiB**
to import this template; smaller profile sizes cannot contain its virtual disk.

## Artifacts and reproducibility

Outputs are `target/template/ubuntu-26.04-2.1.1.qcow2` and the corresponding
`.metadata.tar.xz`. Import both, with metadata first:

```sh
incus image import target/template/ubuntu-26.04-2.1.1.metadata.tar.xz \
  target/template/ubuntu-26.04-2.1.1.qcow2 --alias ubuntu-26.04-2.1.1
```

Incus metadata records the version, architecture and fixed creation epoch.
`target/template/artifacts.json` records exact byte sizes, SHA-256 hashes and the
inventory hash. `packages.txt` records the installed distro package inventory;
`units.txt` records unit states, including every masked updater.
The metadata archive is deterministic. The qcow2 is a fresh conversion of the
pinned image on each build, not a reused result: ext4 mount/journal times, package
installation times and account metadata make its hash nondeterministic. Tools
and package inputs remain identical; reproducible contents do not imply identical
disk bytes or exactly equal compressed sizes. The virtual disk grows from Ubuntu's 3.5 GiB to **12 GiB** before assembly; only
the final root partition/ext4 filesystem grows, preserving firmware partitions
and UUIDs. `partitions-before.json` and `partitions-after.json` retain the
`sfdisk --json` evidence; assembly asserts only partition 1 grows and remains
last on disk. Exact sizes are recorded in the task evidence. The size/hash record is authoritative
for each build.

### Previous T3 size baseline (2.1.0)

The pre-review 2.1.0 build was measured on `db-probook-01` using the same T2 cloud base and Docker tools.
For 2.1.1, use the new build's `artifacts.json` and round-two task evidence.
These are compressed disk artifact sizes, not allocated workspace usage:

| Template build | Compressed qcow2 bytes | GiB | Delta from T2 |
| --- | ---: | ---: | ---: |
| 2.0.0 (T2 baseline) | 1,135,581,696 | 1.058 | — |
| 2.1.0 (T3 build 1) | 2,442,336,768 | 2.275 | +1,306,755,072 bytes (+1.217 GiB) |
| 2.1.0 (T3 build 2) | 2,457,491,456 | 2.289 | +1,321,909,760 bytes (+1.231 GiB) |

The virtual disk increases from 6 to 12 GiB to leave installation headroom;
thin workspace clones do not allocate that entire logical size. Metadata grows
from 320 to 328 bytes. Both previous T3 builds have byte-identical `tools.json`, package
inventories and metadata; compressed disk bytes/sizes vary as described above.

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
through a read-only virtual input disk. Its ext4 transport is populated with a
normal mounted copy inside offline Docker: the pinned `mke2fs -d` population
path rejects the larger runtime image. The nested workspace has a root disk
only, no NIC and no host-path mounts. Tests use `incus exec` over the guest agent,
not SSH. Incus's ephemeral vsock agent identity is runtime platform transport,
not a provisioned owner/model/cloud credential; it is not baked into the image.
All inventory commands run offline; literal IPv4/IPv6 SSH probes must fail,
only loopback may exist, and account/configuration/state trees (including `/opt`
and `/usr/local`) are scanned for
private keys and common token formats without printing their contents. The
checksum-locked upstream ELF executables are excluded from this configuration
scan because they embed token examples and PEM parser constants.
Four npm reference files contain a literal `XXXX` private-key placeholder. The
smoke test exempts only their exact SHA-256-locked public bytes from the same
verified Node archive; modified files and all account/configuration files remain
scanned. No reference directory is exempted.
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
