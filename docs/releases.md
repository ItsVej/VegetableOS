# Signed releases (#VOBP7T5)

The generic ISO is secret-free. Signing and verification do not change the
VEGCONFIG format or the rules for joining and passkey approval. A signature
binds the ISO bytes and immutable GHCR digest to the release tag and commit;
it does not prove the build is free of vulnerabilities. Restore covers local
disks only, never pushes, messages or spend.

## Hosted build and owner signing

GitHub Actions builds the image and unsigned ISO on hosted Ubuntu 26.04 runners. The
repository and GHCR package can remain private. Under **Manage Actions access**
in the GHCR package settings, give `ItsVej/VegetableOS` the **Write** role.
The image job uses its built-in `GITHUB_TOKEN` to publish. The ISO job uses its
own read-only package grant to pull the digest. GitHub issues these job tokens
automatically. The owner signs the release offline with the pinned key.

Set the repository Actions variable `VEG_RELEASE_TEMPLATE_IMAGE` to the full
`ghcr.io/itsvej/vegetableos@sha256:…` reference of an owner-signed release
carrying the intended workspace template. Update the pin when shipping a new
template. To bootstrap a package without a usable template image, build and verify
a release on the bench and push that image to GHCR with the owner's package
credentials. Pin the resulting immutable digest after owner signing. The image
job logs the template version and checksums, and checks the payload before
publishing.

Both jobs reclaim runner disk space before starting. The free-space checks are
minimums. Confirm peak usage on the first hosted run. The private repository needs
an Actions storage budget large enough for its roughly 6–7 GiB ISO artifact.

## Keys and format

[The single pinned key list](../releases/keys.json) pins the owner's production keys (decision 61). The
`owner release key 2026-11-08` key signs new releases after the owner authorized
replacement of the unavailable original key on 2026-11-08. The original
`owner release key 2026-11` pin remains trusted for existing releases; there is
no evidence of compromise. Older verifiers need this updated pin list through a
trusted source/CLI update before they can verify newly signed media. No reinstall
is required to update the verifier. Production verification fails closed with "no release key pinned" if the list is ever empty. The public TEST
key lives only in `fixtures/releases/keys.json` and is passed explicitly by tests.
`publish` refuses an empty pin list, any list containing that fixture key (by
public-key bytes, regardless of label), and an unpinned signing key.
Before the first release, on the owner's trusted computer:

```sh
cargo xtask release keygen --out /secure/offline/vegetableos-release.pk8
```

The parent directory must exist outside the repository. Keygen exclusively
creates a 0600 PKCS#8 Ed25519 key and prints its public half. Put only that
public hex in `releases/keys.json` as an entry with `public_key` and `label`; use the
rotation date. Rebuild the configurator and CLI verification code. Keep the
private half offline on encrypted storage with a separately stored encrypted
backup; test recovery. Never commit it, upload it, pass it to Actions or copy it
to a guest. Sign/publish reject symlinks, repository paths and group/world-readable
keys. Run owner tooling on the owner's computer; signing itself needs no network.
Publishing needs the owner's existing `gh` login and Docker access to public GHCR.
No signing key is passed to either subprocess. Only the private-key file read
buffer is explicitly zeroised. The ring keypair and generated PKCS#8 document
are not explicitly zeroised by this tool.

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

Owner prerequisite: apply and verify the protected v-tag ruleset in the
[GitHub runbook](runbooks/github-org.md) and confirm the repository's GHCR package
access. Enable both release workflows in GitHub Actions before tagging an approved
commit. The workflows produce unsigned build outputs. On **v* tag pushes only**:

1. Existing `image.yml` publishes GHCR with its existing packages grant.
2. `release.yml` (contents and packages read) waits for the image labelled with
   the exact tag commit and builds the generic ISO from its immutable digest.
3. It uploads `vegetableos-release`, containing the ISO, SHA-256 sidecar and image
   digest. Retention is one day. The action versions are listed in the workflow
   policy, and checkout disables credential persistence. The runner receives
   only the per-job token needed for its package operation.

On the owner's computer with the corresponding local tag available:

```sh
cargo xtask release publish --tag vX.Y.Z --key /secure/offline/vegetableos-release.pk8
```

This selects a successful release workflow tag-push run for that exact tag and
commit, downloads its artifact with the owner's `gh`, recomputes the ISO checksum,
resolves GHCR and checks it still matches the image used for the ISO. It validates
size/schema, writes the canonical manifest, signs locally, verifies against the
pinned production key, resolves the remote tag through GitHub (peeling annotated
tags to their commit), requires it to equal the manifest commit, then creates a GitHub Release with the ISO, manifest.json
and manifest.json.sig. It never overwrites an existing release. Review the tag,
commit and trusted source before running; an owner signature endorses the build.
The private key remains on the owner computer throughout. Temporary downloads
are automatically removed on success or failure.

Standalone offline operations (outputs must not already exist):

```sh
cargo xtask release manifest --tag vX.Y.Z --commit COMMIT --iso vegetableos-live.iso --digest sha256:DIGEST --created 2026-11-02T00:00:00Z --out manifest.json
cargo xtask release sign --manifest manifest.json --key /secure/offline/vegetableos-release.pk8 --out manifest.json.sig
cargo xtask release verify --manifest manifest.json --signature manifest.json.sig --iso vegetableos-live.iso
```

For an ISO over the GitHub Release asset limit, download the Actions artifact
before its retention expires and sign it outside GitHub. In a fresh directory on
the owner's computer:

```sh
# Select a successful push run of release.yml for the exact release tag and commit.
gh run download RUN_ID --repo ItsVej/VegetableOS --name vegetableos-release
sha256sum -c vegetableos-live.iso.sha256
```

Peel the local and remote tag to the same commit and check that the run's
`headSha` matches it. Compare `image-digest.txt` with the current digest of the
GHCR release tag using `docker buildx imagetools inspect <release-image-tag>`
after signing in to GHCR. Pass the commit and the `sha256:…` portion of that image
reference to `release manifest`, then `sign` and `verify` as above. Distribute
the ISO, manifest and signature through the owner-supplied release source.

## Browser verification and CORS evidence

On 2026-11-02, a read-only check was run from db-xps-02:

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

The configurator links to GitHub's release page. Download the three assets from
one release using ordinary links, then select them in the local form. It verifies
the signature with WebCrypto Ed25519 and hashes the ISO with MIT-licensed
`@noble/hashes` in 1 MiB slices before preparing any personalisation/output.
A browser without Ed25519 support fails closed; use CLI verification instead.
Local files receive the same mandatory authentication: no unsigned bypass.
The ISO input remains unchanged. Bad signatures, wrong keys, swapped ISO bytes,
unknown fields and wrong versions refuse before a destination can be opened.

## Size and remaining live evidence

The manifest format accepts ISOs below **8 GiB** (`MAX_ISO_SIZE`,
8,589,934,591 bytes; decisions 63 and 80). The generic ISO measured 2,541,252,608 bytes
on 2026-11-05 (hub36 build); the founder chose not to slim the host image for it.
Since decision 80 the image also ships the roughly 3.8 GiB workspace template, so
install media need a USB stick of at least 8 GB.
[GitHub's documented per-asset limit](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)
is **under 2 GiB**. The ISO can be retrieved as a private Actions artifact, subject
to the storage quota. `release publish` still refuses oversized GitHub Release
assets. Use an owner-supplied source for today's ISO and signed manifest: sign
with `release manifest`/`sign`/`verify` and point nodes at the local source. Hosting
larger public media is decided at beta exit. Never truncate, split or publish
unusable media. The [Phase 1 measurement](../reviews/p1/VOBP1T12.md) was
2,031,865,856 bytes; T14 measured 2,068,981,760 bytes.

Offline vectors and gates do not establish a real signed release. Remaining:
founder confirms hosted/public-repository deviation; owner provisions a production
key and backup, ships the public pin, applies/verifies GitHub protections and
fleet removal, runs a tag build, confirms current size, creates a real signed
release and verifies the downloaded three files through CLI and browser. No
release or external configuration was created by this implementation task.

## Format 2 CLI artifacts

Format 1 remains byte-for-byte verifiable. Format 2 adds `cli` after `created`,
a nonempty list sorted by platform. Each entry has `platform`, `size`, `sha256`,
`url` in that order. Names are `veg-PLATFORM`; URLs use the same GitHub release
origin and tag. Sizes are at most 256 MiB. Supported platforms are x86_64/aarch64
Linux gnu/musl and Apple Darwin. The detached manifest signature binds every
artifact digest. Unknown fields and duplicate platforms are refused.

`cargo xtask release manifest` and `publish` accept optional `--cli-dir PATH`.
Place the corresponding trusted, locally built `veg-PLATFORM` binaries there.
Manifest generation hashes them; publish copies them to its private staging
directory before hashing, signing and uploading with the ISO. No CLI artifacts
are implied when this option is absent; it emits the original format 1.
