# Owner UI v0

Build with `pnpm --filter ui build`. The hub serves the immutable build directory at
`/usr/share/vegetableos/ui` on its owner listener only; the image build copies it
there. API routes retain their own session middleware. Public shell assets convey
no authority. The service worker caches only the public shell and fingerprinted
assets; owner API responses are never cached. The build fingerprints the worker
cache from the entry HTML so deployments update the offline shell.

RP ID and origin come from `location.hostname` and `location.origin` at runtime.
The generic image contains no fleet hostname. Both browser and node require the
exact HTTPS origin/hostname; the node is the authority.

Bootstrap registration remains root-local; sign-in uses POST /auth/start and /auth/finish.
The passkey panel accepts trusted node/server-issued `publicKey` options and emits
standard credential JSON for the issuing verifier. Registration responses must go
back to `veg-node approve register-finish` before the node's 120-second timeout.
The sign-in button obtains a server-issued 48-byte challenge and submits the
assertion for verification against the pinned owner key. The hub requires a verified
Access JWT for every network request and issues a host-only HttpOnly session cookie
(renewed on use for 12 hours, at most 7 days) for API calls. Neither identity nor sign-in can approve operations. No session secret belongs in
JavaScript or browser storage. Import the pinned credential's public base64url ID
for operation signing. This public identifier is retained in localStorage
(`veg-public-credential-id`), never a session token or private key; additional nodes use the same public pin.

Regenerate API types using `pnpm --filter ui generate`. Typecheck and build check
that generated types are current. TypeScript 5.9 is scoped to this package because
openapi-typescript needs the compiler API unavailable in the native TS7 CLI.
Queue and pending-operation types come from OpenAPI; canonical operations are also
runtime-checked at the signing boundary. Shared Rust/browser digest vectors include
UTF-8 ordering and the node's thaw epoch in `parameters.epoch`.

The native frost dialog needs no injected styles or scroll-lock library. The owner
listener sends CSP with Trusted Types enforcement, COOP, Permissions-Policy and
HSTS (`max-age=31536000`). HSTS does not depend on Cloudflare configuration; its
edge HSTS setting has not been verified here. Public-key credential get/create are
self-only and unrelated listed browser capabilities are disabled.

## Browser harness

`pnpm --filter ui browser` builds the UI and drives the Chromium already on the machine
(`CANOPY_CHROMIUM` overrides the path) through every main screen at phone and desktop width, in
light and dark. Each screen gets a screenshot and an axe-core run in the real browser, where
contrast and layout can be judged. Nothing is downloaded.

By default the suite starts `e2e/fixture-server.ts`: the built shell behind the hub's own
security headers, read from `crates/veg-hub/src/static.rs`, plus an invented owner API typed
against `src/lib/api.gen.ts`. Each test gets its own garden in a named scenario (`normal`,
`empty`, `attention`, `stale`, `many`, `signed-out`, `unclaimed`, `hung`, `unreachable`) and can
change it while the page is open. `pnpm --filter ui browser:serve` serves the same garden for a
person: open `/__fixture/use/attention` to pick a scenario.

| Variable | Meaning |
| --- | --- |
| `CANOPY_BASE_URL` | Drive a real hub instead of the fixture. Scenario tests skip; the `real hub` tests run. |
| `CANOPY_STORAGE_STATE` | Playwright storage-state file holding the owner session for that hub. It is an owner credential: keep it outside the repository and delete it afterwards. |
| `CANOPY_INSECURE_TLS=1` | Accept a bench hub's private certificate. |
| `CANOPY_EVIDENCE` | Where screenshots, axe findings and traces go. Default `test-results/`. |
| `CANOPY_STAGE` | Sub-folder for this run, such as `before` or `after`. Default `current`. |

Passkey ceremonies need the exact HTTPS origin, so the fixture never signs in for you. Keep
evidence outside the tracked tree.

Against a real hub, run the built suite directly so it does not rebuild first:

```sh
CANOPY_BASE_URL=https://vegos.example.com CANOPY_INSECURE_TLS=1 \
  CANOPY_STORAGE_STATE="$XDG_RUNTIME_DIR/canopy-owner.json" \
  pnpm --filter ui exec playwright test screens
```

Every scenario test skips itself, and one walk remains. It reads which machines and workspaces
the hub has, opens each screen that needs no chosen state (the main screens, one machine's
sheet, one workspace's tabs) and presses nothing. Any request that would change the hub is
stopped in the browser before it leaves, and the test fails if one was attempted.

## Founder phone evidence (pending)

The parent review record must record the date, phone/browser, exact HTTPS origin
and RP ID, and result of these steps after P4T6 integration:

1. Begin first-node registration at the trusted console; import creation options,
   register on the phone and finish at the console within 120 seconds.
2. Sign in using server-issued options and verify the response on the server.
3. Import the public credential ID. Prepare a thaw and a template edit, review all
   canonical fields and digest, approve with UV and confirm node acceptance.
4. Confirm an altered digest refuses before a passkey prompt, expired operations
   fail, and replayed approvals fail at the node.
5. Cancel a frost dialog, then confirm per-bed and garden-wide frost. Confirm thaw
   needs a fresh assertion and revoked tokens stay revoked.
6. Install the PWA, disconnect and reopen: only the shell works; no cached owner
   data or approval result appears. Check keyboard focus, zoom and mobile layout.

Hardware-backed passkeys, Access and live Incus containment remain bench/manual
checks; component software tests do not establish this evidence.
