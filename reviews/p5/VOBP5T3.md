# Review record: #VOBP5T3 (Rakazo recipe on the guest domain)

- **Branch:** `vob/p5/t3-rakazo`, stacked on #VOBP5T2 (restacked as `2c8da78`). Reviewed at `8302e62` (round 1), `d5b978f` (round 2) and `074f0de` (round 3). No PR was opened.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T3; ...)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: bypass scope, domain separation, sign-up off, egress capture.
- **Implementation:** GPT-6.1 Sol on `db-xps-02` (`/home/lode/.t3/worktrees/vegetableos/t3-755787b0`). The implementer's evidence file is `reviews/p5/rakazo.md`; its checklist is merged below.

## Parent decisions that bound this task

- **Decision 52 (recipe licences):** every recipe manifest carries a required `licenses` field. Repository dependencies keep the Apache-compatible gate, and LGPL is still rejected for them. The schema, verifier and Codex manifest digest were updated here.
- **Stock app, URL-only QR:** the phone uses the stock Rakazo app. The QR carries only the public guest URL; it signs in nothing and has no secret. One-scan session pairing is PENDING for the founder, because the stock app has no supported session-transfer protocol in this pin.
- **Live install needs the Phase 6 change-set executor.** No approved change-set execution exists on this base, so requests cannot install, approve or publish. This task does not widen the Phase 5 envelope.
- **Live acceptance moves to #VOBP6T5 (kill test 10), after #VOBP6T2:** two agents delegating through a synthetic broker, the egress capture (broker plus proxied `exp.host:443` only), phone sign-in on a stock app, and sign-up refused on the real guest domain.

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T3.round1.opus.txt) | NOT CLEAN (2 high, 5 medium, several low) | the publication sign-up probe expected the wrong response (upstream returns 400 `REGISTRATION_CLOSED`), so publication could never pass; the probe used a public password and could leave a live account; the node did not enforce domain separation; systemd-run could rewrite `$$` and `${X}` in the stored request; the public web container could read every secret; the model route needed an admin-UI step; Expo push could not reach the proxy; the pending queue had no current-revision marker; `harden.py` relied on `assert` |
| Opus 2 | [`round2`](VOBP5T3.round2.opus.txt) | NOT CLEAN (3 medium, 3 low) | the Expo proxy fix failed at runtime (a package `ProxyAgent` with the built-in `fetch`); the node still accepted a guest hostname that is a parent of an owner domain; stripping `X-Forwarded-For` put every public client into one sign-in rate limit |
| Opus 3 | [`round3`](VOBP5T3.round3.opus.txt) | **CLEAN REVIEW** (at `074f0de`) | none |

**Final verdict: CLEAN REVIEW** (Opus round 3, at `074f0de`). Round 3 found no install, approval or publish bypass before the Phase 6 executor, and confirmed decision 52, the stock app and the URL-only QR all hold.

## Outstanding evidence

Nothing below is claimed. Live items move to #VOBP6T5 (kill test 10) unless noted.

- [ ] Owner-approved install from the catalog in a persistent 4-vCPU/8-GiB VM (needs the Phase 6 executor).
- [ ] Migrations, private owner bootstrap and agent reconciliation wired to that executor.
- [ ] Two persistent agents configured only in Canopy delegate a task through a synthetic broker, with an observed completion.
- [ ] Packet capture with direct sockets denied: only the broker plus proxied `exp.host:443`; LAN, node, tunnel, other VM and host sockets fail, with controls.
- [ ] Live sign-up refusal before publication; API and worker private flags, stdio disabled and skill-write tools absent in the built running app.
- [ ] Real separately registered guest domain and constrained host web forward; owner-created exact-host WAF and rate-limit resources (`deploy/cloudflared/guest.yml` comments are not deployed resources).
- [ ] Phone scans the public URL, opens the served page, copies the origin into the stock app and signs in. App Store and APK links are unverified.
- [ ] One-scan QR session pairing: PENDING FOR FOUNDER.
- [ ] Upstream Docker build, full upstream typecheck and a transitive image licence audit (component declarations are disclosure, not an audit).
- [ ] The live integration harness is incomplete. The dry run (`cargo xtask itest recipe-rakazo --dry-run`) covers local restrictions only and no live success is claimed.

## Implementation and remediation log

Written by the implementer. It is implementation evidence, not review approval.

### Local evidence checklist (from `reviews/p5/rakazo.md`)

- Required licence declarations, strict verifier and schema parity; decision 52 keeps the repository's Apache-compatible gates.
- Upstream v0.3.5 source archive and local payloads pinned by SHA-256; Node base and PostgreSQL by image digest.
- Catalog ports, credential type and the sole egress addition `exp.host:443` require a change set. No approval boolean or free-install path.
- Hub owner API, generated OpenAPI and client expose status and request. The node stores a bounded durable request; one to sixteen agent roles and delegation edges are validated.
- Canopy install and team-change request, add and remove agents, roles, delegation, status and a local public-URL QR, with UI tests.
- Compose renderer: 4 vCPU and 8 GiB request; read-only API, worker and web; unprivileged, capabilities dropped, no host networking or Docker socket; CPU, memory and PID limits; internal database network; only web published.
- Task token supplied by private file or stdin, absent from Compose and Incus config. Fixed OpenAI-compatible broker route; no provider account credentials.
- Source transformation removes skill-write tools and rejects API and tool mutation methods. MCP stdio, integrations, public model discovery and analytics are off.
- Publication preflight accepts only HTTP 400 JSON code `REGISTRATION_CLOSED` for sign-up, cleans up its random probe account through private PostgreSQL, and cannot publish DNS.

### Round 1 remediation (amended to `d5b978f`)

H1 exact sign-up classification; H2 random per-run identity, verified cleanup and a pending latch; M1 node domain containment against the enrolled RP and trusted Access and fleet domains; M2 `--expand-environment=no` on shared hub `systemd-run` calls (real systemd 262 round trip); M3 web container mounts only public pages and an origin-only file; M4 fixed broker model with no stored credential row; M5 explicit Undici `ProxyAgent` to `10.231.0.1:4750`; M6 one transactional desired slot per node with a monotonic revision; M7 explicit raises instead of `assert`, with marker tests under `python -O`. Lows: bounded tool index, proxy header and path handling, tests, UI trimming and ordering, self-contained evidence file, unverified phone links, scope listing.

### Round 2 remediation (amended to `074f0de`)

R2-M1 the Expo send and receipt POST now pairs the package `ProxyAgent` with upstream `dispatcherFetch`, tested through a loopback CONNECT stub (`scripts/rakazo-expo.mjs`); R2-M2 the node also rejects a guest hostname that is a parent of any trusted domain; R2-M3 the web proxy overwrites `X-Forwarded-For` with `CF-Connecting-IP` or the socket peer. Lows: a missing `bot-domains.json` now reads "Rakazo domain policy not provisioned (Phase 6)"; deny rules use the normalised path while upstream receives the original URL; a stray blank line was removed and the digests refreshed.

### Validation (all on `db-xps-02`)

- Round 1 final tree: `mise run check` passed (151.53 s), `mise run deny` passed, `cargo xtask itest recipe-rakazo --dry-run` passed (eight runtime tests).
- Round 2 final tree: `mise run check` passed (79.85 s), `mise run deny` passed, `node --test scripts/rakazo.test.mjs` 3 passed, `test_runtime.py` 8 passed, `test_configure.py` 3 passed, `cargo test -p veg-node --lib bot` 2 passed.
- Opus round 3 reran: `cargo test -p veg-node -p veg-hub --locked --offline` and the Python, Node and UI (38) suites, all passing.
- Not run: Docker image build, upstream typecheck, Incus, Cloudflare or phone checks.
