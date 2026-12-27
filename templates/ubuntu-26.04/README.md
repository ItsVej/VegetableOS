# Ubuntu 26.04 workspace template

Version **3.7.0**, x86-64, complete core CLI, language/runtime, containers/infra/security,
browser/document/media/local CPU inference toolkit tiers (T2–T5), and the upstream-tracked
`t3os` guest layer (per-session virtual X11 displays, `desktop` MCP and agent ergonomics).
Codex and OpenCode are installed by default and use only the host broker and tenant MCP.

```sh
cargo xtask template
cargo xtask itest template
```

The builder requires the repository toolchain (including pnpm/Biome), Python
3.11+, curl and Docker. It first builds the suite image `vegetableos-itest:t14` from
its pinned-base Dockerfile. Assembly is privileged **inside Docker**, with networking disabled,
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
  It also retains pins for release archives inspected and superseded during selection;
  only `downloads.json` supplies build inputs.
  Builds install only these
  local debs marked `kind: deb` with `dpkg`; the keyring is build-only. Any
  unlocked `.deb` in the cache or install staging directory aborts before dpkg.
  The locked `libsystemd-shared` pre-dependency is configured in a first dpkg
  batch before systemd; the ordinary closure follows, then LibreOffice frontends
  marked `deferred` install after their `libreoffice-common` Pre-Depends is configured. No apt update or online
  dependency resolution occurs.
- ast-grep, Mike Farah yq, DuckDB and watchexec use versioned
  upstream release URLs and SHA-256 hashes. These hashes pin the downloaded
  public artifacts; they are not a claim of upstream signature verification.

All 95 inventory entries (42 from T2, 18 runtime, 16 T4, 16 T5 two T7 entries and Codex) are pinned.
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
disabled. `MISE_OFFLINE=0` permits explicitly requested installs through the
workspace network policy; `MISE_DISABLE_UPDATE_WARNING=1` suppresses update warnings. Global mise activation and its shim directory are deliberately absent.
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

The offline suite checks all 76 version entries as the workspace user, twelve
PATH resolutions across fresh Fish/Bash login shells, exact npm/pnpm version
stdout with empty stderr in both shells, the no-shell system service environment, Volta's actual image
selection, pnpm/uv configuration, Python venv creation and a dependency-free
Rust compile/run. No T5 packages or project-local libraries are added.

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

## Containers, infrastructure and security

The signed Ubuntu **20261029T000000Z** snapshot supplies Docker Engine/client
**29.1.3-0ubuntu4.1**, Compose **2.40.3+ds1-0ubuntu1**, Buildx
**0.30.1-0ubuntu1**, containerd **2.2.2-0ubuntu1.2**, runc **1.4.0-0ubuntu1**,
Ansible's collection bundle **13.1.0+dfsg-1ubuntu1** with core **2.20.1-1**,
and age **1.2.1-1build1**. This maintained distro stack meets the toolkit's
Engine, Compose v2 and Buildx needs, shares the existing signed snapshot trust
chain, and needs no additional apt repository/key. Exact revisions, dependency
closure and hashes remain locked even though apt sources are removed after assembly.

The remaining tools use official checksum-locked release artifacts: OpenTofu
**1.13.2**, Terraform **1.15.9**, kubectl **1.37.1**, Helm **4.3.0**,
kubeconform **0.7.0**, Gitleaks **8.30.1**, Trivy **0.76.1** and SOPS **3.13.3**.
These versions were selected from the bench's cached distro release metadata;
no latest-release or authenticated API was queried. Gitleaks uses the upstream
release because the snapshot's 8.16.0 is considerably older. Upstream hashes pin
public release bytes; no upstream signature verification is claimed for these
archives. They are verified again inside the offline assembly container.

Docker runs **only inside the workspace VM**. `/run/docker.sock` is that guest's
own systemd-activated Unix socket (0660, root:docker); the service consumes only
that Unix descriptor. There is no TCP daemon endpoint, host socket or host-path
mount. The `ubuntu` account **is in the docker group**, which is root-equivalent
inside its own VM. The VM boundary and node containment policy enforce isolation;
the account and these defaults are not a security boundary. The default bridge,
IP forwarding, masquerading, userland proxy and Docker firewall manipulation are
disabled; local smoke containers explicitly use `--network=none`. Projects may
create guest-local networks when needed, within the workspace's outer network
policy. Node hosts do not gain Docker. The dev bench's existing Docker is used
only as the privileged build/QEMU namespace. Only `docker.socket` is enabled at boot;
`docker.service` and `containerd.service` remain disabled and inactive until the first
Docker daemon request starts them through socket activation.

This is Moby Engine plus CLI plugins, with no Docker Desktop, Scout, subscription,
update service or telemetry agent. Distro updates remain masked and apt has no
sources; Docker/Compose/Buildx do not self-update. Terraform/OpenTofu wrappers
set `CHECKPOINT_DISABLE=1`, and SOPS sets `SOPS_DISABLE_VERSION_CHECK=true`,
including when run without a login shell. SOPS and age are preinstalled
**conditionally for use** when a project adopts encrypted configuration in Git;
no recipient, identity or decryption key is provisioned. Ansible's only supplied
inventory target is localhost. No kubeconfig, cloud credentials, Terraform
credentials/provider cache, Helm repositories or Docker auth are supplied.
Kubeconform needs project-selected local schemas for offline validation; Helm
needs local charts. Neither tool promises uncached remote inputs work offline.

### Trivy database policy

No vulnerability DB, Java DB, VEX repository or downloaded check bundle is shipped.
The `trivy` wrapper always exports `TRIVY_SKIP_DB_UPDATE=true`,
`TRIVY_SKIP_JAVA_DB_UPDATE=true`, `TRIVY_OFFLINE_SCAN=true`,
`TRIVY_SKIP_CHECK_UPDATE=true`, `TRIVY_SKIP_VEX_REPO_UPDATE=true`,
`TRIVY_SKIP_VERSION_CHECK=true` and `TRIVY_DISABLE_TELEMETRY=true` before executing
the pinned binary. These defaults cover direct non-shell invocations too.
A vulnerability scan with an empty cache **fails closed** rather than downloading
on first use. Version and secret scans work without a vulnerability DB. The
integration test verifies the missing-DB failure; it does not claim a successful
vulnerability scan or a current vulnerability dataset.

For a project needing vulnerability scans, the owner must supply a public DB
archive as an admitted, versioned input, with its URL and SHA-256 in the project's
reviewed lock. Verify that hash **before** extracting `trivy.db` and `metadata.json`
to the chosen Trivy cache's `db/` directory (and the analogous `java-db/` files
when Java scanning requires them). Record the DB build timestamp and assess
staleness; updating is another deliberate verified input, never an automatic
fetch. No registry credential or unpinned OCI tag is part of this template.
The binary under `/usr/local/libexec/` and explicit CLI flags can override wrapper
defaults; these defaults are not a network security boundary. Production egress
remains the node/proxy's responsibility in T6/T9/P3.

### Local builds and hello-world fixture

The template is built on the owner's own machines from upstream downloads and is
**not distributed as a built image**. Publishing a built template image would first
require collecting each static binary's bundled third-party licence lists, including
kubectl, Helm, OpenTofu, Terraform, Trivy, Gitleaks, SOPS and kubeconform, and reviewing
the other bundled executables' notices. No template-image publishing path is provided.

`cargo xtask template` (including `--manifest-only`) generates
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) from the same typed definition
as `tools.json`, with licence identifiers and source URLs for all T2–T5 tools,
the auxiliary container runtimes and the hello-world fixture. Upstream archive
licence/NOTICE files are retained under `/usr/share/doc/vegetableos/`; distro
packages retain `/usr/share/doc/*/copyright`. Terraform's full, unmodified
vendor `LICENSE.txt` is retained in its own directory. For executable-only archives,
additional checksum-locked upstream source archives supply only their top-level licence
and attribution files; source code is not installed in the guest. Its **BUSL-1.1** binary-only
redistribution is the founder exception in decision 33: no Terraform code is
vendored or linked into VegetableOS; OpenTofu remains preferred for new work.

[`assets/hello-world.LICENSE`](assets/hello-world.LICENSE) contains the byte-for-byte
upstream MIT licence from the pinned, SHA-256-verified source archive; every build
checks that it matches. `assets/hello-world.tar` is a small, vendored Docker transport saved from the
bench's already cached public docker-library image, with canonical tar headers
and a fixed `hello-world:template` tag. `template.json` pins the tar SHA-256,
upstream amd64 OCI manifest digest and config/image ID. The build validates the
complete manifest/config/layer digest chain before copying it to
`/usr/share/vegetableos/`; no registry lookup or Docker daemon runs at build time.
The offline test loads it into the **guest** daemon, checks the resulting image
ID, and runs `docker run --pull=never --network=none ... hello-world:template` as
`ubuntu` with all capabilities dropped and a read-only root. The guest has no
NIC. Socket activation, mode, group, exact daemon argv and the kernel's TCP
listener tables are also asserted; the test rejects any dockerd TCP listener,
on any port, and any listener on 2375/2376. No host Docker socket is forwarded.

## Browser, documents, media and local CPU inference

Playwright **1.60.0** and playwright-core are unpacked offline from the two
checksum-locked npm release tarballs into `/usr/local/lib/node_modules`.
`playwright` is on PATH. Root ancestor links under `/node_modules` make both
`require('playwright')` and ESM `import { chromium } from 'playwright'` work from
any directory; a project's nearer `node_modules` takes normal precedence.
No npm lifecycle script or browser installer runs during assembly.

Brave stable **1.100.58**, bundling Chromium **158.0.8127.42**, replaces both
Google Chrome for Testing and Google's chrome-headless-shell (founder decision
2026-10-31). The signed package changelog dates it to **2026-10-28**; the next
stable package, 1.98.63, dates to October 30, after the October 29 cutoff.
The official apt objects also report October 28 and October 30 respectively
in their `Last-Modified` headers.
Playwright **1.60.0** remains unchanged: the offline suite exercises its CDP
compatibility against Brave rather than requiring matching Chromium versions.
Brave's version command combines Chromium's major and Brave's release as
`158.1.100.58`; its stable-channel label is blank. The inventory pins that format.

`downloads.json` locks the official Brave apt signing key, signed InRelease,
Packages index and versioned amd64 deb by SHA-256. Every offline assembly
requires a valid InRelease signature from pinned key
`DBF1A116C220B8C7164F98230686B78420038257`, its SHA-256/size entry for Packages,
and that index's SHA-256/size/version/architecture/filename entry for the deb.
The signed payload is extracted selectively: no maintainer scripts, apt source,
cron updater, vendor AppArmor profile, management service or setuid helper is
installed. Brave replaces InRelease and Packages at the same URL with every release,
and its signing key when it adds one, so the locked copies are committed as
`assets/brave-*`. To update Brave, replace InRelease and Packages together with the
deb's entry in `downloads.json`.
The snapshot supplies shared libraries and DejaVu/Liberation fonts.

One unmodified Brave binary lives at `/opt/brave.com/brave/brave.real`. Root-owned
launchers occupy the paths that Playwright 1.60.0 resolves for default
`chromium.launch()`, `channel: 'chromium'` and `channel: 'chrome'`, including
the historical revision-1223 headless-shell path. These paths contain launchers,
not Google binaries. `brave-browser`, `chromium` and `chromium-headless-shell`
commands resolve to the same Brave launcher. `PLAYWRIGHT_BROWSERS_PATH` and
`PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1` are loaded by Bash, Fish,
`/etc/environment` and systemd `environment.d`. Non-shell services running as
**ubuntu** must load `EnvironmentFile=/etc/environment`; Incus exec does not
load PAM. The Playwright CLI wrapper supplies these variables itself.

`brave-policy.json` installs as `/etc/brave/policies/managed/vegetableos.json`.
Mandatory policies disable Rewards, Wallet, VPN, Leo/AI (including local AI),
Tor, News, P3A, stats pings, web discovery, metrics/crash reporting, component
updates and background mode. They also disable sign-in/sync, suggestions,
translation, spellcheck, DNS-over-HTTPS, network prediction and Safe Browsing
fetches. Launcher switches disable crash reporting, background networking,
component updates, domain reliability, sync and pings on every entrypoint (placed
before any bare `--`, after which Chromium treats arguments as plain arguments).
The template is updated only by a reviewed rebuild; no Brave auto-updater runs.
Safe Browsing's online checks are unavailable in this offline automation profile.

### Chromium sandbox

Upstream Playwright disables the Chromium sandbox by default. The root-owned
launchers remove sandbox-disabling switches and exec Brave. This applies to
**any Playwright copy** using these shared paths, including an ordinary
project-local `npx playwright test` with upstream's default `--no-sandbox`.
No Playwright file is modified. The CLI's Node path comes from the locked pin.

The launchers strip these switch names, matched as Chromium parses them on Linux
(after trimming ASCII whitespace, with a `--` or `-` prefix and any `=value`), while
passing all other arguments through verbatim. The caller's final disabled-feature
list is preserved when the launcher adds its fixed opt-outs:

| Switch | Reason |
| --- | --- |
| `--no-sandbox` | Disables all Chromium sandbox layers; supplied by default by Playwright. |
| `--disable-namespace-sandbox` | Disables the namespace sandbox. |
| `--disable-seccomp-filter-sandbox` | Disables seccomp filtering. |
| `--disable-setuid-sandbox` | Disables the alternate setuid layer (no setuid helper is installed). |
| `--disable-gpu-sandbox` | Disables the GPU process sandbox. |
| `--single-process` | Moves renderers into the unsandboxed browser process. |
| `--in-process-gpu` | Moves GPU work into the browser process. |
| `--no-zygote` | Bypasses the zygote used to create sandboxed children. |

Ubuntu 26.04's `kernel.apparmor_restrict_unprivileged_userns=1` remains enabled.
`/etc/apparmor.d/vegetableos-brave` contains one named `flags=(unconfined)`
profile granting `userns`, attached **only** to `/opt/brave.com/brave/brave.real`.
Chromium's `/proc/self/exe` re-exec resolves to that same binary. The guest test
observes browser, zygote and renderer paths and labels for all three launch
forms. There are no path wildcards, global namespace exception or setuid helper.

The guarantee covers launches through the shared launcher paths. A process that
execs the real Brave binary directly with `--no-sandbox` bypasses the launcher.
Arbitrary other executables, browser archives and launch mechanisms are outside
this guarantee. The profiles do not confine browser file/network access; the
**VM remains the security boundary**, with the node/proxy enforcing the fleet
envelope. No credential is provisioned, and no new egress is granted.

The NIC-less integration test requires AppArmor enabled, the exact Brave profile loaded
and the global userns restriction still set to 1. As ubuntu, **both the global
package and an independent project-local playwright@1.60.0** render a local
file, check DOM text and PNG screenshots with all three launch forms. The project package
and its core dependency are installed with offline npm from the same
SHA-256-verified tarballs transported on the test input disk, with no lifecycle
scripts or global module resolution. Each renderer must have an extra PID
namespace, a distinct user namespace mapping and `Seccomp=2`. Both packages are
also tested with all switches in the table explicitly supplied to the launchers.
Installed global package files are compared byte for byte with the tarballs.
Playwright rejects leading-whitespace arguments before launch; those switch
variants are exercised directly by the generated-launcher regression test.

A scratch-only negative control launches **the real Brave binary** directly
with `--no-sandbox`: it must render first, then fail the **unchanged** namespace
assertion. A browser startup failure cannot count as a successful negative
control. Installed browser/test files are not changed for these controls.

The browser smoke runs under root `strace -f -e trace=connect`, following the
ubuntu launcher and sandboxed children from launch through render and shutdown.
It rejects **attempts**, including failed connects, to every non-loopback IPv4
or IPv6 address, and rejects unparsed connects. This covers `connect(2)` during
launch, render and shutdown in an offline test VM only: unconnected UDP sends and
delayed or online-only background fetches are not observed, so the managed
policies above are the control for optional services, and the egress proxy
allowlist is the boundary. Local IPC is permitted. The
unit test challenges the parser with failed IPv4/IPv6 external connections,
unknown addresses and an empty trace. The `brave://policy` update event verifies the
managed settings are recognized, mandatory platform policies at runtime.

A project pinning a **different Playwright version** must deliberately acquire
that version's matching browsers through admitted proxy inputs, verify each
archive against its reviewed SHA-256 lock, install them in a separate shared
or project path, and add exact-binary AppArmor profiles for the new paths.
Set `PLAYWRIGHT_BROWSERS_PATH` to that path, keep the download opt-out and
explicitly use `chromiumSandbox: true` with the unmodified project package.
Alternatively request a new locked template version. Merely adding a package
pin will not download browsers at first use; absent revisions fail. Firefox,
WebKit and Playwright's optional video-recorder helper are not preloaded.

### Documents and media

OCRmyPDF reports the snapshot repack version **16.13.0+dfsg1**; the inventory
checks that complete output as well as Debian revision **16.13.0+dfsg1-1**.
The signed snapshot supplies Poppler utilities, Pandoc, Tesseract with English
data, OCRmyPDF and its Ghostscript dependency, libvips CLI plus shared library,
and FFmpeg/ffprobe. These retain their distro copyright files. Poppler and
Pandoc are GPL; FFmpeg includes GPL components and LGPL libraries; libvips is
LGPL; Ghostscript is **AGPL-3.0-or-later**. OCRmyPDF and LibreOffice are MPL-2.0.
They are standalone guest tools, never linked into VegetableOS. The repository
source dependency licence policy is unchanged, and built images are not
published. Brave's MPL-2.0 primary licence does not replace its bundled third-party
licences. The package's LICENSE and copyright/changelog are retained;
`brave://credits` exposes bundled notices. Collect/review them and applicable
source obligations before any distribution.

LibreOffice **26.2.6.3** is included for conditional use when a project needs
office conversion: only the Writer/Calc/Impress **-nogui** package closure,
without recommended GUI/Java packages. The measured compressed delta is below
the founder's **450 MiB** inclusion ceiling: **102.4 MiB** compressed (measurements below).
The offline suite generates an image-only PDF at runtime, verifies it initially
has no text, runs OCRmyPDF and finds the expected text with pdftotext. It also
converts Markdown with Pandoc, creates a libvips thumbnail, generates a one-second
lavfi clip and reads its duration with ffprobe, and converts a generated ODT to
PDF using headless LibreOffice with a temporary local profile.

### llama.cpp

The snapshot's **8681+dfsg-1** `llama.cpp-tools` and `libllama0` use **libggml0
0.9.11-1**, with CPU-specific backends only. No CUDA/Vulkan ggml plugin, model,
model download or GPU passthrough is supplied. The packaged `llama-server.service`
is masked and inactive; no inference daemon starts at boot. Use only when a project needs
local CPU inference and supplies a licence-appropriate, checksum-verified model
through the normal owner/proxy envelope. `llama-cli --version` is checked
offline; inference quality/performance is not claimed without a model.

## Artifacts and reproducibility

Outputs are `target/template/ubuntu-26.04-3.7.0.qcow2` and the corresponding
`.metadata.tar.xz`. Import both, with metadata first:

```sh
incus image import target/template/ubuntu-26.04-3.7.0.metadata.tar.xz \
  target/template/ubuntu-26.04-3.7.0.qcow2 --alias ubuntu-26.04-3.7.0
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

The pre-review 2.1.0 build was measured on a development bench using the same T2 cloud base and Docker tools.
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

### T4 size measurements (2.2.0)

Measured on a development bench with the same pinned cloud base and Docker tools.
These are compressed artifact sizes; the virtual disk remains **12 GiB**.
Both final builds have identical `tools.json`, generated third-party notices,
package inventories and metadata. Disk bytes and compressed sizes vary between
fresh assemblies; each build's `artifacts.json` is authoritative.

| Template build | Compressed qcow2 bytes | GiB | Delta from T3 |
| --- | ---: | ---: | ---: |
| 2.1.1 (T3 baseline) | 2,429,180,928 | 2.262 | — |
| 2.2.0 (T4 build 1) | 2,970,119,168 | 2.766 | +540,938,240 bytes (+0.504 GiB) |
| 2.2.0 (T4 build 2) | 2,882,685,440 | 2.685 | +453,504,512 bytes (+0.422 GiB) |

Metadata grows from 328 to 340 bytes. The final integration suite uses build 2.

### T5 size measurements (2.3.0)

Measured on a development bench; the logical disk remains **12 GiB**. These are
compressed qcow2 artifact sizes, rather than allocated workspace storage:

| Template build | Compressed bytes | GiB | Delta from T4 |
| --- | ---: | ---: | ---: |
| 2.2.0 (T4 baseline) | 2,882,685,440 | 2.685 | — |
| 2.3.0 (original build 1) | 3,885,604,864 | 3.619 | +1,002,919,424 bytes (+0.934 GiB) |
| 2.3.0 (original build 2) | 3,863,924,736 | 3.599 | +981,239,296 bytes (+0.914 GiB) |
| 2.3.0 (review-fix build 1) | 3,899,886,080 | 3.632 | +1,017,200,640 bytes (+0.947 GiB) |
| 2.3.0 (review-fix build 2) | 3,760,984,576 | 3.503 | +878,299,136 bytes (+0.818 GiB) |

The two review-fix builds have identical generated inventory, notices and
package lists; the final guest suite uses review-fix build 2.
A separate offline measurement starts with the hash-verified T4 disk, installs
the T5 groups in the order below and compresses the unmounted disk after each
group. Shared dependencies belong to the first group needing them. LibreOffice
is compared against the **same saved pre-office disk**, configuring its common
package before the frontends. Inputs/staging, apt caches and logs are removed
before measurement; nothing is downloaded in the disk-assembly container.

| Added group | Compressed input archives (MiB) | Used guest disk delta (MiB) | Compressed disk delta (MiB) |
| --- | ---: | ---: | ---: |
| browser | 310.5 | +715.0 | +200.9 |
| documents | 98.7 | +376.7 | +177.1 |
| media | 82.1 | +239.9 | +86.7 |
| local-ai | 5.8 | +26.0 | -11.9 |
| office | 101.6 | +354.1 | +102.4 |

**LibreOffice decision: include.** The paired compressed delta is **107,347,968
bytes (102.4 MiB)**, below **450 MiB**; its used filesystem delta is
354.1 MiB. This covers the full new no-GUI
Writer/Calc/Impress dependency closure (including required Draw).

Compressed group deltas do not sum to the fresh-build growth above. The group
series starts from an already assembled parent and has a different allocation
history. Nonzero freed staging blocks and their later reuse are an **estimated
explanation**, not a measured attribution, for the roughly 380 MiB gap in the
original builds. The llama.cpp row shows that compressed size can shrink while
used filesystem space grows; it does not establish the cause of that gap. No claim is made that llama.cpp saves disk.
Filesystem times also vary. The paired office result, input archive totals and
used filesystem deltas are recorded alongside the exact full-build sizes.

### Brave replacement measurements (3.0.0)

Measured on a development bench using the same 12 GiB virtual root disk. The recorded
2.6.0 baseline is 3,903,221,248 bytes (3.635 GiB). Both final Brave builds use
identical source inputs and produce byte-identical inventory and notices.

| Template | qcow2 bytes | GiB | Delta from recorded 2.6.0 baseline |
| --- | ---: | ---: | --- |
| 3.0.0 (Brave build 1) | 3,950,902,784 | 3.680 | +47,681,536 bytes (+45.5 MiB) |
| 3.0.0 (Brave build 2) | 3,812,864,000 | 3.551 | -90,357,248 bytes (-86.2 MiB) |

Fresh qcow2 sizes vary with filesystem allocation and freed staging blocks;
these measurements do not establish a fixed browser-only compressed delta.
The offline template suite passes 94 tool checks, all 12 positive launches
(global and independent project-local Playwright, defaults and disabling-switch
challenges, each in default/chromium/chrome form), and the real Brave sandbox
red control. The four root strace runs capture 44 local IPC connects and zero
Internet connection attempts across launch, rendering and shutdown. Runtime
policy inspection confirms all 27 mandatory settings are recognized and loaded.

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
The founder's 2026-10-30 carve-out permits only the exact incus-agent executable
on guest AF_VSOCK port 8443. The guest systemd SSH generator is masked and the smoke test rejects additional
listeners. The template sets `security.guestapi=false`. See the
[workspace guide](../../docs/workspaces.md) for the guest API scope.
All inventory commands run offline; literal IPv4/IPv6 SSH probes must fail,
only loopback may exist, and account/configuration/state trees (including `/opt`
and `/usr/local`) are scanned for
private keys and common token formats without printing their contents. The
checksum-locked upstream ELF executables are excluded from this configuration
scan because they embed token examples and PEM parser constants.
Four npm reference files contain a literal `XXXX` private-key placeholder. The
smoke test exempts only their exact SHA-256-locked public bytes from the same
verified Node archive; modified files and all account/configuration files remain
scanned. No reference directory is exempted. The same exact-byte check covers both copies
of Chromium's Dutch resource pack (adjacent translated kiosk strings match the
token heuristic) and its SwiftShader/Vulkan libraries (generated identifiers
match that heuristic). Changed bytes must pass the ordinary scan.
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

## Persistent workspace disk

Lifecycle VMs attach an Incus custom block volume as the `workspace` device
(`io.bus=virtio-blk`, serial `incus_workspace`). The enabled
`veg-workspace-volume.service` formats only that blank disk as btrfs and mounts
it at `/workspace` with `compress=zstd:1,noatime,user_subvol_rm_allowed`. Existing btrfs data survives
stop/start; any other signature is refused. The service binds to the exact
by-id device unit, with a 10-second device-job timeout. An absent disk fails
its start dependency loudly. The underlying empty mountpoint is root-owned
mode `0555`; only the mounted btrfs filesystem is writable by `ubuntu`.
A diskless template smoke VM asserts this failure and denied agent writes,
then checks tools in `/home` and `/tmp`; it does not need a workspace volume. The host never mounts guest data. #VOBP2T7 worktrees use
this fixed mount path. See [workspace lifecycle](../../docs/workspaces.md).

## T7 guest worktrees

`veg-guest 0.1.0` is compiled offline from this repository with the pinned Rust
compiler using `--target x86_64-unknown-linux-gnu` and
`RUSTFLAGS='-C target-feature=+crt-static'`. It is a static PIE executable;
`build.py` refuses dirty guest source inputs and records the source commit, clean state and binary SHA-256
in `artifacts.json` and the installed `veg-guest-provenance.json`. Assembly checks the binary hash before installing it at
`/usr/local/bin/veg-guest`. Assembly runs `--version` in the Ubuntu chroot; the
workspace integration runs it as the agent account in Ubuntu 26.04. Its
linked crate dependencies are serde, serde_json and toml 0.9 (for Cargo manifest discovery),
covered by the repository licence gate. The first-party version is checked
against the crate manifest rather than an upstream download URL.

The signed, SHA-256-pinned Ubuntu cloud base already contains `btrfs-progs
6.17.1-1build1`. `downloads.json` records that base package's provenance on the
`ubuntu.img` entry; assembly asserts the installed dpkg version. No additional
package or artifact download is needed. The inventory now lists it explicitly.
The mount option `user_subvol_rm_allowed` lets `ubuntu` delete its own worktrees
without sudo; zstd:1 and noatime remain enabled. Layout, dirty-source semantics,
path relocation, JSON schema and limitations are in [workspaces](../../docs/workspaces.md).

## Codex (P3T6)

Template **3.1.0** adds Codex CLI **0.166.0**. The exact npm platform archive
is SHA-256 locked in `downloads.json`; offline assembly extracts only its static
`codex` binary. No npm install script, optional dependency resolver, voice runtime,
or download runs in the guest. The npm package metadata declares Apache-2.0;
[upstream licence](https://github.com/openai/codex/blob/rust-v0.166.0/LICENSE)
is retained in [`recipes/codex/codex.LICENSE`](../../recipes/codex/codex.LICENSE). The same tag's upstream NOTICE is
retained in [`recipes/codex/codex.NOTICE`](../../recipes/codex/codex.NOTICE); both install under
`/usr/share/doc/vegetableos/codex/`. All licence/notice/copyright files in the
pinned npm archive (including its voice NOTICE and licences) are also retained
there under `npm/`, even though those voice binaries are not installed.
Licence SHA-256: `d17f227e4df5da1600391338865ce0f3055211760a36688f816941d58232d8dc`.
The platform archive metadata and tarball were independently downloaded from npm;
only the CLI is extracted, excluding the separately bundled LGPL voice libraries.
Rust and JS repository dependencies are unchanged.

`/usr/local/bin/codex` applies the root-owned `/etc/vegetableos/codex.toml`
as CLI overrides so non-login launches also get the broker provider. It reads
only the host-issued task capability (read from `/run/veg-task-token` when
`VEG_TASK_TOKEN` is absent, delivered at node task start with mode 0600 for
UID/GID 1000); it ships no auth store, API key,
ChatGPT login or provider secret. Provider/profile overrides and login are refused
by the launcher. The VM firewall remains authoritative even if root bypasses it.
`no_proxy` and `NO_PROXY` explicitly exclude the broker; inherited egress proxy
settings remain available for approved tool downloads. Hosted web search, image
generation, plugins, telemetry and remote discovery are disabled. Update checks
stay on: the node runs OpenAI's standalone installer once in each workspace, and
`codex update` then maintains `~/.local/bin/codex` natively. The template copy in
`/usr/local/libexec/codex` is only the fallback until that install exists; OpenCode
follows the same pattern with `~/.opencode/bin` and `opencode upgrade`
([workspace CLIs](../../deploy/workspace-clis/README.md)).
Select a host-allowlisted model with `--model` when the task template requires it.

Run `python3 recipes/codex/test_codex.py` for config/pin checks and
`python3 recipes/codex/test_codex.py --binary PATH` for the real CLI
no-fallback test. The latter uses Linux x86-64 ptrace (including forked threads),
a clean environment/home, a synthetic token and a fake broker returning 401.
Other explicit IPv4/IPv6 destinations in connect, sendto, sendmsg and
sendmmsg fail; io_uring_setup fails outright. This covers IP DNS attempts through
those calls. Unix resolver IPC (for example nss-resolve) and sends on inherited
connected sockets are not classified. This offline smoke is evidence about the
pinned binary, not a replacement for the VM firewall. Only the broker
address is substituted with loopback; the shipped provider options remain intact.
This must pass on the pinned extracted binary before a version bump is accepted.

Template **3.5.0** combines Codex 0.166.0 and its fixed broker provider with the
tenant MCP, generated workspace instructions, sshd and T3 prerequisites. Both proxy
bypass variables include the broker and loopback addresses.

Codex installation is now defined in the [verified recipe catalog](../../recipes/README.md).
The default image consumes that catalog offline; version, launcher protections and
3.5.0 egress policy remain unchanged.


Template 3.5.0 upgrades the workspace harness to OpenCode 2.2.5. See the
[config migration and T3 0.1.6 compatibility evidence](../../docs/decisions/t3-workspace-agents.md#opencode-2-migration-t73).
The signed refresh path supports workspaces from 3.3.0 and 3.4.0; their host
configuration policies remain installed. The operator recipe is unchanged.

Template **3.5.1** permits T3 0.1.7 title generation through the fixed-provider
Codex wrapper. Only `--config X`, `--config=X` and `-c X` overrides for
`features.plugins=false`, `features.apps=false`, quoted `model_reasoning_effort`
(`minimal`, `none`, `low`, `medium`, `high`, `xhigh`, `max`, `ultra`), quoted
`service_tier` (`default`, `priority`, `flex`) and disable-only MCP sets are allowed.
MCP sets must have exactly the form `mcp_servers={"name"={enabled=false},...}`
(or an empty set), with unique, nonempty names using ASCII letters, digits,
underscore, dot or hyphen. Other keys, values, escapes and trailing text are refused.
Provider, endpoint, auth and profile overrides, `--enable`/`--disable` and
login/logout remain refused. Prompt text after `--` or stdin marker `-` is not inspected.
The VM firewall and host broker remain authoritative.

Rebuild and import the 3.5.1 template to deliver this change. Existing workspaces
need the explicit stopped `veg-node workspace upgrade` flow for configuration
compatibility. That command leaves guest software unchanged: deliver the wrapper
with a signed root-template refresh (see [updates](../../docs/updates.md)),
a rebuilt workspace, or the verified Codex recipe install. Changing the recipe
source alone does not replace their installed wrapper. The new egress policy is identical
to 3.5.0, and older workspace policies remain installed.

The locally inspected T3 0.1.7 bundle lists MCP with `codex mcp list --json`
plus the plugin/app disable overrides. Its default app-server launch is
`codex app-server`; installation probes use `--version` and `app-server --help`.
Provider status uses the same app-server path with `account/read`, `skills/list`,
model discovery, `config/read` and `account/rateLimits/read` RPCs, plus a `--version`
fallback. No additional refused flags appear in these default paths.
Configured instance launch arguments or `T3CODE_CODEX_LAUNCH_ARGS`
can still supply refused overrides; this change does not authorize them.

## Pi (P9T98)

Template **3.6.0** adds MIT-licensed `@earendil-works/pi-coding-agent` **0.84.1**
for T3 Code 0.1.6/0.1.7. Node **24.19.0** exceeds its >=22.19.0 requirement.
`downloads.json` locks all **144** npm package locations by version, registry
URL, SHA-512 integrity and independently computed SHA-256. Six Pi workspace
packages lack integrity in upstream's shrinkwrap; their registry version metadata
supplies it. Every package licence passes the existing JS allowlist; no allowance
is added. Offline assembly extracts the complete tree at `/opt/pi` without npm,
install scripts, package resolution or native downloads. The two declared lifecycle
scripts (`@google/genai`, `protobufjs`) are not run. All upstream files/notices stay
in that tree, and `/usr/share/doc/vegetableos/pi/packages.json` records the pins.

`/usr/local/bin/pi` uses the pinned Node executable independently of a project's
Volta selection. It reads `VEG_TASK_TOKEN` or `/run/veg-task-token`, removes ambient
vendor credentials and Pi/Node overrides, and uses a stable, owner-checked, symlink-refusing
mode-0700 profile at `~/.veg-pi`. Config files are mode 0600 and reference the capability
by environment variable; no token is written to disk. The default provider/model
is `vegetableos` / `gpt-6.1-sol` using Responses; the approved
`claude-sonnet-4-5-20250929` uses Messages. These catalog entries do not grant a
route: broker policy and the owner's enabled accounts remain authoritative.
Context/output limits are 500,000/128,000 for GPT (the conservative subscription
context default from [OpenAI's model card](https://developers.openai.com/api/docs/models/gpt-6.1-sol))
and 200,000/64,000 for Claude (the GA limits in
[Google's provider model card](https://docs.cloud.google.com/vertex-ai/generative-ai/docs/partner-models/claude/sonnet-4-5)).
Reported local prices are zero placeholders; broker usage is the accounting source.
Offline startup, version checks and telemetry switches are pinned. Login, auth
credential printing, package installation and vendor provider overrides are refused.
Only `auth check --provider vegetableos --json --no-refresh` is allowed for T3's
readiness probe. `--no-approve` ignores project `.pi/settings.json` (including
packages and shell overrides); `--no-extensions` disables automatic extension
discovery. Skills, prompts and context files remain discoverable as data; explicit T3 extensions,
RPC mode, sessions and T3 MCP environment are retained. T3 supplies the durable
session file; terminal `--continue`/`--resume` also retain their session store.
Configuration is atomically rewritten each launch without touching sessions. No new egress
is added; 3.6.0 keeps the exact 3.5.0/3.5.1 policy, which the host continues to ship.

RPC `set_model` can still select built-in providers, but they have no supplied
credentials or vendor egress. The deny-list also removes Copilot's `GH_TOKEN`;
keeping other environment entries preserves T3/MCP and injected extension inputs.
The firewall and broker remain the enforcement boundary.

Run `python3 templates/ubuntu-26.04/test-pi.py` for wrapper/installer tests. The
normal JS script gate runs those tests and checks every Pi package licence and integrity field.
Rebuild/import the template and update the node before creating new workspaces;
existing guests require the normal signed template refresh. Template 3.6.0 also
carries #VOBP9T96's Codex wrapper change. #VOBP9T95's provider table registers
`"pi": {"driver":"pi","enabled":true}` when `/usr/local/bin/pi` is installed.

Live acceptance, performed by the parent on the dev bench: as `ubuntu`, confirm
T3 shows Pi ready and lists the broker models; make a two-turn file edit with the
second turn reading the first turn's result, verify RPC/session continuity and
T3's injected MCP/approval extension, and correlate both turns with broker usage.
Repeat a cold start with Internet denied while the broker remains reachable;
require no vendor login, model/package fetch or extra egress. Check the Claude
Messages route if that approved owner route is enabled, and verify a rejected
broker token fails without fallback. Offline package probes are not live inference
or firewall acceptance evidence.

The template credential scan retains exact-byte exceptions for two public AWS SDK
STS type-reference files bundled by Pi; their archive/member provenance and SHA-256
are in `xtask/itest/public-credential-artifacts.json`. They contain public example
access-key strings. Modified bytes remain subject to the ordinary scan.

Reproducible offline capability probe (after fetching the pinned tarballs into a
local cache; it verifies all hashes and freshly extracts Pi 0.84.1):

```sh
python3 templates/ubuntu-26.04/probe-pi.py /path/to/tarball-cache /path/to/node-24.19.0
```

This runs the actual wrapper with test-only in-process patches to its Node/CLI
paths and broker constant, never a guest environment or argument override. It
closes piped stdin (Pi print mode waits for EOF), asserts the exact synthetic
Bearer header and model for both HTTP paths, and guards/logs every Node TCP
connection, refusing any destination except the loopback mock. HTTP 401 responses
end the probe without a model call. It is separate from the normal gate because
CI does not have the 144 downloaded template tarballs. Recorded output is in the
review record and commit body.


### t3os guest layer (3.7.0)

Template **3.7.0** integrates an upstream-tracked guest layer from
[pingdotgg/t3os](https://github.com/pingdotgg/t3os) (`v0.0.8`, MIT), pinned by
release tarball and SHA-256 in `downloads.json` alongside its 68 snapshot-locked
X11/Openbox/TigerVNC/ImageMagick `.deb` packages.

Only the explicitly allowlisted guest-UX files (`t3os-space`, `t3os-spaced`,
`desktop_mcp.py`, `agent-shell.sh`, Openbox/tint2 theme and OFL fonts,
disk-backed `/tmp`, and higher `inotify`/`max_map_count`/`nofile` limits) are
installed. Bare-metal installer, firewall, Tailscale, hardware watchdog, Ubuntu
26.10 edge kernel, Google Chrome, and direct-update files are excluded.
VegetableOS adaptations keep the pinned **Brave** browser (with the exact
`vegetableos-brave` AppArmor `userns` profile), **hub-brokered** model
credentials, and secret-free image builds (generating a loopback VNC password
per workspace on first start via `/usr/local/lib/t3os/ensure-vncpasswd`).

To check or track newer upstream `pingdotgg/t3os` releases:

```sh
cargo xtask template sync-t3os            # dry-run diff & adapter check against latest tag
cargo xtask template sync-t3os --apply    # update pins and regenerate notices
```

The egress policy is unchanged from 3.6.2.

### T3 Code 0.1.11 and current CLIs (3.6.2)

Template **3.6.2** moves the baked CLIs to Codex **0.171.0**, OpenCode **2.3.2**
and Pi **1.6.0**, the versions T3 Code 0.1.11's model manifest rates as supported
(it refuses Pi before 0.84.3). Pi 1.6.0 publishes no shrinkwrap; its
dependency tree was resolved once with `npm install --package-lock-only
--ignore-scripts` under the pinned Node 24.19.0, and `downloads.json` locks all
**123** packages by registry URL, SHA-512 integrity and SHA-256, nested under
Pi's own `node_modules` as before. Its entry point is now `dist/bundle/cli.js`.
The Codex launcher also accepts T3 0.1.11's fixed overrides
(`thread_unload_delay_secs=0`, `features.connectors`, `features.codex_hooks`,
`features.hooks` and per-server `mcp_servers.NAME.enabled=false`), all disabling.
The egress policy is unchanged from 3.6.1.

### Claude catalog discovery (3.6.1)

Template **3.6.1** lets Pi discover the broker-approved Claude catalog at launch.
It retains the Codex default and the existing egress policy. Existing guests keep
their software until an explicitly approved template refresh; this update does
not replace their root disks or home directories. Host-side Claude Code also
uses catalog discovery. Catalog access requires a new model-route passkey
approval; previous exact-model policies remain exact.
