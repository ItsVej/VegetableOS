# Verified recipe catalog

`schema.json` documents manifest version 1. The node additionally checks canonical
names, unique artifact filenames, nonzero ports, digest syntax, and that the
installer is a pinned artifact. Unknown fields fail closed. SHA-256 covers the
exact manifest bytes (including whitespace), every downloaded archive, installer,
launcher, configuration and notice. Skill references are SHA-256 catalog pins.

Pins are trusted catalog state, reviewed with the repository; a manifest cannot
supply its own trusted digest. `verify` accepts host-fetched bytes and releases
nothing until every artifact matches. Fetching is host-only; installation is
offline. Never download or execute additional dependencies from an installer.
Do not treat a recipe's declaration as an egress grant or provision credentials
into a guest.

`VerifiedRecipe::classify` consumes the node's owner-approved egress set. Ports,
credential types, or egress outside that set return `requires_change_set`.
`free_payload` refuses these recipes. Phase 6 consumes `manifest()` and `digest()`
to compute the canonical change-set diff and bind it to node-verified passkey
approval. No approval boolean, bearer capability, or placeholder approval path
exists here. Credential types describe host broker integrations, never guest
secrets. The catalog does not write firewall, proxy, port or credential policy.

## Codex

The default workspace still includes Codex 0.166.0, now assembled from this
catalog rather than an independent template recipe. The template's 3.3.0 tool
inventory and production smokescreen policy are unchanged. The launcher and
broker-only provider configuration are migrated from 3.2.0. Since 3.3.0 the
recipe also installs the package's `codex-code-mode-host`, which Codex uses to
run every tool call, and approves `veg-mcp` tools by default: the node enforces
the owner's policy on each call, and Codex's per-call prompt cannot be answered
by a non-interactive agent. Codex adds no proxy egress, ports or credential requirements;
`VEG_TASK_TOKEN` remains the existing scoped host capability.

`python3 recipes/stage.py target/template/cache target/template/codex-recipe`
fetches the pinned public npm archive on the host and invokes the Rust verifier.
The output directory must not exist. Workspace assembly does this automatically
before mounting the verified payload read-only into the offline image builder.

## Bench verification

`cargo xtask itest recipe-codex --dry-run` describes the test without starting a
VM or Incus. On the ProBook dev bench, build the current ISO and template, stage
the recipe as above if using older cached template artifacts, and run
`cargo xtask itest recipe-codex` from the isolated bench checkout. This reuses
the full synthetic egress suite, creates a fresh workspace, removes its default
Codex binaries and reinstalls from host-verified catalog bytes. It checks the
pinned version, launcher refusals, synthetic broker syscall proof, exact
production-policy checksum, stable firewall rules and workspace containment.
No subscription credentials are needed. ISO/template build and live Incus proof
are deliberately outside the ordinary local gate.

## Licences of recipe-installed software

Decision 52 distinguishes upstream installation from redistribution. The
Apache-2.0-compatibility rule still governs VegetableOS code, build and runtime
dependencies, host images, and release artifacts. Neither `deny.toml` nor
`scripts/lib/licenses.mjs` gains an exception. In particular, LGPL remains
rejected for repository dependencies.

A recipe may install other OSI-approved upstream software in the owner's VM.
Its required `licenses` array declares `{ "component": "app-name", "license":
"Apache-2.0" }` for the app (component must equal manifest `name`), plus every
notable bundled component whose licence is not Apache-2.0-compatible. The
verifier accepts a bounded, schema-enumerated set of OSI-approved SPDX IDs;
additional IDs require catalog review. Missing declarations, duplicate
components and unknown IDs fail closed. This is disclosure, not an automated
transitive licence audit; reviewers must compare the upstream notices and
lockfile with the declarations before accepting a catalog pin.

For Rakazo v0.3.5 this includes the Apache-2.0 app and the LGPL-3.0-or-later
`@img/sharp-libvips-linux-x64` bundle: fribidi, glib, libexif, libheif, librsvg,
libvips, pango and proxy-libintl. Its README also identifies MPL-1.1 cairo.
The recipe must preserve upstream licence notices. See the published
[libvips bundle metadata](https://registry.npmjs.org/@img%2fsharp-libvips-linux-x64/1.3.4).

The host fetches pinned artifacts directly from upstream at install time.
VegetableOS must never vendor, mirror or redistribute these artifacts, bake
them into its host image, or cache them in release artifacts. Fetch caches
stay local to the node. The Ubuntu workspace's existing GPL/LGPL system
packages illustrate the same owner-VM distinction. Declaring an upstream
licence grants no network, port, credential or approval capability.
