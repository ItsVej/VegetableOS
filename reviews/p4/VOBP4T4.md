# #VOBP4T4: Canopy PWA v0 review record

Implementation on db-xps-02, Linux x86_64, in the assigned checkout only.
Restacked `2ff284b` onto revised hub API `b4c111d` without conflicts.
This records remediation and local evidence, not a clean independent review.
The round 1 review is reproduced below; a fresh independent review belongs to the parent.

## Round 2 remediation

This section addresses the round 2 independent review of `cd7a5d6` on
`b4c111d`. It records implementation evidence, not a clean independent review;
the parent's fresh review remains required.

- M-new: removed the pasted-challenge sign-in button and assertion flow. The
  passkey panel states that server-issued sign-in arrives with the tunnel in
  #VOBP4T6. Registration rebuilds an explicit allowlist of creation fields,
  including every nested object; pasted extensions and unknown properties are
  dropped. RP stays exact, user verification is required, timeout is fixed and
  attestation is `none`. Tests check the exact options passed to `create`, reject
  sign-in-shaped pasted options without either ceremony, and guard all UI source
  files against assertion entry points outside `signOperation` and its sole
  approval-screen caller. A component test exercises the real signing helper and
  proves `get` receives the browser-computed operation digest only after approval.
- L-new-1: kind, node, target and parameter keys escape every character outside
  printable ASCII. Values additionally escape non-ASCII spaces (U+00A0,
  U+2000–200A, U+202F, U+205F, U+3000), Hangul fillers (U+115F, U+1160,
  U+3164, U+FFA0), braille blank U+2800, variation selectors (U+FE00–FE0F,
  U+E0100–E01EF) and combining marks. All escaped text triggers the warning badge.
  Class-specific component tests cover visible escapes, warnings and unchanged
  digests; ordinary Unicode values remain readable. Canonical signing bytes and
  the shared Rust digest fixture are unchanged.
- L-new-2: expiry retains raw Unix seconds and adds local date/time plus remaining
  minutes, refreshed every second and clamped to zero after expiry. A clock-driven
  test covers the local timestamp, countdown and expiry. Signing still rechecks
  the original absolute expiry immediately before requesting an assertion.
- Optional static-handler nit: unchanged as requested.

Round 2 validation ran only in this checkout on db-xps-02 (Linux x86_64).
No SSH, real credentials, pushes, PRs, external writes or delegated reviews.

- `mise run install`: passed, frozen lockfile.
- `pnpm --filter ./apps/ui test`: passed, 21 tests in 5 files.
- `mise run check`: passed (full gate). The first attempt caught Biome's
  misleading-character-class lint on explicit variation-selector ranges; using
  Unicode mark classification for those ranges fixed it, and the full rerun passed.
- `mise run deny`: passed; existing duplicate/unused-allowance warnings only.
- `cargo test -p veg-hub --locked`: passed, 15 tests.
- `git diff --check`: passed.

Logs: `/tmp/vob-t4-r2-{install,ui,check,deny,hub}.log`.
The founder's phone passkey flow and server-issued sign-in remain pending #VOBP4T6;
image/static deployment and Incus owner-plane integration still require the
ProBook bench. No new real-browser/phone or deployed Cloudflare header evidence
was collected in this remediation. Round 1 production CSP evidence remains as
recorded below.

## Round 1 remediation

- Revision: regenerated OpenAPI types; queue and pending operations use generated
  schemas, removing the nonexistent assistant field. Canonical fields still undergo
  runtime validation before signing. Thaw's epoch is exactly the node's string in
  `parameters.epoch`, covered by a shared fixture in
  `crates/veg-common/fixtures/operation-digests.json`. Rust authz tests and UI tests
  read that same fixture (restore, UTF-8 ordering, thaw epoch).
- Revision: one owner-router composition function resets the API fallback before
  merging the shell fallback. Known API handlers retain session checks; unknown
  `/owner` paths are denied by the shell dispatcher. The merged-router test
  deliberately supplies an explicit API fallback to prove composition cannot panic,
  and covers authenticated API calls, unauthenticated denial, unknown owner paths,
  assets, SPA navigation and security headers.
- M1: runtime `location.hostname` / `location.origin`; HTTPS required. The generic
  build contains no fleet hostname; exact pin enforcement remains node-local.
- M2: canonical text renders Unicode controls, format characters, line/paragraph
  separators and all requested bidi/invisible ranges as visible escapes, with a
  warning badge. The original bytes alone feed the digest. Tests include bidi,
  zero-width, BOM, controls and the unassigned U+2065 in the requested range.
- M3: replaced the panic modal with native `dialog`, eliminating injected scroll
  locking styles. Production build tested with the exact Rust CSP and equivalent
  headers on loopback, with synthetic API data. First headless run caught worker
  registration requiring TrustedScriptURL. Added the `veg-worker` Trusted Types
  policy accepting only `/sw.js`; CSP permits only this policy, without a default
  policy or unsafe-inline. Final run has zero CSP reports or console/page errors.
- M4: localStorage retains only the public credential ID (`veg-public-credential-id`).
  Private keys and session secrets are never stored. Storage failure falls back to
  the current in-memory value. Remount test proves the ID is restored.
- L5: Home owns an enduring live status region with delivery and untrusted node
  result. Test approves, removes the queue card on refetch and still sees the result.
- L6: display the computed SHA-256; the initial hub digest is labelled unverified.
  Mismatches are visible and refused before credentials or relay.
- L7: consistent Frost/frost copy; native modal focuses Cancel, restores trigger
  on cancel, and moves focus to an enabled status region during confirmation.
- L8: solid white on #8c2020, including hover. Browser-computed contrast 8.9646:1
  (AA minimum 4.5:1). Same destructive colors in both themes.
- L9: COOP same-origin, explicit Permissions-Policy denying listed unrelated
  capabilities and permitting publickey-credentials-get/create only for self,
  CSP Trusted Types enforcement, HSTS max-age=31536000. HSTS is sent by the hub;
  Cloudflare's own HSTS setting is unverified and not relied on.
- L10: packageManager now contains the npm registry SHA-512 integrity pin. Image
  UI stage uses corepack enable/install, then pinned pnpm. Local `corepack install`
  and `corepack pnpm --version` passed (12.15.0).
- L11: each queue item has an error boundary including row access. Malformed
  rows fail locally while the rest of the owner console remains available.

## Local verification

All commands ran in this checkout on db-xps-02. No SSH, credentials, pushes,
PRs, external writes or independent delegated reviews.

- `mise run install`: passed (frozen lockfile).
- `pnpm --filter ./apps/ui generate`: passed; regenerated types committed.
- `pnpm --filter ./apps/ui test`: 12 tests passed in 4 files.
- `pnpm --filter ./apps/ui build`: passed (production Vite build and worker).
- `cargo test -p veg-hub --locked`: 15 tests passed.
- `cargo test -p veg-common --features authz shared_operation_digest_vectors --locked`:
  shared Rust fixture test passed.
- `mise run check`: full gate passed after correcting test paths/imports and
  moving owner_router before the test module for Clippy.
- `mise run deny`: advisories, bans, licences and sources passed; existing
  duplicate/unused-allowance warnings remain non-blocking.
- `corepack install` and `corepack pnpm --version`: passed, 12.15.0.
- `git diff --check`: passed.

Logs: `/tmp/vob-t4-r1-{install,ui,build,hub,vectors,check,deny,csp}.log`.
The headless harness is `/tmp/vob-t4-r1-browser/check.mjs` with Playwright 1.61.1
(Apache-2.0), temporarily installed outside the repository. Command:
`node /tmp/vob-t4-r1-browser/check.mjs`. The preview command is
`node /tmp/vob-t4-r1-browser/server.mjs` and serves production `apps/ui/dist`
with the CSP read directly from Rust. An initial full Chromium launch lacked
libcups; the existing Chromium headless shell ran without system changes.
Shared preview browser also loaded the production shell and was closed afterward.

Final headless evidence: title Canopy · VegetableOS; meaningful owner UI; no
framework overlay; no mobile horizontal overflow; Cancel focused on open;
confirmation leaves focus on its live status; zero CSP events, zero console
messages, zero page errors. Synthetic pending thaw (epoch) and frost result only;
no passkey or session credential was used. Screenshots at 1280x800 and 390x844:

- `/tmp/vob-p4t4-shots-r1/desktop.png`
- `/tmp/vob-p4t4-shots-r1/mobile.png`
- `/tmp/vob-p4t4-shots-r1/panic-mobile.png`
- `/tmp/vob-p4t4-shots-r1/csp-report.json`

## Open evidence

- Pending: founder phone passkey flow on exact HTTPS RP/origin, after P4T6 session
  integration. This UI does not mint owner sessions; API calls fail closed until
  the owner proxy supplies verified authentication.
- Pending: image build, static deployment and Incus owner-plane integration on
  the ProBook dev bench. No remote work or image builds were performed here.
- Completed locally: in-browser CSP check of production build through a
  header-equivalent preview. Actual deployed HTTPS/Cloudflare headers remain a
  deployment check; the local run does not establish that evidence.

## Round 1 review (verbatim)

# #VOBP4T4 independent review: Canopy PWA v0 (`git diff HEAD~1 HEAD`, 2ff284b on 1cd4750)

**Verdict:** not a clean review. I found no Critical or High issues. There are four Medium and several Low findings. The main approval-integrity property holds: the passkey challenge is computed in the browser from the same validated fields the screen shows (`apps/ui/src/lib/approval.ts:36-66`, `passkey.ts:59-65`). The hub-supplied digest is only compared against it, never signed.

**Tests (run on this host, in this worktree):**
- `pnpm --filter ./apps/ui test`: 9 tests in 4 files passed.
- `cargo test -p veg-hub --locked`: 14 tests passed.
- The browser digest vectors match the Rust ones exactly (`approval.test.tsx:74,78` and `static.rs:126,134`).

## Medium

1. **The generic host image is hard-wired to the founder's hostname.** `apps/ui/src/lib/passkey.ts:3-6` falls back to `vegos.lodekennes.com` for both the RP ID and the origin. `image/Containerfile` (the new `ui` stage) passes no `VITE_RP_ID` or `VITE_PWA_ORIGIN`.
   - **Effect:** every image ships the founder's RP. Any other fleet's `checkOrigin()` (`passkey.ts:7-16`) fails, so that fleet can't approve anything. This conflicts with decisions 34–36: the image stays generic, and per-fleet settings live only in `VEGCONFIG`.
   - **Fix:** use `location.hostname` and `location.origin` at runtime, or serve a small per-fleet config file from the hub. The browser-side check adds little security anyway, because the node enforces the exact `rpIdHash` and origin (row 8).

2. **Hidden Unicode characters can make a canonical field look like something else.** The approval screen renders fields as plain React text (`components/approval.tsx:48-66`), which is safe from XSS. But bidirectional overrides (U+202E, U+2066–2069), zero-width characters and other invisible characters display as-is.
   - `serde_json`'s `to_string` (used for the `template` parameter in `veg-node/src/panic.rs:360`) escapes control characters but not these.
   - A template string or target supplied by an assistant or guest could therefore reorder or hide content on screen while the signed bytes differ from what the owner reads. Row 19 explicitly defends against a compromised assistant or guest, so this matters.
   - **Fix:** show invisible characters as visible escapes (for example `\u{202E}`) with a warning badge, and add a test for it.

3. **The CSP was never tested in a real browser with the production build.** The screenshots come from the Vite dev server, not from the hub serving the build with the `CSP` header (`static.rs:14`).
   - Radix `AlertDialog` locks page scrolling through `react-remove-scroll`, which injects a `<style>` element. With `style-src 'self'` and no nonce, the browser blocks it. The likely result is CSP violations in the console and a page that still scrolls behind the panic dialog.
   - **Fix:** serve `dist/` through `veg-hub` (or a header-equivalent preview), check the console for CSP reports, and record the result in the review. If the style is blocked, either accept the loss of scroll locking or add a nonce.

4. **The pinned credential ID is held in memory only.** It lives in React state (`home.tsx:10`, `authentication.tsx:126-132`). After every reload or PWA relaunch, the owner must paste a base64url ID before any approval works (`passkey.ts:58`). That is a real obstacle for the phone flow the plan requires.
   - The ID is public, so storing it in `localStorage` is fine. Alternatively, drop `allowCredentials` and use a discoverable credential, since the node pins the key anyway.

## Low

5. **The approval confirmation is never seen.** `approval.tsx:79` shows "Approval delivered…", but the queue invalidation in `home.tsx:79` immediately unmounts the card. The node's result (for example a thaw report) is also discarded. Lift the success message and result into a status region in `Home`.

6. **The digest shown on screen is the hub's, before it has been checked.** `approval.tsx:66` renders `pending.digest`. Show the browser-computed digest instead, or label the hub's value "claimed by hub" until it is verified.

7. **The panic copy mixes "Freeze" and "Frost".** `panic.tsx:23,28,51` say "Frost …", "Freeze … ?" and "Confirm frost". Row 28 maps panic to "frost", so use one term consistently. Separately, after "Confirm", focus returns to a trigger that is disabled while busy (`panic.tsx:22`), so focus falls back to the page body.

8. **The destructive button's contrast may be below AA.** In `panic-mobile.png`, "Confirm frost" is red text on a pale pink tint (the radix-nova `destructive` variant). It looks below 4.5:1. Measure it, and darken the text or use a solid background if it fails.

9. **Some security headers are missing** from `static.rs:16-33`:
   - `Cross-Origin-Opener-Policy: same-origin`
   - `Permissions-Policy` limiting `publickey-credentials-get` and `publickey-credentials-create` to `self` and disabling everything else
   - `require-trusted-types-for 'script'` in the CSP (React is compatible)
   - HSTS, unless Cloudflare is confirmed to set it

10. **pnpm is fetched without an integrity pin.** The `Containerfile` UI stage runs `npx --yes pnpm@12.15.0`, which downloads pnpm at build time unverified. Prefer corepack with the `packageManager` hash.

11. **A malformed queue row can crash the whole page.** `home.tsx:27` casts unvalidated queue data. A non-string `assistant` value thrown into React has no error boundary, so it blanks the screen. Only a compromised hub could cause this, which is already an accepted risk, but an error boundary around each card is cheap.

## Will need to change with the hub API revision

- **Typed schemas:** `Pending` is hand-written (`lib/api.ts:40`), and the `assistant` field doesn't exist in the hub's response. Switch `rows` and `Pending` to the generated response schemas once they exist.
- **Thaw epoch:** `validateOperation` requires an exact top-level key set and string-only parameters (`approval.ts:8,18`), and the encoder is hand-mirrored. If the epoch is added as a top-level field, the validator, encoder and vectors must change together. Move the shared vectors into `veg-common` and add a thaw-with-epoch vector.
- **Deny-by-default routes:** the static router is merged as the owner router's fallback (`main.rs`, `.merge(r#static::router(...))`). If the revised API router gains its own fallback, axum's `merge` panics at startup. Today `/owner/*` returns 404 only because of a check inside the static handler (`static.rs:49-51`). Add a test of the merged router itself, which no current test covers.
- **Owner session:** the UI sends no `x-veg-owner-session` header, so every owner call returns 403 until #VOBP4T6's proxy exists. The handoff states this; keep it in the PR risks.

## Checked and clean

- **XSS:** there are no `dangerouslySetInnerHTML`, `innerHTML` or browser-storage uses anywhere in `src`. Assistant text, the hub's template listing, error bodies and panic reports are all rendered as text and labelled untrusted.
- **WebAuthn:** the challenge is the 32 raw digest bytes, the RP ID is set exactly, user verification is `required` for approvals, registration and sign-in, and the RP is checked before registration and sign-in.
- **Expiry:** expired operations and expiries beyond 15 minutes are refused. The node issues 300 s, so this is consistent.
- **Static serving:**
  - **Traversal:** encoded paths, `.` and `..` segments, backslashes and NUL are rejected.
  - **Containment:** symlinks are resolved and must stay inside the UI directory.
  - **Content types:** served from an allowlist; anything else gets 404.
  - **Methods:** only GET and HEAD.
  - **SPA fallback:** applies only to extension-less paths outside `/assets/`.
  - **Headers:** `nosniff`, `no-referrer` and `frame-ancestors 'none'` are set.
- **Service worker:** it never handles `/owner*`, non-GET requests or URLs with query strings. Navigation goes to the network first, with the shell as the offline fallback. Hashed assets are cache-first under a cache name tied to the build's `index.html`.
- **shadcn:** `components.json`, the `@/` path aliases in both tsconfig and Vite, and `cn` are present. `Card` and `Button` are used on the approval screen.
- **Garden vocabulary:** it appears only in visible copy. Identifiers, cache names, CSS classes and API paths stay plain. The restore copy keeps invariant 5 ("local disk only").

## Open evidence before merge

These are pending per the handoff and the plan entry:
- the recorded manual passkey flow on the founder's phone;
- the image build and static-asset deployment check on the ProBook dev bench;
- the in-browser CSP check from finding 3.

The review record must note all three.

## Review rounds

- Opus command form: `claude -p "<OPUS template>" --model opus`; skills per the plan's `OPUS(#VOBP4T4; ...)` line: `code-review`, `security-review`, `ui-ux-pro-max`, `design:accessibility-review`; focus: approval-screen integrity, XSS, accessibility.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T4.round1.opus.txt) | NOT CLEAN (4 medium, 7 low) | image hard-wired to the founder's hostname; hidden Unicode could disguise approval fields; production CSP never tested in a browser; pinned credential ID lost on reload |
| Opus 2 | [`round2`](VOBP4T4.round2.opus.txt) | NOT CLEAN (1 medium, 2 low) | the sign-in button would sign any pasted challenge without showing what it signs; some lookalike characters still rendered as-is; expiry shown only as raw seconds |
| Opus 3 | [`round3`](VOBP4T4.round3.opus.txt) | **CLEAN REVIEW** | none; five optional nits (a few blank-looking characters, escape ambiguity, a source-text tripwire test, Approve enabled at zero minutes, blocking file reads) |
| Restack | [`VOBP4-restack-p3t6`](VOBP4-restack-p3t6.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | chain-level review of the restack onto #VOBP3T6; none of its findings name this task |
| Rework | [`VOB-integration-r2`](VOB-integration-r2.opus.txt) | CLEAN REVIEW | chain-level check of the rework; this task's subject unchanged, no finding against it |

**Final verdict: CLEAN REVIEW** (Opus round 3). The later restack onto #VOBP3T6 was reviewed only at chain level (`VOBP4-restack-p3t6`, then `VOB-integration-r2`, CLEAN); neither raised a finding against this task.

## Outstanding evidence

- Founder's phone passkey flow with the server-issued sign-in, on the real HTTPS RP and origin, after #VOBP4T6.
- ProBook image build, static-asset deployment and Incus owner-plane suite.
- Headers on the deployed edge, including any HSTS that Cloudflare adds (the local CSP run on the production build is done and reported no violations).
