# VegetableOS bootc image

The image extends Fedora 44 bootc, pinned by OCI digest. Fedora packages provide
Incus and its client, LVM2, nftables, Podman (for future quadlets), OpenSSH server
and jq. Cloudflared 2026.10.4-1 comes from Cloudflare's RPM repository, using a **committed**
repo file (`image/repos/`) and a **committed signing key** (`image/keys/`), with `gpgcheck=1`. Smokescreen is built statically from commit
`68e7b8218e226bc47d09ce705fdb8fed82145ceb` in a separate pinned Go builder.
No out-of-tree kernel modules or VegetableOS daemons are added.

This image enables `sshd` and adds nothing else beyond the reviewed Fedora base defaults listed in
`image/checks/enabled-units.txt` (enforced at build time). Incus and cloudflared are left unconfigured and inactive
for later tasks. No login users, passwords, SSH keys or credentials are added.

From the repository root on the ProBook dev bench, using Docker without sudo:

```sh
cargo xtask image
cargo xtask image --tag veg:dev
```

The command builds and then lints the image, equivalent to:

```sh
docker build -f image/Containerfile -t veg:dev .
docker run --rm veg:dev bootc container lint --fatal-warnings
```

The Containerfile also runs lint as its last build step. Building requires network
access to the pinned images, GitHub, Fedora repositories and pkg.cloudflare.com.
Fedora RPM dependencies follow the release repositories; the base, Go builder,
Smokescreen commit and cloudflared version are pinned. To update the base, resolve
`docker buildx imagetools inspect quay.io/fedora/fedora-bootc:44` and review the new
digest before replacing it.

The image workflow builds, lints and publishes to `ghcr.io/itsvej/vegetableos:<tag>` only on `v*` tag
pushes, or on a manual dispatch **from `master` or a `v*` tag**. The job refuses every other ref. Dispatches
from `master` publish `sha-<full commit SHA>`. It is never triggered by branch pushes or pull requests.
Local builds do not publish anything.

## Pinned trust

- **Cloudflare packaging key** (`image/keys/cloudflare-packaging-2025.asc`). Fetched 2026-10-27 from
  `https://pkg.cloudflare.com/cloudflare-ascii-pubkey.gpg`. It is "CloudFlare Software Packaging 2025", rsa4096,
  created 2025-10-23, fingerprint `CC94 B39C 77AE 7342 A68B 8962 8A68 2D30 8D4E 5E73`, sha256
  `13cd7aecdf37b445eb5135e967c7913c7fd66f3bd7408a97630e2db257b86281`. No independent publication of this
  fingerprint was found, so it is trust-on-first-use. Any key rotation must arrive as a reviewed diff.
- **smokescreen** commit `68e7b82` was verified on 2026-10-27 as the tip of `stripe/smokescreen` `master`
  (GitHub compare: `identical`), not a fork-only commit.

## Unit invariants

`image/checks/units.sh` runs during the build. It fails the build if any of these hold:

- the bootc auto-update timer or service is not explicitly masked (row 3: updates are passkey change sets only);
- an Incus unit is in any state other than `disabled`, `masked`, `not-found` or `indirect` (not enabled
  itself; `incus.service` is only reachable through its disabled socket);
- the full set of enabled unit files differs from `image/checks/enabled-units.txt`, the reviewed Fedora base
  defaults plus `sshd`. A package preset that enables something new fails until that list is updated in a
  reviewed diff.

cloudflared ships no unit file. It is configured in a later task. `image/rootfs/usr/lib/systemd/system-preset/40-vegetableos.preset`
also keeps the Incus units disabled when the first-boot `preset-all` runs.

The Cloudflare repo uses `includepkgs=cloudflared`, so no Fedora package can resolve from it. It does not
set `repo_gpgcheck`, because the metadata is unsigned. Integrity comes from the exact version pin plus the
RPM signature check against the committed key.
