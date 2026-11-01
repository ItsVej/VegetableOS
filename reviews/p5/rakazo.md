# #VOBP5T3 — Rakazo evidence

Implementation evidence, **not a clean independent review**. Parent owns Opus
review and founder recording. No push, PR, external write, phone test or guest
publication was performed on db-xps-02.

## Local evidence checklist

- [x] Required upstream licence declarations, strict verifier and schema parity.
- [x] Decision 52 retains repository Apache-compatible dependency gates.
- [x] v0.3.5 source archive and local payloads pinned by SHA-256; local app build
  emits its content digest; Node base and PostgreSQL use image digests.
- [x] Catalog ports, credential type and sole egress addition `exp.host:443`
  require a change set. No approval boolean or free-install escape.
- [x] Hub owner API and generated OpenAPI/client expose status and request.
  Node stores a bounded durable request with manifest/configuration bytes;
  one to sixteen agent roles and delegation edges are validated.
- [x] Canopy install/team-change request, add/remove agents, roles, delegation,
  status and local public-URL QR; UI tests cover two-agent request and QR.
- [x] Compose renderer: 4-vCPU/8-GiB request; read-only API/worker/web;
  unprivileged, capability drops, no host networking or Docker socket,
  CPU/memory/PID limits, internal database network, only web port published.
- [x] Task token supplied by private file/stdin, absent from Compose/Incus
  environment config. Fixed OpenAI-compatible broker route, private endpoint
  flags on API and worker. No provider account credentials.
- [x] Source transformation removes skill-write tools and rejects API/tool
  mutation methods. Empty approved skills catalog. MCP stdio, integrations,
  public model discovery and analytics disabled in rendered configuration.
- [x] Guest web server serves the phone HTML and copy script on the guest origin.
- [x] Publication preflight checks live Compose flags and HTTP 400 JSON code REGISTRATION_CLOSED
  for sign-up; unsafe/unavailable startup refuses. It cannot publish DNS.
- [x] `cargo xtask itest recipe-rakazo --dry-run` exercises local restrictions
  and reports live requirements. Live invocation refuses the missing Phase 6
  executor; there is no claim of `IT recipe rakazo` live success.

## Blocking dependency and implementation limits

**Phase 6 approved-change-set execution is absent from the assigned base.**
This is the installation dependency, not an owner permission prompt. Consequently
requests cannot yet apply Docker daemon/network changes, launch/migrate/seed
Rakazo, reconcile desired agents into its database or publish the guest route.
This task does not implement that executor or widen the Phase 5 envelope.
The rendered daemon override names only the reserved web address; host nftables
must enforce that limit in the future executor. The manifest remains refused by
`free_payload`, including when its egress is already granted.

**Live integration suite implementation is incomplete:** the xtask entrypoint
and local preflight exist, but automated live catalog installation, synthetic
broker delegation, direct-socket negative controls and egress packet capture
still need the approved execution adapter and actual bench harness. Static
checks do not establish these properties. The local source-build flow is not
an image build validation and its generated application has not been executed.
No compiled upstream typecheck or full transitive dependency/image licence audit
has run. Component declarations are disclosure, not a complete audit.

## ProBook and owner live items — PENDING

- [ ] Owner-approved install from catalog in a persistent 4-vCPU/8-GiB VM.
- [ ] Migrations, private owner password/OIDC bootstrap and stable agent
  reconciliation wired to the future node-approved request executor.
- [ ] Two persistent agents configured only in Canopy delegate a task through
  a synthetic broker, with an observed completion (not a mocked UI request).
- [ ] Capture with direct sockets denied: only broker plus proxied
  `exp.host:443`; LAN/node/tunnel/other VM/host sockets fail with controls.
- [ ] Live signup refusal before publication; API/worker private flags,
  stdio disabled and skill-write tools absent in the built running app.
- [ ] Real separately registered guest domain and constrained host web forward.
- [ ] Owner creates and verifies exact-host WAF and rate-limit resources;
  `deploy/cloudflared/guest.yml` comments are not deployed Cloudflare resources.
- [ ] Phone scans public URL, opens served page, copies origin into stock app,
  then signs in using password/OIDC. Expo push disclosed.
- [ ] **One-scan QR session pairing: PENDING FOR FOUNDER.** Stock app has no
  supported session-transfer protocol in this pin. Accepted URL-only fallback
  carries no secret and has no authentication expiry; it does not sign in.
- [ ] Independent clean Opus/security review; no approval claimed here.

## Validation

On db-xps-02 the round-1 remediation tests cover exact signup classification,
random identities and verified cleanup, web-only mounts, fail-closed source
patch markers under Python -O, fixed headless broker routing and explicit Expo
proxy dispatch. Node tests cover 150 superseding edits with one current revision,
idempotency, byte-preserving dollar strings, oversize and symlink rejection,
and RP/Access/fleet domain containment. Hub tests cover bot route classification
and all owner routes' rejection of bearer/node identities without a session.
UI tests cover canonical hostnames, request bodies and local URL QR.
A real local systemd 262 user transient service round-tripped
`Budget $$5 and ${X}` with `--expand-environment=no` (exit 0).
Image checks already require systemd >=257; the switch needs >=254.
Upstream skill exports and their original types are preserved; the indexed tool
access now uses an explicit non-null assertion inside the bounded loop.
Full upstream typecheck/build remains a bench item.
App Store/APK links are explicitly unverified.
Repository gates establish local consistency only. They do not close the live
items or the executor/harness/licence-audit implementation limits above.

## Round 1 remediation

- H1: Publication accepts exactly HTTP 400 JSON code REGISTRATION_CLOSED; classifier and mocked live-response tests reject 2xx, other 403, redirects and malformed bodies.
- H2: Random per-run email/password; every 2xx deletes the probe user via private PostgreSQL, verifies zero rows and records cleanup; ambiguous failures latch publication off. Tests cover uniqueness, deletion SQL, verification failure, records and the latch.
- M1: Node request control loads the enrolled RP and trusted Access/fleet domains; missing policy or equal/descendant guest domains fail. Domain containment tests pass.
- M2: All hub systemd-run control calls disable environment expansion, including prepare-template; real systemd 262 preserved dollar strings, and the revision test preserves those strings in the stored configuration.
- M3: Web mounts only public pages, origin-only JSON and launcher code; Compose tests assert its exact mounts and preparation tests check the origin file contains no secret.
- M4: Pinned model selection, pinned-run check, connected-model validation and executor guards accept only the fixed broker model without stored credentials; Phase 6 must set agent/helper model fields as documented. Pinned-source tests execute selection, pin and validation functions with no stored credential and check the executor guard; live headless execution remains unverified.
- M5: Both Expo fetch paths use an explicit Undici ProxyAgent to 10.231.0.1:4750; pinned-source tests check the patch. Live proxy capture remains pending.
- M6: One transactional SQLite slot supersedes prior configurations with monotonic revisions; identical retry retains revision. Tests cover 150 edits without queue exhaustion, sole current status, oversize, symlinks and invalid configuration. Phase 6 must reject stale revisions under the node operation lock.
- M7: Explicit raises replace assertions; all patch targets require markers. Tests remove each source-file marker and invoke Python -O, requiring failure.
- Low/typecheck: Bounded indexed tool access is non-null asserted, and the skill catalog keeps upstream exports/types while returning no entries. Full upstream typecheck remains unrun.
- Low/proxy: Decoded normalised paths drive the deny regex; spoofed Forwarded/X-Forwarded-For are removed. Executed web-handler tests verify both; README documents the wider MCP private-endpoint flag scope.
- Low/tests: Publication has policy/success/redirect/cleanup tests; bot GET/POST classification and the existing all-owner-route session-denial test cover hub authorization; UI hostname tests cover malformed labels and IPs.
- Low/UI: Delegation targets trim whitespace, Approvals precedes Rakazo, and status presents revision/hostname/agent count and pending state.
- Low/evidence: This record contains the evidence and limitations directly, with no temporary-file dependency.
- Low/phone: App Store/APK links are labelled unverified in the generated page and README; no upstream verification or phone pass is claimed.
- Low/scope: The PR handoff includes node/hub/UI, manifest/schema, licence decision and Codex pin scope inherited from this task, plus the remediation dependency declaration; no delegates were started.

Gate evidence on db-xps-02: `mise run check` passed (exit 0, 121.57 s),
including all Rust suites, 38 UI tests, 91 install-config tests, 16 configurator
tests, 15 script tests, build, typecheck, lint, licence and link gates.
`mise run deny` passed (exit 0; advisories/bans/licenses/sources all OK).
`cargo xtask itest recipe-rakazo --dry-run` passed with eight Python runtime
tests. Final web-handler tests additionally preserve encoded query parameters.
Existing duplicate dependency warnings and the broken issue symlink warning
remain; neither is a new gate failure. No Docker image build, upstream complete
typecheck, Incus execution, real Cloudflare publication or phone test was run.
