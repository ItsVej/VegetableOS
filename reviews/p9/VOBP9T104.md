# #VOBP9T104 — Muse Code integration

Branch `vob/p9/t104-muse`, base `ce59fd9bd0a3b37e3d2e0540531f66e28f2618d6`.
PR [#106](https://github.com/ItsVej/VegetableOS/pull/106).
Reviewed commit `76db0d54bb5f840c526eb9f0df9f7445eece0e3f`; corrections
and review completion `79b31968e460d17aa69c66b2589690792bb8c198`.
Parent implementation: GPT-6.1 Sol.
Founder priority: Grok → Antigravity → Muse. This task completes Muse.

## Implementation and authority

Pin Meta Muse Code 1.4.14-R7309.1 by raw size and SHA-256, independently checked
against its versioned manifest. Fetch on the node and install only inside the
VM through the existing verified installer. No proprietary runtime, SDK or
native instruction/schema capture is redistributed.

Use private XDG config/data/cache directories with only a workspace capability
as the native bearer credential. Keep HOME, native MSP bytes, session MCP,
history and T3 resume intact. Disable contributor mode and native updates;
preserve owner T3 opt-outs and binary overrides. Show delivery status in Canopy.

Add only exact `muse-wonder-1.0` through a fresh node-verified model-route passkey
plus the live hub Meta catalog. Scope native `/muse-code/models` like inference,
and restrict Muse inference to Responses. CI stays Codex-only. No new egress,
provider credential, account authority, substitute model or metered fallback.

The native tool payload exceeded the old 131072-byte input ceiling. The new
route operation explicitly signs a 1048576-byte ceiling. Existing loaded
policies are unchanged until the owner's new approval. The legacy
`max_input_tokens` field measures bytes; Canopy now labels input units as bytes.
Native context metadata remains a token count, independent of the byte ceiling.

## Verification on db-xps-02

Repository `/home/lode/.t3/projects/vegetableos`.

- Fixture installer/profile checks passed: raw digest refusal preserves the
  existing executable; capability-only private files, environment stripping,
  endpoint/model override refusals and history preservation.
- T3 settings checks passed for Muse and Antigravity owner overrides/opt-outs.
- Focused broker suite and 29 node start-work tests passed.
- Real pinned Muse plus T3's exact SDK 1.4.6 passed native MSP initialize,
  catalog, streamed file/MCP tools/results, cancellation, process restart and
  resumed prompting, in a network namespace with only loopback enabled.
  Log `/tmp/vegetableos-t104-native-isolated.log`.
- Fourteen actual synthetic-session native request bodies, captured locally
  with mode 0600, replay through the real HTTP broker. The initial replay
  failed at the old 131072-byte input limit (largest Rust-encoded request
  137167 bytes), then passed at the newly signed route limit. Logs
  `/tmp/vegetableos-t104-replay-red.log` and
  `/tmp/vegetableos-t104-replay-green.log`. Command:
  `VEG_MUSE_NATIVE_REQUESTS=/home/lode/.cache/vob-muse-recon/native-isolated-replay.json
  cargo test -p veg-broker --test broker muse_replays_real_native -- --ignored`.
- The mandatory legacy-policy regression rejects the same larger input under
  an old input cap, without an upstream call. New code defaults do not widen
  loaded grants.
- Full gate and independent Opus reviews: pending.

## Live acceptance limits

Meta owner sign-in and entitlement, the actual node-verified owner passkey,
privileged Incus runtime installation, a live T3 fleet turn and real provider
usage are not established by local probes. No owner consent or model request
was performed by these probes. The T105 live sign-in task cap remains active;
the next image includes its persistent source fix.


## Independent Opus review and resolution

Both independent axes reviewed immutable commit
`76db0d54bb5f840c526eb9f0df9f7445eece0e3f` against `ce59fd9b`.
Invocation: T3 Code `delegate_task`, provider `claudeAgent`, model
`claude-opus-5-5`, `options: {effort: high}`; read-only, no child agents.
The Standards task loaded `code-review` Standards/smell criteria and `ponytail`
full; the Spec task loaded `code-review` Spec criteria and `ponytail` full.
This was a native tool invocation, not a shell `claude` command.

Standards verdict: **"BLOCKED, not a CLEAN REVIEW."** Spec verdict:
**"not clean. There is one blocker."** Both identified the same stale UI test
assertion: it still expected input tokens beneath the new input-bytes check.
The r4 gate confirmed those two approval-test failures. The parent removed the
redundant new assertion and corrected the existing one to bytes, exactly the
requested minimal fix. No runtime change was necessary. The Spec conclusion
explicitly states: **"After that, the Spec axis is clean."**

The condition is now met: `mise run check` passed, exit 0, 115.68 s, all 329 UI
tests, `/tmp/vegetableos-t104-check-final.log`. Full format, Clippy, TS checks,
Rust/UI/script tests, build, licence and link gates ran. Earlier failed runs are
superseded, not counted as passing. Both reviews traced the signed byte-cap
change, unchanged legacy grants, exact/live Muse model restriction, CI scope,
private capability-only profile and runtime-only installer without finding an
additional blocker. Final source-delivery verdict: **CLEAN REVIEW**, after the
sole blocker's specified fix and passing full gate; no new independent recheck
is claimed for that small test correction.

The parent also fixed the misplaced Gemini/Muse/byte-cap documentation and
aligned the probe's synthetic catalog context with the known native figure.
The current native probe passed again, with loopback-only networking:
`/tmp/vegetableos-t104-native-final.log`. Optional global provider-predicate
refactors and new metadata abstractions were declined to keep scope small.
Duplicated opt-in probe pins and provider paths remain nonblocking nits.

Whether the vendor actually suppresses every update attempt is not proven by
a loopback-only run; the wrapper sets its documented no-update switch and the
existing deterministic network policy remains authoritative. Live acceptance
limits above are unchanged. PR metadata is added before merge; squash merging
retains one delivered commit for this task.
