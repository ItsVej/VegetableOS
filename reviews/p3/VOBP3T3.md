# Review record: #VOBP3T3 (ChatGPT subscription through host-only CLIProxyAPI)

- **Branch:** `vob/p3/t3-cliproxy`, stacked on #VOBP3T2 (`vob/p3/t2-broker`). Restacked onto each broker revision; kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T3; …)` line);
  skills: `code-review`, `security-review`; focus: terms evidence, exposure of CLIProxyAPI, paused routing with no metered fallback, quota accounting.
- **Implementation:** GPT-6.1 Sol (high reasoning) on `db-xps-02`; the round 4-6 fixes and the last restack by the parent (Claude Opus). Founder decision 47 recorded by the parent.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T3.round1.opus.txt) | NOT CLEAN (3 medium, 4 low) | an adapter that was down used up quota; every upstream non-2xx became "paused"; the broker unit could read the OAuth store |
| Opus 2 | [`round2`](VOBP3T3.round2.opus.txt) | NOT CLEAN (1 medium, 2 low) | `-`-prefixed rules left the OAuth store readable on a fresh hub; 5xx used up quota; hidden files skipped the Codex-only check |
| Opus 3 | [`round3`](VOBP3T3.round3.opus.txt) | NOT CLEAN (2 medium) | a guest-chosen output limit shrank the reservation while CLIProxyAPI strips it upstream (spend exit criterion); the broker could reach the adapter's tokens through `/proc/<pid>/root` |
| Opus 4 | [`round4`](VOBP3T3.round4.opus.txt) | NOT CLEAN (1 low) | with `PrivatePIDs=yes` the broker ignores SIGTERM, so stops waited for the timeout |
| Opus 5 | [`round5`](VOBP3T3.round5.opus.txt) | NOT CLEAN (1 low) | a SIGKILL stop would leave the unit `failed` |
| Opus 6 | [`round6`](VOBP3T3.round6.opus.txt) | NOT CLEAN (1 low) | a stray compiled Python file was committed |
| Opus 7 | [`round7`](VOBP3T3.round7.opus.txt) | **CLEAN REVIEW** | none |

## Final verdict

**CLEAN REVIEW** (Opus round 7, at `febc99d`).

## Follow-ups

- Containment-2 (#VOBP3T6) items 1-7 in `deploy/cliproxyapi/README.md`: live mount and PID isolation, key 401 checks, outage status codes, guest isolation, distinct peers, container start under SELinux, prompt stop, and a Codex overrun check against the configured model limits.

## Implementation and remediation log

- Branch: `vob/p3/t3-cliproxy-r1`, direct parent revised broker `c50e2f7`.
- Restacked `aab12d7` on db-xps-02 in
  `/home/lode/.t3/worktrees/vegetableos/t3-f53323a6`.
- Conflicts resolved preserving the revised HTTP front end, host policy validation,
  request compatibility, revocation watchdog, total timeout, terminal-event
  accounting, restart totals and broker-only writable state directory.
- Founder decision 47: subscription only, unavailable means paused, no metered
  fallback and no non-OpenAI providers. No credentials or live login used.

## Review round 1 disposition

1. **M1:** a literal-loopback TCP transport records the first successful socket
   write, including headers. Every pre-byte error releases the reservation;
   partial writes and later ambiguous outcomes retain the worst-case charge.
   Shutdown handles preserve watchdog revocation; read/write/connect operations
   retain deadline budgets. A deterministic zero/partial-write test and 30 repeated
   adapter-down requests show release without quota exhaustion. Existing silent
   upstream, disconnect, revocation and terminal-event tests still run.
2. **M2:** only 401/403/429/5xx upstream responses return paused 503; other
   non-success responses return generic `request rejected` (502). Confirmed 4xx
   releases remain intact. Tests cover 400/404/422, 401/403/429 and 500 with no
   upstream diagnostics exposed.
3. **M3:** the broker unit makes the OAuth auth directory inaccessible and the
   adapter directory read-only, keeping its revised broker-only writable path.
   The image check enforces these settings; a fixture removes the restriction
   and verifies failure.
4. **L4:** check/login fixture tests cover non-Codex files, config drift, 0644
   tokens and an empty store, plus successful stores. Login intentionally repairs
   modes/config; failures never leave a ready marker. EXIT/signal traps clean
   `expected.json` and print a generic preflight failure. Model-allowlist tests
   cover accepted OpenAI names and rejected providers; a deleted synthetic broker
   key produces repeated credential-unavailable 503s without upstream contact.
5. **L5:** stderr/container diagnostics go to the journal; start limits stop
   repeated failure (three starts per 60 seconds); service and container umasks
   are 0077. Removed kernel-tunable/clock restrictions from the Podman launcher.
   The image build bundles the digest-pinned Fedora base in an OCI archive;
   pre-start imports it locally and `Pull=never` prohibits runtime registry access.
   The runbook explicitly assigns Quadlet/SELinux, offline start, rollback, token
   refresh modes, journaling/start limits and live isolation to containment-2.
6. **L6:** disabled routes and subscription-with-null-upstream startup entries
   use `paused`, Deny/PolicyDenied, with tests for both cases. Enabled subscription
   startup still records `route_subscription`. Authentication flood tests now
   distinguish the single startup decision from request-generated ledger writes.
7. **L7:** checked v8.0.48 source, not just example comments: `service_models.go`,
   `service_executors.go`, `internal/constant/constant.go` and OAuth alias mapping.
   Added gemini, gemini-interactions, devin and Kimi aliases to the original
   exclusions; included legacy gemini-cli/qwen/iflow and generic compatibility
   defensively. All native non-Codex provider cases are excluded. Global exclusions
   are defence in depth: no plugin/API-key groups and Codex-only store enforcement
   remain the boundary. Source links and caveats are in the deployment runbook.
8. **Archive:** anonymously downloaded the v8.0.48 no-plugin amd64 release;
   `tar -tzf` confirms `cli-proxy-api` and `sha256sum` confirms
   `fb3bada1cdd05a8ef84b9f3b777c1019092c87def6405d057fbe1b2be9def22f`.

## Local verification

- `mise run install`: passed, frozen pnpm lockfile, no lockfile changes.
- `cargo test -p veg-broker --offline`: passed (29 tests: 2 library,
  2 frontend, 14 broker, 11 policy).
- `node --test scripts/cliproxyapi.test.mjs`: passed (2 fixture suites).
- `sh -n deploy/cliproxyapi/check.sh deploy/cliproxyapi/login.sh image/checks/cliproxyapi.sh`: passed.
- `mise run check`: passed (92.40 seconds); 301 Rust tests passed, 2 existing
  PTY recorder tests ignored; 8 script tests and 1 UI test passed. Formatting,
  Clippy/lint, TS typecheck, build, licences, Markdown links and deny passed.
- `mise run deny`: passed; advisories, bans, licences and sources all OK.
  Existing duplicate-dependency warnings remain. No dependency was added.
- Logs: `/tmp/vob-p3t3-check.log`, `/tmp/vob-p3t3-deny.log`,
  `/tmp/vob-t3-broker.log`, `/tmp/vob-t3-scripts.log`.
- Initial compile caught use of a private ureq timeout helper; replaced with
  explicit public timeout checks. Initial integration run caught a fixture model
  mismatch and startup-ledger baseline assumptions; corrected while preserving
  the parent's tests. Initial full gates caught a redundant `continue` and numeric-literal style
  warnings; corrected.

No SSH, other-machine work, credentials, live model calls, image build, Podman
runtime test, guest port scan, push or PR. Container runtime and live acceptance
remain #VOBP3T6 on the dev bench after egress #VOBP3T4. No new independent review
was performed: the round 1 review had three medium and four low findings, and
this implementation note is not a clean independent review. No Claude invoked.

## Review round 2 fixes and restack

Implemented on db-xps-02 in
`/home/lode/.t3/worktrees/vegetableos/t3-8947273a`, branch
`vob/p3/t3-cliproxy-r2`. Restacked `eba6f45` directly onto `bd17cdb`.
The unit conflict preserves the parent's allowlist mount namespace. This is
implementation evidence, not a new independent clean review. The supplied
round 2 review was not clean (one medium, two low); no Claude or subagents ran.

1. **Medium 1:** broker binds only the mandatory read-only
   `/var/lib/vegetableos/cliproxyapi/broker-key`, never auth or adapter config.
   The parent's read-only temporary fleet-state/config mounts remain intact.
   Root 0700 tmpfiles entries create both adapter directories. No optional
   failure-open prefix remains on the key. Missing login key intentionally
   prevents broker startup. The image check parses accumulated/reset unit
   directives, requires the hiding parent mount and broker-only StateDirectory,
   and rejects broad/auth/config/writable binds. Fixtures cover resets,
   whitespace, split bind lines, broad binds, optional key, wrong state dir and
   missing/wrong-mode tmpfiles. Runtime mount inspection remains containment-2.
2. **Low 2:** examined the public v8.0.48 source. Auth selection defaults to
   503 but plain no-auth errors get generic `internal_server_error` in the
   public response; releasing that code would release unrelated ambiguous
   generations. It remains charged. Terminal refresh/auth errors do get a
   distinct `upstream_authentication_required`; 5xx with that exact JSON code
   now releases, with bounded parsing and no diagnostic forwarding. A regression
   checks repeated terminal failures with a one-request cap, then verifies a
   generic 503 consumes it. Source citations and exact paths are in the runbook.
3. **Low 3:** preflight explicitly rejects every hidden auth entry, including
   double-dot names, directories and dangling links; fixtures cover each.
4. **Client-key schema:** `internal/config/config_v8.go` maps
   `access.api-keys` to the SDK client field and removes top-level upstream
   key maps. `internal/access/config_access/provider.go` enforces the keys.
   Existing client-key config is correct. The same source exposed an ignored
   retry block: moved `upstream.retry` to `routing.retry` so zero retries
   actually takes effect. No-key/wrong-key 401 checks remain containment-2.
5. **Output ceiling:** the pinned Codex Responses translator and executor strip
   `max_output_tokens` and `max_completion_tokens`, rather than rejecting.
   Kept broker injection/reservation and documented after-the-fact actual-usage
   accounting and durable overrun pause. This cannot enforce an upstream hard
   generation cap, and the parent's hard-cap deployment condition is not met.
   Routing stays disabled pending the containment gate and owner acceptance.
6. **Peer isolation:** inbound header limits use accepted TCP peer IPs before
   outbound dispatch. P3T3 introduces only an outbound loopback hop, no inbound
   relay or SNAT. The base's guest fence stays closed pending P3T4; distinct live
   guest addresses and flood isolation must be verified with P3T4 in containment-2.
7. **Restack regression:** the parent's denial-rate test now measures from the
   startup ledger baseline introduced by P3T3. It still asserts exactly four
   denial writes for 100 attempts and one more in the next window. Parent
   concurrency, revocation, request compatibility, output injection and durable
   overrun controls are preserved.

Containment-2 retains offline archive start/rollback, Quadlet/SELinux/runtime
hardening, diagnostics/start limits, refreshed token modes, start-broker-then-login
mount isolation, no-key/wrong-key 401, live error status/code evidence, guest
port scan/distinct peer addresses, Codex compatibility and after-the-fact overrun
acceptance. No live model request, image build/boot, login, secret access, SSH,
push or PR was performed.

### Round 2 validation

All commands ran locally in this checkout on db-xps-02:

- `mise run install`: passed, frozen lockfile, 175 packages reused, no downloads.
- `cargo test -p veg-broker`: passed, 35 tests (4 library, 4 ingress/control,
  15 HTTP, 12 policy), including distinct-peer flood isolation and terminal
  subscription-auth release versus generic 5xx charging.
- `node --test scripts/cliproxyapi.test.mjs`: passed, both fixture suites.
- `mise run check`: passed; final run 98.43 seconds. Formatting, Clippy/lint,
  typecheck, workspace Rust/JS tests and builds, licences, links, scripts and deny
  all passed. Two pre-existing PTY recorder tests remain ignored.
- `mise run deny`: passed separately; advisories, bans, licences and sources OK.
- `sh -n deploy/cliproxyapi/check.sh deploy/cliproxyapi/login.sh image/checks/cliproxyapi.sh image/checks/units.sh`:
  passed. `git diff --check`: passed.
- Initial runs caught an incorrect test config field, a shell errexit exemption
  in the new hidden-entry loop, and the restack startup-ledger baseline conflict.
  Corrected each and reran the relevant suites and full gate.
- Existing duplicate dependency warnings and the image issue symlink warning
  remain non-failing. No dependency or lockfile changes.

Logs: `/tmp/vob-p3t3-r2-check-final.log`, `/tmp/vob-p3t3-r2-deny.log`,
`/tmp/vob-p3t3-r2-broker.log`, `/tmp/vob-p3t3-r2-scripts.log`.
Public source was unpacked only to `/tmp/vob-p3t3-r2-source`; no active jobs or
remote cleanup remain.

## Review round 3 fixes and restack

Implemented locally on db-xps-02 in
`/home/lode/.t3/worktrees/vegetableos/t3-f62d7345`, branch
`vob/p3/t3-cliproxy-r3`. Restacked `419cd0e` directly onto broker round 3
`1ab0596`. Read the supplied round 1, round 2 and verbatim round 3 reviews.
The round 3 review was not clean (two medium findings); this section records
implementation evidence, not an independent clean review. No Claude or delegated
agent was invoked.

1. **Medium 1 (spend):** subscription admission reserves the full host
   `max_input_tokens + max_output_tokens` even when the guest asks for one output
   token. Local stub tests cover Responses and chat, asserting both the durable
   reservation and conservative missing-usage settlement. Revocation/disconnect
   tests now expect the same host maximum, preserving the watchdog assertions.
   Both runbooks require the host output bound to cover each model's real output
   maximum including hidden reasoning, or input plus output to cover its context
   window. The allowlist permits future OpenAI names/aliases; no static minimum
   table can cover that set, so verification is an explicit owner deployment
   requirement. The overrun pause remains a misconfiguration tripwire. Replaced
   the README's claim that spend enforcement is only after the fact.
2. **Medium 2 (procfs):** `PrivatePIDs=yes` gives the broker its own PID namespace
   and procfs. Fedora 44 is the host base; its published systemd 259 supports
   PrivatePIDs (introduced in 257), with primary-source links in the runbook.
   The image check requires the built image's systemd >= 257 and the final
   PrivatePIDs setting. Fixtures reject its removal, a later `no` or reset, and
   systemd 256. Kept the adapter's existing host-owned store contract instead of
   adding UserNS/volume chowns. Containment-2 must enter both broker PID and mount
   namespaces, verify adapter invisibility, and fail to expose auth via
   `/proc/*/root` or read the adapter's `/proc/<pid>/mem`, including after login
   and restart; kernel PID namespace support is a required live check.
3. **Restack:** preserved the parent's workspace-directory checks and denial
   summaries. Resolved the denial test against the startup ledger baseline while
   retaining both suppressed-denial count assertions and bounded write checks.
   No ledger schema, credential handling or fallback route was added.

### Round 3 validation

All commands ran in this checkout on db-xps-02:

- `mise run install`: passed with the frozen lockfile.
- `cargo test -p veg-broker`: passed, 38 tests (5 library, 4 ingress/control,
  16 HTTP, 13 policy); no model network calls.
- `node --test scripts/cliproxyapi.test.mjs`: passed, both fixture suites.
- `mise run deny`: passed separately; advisories, bans, licences and sources OK.
  Existing duplicate-dependency warnings remain non-failing.
- `mise run check`: passed (54.97 seconds): formatting, Clippy/lint, typecheck,
  workspace tests/builds, dependency and JS licence checks, Markdown links and
  script tests. Two existing PTY recorder tests remain ignored.
- `sh -n image/checks/cliproxyapi.sh deploy/cliproxyapi/check.sh deploy/cliproxyapi/login.sh`
  and `git diff --check`: passed.

Logs: `/tmp/vob-p3t3-r3-install.log`, `/tmp/vob-p3t3-r3-broker.log`,
`/tmp/vob-p3t3-r3-scripts.log`, `/tmp/vob-p3t3-r3-check.log`,
`/tmp/vob-p3t3-r3-deny.log`.

No SSH, remote work, credential access, live login/model request, image build or
boot, Podman runtime test, push or PR. No remote jobs or cleanup remain. Live
namespace checks and model-limit verification remain required by containment-2
before owner opt-in. No metered fallback or ledger schema change.

## Round 4 remediation and restack

- Restacked onto the broker's round 4 commit `50ecc3d` (TasksMax=512, fallible spawns, mapped-address
  canonicalisation). Conflicts in `lib.rs` tests, the watchdog call site in `proxy.rs` and
  `image/checks/units.sh` were resolved by keeping both sides: the tracked-connector agent now uses the
  parent's fallible `Watchdog::new` (503 and release when nothing was sent), and the unit check keeps
  `TasksMax=512` with this PR's bind list.
- **Low 1 (round 4), stop latency under `PrivatePIDs=yes`:** the broker is PID 1 of its own PID namespace
  and installs no SIGTERM handler, so SIGTERM was dropped and every stop waited for the stop timeout. The
  unit now sets `KillSignal=SIGKILL` (the ledger is durable and the broker has no graceful shutdown), and
  `image/checks/units.sh` requires it. Containment-2 item 7 checks that stop and restart complete promptly.
- Two parent tests needed adjusting after the restack: `denial_summaries_keep_each_suppressed_rule` now
  offsets by this PR's startup route record, and `failed_watchdog_spawn_replies_503...` uses the
  allowlisted test model `gpt-test`.

## Round 5 remediation

- **Low 1 (round 5), failed state after a SIGKILL stop:** the unit now also sets `SuccessExitStatus=SIGKILL`, so
  a deliberate stop ends `inactive`/`Result=success` rather than `failed`; `image/checks/units.sh` requires it
  and containment-2 item 7 checks `Result` and `ActiveState` after the stop.
