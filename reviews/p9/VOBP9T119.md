# #VOBP9T119 — coding service instructions

PR #120, reviewed production commit
`1fe0a1b38e89bcc6981d929810782a207f92fb75` (final amendment completes only this record). Branch `vob/p9/t119-service-instructions`, base
`cf0983874455951a875e68d38cb3dd80c9f04eb6`.

## Requirement and diagnosis

The owner requested that installed custom AGENTS.md apply to every installed
coding service, reporting Antigravity missing it. Delivery previously linked
only Codex, Claude and OpenCode. Grok, Pi and Muse use private launcher profiles
that do not inherit those files. Antigravity had a GEMINI.md link, but the real
pinned ACP 1.4.1 omitted a synthetic custom marker from its model requests;
an additional global-config path did not fix it either.

## Change and evidence

The shared installer now covers all seven services, preserves the canonical
builtins/fleet/workspace composition, and creates private profile directories
with descriptor-based no-follow traversal, user ownership and mode 0700.
Antigravity uses its native `_meta.antigravity.systemPrompt.append` extension on
new/load/resume, preserving the client append, MCP values and unrelated metadata.
No account, routing, broker, credential or session-history changes are included.

Evidence on db-xps-02: `/home/lode/.cache/vob-t119`. Fleet delivery failed before
the fix (`fleet-red.log`) and passes after. The pinned real ACP probe ran as
ubuntu in a disposable xps-01 cache directory with a synthetic loopback gateway;
`native-red.log` shows missing instructions before the fix, and `native-green.log`
passes with custom instructions, tools, MCP, cancellation and resume. Muse and
Grok native probes similarly assert global instruction markers on main coding
requests; auxiliary requests are handled separately. Real provider/model calls
are unnecessary for instruction-loading verification and were not made.

## Independent review

The founder's standing authorization permits Sol instead of rate-limited Opus.
Native `spawn_agent(task_name="t119_review", fork_turns="none",
model="gpt-6.1-sol", reasoning_effort="high")` reviewed the uncommitted production
and test diff read-only against the fixed base, using `code-review` Standards and
Spec criteria and `ponytail`. The self-contained brief required all seven native
paths, actual request evidence, private modes, symlink safety, custom text updates,
client prompt/MCP preservation and no remote actions or edits.

Verdict: **CLEAN REVIEW — Standards: 0; Spec: 0; one optional test-isolation nit.**
The reviewer ran Antigravity, runtime, Muse, Pi and fleet-instructions checks and
inspected the native evidence. The optional hermeticity nit was resolved by
removing an obsolete no-op session/new expectation; explicit session mutation and
MCP-preservation assertions remain. A Grok probe handler assertion was moved into
the main test flow and auxiliary requests classified, preventing a background
handler failure from coexisting with a PASS result. The same assertion placement
is used for Muse. No extra delegate was started for these small test fixes.

## Final validation

`mise run check` passed on db-xps-02 in 117.56 s: all Rust tests, 118 script tests,
332 UI tests, 46 configurator tests, 92 install-config tests, formatting, lint,
typecheck, build, license and link gates. Log: `check.log` in the evidence directory.
Native final logs: `native-green.log` (Antigravity), `grok-native-final.log`,
`muse-native-final.log`. The final probe assertion-placement fixes passed against
real pinned guest binaries with synthetic loopback model responses.

Runtime deployment is recorded separately in the local operational receipt.
No live agent session is forcibly restarted; new sessions pick up updated
instructions. Existing native session refresh behavior is not claimed to change.
The existing beta.6 installer predates this fix.
