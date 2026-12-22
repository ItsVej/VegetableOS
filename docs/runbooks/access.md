# Owner remote access

Run setup on the owner's computer, never in a guest or on an appliance.
Setup is the single Cloudflare writer. It already creates and verifies both
applications and both DNS records; this task retains those ownership checks.
No browser configurator, installer or daemon calls the management API.

After all remote read-backs pass, setup checkpoints beside `--hub-out` as
`<hub-out>.resume` (mode 0600, atomically written; choose a persistent directory
outside `/tmp` and `/var/tmp`). If the external Access check or local output write
fails, it keeps the tunnel, both applications and owner policies, and both DNS
records. Rerun the same command with a fresh short-lived token: setup re-reads
all saved IDs and repeats the security checks before verification and publication.
Changed options or remote state are refused. `--force` resumes a pending rotation;
it does not start another one. Add `--restart` with the original options to
restore/delete the saved changes and start fresh. If cleanup fails, retry
`--restart` or reconcile the named objects in the dashboard before deleting the
resume file. Early failures and security read-back mismatches during creation
still roll back.

The resume file contains the locally generated tunnel credential so the resumed
`hub.toml` works; setup does not rely on retrieving credentials for a locally
managed tunnel. Treat it as a secret, like `hub.toml`. It never contains the
setup API token. Owned secret buffers are zeroized as in normal setup (parser
and transport temporaries cannot be guaranteed erased). The resume file is
removed after both local outputs are published. Revoke each setup token even
after a failed run; the tunnel activates only after setup verification passes.

## Configure

Run `veg iso personalize` on the owner's computer. It runs Cloudflare
setup inline when no hub block is supplied, reads policies back and verifies both
unauthenticated redirects to the exact team. The hub automatically activates its
tunnel only when the generated config matches the verified SHA-256. Any later
byte change invalidates its acknowledgement. See [hub bootstrap](hub-bootstrap.md).

## First login

Open the dashboard URL, enter the emailed Cloudflare code, then enter your
setup code and choose **Create your passkey**. Touch ID and passkey managers
such as 1Password work. Canopy signs in automatically after registration.
When a pin already exists, Canopy shows only **Sign in with your passkey**.


The hub fetches only the team's HTTPS signing certificates, with redirects off,
a ten-second timeout and a 1 MiB limit. It caches them for their max-age (at most
one hour; five minutes when absent). Expired-cache fetch failure denies access.
An unknown signing key triggers a refetch at most once per minute (including failed
attempts), then fails closed if still unknown. JWT clocks allow 60 seconds for
not-before and 30 seconds for expiry. Owner email matching ignores ASCII case.

## Founder evidence checklist

Do these live checks on the deployed fleet; repository mocks do not prove them.
Keep a redacted transcript and screenshots with the phase gate evidence.
Never save Access JWTs, cookies, tunnel secrets or setup tokens in evidence.

- [ ] On a phone outside the LAN, open `https://vegos.example.com` in a fresh
      browser. Record the Access prompt before any PWA response; wrong identity
      must fail, and the owner must complete email-code login.
- [ ] Use **Sign in with passkey**. Inspect server options: challenge decodes to
      48 bytes, exact RP hostname, UV required. Record successful sign-in and a
      cookie named `__Host-veg-owner`, Secure, HttpOnly, SameSite=Strict,
      Path=/, Max-Age=604800, with no Domain attribute.
- [ ] Confirm owner reads fail without that cookie, after 12 idle hours or 7 days
      from sign-in, and with a different Access identity. A hub restart requires
      another passkey sign-in; a page reload keeps the session.
- [ ] Prepare a harmless test operation. Confirm its separate 32-byte digest
      assertion verifies on the node against the same pin and exact origin.
      Access and sign-in alone must leave the pending operation unapplied.
- [ ] Capture this redacted curl transcript, including response status/headers:

```sh
# From outside the LAN: expect an Access login redirect/denial, never UI/API data.
curl -sS -D - -o /dev/null https://vegos.example.com/
curl -sS -D - -o /dev/null https://vegos.example.com/owner/status
# At the trusted hub console: no Access header, expect HTTP 403 on all three.
curl -i http://127.0.0.1:9080/
curl -i http://127.0.0.1:9080/owner/status
curl -i -X POST http://127.0.0.1:9080/auth/start
# Forging the header must also fail.
curl -i -H 'Cf-Access-Jwt-Assertion: forged' http://127.0.0.1:9080/owner/status
```

There is no HTTP root fallback or owner-session file. Recover at a trusted local
root console; local node recovery remains governed by decision 49. Access proves
the person, never an approval. Cloudflare and the hub can misrepresent the UI,
an accepted beta risk.

## Existing installations and legacy blocks

For an existing SSH-only installation, rerun owner-side setup with `--force`,
install the same public owner JSON (hostname, team, audience, email) as
`/etc/vegetableos/owner-access.json` at a trusted root console, update the
installed tunnel credentials, and rerun `veg-node init --hub` with the new tunnel
and SSH audience to render ingress. No account API token belongs on the hub.
Pre-T16 blocks lack setup verification: rerun setup and personalise with the new
verified block, or inspect both Access applications and test both remote redirects
and wrong-identity denial, then acknowledge the exact rendered bytes manually:

```sh
install -o root -g root -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED
systemctl restart vegetableos-hub.service
systemctl enable --now vegetableos-cloudflared.service
ss -ltn # Owner listener must be 127.0.0.1:9080, never a LAN address.
```

Adding the account-wide email-code provider also makes that login method available
to other self-hosted Access apps without `allowed_idps`; review their policies.
Setup never PUTs the organization or touches the App Launcher. Existing shared
org MFA and launcher policies stay unchanged; remove them manually if unused.
Rerunning converges only the two VegetableOS apps to owner email only, OTP IdP,
30-day (`720h`) sessions and `mfa_config.mfa_disabled=true`, with no policy MFA override.

### Cloudflare endpoint evidence (2026-11-02)

The founder’s live calls with Apps and Policies Edit plus Organizations, Identity
Providers, and Groups Edit returned `auth.forbidden` on app-scoped and reusable
policy writes. Full `PUT /accounts/{account}/access/apps/{app}` succeeded with
inline policies, including clearing policy MFA. Setup uses app POST/PUT, not
separate policy endpoints. It preserves the full app body except server-owned
`id`, `aud`, `created_at`, `updated_at`, `uid` (and timestamp aliases), and includes
policy `id`, `name`, `decision`, `include`, `exclude`, `require`,
`session_duration`, `precedence`; desired owner policies omit `mfa_config`.
Incomplete inline responses fail closed.

The [application update API](https://developers.cloudflare.com/api/resources/zero_trust/subresources/access/subresources/applications/methods/update/)
documents inline policies and `mfa_disabled`; the
[MFA guide](https://developers.cloudflare.com/cloudflare-one/access-controls/policies/mfa-requirements/)
documents application overrides of global MFA. Docs describe policy endpoints,
but the live permission failure is why setup avoids them.

An org PUT previously required the full object minus `created_at`, `updated_at`,
`has_migrated_private_apps` and null-valued `service_token_inactivity`. This design
needs no org PUT, so that writer was removed.

The token template has only five required rows: Tunnel Edit, Apps and Policies
Edit, Organizations/Identity Providers/Groups Edit (OTP creation and team read),
DNS Edit and Zone Read. No account settings or launcher-only permissions are
needed. Scope it to the selected account and zone and revoke it after setup.

## Workspace remote access & supported desktop clients

Workspaces run inside isolated virtual machines on your hardware. They are operated using supported desktop clients (such as T3 Code or terminal OpenSSH) from your preparation computer, not inside the mobile browser window.

### SSH configuration
To configure access to a workspace on your preparation computer:
```bash
# Safe automatic configuration (appends or updates Host veg-workspace-<name> in ~/.ssh/config):
veg workspace ssh-config <workspace-name> --write

# Connect via standard SSH:
ssh veg-workspace-<workspace-name>

# To remove configuration when finished:
veg workspace ssh-config <workspace-name> --uninstall
```

Strict host key checking is always enforced; the tooling will never set `StrictHostKeyChecking=no` or `/dev/null` known hosts.

### Official T3 Code documentation
- [T3 Code Installation Guide](https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md)
- [T3 Code Remote Access Guide](https://github.com/pingdotgg/t3code/blob/main/docs/user/remote-access.md)
- [T3 Code Release v0.1.6](https://github.com/pingdotgg/t3code/releases/tag/v0.1.6)

### Device roles: Phone vs Preparation Computer
- **Phones / Mobile Devices**: Supported for the Canopy Progressive Web App (PWA). Use your phone to create workspaces, monitor hardware and build metrics, and cryptographically sign passkey approvals.
- **Preparation Computer**: A supported desktop computer (Linux or macOS) with OpenSSH and T3 Code installed, used for interactive coding sessions and terminal access to workspace environments. On macOS, `veg` cannot write install sticks; use Linux or the in-browser configurator for that.


## Root-console recovery fallback

This is for a fleet that has no passkey yet. If you had one and lost it, run
[`veg owner recover`](../owner-authorisation.md#i-lost-my-passkey).

If the setup code is lost, expired or locked, register the first passkey from the
hub's console instead: follow [console registration](../owner-authorisation.md)
(`veg-node approve register-start vegos.example.com https://vegos.example.com --first-node > options.json` from the physical console if an optional console password was configured, or `veg owner register-start vegos.example.com https://vegos.example.com` via SSH using your owner key if password was skipped; then
import into the PWA recovery bridge on the origin, create the passkey, and return
`registration.json` to `veg-node approve register-finish registration.json` or `veg owner register-finish registration.json`).

Note that direct physical console login requires that a console password was configured during media preparation. Root password login is disabled by default (decision 55); if the console password was skipped during personalisation, the `owner` account has no password and physical monitor/keyboard login is locked, leaving SSH with the owner key as the sole local recovery mechanism.

The bootstrap hash and expiry live in root-only
`/var/lib/vegetableos/owner-bootstrap.json` (0600). The bootstrap service
removes this file and exits successfully after an owner is pinned. It can
restart after failures without write access to `/etc/vegetableos`.

The bootstrap code is shown once at personalise, never saved as plaintext.
The root node approval process checks its hash and expiry; the Access-protected
hub route only relays requests and grants no session. It consumes the code when
the owner pin commits. A correct code can replace an interrupted ceremony; only
the latest ceremony is live and must finish within 120 seconds. Only incorrect
code attempts increment the persistent 5-attempt lockout budget across reboots;
valid ceremony starts do not consume attempts. If cancelled or interrupted,
the ceremony can be retried with the same code. Five incorrect attempts
lock the path until console recovery (deliberately stricter than a timed window);
reboot alone cannot reset attempts. If lost, expired or locked, use the PWA's
"Lost your setup code? -> Use root console recovery" bridge and
[console registration](../owner-authorisation.md). A pinned owner closes this path;
only root can open it again, for [a lost passkey](../owner-authorisation.md#i-lost-my-passkey). Bearer and fleet MCP credentials cannot use it.

An attacker who compromises only the owner's email inbox can pass Access OTP
and exhaust the five incorrect code attempts. This denies automatic
setup but grants no owner authority: the attacker still lacks the setup code
and passkey. Decision 53 accepts this lockout denial of service; use the root
console registration fallback to recover. Rebooting does not reset attempts.
