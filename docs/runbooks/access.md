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
after a failed run; do not enable the tunnel until setup and owner checks pass.

## Configure

- [ ] Run `veg cloudflare setup --zone lodekennes.com --ui-hostname vegos.lodekennes.com --ssh-hostname vegos-ssh.lodekennes.com --owner-email OWNER_EMAIL --hub-out hub.toml`.
      Paste the short-lived token at the hidden prompt, never into argv or environment.
- [ ] Confirm setup reads back exactly one owner allow policy per app, a
      15-minute session and security-key-only Access MFA; no bypass or service tokens.
      Revoke the setup token using the printed link.
- [ ] Import this new hub block during personalisation. Existing SSH-only hub
      blocks remain readable; the node API stays available and all owner requests
      return 503 until owner Access is configured. Rerunning setup
      with `--force` rotates tunnel credentials; update installed credentials as well.
- [ ] First boot writes root-owned `/etc/vegetableos/owner-access.json` from the
      block's `cloudflare.owner_access` settings and renders
      `/etc/cloudflared/config.yml` from the fleet template. It leaves the tunnel
      disabled until the owner acknowledges the exact rendered configuration.
      For an existing installation, use a trusted local root console to install
      the same public JSON settings (hostname, team, audience, email), render the
      fleet template by rerunning veg-node init --hub with the new tunnel and SSH audience, and update its
      tunnel-scoped credentials. No account API token belongs on the hub.
- [ ] Inspect ingress: PWA only to `http://127.0.0.1:9080`, SSH to the existing
      jump host, final 404. The UI RP ID is the configured exact hostname;
      origin is `https://` plus that hostname. Neither is baked into the image.
- [ ] Bootstrap the passkey on the first node using
      [owner authorisation](../owner-authorisation.md). Return the browser's
      registration response through the trusted root console. The hub uses that
      same local pin and counter store, outside snapshots. Additional nodes import
      the public pin; they do not register a different key.
- [ ] Check both Access applications remotely, then at the hub's root console run:

```sh
install -o root -g root -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED
systemctl restart vegetableos-hub.service
systemctl enable --now vegetableos-cloudflared.service
ss -ltn # Owner listener must be 127.0.0.1:9080, never a LAN address.
```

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

- [ ] On a phone outside the LAN, open `https://vegos.lodekennes.com` in a fresh
      browser. Record the Access prompt before any PWA response; wrong identity
      must fail, and the owner must complete security-key MFA.
- [ ] Use **Sign in with passkey**. Inspect server options: challenge decodes to
      48 bytes, exact RP hostname, UV required. Record successful sign-in and a
      cookie named `__Host-veg-owner`, Secure, HttpOnly, SameSite=Strict,
      Path=/, Max-Age=300, with no Domain attribute.
- [ ] Confirm owner reads fail without that cookie, after five minutes, and with
      a different Access identity. Reload/restart requires another passkey sign-in.
- [ ] Prepare a harmless test operation. Confirm its separate 32-byte digest
      assertion verifies on the node against the same pin and exact origin.
      Access and sign-in alone must leave the pending operation unapplied.
- [ ] Capture this redacted curl transcript, including response status/headers:

```sh
# From outside the LAN: expect an Access login redirect/denial, never UI/API data.
curl -sS -D - -o /dev/null https://vegos.lodekennes.com/
curl -sS -D - -o /dev/null https://vegos.lodekennes.com/owner/status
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
an accepted beta risk. Rakazo's separate guest domain is outside this ingress.
