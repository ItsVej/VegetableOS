# Spike: Cloudflare OAuth for `veg cloudflare setup` (#VOBP1T20)

- **Date:** 2026-10-29. Research from public Cloudflare documentation by a Claude Sonnet research agent; no sign-in,
  no account, no client or token was created.
- **Question:** can a CLI get Cloudflare API access through third-party OAuth (Authorization Code with S256 PKCE and a
  loopback redirect) with permission to manage a Cloudflare Tunnel, edit DNS in one zone, and manage Access
  applications and policies?
- **Verdict:** partial. The mechanism fits a CLI, but the required scopes could not be confirmed.
- **Founder decision:** token now, OAuth later. Decision 41 and the #VOBP1T20 plan text are amended to match.

## Confirmed (Cloudflare sources)

- **Self-managed OAuth clients** launched on 2026-06-03 for all plans
  ([changelog](https://developers.cloudflare.com/changelog/post/2026-06-03-public-oauth-clients/),
  [overview](https://developers.cloudflare.com/fundamentals/oauth/)). A client is created in an account and starts
  private: only members of that account can authorise it. Making it public needs a name, logo, URL and DNS TXT domain
  verification, and is permanent.
- **CLI flow:** Authorization Code with PKCE, `S256`, and no client secret for native clients. No device flow.
  Endpoints are under `dash.cloudflare.com/oauth2/`
  ([integrate](https://developers.cloudflare.com/fundamentals/oauth/integrate-with-cloudflare/)).
- **Scopes** are fixed when the client is created and mirror API-token permission names. The catalogue is
  `GET /client/v4/oauth/scopes`, which needs authentication
  ([reference](https://developers.cloudflare.com/api/resources/iam/subresources/oauth_scopes/)).
- **Revocation:** the user's profile, "Manage OAuth authorizations"
  ([authorizing](https://developers.cloudflare.com/fundamentals/oauth/authorizing-an-application/)).
- **Token templates:** the dashboard accepts a pre-filled `permissionGroupKeys` link for user tokens
  ([template](https://developers.cloudflare.com/fundamentals/api/how-to/account-owned-token-template/)). Documented keys
  include `dns`, `zone`, `access` and `access_acct`; no Tunnel key is listed, and expiry cannot be pre-filled, so the
  owner adds Tunnel, the zone restriction and an expiry in the form.
- **Permissions needed** ([reference](https://developers.cloudflare.com/fundamentals/api/reference/permissions/)):
  Account: Cloudflare Tunnel Edit; Account: Access: Apps and Policies Edit; Account: Access: Organizations, Identity
  Providers, and Groups Read; Zone: DNS Edit and Zone: Zone Read, restricted to the one zone.
- **Token check:** `GET /user/tokens/verify` returns `status` (`active`, `disabled`, `expired`) and `expires_on`
  ([reference](https://developers.cloudflare.com/api/resources/user/subresources/tokens/methods/verify/)). It applies to
  user-owned tokens.
- **Hardware key:** Access "independent MFA" is enforced by Cloudflare, not the identity provider. Organisation,
  application and policy settings take `mfa_config.allowed_authenticators`, which accepts `security_key`
  ([independent MFA](https://developers.cloudflare.com/cloudflare-one/access-controls/access-settings/independent-mfa/)).

## Not confirmed

- No public page lists OAuth scope IDs for Tunnel, Access applications and policies, or zone-scoped DNS edit. One
  third-party report (2026-10-15) saw 397 scopes and confirmed only `zone.read`; another lists `dns.read` and
  `dns.write`.
- Third-party reports, not Cloudflare docs: access tokens last 3600 s, refresh tokens need `offline_access` and
  rotate, and `/user/tokens/verify` rejects OAuth tokens.
- Whether independent MFA needs a particular plan, and how to detect enforceability before applying it.

## Consequences for #VOBP1T20

1. Build the pasted-token path: open the template link, accept the token in a hidden prompt, verify it is active with a
   near expiry, hold it in memory only, and end with the revoke link.
2. Require the hardware key through Access independent MFA with `allowed_authenticators = ["security_key"]`. If the
   account rejects that configuration, stop with an error instead of relaxing the policy.
3. During the founder-present dry run, list the account's OAuth scopes. If Tunnel, Access and DNS edit exist, add an
   OAuth path in a follow-up task, using a client registered in the owner's own account.
