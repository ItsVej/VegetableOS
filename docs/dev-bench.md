# Development bench

Use a dedicated Linux development host for image builds and the development VM.
Run these commands from a local checkout. Reserve installed appliances for
workspace workloads.

## Prerequisites

Use the repository's pinned Rust/mise/pnpm toolchain, existing Docker daemon
(Docker 28+ with image mounts), Docker access, readable/writable `/dev/kvm`, and
OpenSSH clients (`ssh`, `ssh-keygen`). Allow about 12 GiB available RAM for the
dev VM and tens of GiB disk for archives, images and sparse disks. Builds need
network access to the pinned image registries and Fedora repositories. No host
packages, services, modules, firewall rules, bridges or sysctls are changed.
`devvm up` checks the Docker **server** version and requires 28 or newer: older
servers can expose ports published to `127.0.0.1` to hosts on the same L2 network.

The checkout must be below `~/Projects/_agent-work/`. Output symlinks and unsafe
paths are rejected before writing. Use one checkout at a time: image tags
(`veg:dev` and the suite/B tags) are global to the Docker daemon, so parallel
builds from different checkouts can replace each other's images. Directory locks
and container ownership labels prevent takeover of another checkout's VM, but
do not serialize image builds across checkouts.
The installer suite is trusted privileged tooling; review its scripts first.

## Build the installer yourself

Build on an x86-64 Linux computer with Git, Rustup, a C compiler and linker, Python
3.11 or later, curl, Docker, mise and pnpm. The checkout has to be below
`~/Projects/_agent-work/`:

```sh
mkdir -p ~/Projects/_agent-work
git clone https://github.com/ItsVej/VegetableOS.git ~/Projects/_agent-work/VegetableOS
cd ~/Projects/_agent-work/VegetableOS

mise install
mise run install
mise exec -- cargo xtask template
mise exec -- cargo xtask iso
cargo build --locked --release -p veg-cli
```

This gives the generic installer `target/iso/vegetableos-live.iso`, without settings or
secrets, and the command `target/release/veg`. Follow the [install guide](install.md)
with both, naming your own file so that nothing is downloaded:

```sh
target/release/veg iso personalize --iso target/iso/vegetableos-live.iso
```

`veg iso add` and `veg recover stick` take `--iso` too. To use the CLI on a Mac, build it
there with the same `cargo build` and copy the ISO over. See the
[image guide](../image/README.md) for what is in the image.

## Commands

```sh
cargo xtask --help
cargo xtask image
cargo xtask iso
cargo xtask itest --help
cargo xtask itest installer --help
cargo xtask itest installer
# Reuse an existing ISO instead of rebuilding it:
cargo xtask itest installer --iso target/iso/vegetableos-live.iso

cargo xtask devvm --help
cargo xtask devvm up
# First installation can also reuse an existing ISO:
cargo xtask devvm up --iso target/iso/vegetableos-live.iso
cargo xtask devvm status
cargo xtask devvm ssh
cargo xtask devvm ssh -- uname -a
cargo xtask itest smoke
# Disposable profile and extra virtual storage disk (ordinary dev VM untouched):
cargo xtask itest pool
cargo xtask devvm down
```

### Break a fleet on purpose

```sh
# Three real installs from one stick, enrolled with a software passkey:
cargo xtask itest fleet create --iso target/iso/vegetableos-live.iso
# Freeze the hub, cut power, move the clock past 90 days, lose the hub:
cargo xtask itest fleet drill hub-hang power-cuts certificates hub-lost
# The same after updating the fleet to the image from `cargo xtask image`:
cargo xtask itest fleet image candidate veg:dev
cargo xtask itest fleet drill --image=candidate hub-hang
# From the installed release to that image, as a signed release approved with the passkey:
cargo xtask itest fleet drill --to=candidate update
# From a release whose hub hangs: the hub over SSH first, then the others from Canopy:
cargo xtask itest fleet drill --to=candidate update-hub-first
# The same over a member's slow connection that drops out:
cargo xtask itest fleet drill --image=candidate update-bad-network
# A new version whose hub or kernel cannot work must undo itself:
cargo xtask itest fleet drill --image=candidate update-broken-hub update-broken-boot update-broken-member update-retried
# The hub's disk dies; rebuild it from a member's copy and the recovery code, with power cuts during setup:
cargo xtask itest fleet image candidate veg:dev --iso target/iso/vegetableos-live.iso
cargo xtask itest fleet drill --image=candidate hub-rebuilt pc-added
# The owner's passkey is lost while a member is off; their SSH key makes a new one:
cargo xtask itest fleet drill --image=candidate lost-passkey
# A passkey that counts its uses must not restart the hub; a busy member must still answer:
cargo xtask itest fleet drill --image=candidate passkey-used quick-answers
# One PC has an old hard disk; its first workspace must still be ready without a retry:
cargo xtask itest fleet drill --image=candidate slow-disk
# The kernel inside a workspace crashes; the workspace must restart by itself:
cargo xtask itest fleet drill --image=candidate workspace-crash
# Its virtual machine process dies on the host; it must start again, and one you turn off must not:
cargo xtask itest fleet drill --image=candidate workspace-killed
# It hangs instead; the owner must hear of it, and be able to turn it off (an hour and a half):
cargo xtask itest fleet drill --image=candidate hung-workspace
# A restart lets programs in a workspace finish, and never resumes a frosted one:
cargo xtask itest fleet drill --image=candidate clean-restart
# A Windows workspace works on through an update. Needs your own exported Windows image, which stays
# on this computer: incus image export windows-11-pro, then save it as target/itest/fleet/files/windows-11
cargo xtask itest fleet drill --to=candidate update-windows
# The owner removes machines, and lets one back in; every certificate expired:
cargo xtask itest fleet drill --image=candidate machine-removed machine-returns
# These enrol their own fleet: a machine behind NAT, and one inside a Debian PC that `veg machine add` set up.
cargo xtask itest fleet drill --image=candidate behind-nat pc
# Three days of random faults, watching for leaks; the same seed repeats the same faults:
SOAK_HOURS=72 SOAK_SEED=72 cargo xtask itest fleet drill --image=candidate soak
```

`cargo xtask itest fleet open --image=candidate` keeps a fleet running and serves
its Canopy on loopback. Start a browser that finds it there, and sign in at
<https://vegos.example.com/bench/sign-in>:

```sh
chromium --user-data-dir="$(mktemp -d)" --ignore-certificate-errors \
  --host-resolver-rules='MAP vegos.example.com 127.0.0.1:8443'
```

To test updating from the last release, create the fleet in a checkout of that
release and move its `target/itest/fleet` here. A drill passes only if the fleet
recovers without help. Drills run on throwaway copies of the enrolled disks, on
a LAN inside a container without internet access. They need 18 GiB of free
memory and about 60 GiB of disk. Results are in `target/itest/fleet/drills/`.

`iso` builds/checks the image and creates the generic live ISO. `itest installer`
does that by default; `--iso` resolves relative paths against the repository root
and must be an existing file under `_agent-work`, with no commas in its path.
Image B derives from local `veg:dev`, with an extra dracut module and marker to
change both image and boot digests. Use a compatible VegetableOS beta ISO when
passing `--iso`. Every QEMU and privileged operation happens in Docker, using a
suite container whose Fedora base is pinned by digest. It mounts only the output
directory and read-only scripts/ISO, never the Docker socket or home directory.

`devvm up` installs the generic ISO once to an 80 GiB sparse qcow2, then boots the
installed disk on later runs. QEMU uses q35/KVM, `-cpu host`, UEFI/OVMF, 11 GiB RAM,
four vCPUs and a virtio NIC. Only the installer suite is privileged; devvm maps
only `/dev/kvm`. The VM is persistent writable development state: a new ISO does
not automatically update it. Once installed, `devvm up --iso ...` ignores the
ISO argument, including a missing file; it boots the existing disk. Stop and
remove its installed marker/base to reinstall.

A dev-only Ed25519 keypair is generated in the private (0700) devvm directory.
Only the public key enters the VM through the `ssh.authorized_keys.root` systemd
credential. The private key stays on the bench, never in Git or the VM. SSH uses
only this key, with a dedicated known-hosts file: the first loopback connection
accepts the host key, later connections verify it. This development access does
not implement fleet adoption or owner approval. No model, owner or GitHub
credentials are copied into the guest.

## Networking deviation

The task entry records user networking as a deviation from the planned bridge.
The task prohibits host network reconfiguration, so this bench uses QEMU user
networking. Docker publishes **only
`127.0.0.1:2222:2222`**. In the container's isolated network namespace, QEMU
listens on **`0.0.0.0:2222`** and forwards to guest port 22. Other containers on
the Docker bridge can reach that listener; SSH key authentication still applies.
Connect from the bench to
`root@127.0.0.1:2222`. No host network mode or LAN-facing port is used. Keep port
2222 free. Outbound connections use QEMU/Docker NAT. This OS development VM is
not a sandbox for untrusted workspace tasks; production workspace egress policy
must still be implemented in the later tasks.

A bridge requires explicit owner approval for host interface/addressing,
DHCP/routing and firewall changes, a maintenance window, preserved bench access,
and a tested rollback. This task does none of those changes.

## Nested KVM

Status and smoke read `/sys/module/kvm_intel/parameters/nested` without changing
it. `-cpu host` exposes available virtualization extensions. Smoke proves SSH
reachability, then checks for a character device at `/dev/kvm` inside the VM.
It prints `SMOKE-KVM PASS` only if present. Host `N`/`0` instead produces
`SMOKE-KVM OWNER-ACTION`: the owner must enable `kvm_intel nested=1` persistently
and reboot the bench in a maintenance window. That documented outcome succeeds
without claiming a KVM pass. Missing guest KVM with nesting enabled or an unknown host setting, or any
SSH failure, is an error. No host module reload/reboot is attempted.
AMD nested KVM is a documented limitation: the current status/smoke check reads
only `kvm_intel`, so an AMD bench reports an unknown host setting and cannot
diagnose disabled nesting. No AMD module setting is changed.

## Files and cleanup

- Image/ISO archives: `target/iso/`.
- Installer logs, `results.txt`, and S3 VGA screenshot: `target/itest/installer/`.
  S1–S8 run sequentially, with 6 GiB/four vCPUs; exactly eight PASS lines are
  required. S1–S7 have no NIC. S8 uses restricted QEMU user networking with SSH
  forwarded only to the container's loopback, no published Docker port, and no
  guest outbound access. Its test-only private keys are generated under the
  container's `/run` and removed on exit; only the public owner key enters the
  VM through a credential. S8 tests hub bootstrap, SSH, tunnel gating, idempotency
  and editor persistence through switch/rollback. Setup errors or a failed
  scenario cause nonzero exit. Earlier T13 SSH overview captures remain separate
  evidence; smoke checks real dev VM SSH.
- Persistent dev VM: `~/Projects/_agent-work/vegetableos/devvm/`: `base.qcow2`,
  `firmware.vars`, `installed`, `id_ed25519{,.pub}`, `known_hosts`,
  `install.serial.log`, and `boot.serial.log` (replaced each boot).
- Docker images: `vegetableos-itest:t14`,
  `vegetableos-itest-b:{unrechunked,tested}`, `veg:dev`, `veg:dev-unrechunked`.
  VM container: `vegetableos-devvm-t14`.

The suite traps exit/signals to remove its scratch disks, OVMF vars, extracted
boot files and B archive, retaining logs/results. SIGKILL or power loss cannot
run a trap: inspect active Docker processes before cleaning leftovers. Do not
run the suite and dev VM simultaneously on a memory-constrained bench. Neither runs in
`mise run check`.

`devvm down` requests guest poweroff and waits for the container to exit, keeping
the disk, firmware, key and logs. On failure it returns an error and retains the
container for inspection. After a confirmed stop, remove the devvm directory to
discard everything. To reinstall and keep the dev-only key, remove only
`base.qcow2`, `firmware.vars` and `installed`; deliberately clear the local
`known_hosts` record when the new guest's host key changes. Never remove another
checkout's directory or container. Logs can be removed when no suite is active.

S6 also captures `rpm -Va` and fails on any capability (`P`) mismatch; see
[image capability checks](../image/README.md#rpm-file-capabilities-vobp1t14).

The [pool suite](storage-pool.md#integration-proof) uses a separate disposable dev
VM profile, a dedicated virtual disk, no guest networking, and real LVM
usage to verify storage provisioning and admission. Do not run it concurrently
with the installer suite or ordinary dev VM on a memory-constrained bench.

## Workspace template

`cargo xtask template` builds the [versioned Ubuntu 26.04 LTS core CLI template](../templates/ubuntu-26.04/README.md)
from checksum-locked public inputs. It rehashes its download cache, verifies the
Ubuntu cloud signature and assembles the disk offline in Docker. The split
Incus image, sizes and hashes are under `target/template/`.

`cargo xtask itest template` needs the existing compatible
`target/iso/vegetableos-live.iso`. It reuses the disposable pool profile, imports
the workspace image into Incus/LVM-thin, and boots a nested VM without a NIC.
All 41 inventory version commands, credential scans and literal-address SSH
refusal probes run offline through the Incus agent. No keypair or SSH access is
needed. The read-only input disk contains only image/test data. Do not run this
suite alongside another dev VM; it uses the same 11 GiB QEMU envelope. Disks and
VMs are removed on completion; retained logs are in `target/itest/template/`.
The shipped node image masks `systemd-ssh-generator` in image-owned `/usr` and in `/etc`, preventing its
AF_VSOCK/AF_UNIX SSH sockets. Installer S6 requires zero AF_VSOCK listeners and
no loaded or active `sshd-vsock` units on an installed system. The template test
checks the node before Incus starts, attributes post-start listeners to Incus's PID,
requires working vsock diagnostics, probes host-vsock SSH refusal/reset from the guest,
and requires masked, inactive guest updaters with no apt sources. It makes no
test-only SSH changes. No-NIC probes do not replace containment drill 1 (#VOBP2T9).

Installed nodes use the configured non-root owner user and `sudo`, as described
in [owner access and migration](owner-user.md). The disposable `xtask devvm`
root login above remains a development-only transport and does not describe
installed-node access.

Workspace work uses fleet MCP `start_work` / `stop_work` directly, without task templates or spending budgets. Model usage remains read-only in the ledger.
