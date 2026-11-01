# Web Push

The hub creates `/var/lib/vegetableos-hub/push/vapid.pk8` at first startup, using the
OS cryptographic RNG. The directory is owned by `veg-hub` with mode 0700; both key and subscription
state have mode 0600. Nothing is generated at image build time or placed in an
image. Never print, commit, or copy the private key, subscription endpoints or auth
secrets into logs or guests. Back up the entire push directory as confidential hub
state. Losing/rotating the key requires revoking and re-enrolling browser subscriptions.
Startup fails closed on unsafe permissions. The private hub lock serializes
state access; subscription writes use atomic rename and fsync.

## Owner setup and revocation

1. Open Canopy through its Access-protected exact HTTPS hostname, install the PWA
   on iOS, and sign in with the pinned owner passkey.
2. Select **Enable notifications on this device** and grant browser permission.
   Permission is requested only from this button. The browser subscribes with the
   hub's public VAPID key and sends the subscription to the owner API.
3. **List subscribed devices** lists opaque device identifiers. Revoke any device
   here (including a lost phone). All settings routes require Access plus a valid
   five-minute passkey owner session. Re-enabling explicitly enrolls a revoked device.
   Browser notification permission can also be revoked in browser settings.

`GET /owner/push` returns the public key and opaque device IDs only.
`POST /owner/push` registers `{endpoint, keys: {p256dh, auth}}`, idempotent per endpoint,
with a maximum of 32 devices. `POST /owner/push/revoke` takes `{id}`.
No fleet MCP or guest route can change subscriptions. Push does not grant an owner
session, approve an operation or substitute for node verification of a fresh assertion.
The service worker only opens the item. The owner reviews the canonical action in
Canopy and signs it separately. A lock screen sees only a fixed generic title and a
relative deep link; no node names, parameters, rationale, amounts or credentials.

## Event interface and deterministic urgency

`push::Push::notify(push::Event)` is the host-only producer interface. Run it on a
blocking task, outside the inbox lock. `Event::Approval([u8; 32])` takes the opaque
operation ID, and `Event::Alert(AlertKind, i64)` takes the persisted monitoring alert
ID. Monitoring emits raise and recovery transitions, with persistent active rules
so repeat samples and hub restarts do not repeat alerts. Both transitions use the
same urgency rules. After committing a transition, the hub drops the monitoring
mutex before sending. The payload links to `/#alert-<positive integer ID>` and the
monitoring UI renders that exact anchor. Approval cards render
`approvals-<operation ID hex>` anchors. Alert history is retained for seven days;
older or pruned items may require opening the monitoring overview.

| Event | Delivery |
| --- | --- |
| Pending approval needing a passkey | Immediate |
| Pool at least 80%, memory pressure, node offline, stuck VM | Immediate |
| Spend near ceiling | One generic digest at 08:00 UTC |

Outages first observed in the first five minutes after the hub opens its monitoring
store suppress both `node_offline` and the matching `node_recovered` push, even
when recovery arrives later. The hub may have been down while the node stayed up.
Both transitions remain in monitoring history. Outages observed before restart or
at/after the five-minute boundary retain normal delivery; other alerts and approvals
are unaffected. A real node outage starting during this grace period is also silent.

The hub checks the digest every minute. The pending flag and next scheduled time
survive restart; a missed morning sends on the first subsequent tick. Multiple spend
warnings coalesce into one link to the monitoring view. There is no model-based
routing until Phase 9. Notifications affect attention only, never authorization.
Immediate delivery is best effort; failure does not remove the canonical item. TTL
is one hour. There is no automatic retry for failed sends; the app remains the source
of truth. Digest flags are consumed before sending to avoid repeat lock-screen alerts
after crashes. Failed delivery may therefore lose a notification, not the action.

## Transport and dependencies

Encryption implements RFC 8291/8188 single-record aes128gcm with the existing
current P-256 dependency and `ring` HKDF-SHA256/AES-128-GCM primitives. Encryption
and decryption are checked against the published RFC 8291 example. `web-push`
requires an unapproved MPL dependency and `web-push-native` pulls a vulnerable
older P-256 dependency, so neither is used. VAPID uses the existing `ring` ES256 signer,
with a one-hour JWT, audience equal to the exact push-service origin, and the Canopy HTTPS origin as the `sub` claim. The hub derives it from the
validated `hostname` in `/etc/vegetableos/owner-access.json`, written by
`veg cloudflare setup`. An unset subject refuses signing and sending; there is no
placeholder fallback. Apple validates the VAPID subject, so verify iOS delivery
first during the real-phone test. RFC 8030 POST requests use the existing
rustls-backed `ureq`, ten-second global timeout, and zero redirects. Immediate requests send `Urgency: high`; the digest sends `Urgency: normal`.
The POST uses the validated URL serialization. No endpoint, provider response or
cryptographic error content is logged. A fixed `push delivery failed` line and an
owner-visible `deliveryFailures` counter (since hub startup) record failed devices.
Invalid stored subscriptions and 404/410 responses prune that device and continue
with the others; other transport failures retain subscriptions for future events.
A busy settings request returns 503 and the UI asks the owner to retry. No new licensing exception is introduced.

Subscriptions permit only HTTPS on port 443, with no userinfo or fragment. Allowed
hosts are exactly `fcm.googleapis.com`, `updates.push.services.mozilla.com`,
`web.push.apple.com`, and a single alphanumeric/hyphen label followed by
`.notify.windows.com`. No arbitrary HTTPS hosts, IP literals, other ports, suffix
lookalikes or redirects are allowed. These cover Chrome, Firefox, Safari and Windows
push; unknown/new provider origins fail closed pending a reviewed allowlist update.
Hub DNS/TLS and the public push provider remain trusted transport dependencies.
The PWA never connects to push origins through fetch; its CSP stays `connect-src 'self'`.

## Validation and device evidence

Rust tests cover the published RFC 8291 ciphertext vector, randomized encryption,
VAPID JWT subject/audience/expiry and this signer's signatures verified independently
by OpenSSL (the RFC 8292 example only checks verification, not our signer), local
mock-service transport headers, redirects, failures and pruning, persisted keys and subscriptions,
unsafe key permissions, revocation, endpoint rejection, minimal payloads, urgency,
digest coalescing and owner-session authorization. Service-worker tests execute the
actual deployed JavaScript, including hostile links and sender text.

A real phone test is still required: check iOS delivery first, enable after sign-in, enqueue a pending approval,
receive and tap the notification, sign in again if expired, inspect the canonical
operation, then verify a fresh passkey is required. Revoke that phone and confirm
subsequent pushes stop. Record browser/OS versions and timestamp with the phase gate.
Do not record endpoint URLs, keys, auth secrets or operation contents as evidence.
No Incus changes or VM integration tests are required by this task.
