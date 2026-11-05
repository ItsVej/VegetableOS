# #VOBP9T69 review

- Branch: `vob/p9/t69-simple-canopy`; no PR or external writes.
- Spec: common Phase 9 workspace brief, decisions 64–67 and the T69 request.
- Review transport: T3 `delegate_task`, `claudeAgent`, `claude-opus-5-5`, high effort (harness requires this transport instead of a CLI subprocess).
- Review scope: `git show HEAD`, Standards and Spec; code-review, website-ux, ui-ux-pro-max, ui-styling and available Anthropic frontend-design guidance; TypeScript/React/security practice. No nested agents.
- Evidence: `/home/lode/.t3/vob-ux-iterations/t69/`. Screenshots use the existing harness with a copied, task-local mock API server; no real hardware, identity ceremony or desktop connection is claimed.
- Existing authentic download and guest identity verification gaps in PAUSED.md remain outside this navigation task. T3 setup explicitly reports that Canopy does not test the desktop connection.

Review rounds and validation evidence follow.

Validation before review: `CARGO_INCREMENTAL=0 mise run install` passed;
`CARGO_INCREMENTAL=0 mise run check` passed on db-xps-02 in 117.91 seconds,
including 309 UI tests. Raw gate log: `/home/lode/.t3/vob-ux-iterations/t69/gate.log`.
Browser checks passed at 390/1280 px with no overflow or page errors.

## Round 1

Reviewed `a08bb673a2ca874ec68c3ca73cd0e3b1d97f25a0`. Verdict: not clean
(3 medium, 6 low). Raw review: `/home/lode/.t3/vob-review-archive/VOBP9T69.opus.txt`.

- M1: retain `/#monitoring` notification routing to Settings activity, with regression coverage.
- M2: remove remaining Assistant template instructions and historical spending-limit copy.
- M3: machine details link to workspace setup; derive heading levels, and display the verified workspace name once.
- L1/L2: open recovery/records on hash changes; only show workspace names matched by the machine listing, with hidden characters made visible.
- L3/L5/L6: remove self-links and obsolete redirects; direct model/connection links and share a single machine picker.
- L4: replace the raw request list with scoped request/token totals from available daily records, explicitly excluding unknown token counts. No ledger request identifiers are rendered.

Round-1 fixes: full local gate passed in 115.80 seconds (311 UI tests), archived
at `/home/lode/.t3/vob-ux-iterations/t69/round2-gate.log`. Browser checks passed
again, and the after screenshots were recaptured. The final danger-zone heading
alignment and crafted-workspace-URL regression were then checked with the UI
suite, typecheck/build and lint/format checks.

## Round 2

Reviewed `87b2b3690e12b9e957e7ee36af205f11c196ee5f`. All round-1 findings
fixed; spec met. Two low findings remained. Raw output:
`/home/lode/.t3/vob-review-archive/VOBP9T69.round2.opus.txt`.

- L1: preserve opaque query values across redirects. A regression showed that
  raw `href` alone is insufficient: this router version normalizes search before
  `beforeLoad`. Router serialization now preserves string values and repeated
  parameters using URLSearchParams, with integration and round-trip tests.
- L2: moved case-sensitive exact-name deletion, exact prepare-request and focus
  restoration coverage to workspace-delete.test.tsx.
- Also made workspace setup link identifiers visible, reused the machine-choice
  style and distinguished the hidden Models page heading from the T62 heading.

Round-2 fixes: full local gate passed in 117.44 seconds (314 UI tests), archived
at `/home/lode/.t3/vob-ux-iterations/t69/round3-gate.log`. A browser callback
check then verified unchanged numeric-looking code/state and caught the setup
panel closing when its child cleared the callback URL. Its initial open state is
now stable; the result remains visible. The final UI suite (314 tests), build,
typecheck and lint passed again, and screenshots/browser checks were recaptured.
Browser report: `/home/lode/.t3/vob-ux-iterations/t69/browser-checks.json`.

## Round 3 — CLEAN REVIEW

Reviewed `62933a92cbd99fee3283f68f813b7a4dc970e931`. Verdict: **CLEAN REVIEW**.
The reviewer confirmed all required findings fixed, spec met and no regressions;
independently reproduced the opaque-query round trip against the installed router.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T69.round3.opus.txt`.
Optional follow-ups only: unused CSS, redundant empty-state text, stricter future
search-value types and remaining internal links that use compatibility redirects.

Final source validation: `CARGO_INCREMENTAL=0 mise run check` passed in
116.04 seconds on db-xps-02, including 314 UI tests (37 files), 45 configurator
tests, Rust, script, formatting, lint, typecheck, build, licence and link checks.
Raw output: `/home/lode/.t3/vob-ux-iterations/t69/final-gate.log`.
The final amendment records review and gate metadata only; reviewed source is unchanged.

No migrations, backend changes, new dependencies or invariant conflicts.
Known authentic installation and trusted guest identity acceptance gaps remain with
the parent delivery/bench work, as recorded in PAUSED.md. No external writes,
remote jobs or image builds were performed. The task-local fixture server is stopped.
