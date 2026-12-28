# Signed releases (#VOBP7T5)

The generic ISO is secret-free. Signing and verification do not change the
VEGCONFIG format or the rules for joining and passkey approval. A signature
binds the ISO bytes and immutable GHCR digest to the release tag and commit;
it does not prove the build is free of vulnerabilities. Restore covers local
disks only, never pushes, messages or spend.

## What a release contains

One folder, uploaded file by file to a GitHub release:

| File | Purpose |
| --- | --- |
| `vegetableos-live.iso.part0`, `.part1`, … | The generic installer in parts of exactly 1 GiB; the last one is shorter |
| `veg-x86_64-unknown-linux-musl`, `veg-aarch64-apple-darwin` | The `veg` command for Linux and for Apple silicon Macs |
| `manifest.json` | Sizes and SHA-256 checksums of the joined ISO and of each `veg`, and the image digest |
| `manifest.json.sig` | The owner's Ed25519 signature over the exact manifest bytes |
| `evidence.json` | Which tests this exact image passed, or why the owner released it anyway |

GitHub refuses files of 2 GiB and more, and the ISO is larger. The signed ISO size
gives the number of parts and the signed checksum covers them joined, so the parts
need no list of their own. To join them by hand, use `cat` in number order.

`veg iso personalize` downloads the parts of the newest release, continues after an
interruption, and refuses anything that does not match a [pinned key](../releases/keys.json).
It keeps one checked installer in `~/.cache/vegetableos` (on a Mac in
`~/Library/Caches/vegetableos`). `VEG_RELEASE_SOURCE` points it, and `veg update --self`,
to another `https://` address or to a local folder with the same files. The signature is
checked the same way for every source.

**What is trusted when.** The first download of `veg` itself is trusted because it comes
over HTTPS from this repository's releases: GitHub and whoever controls the repository
vouch for it. From then on the keys inside `veg` decide, not the website. Someone who
wants more can build `veg` from a source checkout they reviewed.

## Keys and format

[The single pinned key list](../releases/keys.json) pins the owner's production keys (decision 61). The
`owner release key 2026-11-08` key signs new releases after the owner authorized
replacement of the unavailable original key on 2026-11-08. The original
`owner release key 2026-11` pin remains trusted for existing releases; there is
no evidence of compromise. Older verifiers need this updated pin list through a
trusted source/CLI update before they can verify newly signed media. No reinstall
is required to update the verifier. Production verification fails closed with "no release key pinned" if the list is ever empty. The public TEST
key lives only in `fixtures/releases/keys.json` and is passed explicitly by tests.
`sign` refuses an empty pin list, any list containing that fixture key (by
public-key bytes, regardless of label), and an unpinned signing key.
Before the first release, on the owner's trusted computer:

```sh
cargo xtask release keygen --out /secure/offline/vegetableos-release.pk8
```

The parent directory must exist outside the repository. Keygen exclusively
creates a 0600 PKCS#8 Ed25519 key and prints its public half. Put only that
public hex in `releases/keys.json` as an entry with `public_key` and `label`; use the
rotation date. Rebuild the configurator and CLI verification code. Keep an
offline encrypted backup of the private half and test recovery. Never commit
the key or copy it to a guest. For automated tag-driven releases, store the
base64-encoded PKCS#8 bytes only in the `v*`-tag-locked GitHub Actions
`release` environment secret `VEG_RELEASE_SIGNING_KEY` (see the
[GitHub runbook](runbooks/github-org.md)). `sign` rejects symlinks, repository
paths and group/world-readable keys. Only the private-key file read buffer is
explicitly zeroised. The ring keypair and generated PKCS#8 document are not
explicitly zeroised by this tool.

For rotation, add the next public key through owner-reviewed source changes,
ship verifiers, then begin signing with it. For compromise, remove the revoked
key immediately, ship updated verifiers and withdraw affected releases. There
is no remote revocation oracle: cached old verifiers still trust their old key
list. Owners must update their trusted verifier through a separate trusted
channel; a compromised website can replace its own verifier. Authenticate a
source checkout/CLI and its pinned key independently when website trust matters.

Format 1 is UTF-8 compact JSON, exact keys in this order, no whitespace or final
newline: `format`, `tag`, `commit`, `iso`, `image`, `created`. ISO keys are
`name`, `size`, `sha256`, `url`; image keys are `ref`, `digest`. Signature files
contain exactly 128 lowercase hex characters (64 detached Ed25519 signature
bytes) over the **exact manifest bytes**. Trailing newlines and uppercase hex
are refused identically in Rust and the browser; nothing is trimmed. Unknown fields, wrong versions and
noncanonical encodings refuse. Tags are safe `v*` names; commits are 40 lowercase
hex digits. ISO names are fixed to `vegetableos-live.iso`, with a positive byte
size below 8 GiB (decisions 63 and 80) and lowercase SHA-256. URLs must exactly match
`https://github.com/ItsVej/VegetableOS/releases/download/TAG/vegetableos-live.iso`.
Image refs must be `ghcr.io/itsvej/vegetableos:TAG`, digests `sha256:` plus 64
lowercase hex digits. `created` uses UTC RFC3339 seconds with uppercase `T` and `Z`. Shared Rust verification
lives in `veg_common::release`; browser code uses the same pinned key file and
[shared vectors](../fixtures/releases/good.json).

## Build and publish

Before the first release, apply the protected `v*` tag ruleset and the tag-locked
`release` environment (verified to allow only `v*` tags) with secret
`VEG_RELEASE_SIGNING_KEY` from the [GitHub runbook](runbooks/github-org.md). In
the GHCR package settings, give `ItsVej/VegetableOS` the **Write** role under
**Manage Actions access**. Optionally set the Actions variable
`VEG_RELEASE_TEMPLATE_IMAGE` to the last published
`ghcr.io/itsvej/vegetableos@sha256:…` digest so the image build reuses the
cached workspace template when `template.json`, `downloads.json` and
`tools.json` have not changed; when the variable is unset, inaccessible or its
recorded hashes differ from the checkout, the workflow builds the workspace
template automatically with `cargo xtask template`.

Making the repository and GHCR package public is what allows machines and `veg`
to pull releases without signing in; complete the bundled third-party notice
review described in `templates/ubuntu-26.04/THIRD_PARTY_NOTICES.md` before
publicly redistributing a built template image. The workflow itself authenticates
its GHCR reads with `GITHUB_TOKEN`, so it works with both private and public
packages.

### Automated GitHub Actions release (default)

Push an owner-authorized `v*` tag on an approved commit on `master`:

```sh
git tag vX.Y.Z <commit>
git push origin vX.Y.Z
```

1. `release.yml`'s `image` job (without access to the `release` environment)
   reuses or builds the pinned workspace template, builds and rechunks the
   Fedora bootc image, runs `bootc container lint --fatal-warnings`, publishes
   `ghcr.io/itsvej/vegetableos:vX.Y.Z` to GHCR, and passes the exact pushed
   immutable `sha256` digest directly to the `release` job.
2. `release.yml`'s `release` job (`needs: image`, in the `v*`-tag-only `release`
   environment) pulls that exact digest, verifies its revision label matches
   the tagged commit, runs `cargo xtask release gate`, cross-builds both `veg`
   CLI binaries, builds the generic UEFI live ISO, assembles the split parts
   and `manifest.json`, signs `manifest.json` in an isolated step with
   `VEG_RELEASE_SIGNING_KEY` (unsetting the env var before invoking `sign`,
   recording in `evidence.json` that the 15 KVM drills were skipped in CI and
   overridden, and shredding the temporary key file immediately), then verifies
   the complete folder and publishes the GitHub release via
   `cargo xtask release publish` in a separate step without the signing secret.
3. After a template version bump publishes, update `VEG_RELEASE_TEMPLATE_IMAGE`
   to the new immutable GHCR digest so subsequent releases hit the fast path.

### Local bench drills and manual release

When running the full KVM fleet drill suite locally before signing without an
override, run these steps on a Linux machine with KVM. Because pushing a `v*`
tag automatically triggers `release.yml`, build and test from an untagged
`master` commit first, temporarily pause `release.yml` while pushing the tag
and publishing manually, and re-enable it afterward so automated and manual
publications never race on the same tag:

**1. Build or select the candidate image digest and generic ISO:**

```sh
# Trigger `image.yml` manually on `master` (or push a clean local `cargo xtask image`),
# then record its immutable digest:
IMAGE=ghcr.io/itsvej/vegetableos@sha256:…
docker pull "$IMAGE"
cargo xtask iso --image "$IMAGE"
cargo xtask release cli --image "$IMAGE" --out target/release-build
```

An image from `cargo xtask image` and its ISO from `cargo xtask iso` work too
when built without local changes; otherwise the image names no commit.

**2. Test that exact image**, on a computer with KVM:

```sh
cargo xtask release gate --image "$IMAGE"
cargo xtask itest installer --iso target/iso/vegetableos-live.iso
# The machines start from an older version, normally the last release. Check out its tag for this one command:
cargo xtask itest fleet create --iso path/to/older/vegetableos-live.iso
cargo xtask itest fleet image candidate "$IMAGE" --iso target/iso/vegetableos-live.iso
cargo xtask itest fleet drill --image=candidate hub-hang power-cuts certificates hub-lost \
  hub-rebuilt lost-passkey machine-returns pc pc-added \
  update-bad-network update-broken-hub update-broken-boot update-broken-member
# From the older version to this one, the way the owner's machines will go.
cargo xtask itest fleet drill --to=candidate update
```

Do not start from the ISO under test: the `update` drill refuses machines that already run its
image, and records as `from` what they ran.

`gate` runs `mise run check` on the commit the image was built from. It, the installer suite and
every drill leave a small `result.json` under `target/itest` with `drill`, `digest`, `commit`,
`started` and `result`. `digest` is the image the machines ran, or were updated to in an `update`
drill. `commit` is the source of the test itself; run them from the tag without local changes,
or it stays empty and the run does not count.
A drill that installs a machine checks that the installer holds that image and that the
machine boots it, and adds the installer's SHA-256 as `iso`.

**3. Make the release folder, sign, verify and publish:**

```sh
cargo xtask release manifest --tag vX.Y.Z --image "$IMAGE" \
  --iso target/iso/vegetableos-live.iso --cli-dir target/release-build --out target/release-out
cargo xtask release sign --dir target/release-out --key /secure/offline/vegetableos-release.pk8
cargo xtask release verify --dir target/release-out
# Pause automated tag publishing before pushing the tag for manual publish, then re-enable it.
gh workflow disable release.yml --repo ItsVej/VegetableOS
git tag vX.Y.Z "$(git rev-parse HEAD)"
git push origin vX.Y.Z
cargo xtask release publish --dir target/release-out
gh workflow enable release.yml --repo ItsVej/VegetableOS
```

`manifest` takes the commit and digest from the image, collects the results for that digest
into `evidence.json` and says what is missing. Add `--workspace-template JSON` to offer a
[template update](updates.md), and `--evidence DIR` when `target/itest` is in another
checkout. `sign` needs only `manifest.json` and `evidence.json`, so the key can stay on
another computer. It refuses unless the newest run of everything above passed on this digest and
commit, and those that install a machine used this exact ISO. To release anyway, add
`--override "the reason"`; the reason and what was missing are kept in `evidence.json` and
published with the release. That file is not signed: it keeps the owner from signing by mistake
and says what was tested, but it proves nothing to somebody else.

`verify` joins the parts and checks every file as `veg` does. `publish` does that again,
requires the evidence and both `veg` files, checks that the GitHub tag still points to the
signed commit and that GHCR serves the signed digest, then creates the GitHub release. No
step overwrites a signed file or a release.

Machines and `veg` only see a release without signing in once the repository and the GHCR
package are public. Until then, serve the folder from any HTTPS address or copy it, and set
`VEG_RELEASE_SOURCE` and `/etc/vegetableos/update-source`.

## Browser verification and CORS evidence

On 2026-11-02, a read-only check was run from a development host:

```sh
curl -sSIL -H 'Origin: https://config.vegetableos.com' https://github.com/cli/cli/releases/download/v2.83.0/gh_2.83.0_checksums.txt
```

Observed: github.com returned HTTP 302 to
`https://release-assets.githubusercontent.com/github-production-release-asset/...`;
that host returned HTTP 200. **Neither response included
Access-Control-Allow-Origin.** A GET with the same Origin also confirmed the
redirect chain has no allow-origin header. Browser fetch therefore cannot read
this release route. Configurator CSP stays `connect-src 'self'` in both
index.html and public/_headers; no wildcard or redirect origin is admitted.

The configurator links to GitHub's release page. Download the ISO parts, the manifest and
the signature of one release using ordinary links, then select them in the local form. It verifies
the signature with WebCrypto Ed25519 and hashes the ISO with MIT-licensed
`@noble/hashes` in 1 MiB slices before preparing any personalisation/output.
A browser without Ed25519 support fails closed; use CLI verification instead.
Local files receive the same mandatory authentication: no unsigned bypass.
The ISO input remains unchanged. Bad signatures, wrong keys, swapped ISO bytes,
unknown fields and wrong versions refuse before a destination can be opened.

## Format 2 CLI artifacts

Format 1 remains byte-for-byte verifiable. Format 2 adds `cli` after `created`,
a nonempty list sorted by platform. Each entry has `platform`, `size`, `sha256`,
`url` in that order. Names are `veg-PLATFORM`; URLs use the same GitHub release
origin and tag. Sizes are at most 256 MiB. Supported platforms are x86_64/aarch64
Linux gnu/musl and Apple Darwin. The detached manifest signature binds every
artifact digest. Unknown fields and duplicate platforms are refused.
