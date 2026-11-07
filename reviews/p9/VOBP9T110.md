# VOBP9T110 — Installed skills and native OpenCode models

PR [#111](https://github.com/ItsVej/VegetableOS/pull/111); verify the created number before merge.
Reviewed source commit `ce595949c12e84a66da7a0be53842cb61c556d7d`. Branch `vob/p9/t110-skills-opencode`.

The owner requested installed skills on the workspace Skills page, the full
OpenCode model picker (including Big Pickle), and OpenCode Go configuration.
Decision 74 records the provider and billing distinction.

The read-only inventory runs as ubuntu in the guest and never executes skill
code. Fleet-managed configuration remains separate. The OpenCode launcher
uses CLIProxyAPI aliases and native canonical catalog metadata; no vendor key
enters the guest. Root-only key configuration shares the provider login lock,
uses stdin rather than argv and retains initial model-route passkey gating.
Distinct exact Console/Go aliases avoid fallback to other credentials or paid
Console credits. Native session/User-Agent headers reach the provider. The atomic root-only key store feeds derived configuration; that file keeps
its inode so the existing read-only container file bind and the native watcher
see changes without a service restart.

Evidence on db-xps-02:

- Workspace Skills UI regression failed before the inventory, then passed.
- Focused UI: 13 passing tests. Account/check/login scripts: 7 passing tests.
- Installed-skill and separate Console/Go credential tests: 2 passing tests.
- Native pinned OpenCode 2.2.5, isolated temporary guest profile and service port:
  `opencode models` exit 0, lists `opencode-host/big-pickle`,
  `opencode-host/iceman-free`, `opencode-go-host/glm-5.3`. Temporary service stopped.
- Final full gate passed; independent review conditions resolved below. Initial gate caught untracked
  build-context sources, grammar-audit drift and formatting; corrected before
  the final gate.

Limits: no Go key has been supplied, so subscription entitlement/live Go inference
cannot be verified. Public model metadata is the current non-deprecated
models.dev catalog captured 2026-11-07, refreshed on source updates. Existing
OpenCode sessions keep their loaded catalog until a new session starts.
Live deployment and free-model response acceptance are operational acceptance after merge.

## First Opus findings and resolutions

Independent Opus 5.5 high reviews of Standards and Spec initially returned
`BLOCKERS, not a clean review`. They identified:

1. A key addressed to another node could enter the remote argv transport. The
   shared `login_action` now validates the target against the local hub identity
   before any relay, including existing callbacks/sign-ins. A regression verifies
   rejected requests never enter the pending relay queue.
2. The initial base URLs omitted `/openai`. Both groups now use the documented
   `/inference/openai/v1` and `/inference/go/openai/v1` endpoints. Console's official
   model and Go docs explicitly state that every text model works through the
   other APIs because Console translates; uniform Chat Completions is supported,
   without recreating per-model protocol rules in VegetableOS.
3. The new adapter groups and dynamic session headers needed actual pin evidence.
   `probe-opencode.py` ran the real v8.0.48 binary (SHA256
   `56952cf09ee26994e2485f91bf6fab3ed4cf59300da6fb96f1f1823c938e0437`)
   against loopback fixtures: both aliases route correctly; credentials stay
   distinct; native User-Agent/session headers arrive unchanged; rotated keys
   reload without restarting. The primary implementation also confirms header
   expansion in `internal/runtime/executor/openai_compat_executor.go` and
   `internal/util/header_helpers.go` (`ApplyCustomHeadersFromAttrs`).

The real adapter test additionally caught the native watcher's inode behavior:
config reads initially raced startup, and atomically replacing a watched/bound
file loses the watch. The key store remains atomic; only complete validated
*derived configuration* is written to the existing 0600 inode and fsynced.
The original read-only container file bind is retained. A regression asserts
that regeneration preserves the inode; the real adapter test verifies reload.

Nits fixed: guest output shape/field limits are checked and re-encoded; folded
YAML descriptions are readable; Codex and project skill directories are scanned;
free models have an explicit key-free connection action; keys can be removed
without signing out other providers; the phantom POST classification is removed;
OpenCode-specific headers are scoped to its aliases. API-key group documentation
now describes the supported provider configuration. The node refreshes the
managed OpenCode wrapper on start, and T3 explicitly selects it while preserving
owner binary overrides and opt-outs.

Final gate and Opus blocker recheck completed below. Subsequent live Go entitlement
still requires an owner key; no consent or paid usage is claimed.

## Final review and validation

The independent recheck returned: “The source itself has no remaining Standards
or Spec blockers.” Its only condition was to fold in the accepted local-socket
fixture update and pass the gate: “Once the fix is folded into the commit and
`check-final4` passes, this is a **CLEAN REVIEW**.” Both conditions are satisfied.
The fixture now exercises the hub-local socket, uses the actual result envelope,
retains owner-session/no-store checks, checks that the relay queue stays empty,
and has a finite test timeout. The reviewer read and accepted that exact delta
and independently ran its focused test successfully; no re-delegation was needed.

- `mise run check` on db-xps-02: **exit 0, 132.47 s, 329 UI tests and 114 script tests**.
  Log: `/home/lode/.cache/vob-t110-recon/check-final4.log`.
- `cargo test -p veg-hub --locked login_transport_tests`: 2 passed; remote-target
  regression separately passed. The first obsolete relay fixture was corrected
  to the hub-local protocol before the green gate.
- Real pinned adapter fixture: all route/key/header/reload assertions passed.
- `cargo build --release --locked -p veg-node -p veg-broker -p veg-hub`: passed;
  the release node contains the exact launcher, inventory and T3 settings scripts.

Exact orchestration: `delegate_task` with `target:{providerInstanceId:"claudeAgent",
model:"claude-opus-5-5",options:{effort:"high"}}`, `role:"review"`, `mode:"wait"`,
`timeoutMs:600000`, shared read-only checkout. Initial Standards and Spec calls
ran independently; the final call, titled `T110 Opus final blocker recheck`,
reviewed both axes at `ce595949`, the earlier findings, the fix delta and the
pinned adapter evidence. Each loaded `code-review` criteria and `ponytail` full.
This was the T3 native Opus invocation rather than a separate shell CLI process.

Nonblocking nits retained: pathological non-ASCII skill folder names can make
inventory validation fail; credential directory rename durability could be
strengthened with parent fsync; concurrent startup/config writers are theoretical
and the derived file is repaired by the checker. The current 19 installed skills
are verified and within all field limits. Big Pickle remains the initial default;
the owner selects a Go model after adding its subscription key. Go entitlement
and real paid usage are explicitly unverified.

**Final verdict: CLEAN REVIEW.**
