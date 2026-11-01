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
catalog rather than an independent template recipe. The template's 3.2.0 tool
inventory and production smokescreen policy are unchanged. The launcher and
broker-only provider configuration, including `veg-mcp`, are byte-for-byte
migrated from 3.2.0. Codex adds no proxy egress, ports or credential requirements;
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
