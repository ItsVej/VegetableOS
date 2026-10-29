# VegetableOS bootc image

The image extends Fedora 44 bootc, pinned by OCI digest. Fedora packages provide
Incus and its client, LVM2, nftables, Podman (for future quadlets), OpenSSH server
and jq. Cloudflared 2026.10.4-1 comes from Cloudflare's official RPM repository
with RPM signature checking. Smokescreen is built statically from commit
`68e7b8218e226bc47d09ce705fdb8fed82145ceb` in a separate pinned Go builder.
No out-of-tree kernel modules or VegetableOS daemons are added.

Only sshd is enabled. Incus and cloudflared are left unconfigured and inactive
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

The image workflow builds, lints and publishes to
`ghcr.io/itsvej/vegetableos:<tag>` only for `v*` tags or manual dispatch. Manual
dispatch uses `sha-<full commit SHA>`. It is never triggered by branch pushes or
pull requests. Local builds do not publish anything.
