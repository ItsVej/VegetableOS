# #VOBP9T103 — Antigravity gateway integration

PR [#104](https://github.com/ItsVej/VegetableOS/pull/104).
Branch `vob/p9/t103-antigravity`, base `68399960db4b548f091247594bf1f7358d17655e`.
Founder priority: Grok, Antigravity, then Muse. This task delivers Antigravity.
Parent implementation: GPT-6.1 Sol.

## Implementation

Pin Google's ACP 1.4.1 ZIP and both executable digests. Fetch on the node without
executing vendor code; bounded fixed-name extraction and notice generation run
inside the VM. Install before T3 registration, preserve owner disabled/binary
settings, and expose per-workspace availability in Canopy.

Use only a workspace capability through the custom gateway. Adapt T3 0.1.6's
eager personal-auth request to the actual native gateway method, preserving the
native response and other ACP bytes. Keep native session history across child
restarts. No guest Google credential or browser login is supplied.

Add exact `gemini-3.8-flash-high` only through a fresh model-route passkey and
live hub catalog. Map the native base-model/high-thinking combination to that
exact ID. Support narrow Genai text/client-tool unary and SSE, with usage,
redaction, EOF validation and existing revocation/disconnect enforcement. Media,
hosted tools, cached upstream context, arbitrary paths and unknown fields are
refused. Google API/Vertex providers remain excluded, as do Antigravity's
Claude/GPT/Grok routes. No egress or metered fallback is added; CI stays Codex.

## Verification on db-xps-02

Repository: `/home/lode/.t3/projects/vegetableos`.

- Fixture installer/auth tests passed, including sibling digest refusal,
  unsupported ZIP members, capability environment and opaque non-auth frames.
- T3 registration checks passed, including explicit binary override and opt-out.
- Focused broker Gemini tests passed: actual local HTTP unary/SSE, exact native
  route binding, host-only key/redaction, usage, rejected grants/catalog outage,
  media/hosted/state/unknown fields, terminal EOF, late usage and revocation.
- Node workspace tests passed (28); start-work focused tests passed (29).
- Real pinned native probe passed initialize, T3 eager auth, native high model,
  streamed file and MCP tool/results, cancellation and session load after a
  process restart: `/tmp/vegetableos-t103-native-probe-resume.log`.
  Command: `TMPDIR=/home/lode/.cache/vob-agy-recon python3
  deploy/workspace-clis/probe-antigravity.py --binary
  /home/lode/.cache/vob-agy-recon/runtime/agy_acp_server.par --harness
  /home/lode/.cache/vob-agy-recon/runtime/localharness_external`.
  This uses a synthetic local Genai endpoint and isolated home, no Google
  account or real model calls. Both native executable hashes are checked first.
- Full local gate and independent Opus review: pending.

## Live acceptance still required

Real Google subscription entitlement and catalog availability, owner Google
sign-in on the hub, node-verified model-route passkey, actual privileged Incus
installation and a live T3 fleet model turn. No local mock probe proves these.


## Initial independent Standards review and parent fixes

Opus Standards reviewed immutable tree `1c34ee68f24a24cb53e17f25a691633f5dbb3904`
against base `68399960`. Invocation: T3 Code `delegate_task`, provider
`claudeAgent`, model `claude-opus-5-5`, `options: {effort: high}`; skills
`code-review` Standards axis including its smell baseline and `ponytail` full.
No shell CLI invocation is claimed for this tool-native review.

Verdict: **"not clean. There is one blocker."** The full gate stopped at a
Clippy missing-semicolon error after 31.72 s. The parent added the semicolon;
focused Clippy now passes. The remaining gate tasks are not claimed passed from
that interrupted run.

The parent also fixed the three concrete nonblocking installer findings:

- Notices use an isolated working directory, require exit 0 and nonempty output.
  The real pinned runtime, run as local uid 1000 with isolated HOME/TMPDIR/cwd,
  returned exit 0 with 3,158,071 notice bytes. Real privileged Incus installation
  remains separate acceptance. Fixture tests exercise the actual notice branch
  with a fake child, checking uid/gid, cwd and rejection of empty/failed output.
- Killed-install recovery reclaims only known staging names, regular files
  owned by the installer, and only after their process no longer exists.
  A regression checks stale artifact removal. Antigravity's guest timeout is
  240 s and its outer node timeout 600 s; actual fleet install timing is pending.
- Existing dangling skill/instruction links no longer block adapter startup;
  they are preserved without following them while deciding whether to link.

The small Grok decoder change keeps the unprivileged decoder's output descriptor
away from the final privileged executable: root copies and verifies its output
before publication. It is intentional hardening of the shared installer touched
by this task, with the existing Grok digest-preservation regression retained.
No new runtime pin, egress or Grok behavior is added.

Declined broad protocol-enum/refactoring and bounded-loop deduplication because
they would expand this delivery. Renamed the closed-object validator, caught
malformed deeply nested auth frames, and kept unknown usage fail-closed rather
than trusting a contradictory later counter. No final CLEAN verdict is claimed
yet; Spec review and final full gate are pending.


Full gate after the parent fixes: `mise run check` passed, exit 0, 129.42 s,
329 UI tests; `/tmp/vegetableos-t103-check-r2.log`. This supersedes the first
lint-failed run. Final independent review remains pending.


## Standards final recheck and Spec follow-up

Opus Standards final recheck at commit
`5eb40b0c964fa3c67fc094743da4df0eb31815d8`, base `68399960`, returned
**"CLEAN REVIEW"**. T3 `delegate_task`, `claudeAgent`, `claude-opus-5-5`,
`options: {effort: high}`, code-review Standards/smell baseline and ponytail
full, read-only with no child agents. It independently ran the fixture installer
check and read the complete passing gate log. Remaining nits are repeated
provider branches, rare staging-cleanup races/PID reuse, untested cleanup
refusals, and small notice/symlink leftovers; no hard violation remained.

The initial Spec review of tree `1c34ee68` returned **"Not clean: one blocker"**,
the same missing semicolon/full-gate failure already fixed above. It found no
other Spec blocker, independently reran the real pinned native probe, captured
all four original native requests and checked their fields against the validator.
It traced T3 eager auth, binary/harness resolution and exact signed/live model
binding. Invocation used the same T3 model/options and `code-review` Spec axis,
`ponytail` full, read-only with no child agents.

The parent closed its two concrete test gaps directly:

- The probe now uses T3's exact `session/resume` method after a process restart
  and sends another prompt after resuming; passed. It also passed with only
  loopback available in an isolated Linux user/network namespace, no external
  network: `/tmp/vegetableos-t103-native-probe-captured.log`.
- Optional private capture saves only the probe's synthetic native requests,
  never production conversations. All five real request bodies (file/MCP tools,
  cancellation and resumed prompt/history, including thought signatures) replay
  through the actual local HTTP broker and its ordinary roundtrip assertions.
  `VEG_AGY_NATIVE_REQUESTS=/home/lode/.cache/vob-agy-recon/native-broker-replay.json
  cargo test -p veg-broker --test broker gemini_replays_real_native -- --ignored`
  passed, exit 0; `/tmp/vegetableos-t103-native-broker-replay.log`.
  Vendor instruction/schema text remains local and is not redistributed.

After the CLEAN Standards commit, production runtime code is unchanged; only
probe/replay coverage, plan bookkeeping and review documentation changed. The
plan now records T41's partial supersession and includes T100–T103 in the gate
dependencies. The full gate is being rerun at the committed source for clearer
provenance. A final Spec verdict remains pending. The broker's existing 131072
byte input ceiling can limit long native sessions and is not widened by this task.


## Final acceptance for source delivery

The final Spec recheck at
`497311769a4ccf94f5b72fff8ea910a98798661f` (tree `3b10f86c`) returned
**"CLEAN REVIEW"**, conditional only on the committed-head gate completing.
Invocation: T3 Code `delegate_task`, provider `claudeAgent`, model
`claude-opus-5-5`, `options: {effort: high}`; skills `code-review` Spec criteria
and `ponytail` full; read-only, no child agents. It confirmed all production code
was unchanged from the CLEAN Standards head and independently inspected the
native capture (0600, 316512 bytes), replay results and exact T3 resume coverage.
It found no missing/wrong requirement or scope creep. Remaining nits were the
probe's fixed request count, stream-only native replay (synthetic unary is
covered), and synthetic upstream response shapes.

The condition is met: `mise run check` at committed head `497311769a` passed,
exit 0, 119.46 s, all 329 UI tests, `/tmp/vegetableos-t103-check-final.log`.
Subsequent changes only complete this review record. Both independent axes are
**CLEAN REVIEW**. PR metadata is linked by the delivery PR before merge.
Actual Google subscription, owner sign-in/passkey, privileged guest installation
and a real fleet model call remain the explicit live acceptance limits above.


Delivery PR #104 contains the reviewed source and review-record completion only.
Squash merge retains one delivered commit for #VOBP9T103; no force push is used.
