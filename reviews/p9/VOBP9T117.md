# #VOBP9T117 — replacement release-signing key

- PR: [#118](https://github.com/ItsVej/VegetableOS/pull/118), verify number before merge.
- Branch: `vob/p9/t117-release-key-rotation`.
- Base: `1204545fa80b16ce711d398c268eb802920929f0`.
- Reviewed code commit: `7d776bde4bb341fc98a5cc021cb7ab79c9400e02`
  (reviewed uncommitted against the base; only this record is finalized afterward).

## Scope and authorization

The owner could not locate another signing key and explicitly authorized a new
key (and reinstall if necessary). No reinstall is needed. Generate a replacement
on the signing machine using the existing `xtask release keygen`, outside the
repository, with exclusive 0600 creation. Only its public half enters source.
Keep the old public pin for historical release verification: loss of access is
not evidence of compromise. No private key, share URL or private item contents
are recorded in this review or transferred to build machines.

Rust and browser verifiers consume the same updated `releases/keys.json`.
Old binaries still trust their embedded old list; ship a trusted verifier update
before asking them to verify the new media. Production signatures and real
media verification remain packaging acceptance, separate from source tests.

## Validation and independent review

The full `mise run check` passed, exit 0 in 156.14 seconds (332 UI, 46
configurator and 118 script tests). The production-pin assertions include both
keys and continue rejecting fixture-signed releases. A local key-ownership probe
verified correspondence to the new public pin without signing a release or
printing private material. Evidence: `/home/lode/.cache/vob-t117` on db-xps-02.

The owner explicitly allowed independent Sol instead of rate-limited Opus.
Native `spawn_agent` invocations: `t117_standards` and `t117_spec`, each
`fork_turns:none`, model `gpt-6.1-sol`, low reasoning, read-only, with the
`code-review` Standards/Spec criteria and `ponytail` minimal-change checks.
Neither reviewer accessed private material or ran remote actions.

Standards verdict: **CLEAN REVIEW**. No blockers or smells: public-only trust
addition, retained historical pin, shared Rust/browser consumers and minimal
scope. Spec verdict: **CLEAN REVIEW** for the source changes; no scope creep or
weakened verification. Both reviewers require this record to distinguish source
checks from pending real-media acceptance. No findings required code changes.

## Operational limits

The generated private key remains on the signing machine. An owner-controlled
encrypted backup remains to be arranged; source contains no recoverable private
material. Existing signed media and installation data are preserved. The T116 image and
ISO passed canonical image checks, layout validation and a real UEFI/KVM boot
that refused installation with no eligible disk; T117 media must be rebuilt to
include the replacement public pin before signing.
