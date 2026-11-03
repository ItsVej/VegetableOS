# Bootstrap the hub

Run this on the owner's trusted computer:

```sh
veg iso personalize --fleet --iso generic.iso --device /dev/sdX
```

Answer the questions, open the single token link and paste the short-lived token.
Insert the stick when prompted. Setup writes and verifies it. Cloudflare management
runs only on the owner's computer, never on nodes, guests or a hosted service.
Defaults are `vegos.<zone>` and `vegos-ssh.<zone>`.
Choose the non-root owner username during personalisation. Host SSH uses that
account and privileged commands use `sudo`; `--hub-user` can override the
standalone setup default. Existing nodes use the [owner migration runbook](../owner-user.md).

The token needs these six rows, scoped to the selected account and zone:

- Account: Cloudflare Tunnel Edit.
- Account: Access: Apps and Policies Edit.
- Account: Access: Organizations, Identity Providers, and Groups Edit.
- Account: Access: Service Tokens Edit (for the Assistant's identity).
- Zone: DNS Edit.
- Zone: Zone Read.

The [documented token keys](https://developers.cloudflare.com/fundamentals/api/how-to/account-owned-token-template/)
are `access` and `access_acct`, both `edit`. Tunnel's undocumented `argotunnel` key
was observed to pre-fill on 2026-11-03. Access: Service Tokens has no short key and is
never pre-filled: add that row manually, then check all six rows in the dashboard.
Set token expiry to tomorrow; setup accepts 15 minutes to 48 hours remaining.
Never pass the token in argv or environment. Automation uses `--non-interactive`
and one token line on stdin. Revoke it after setup, including failed runs.

Setup adds an email-code IdP if needed, an exact-owner App Launcher policy and
security-key support for Access MFA. It preserves other IdPs, launcher policies,
authenticators and the global MFA requirement. VegetableOS's two applications
admit only the owner, require `security_key` and use 15-minute sessions. Setup
reads everything back and verifies unauthenticated redirects to the exact team.

## First login

1. Open `https://<team>.cloudflareaccess.com`, sign in with the emailed code, go to Account → MFA devices → Add a security key, and tap your key.
2. Open `https://<ui-hostname>` → enter the code shown at personalise → register your passkey.

## Install and automatic activation

Boot the hub from the stick first. The installer claims its hub block from the
stick. Firstboot uses the same tunnel renderer as setup and compares the actual
config's SHA-256 to setup's verification record. A match writes the byte-identical
`ACCESS-POLICY-VERIFIED` and enables the tunnel. Missing or mismatched verification
leaves it off with a console reason. Later config changes invalidate the acknowledgement.
No Cloudflare API token is carried to the hub.

Installer-created, signature-free workspace partitions carry their PARTUUID in a
private install marker. After boot, the pool oneshot starts Incus, ensures the
pool and admits workspaces. Ambiguous or existing storage remains manual;
failures appear in the console overview without blocking boot.

## Resume and recovery

`veg cloudflare setup` remains available independently. Import an existing block
with `veg iso personalize --config fleet.toml --hub-block hub.toml`. Treat hub blocks,
resume files and media as secrets. A resume file beside the output records the
locally generated tunnel credential, never the setup API token. Rerun with the same
options and a fresh token to resume; `--force` resumes rotation, and `--restart`
abandons the saved managed resources. Additive org changes remain in place.
Rotation invalidates the installed tunnel credential; reinstall or update it
from a trusted local console. Never weaken origin JWT checks to recover access.

## Founder-present dry run

Repository mocks do not prove deployed Access behaviour. From outside the LAN,
verify both hostnames redirect before serving data, wrong identities fail and the
owner completes security-key MFA. Verify passkey registration and node-verified
operation approvals. Keep evidence free of tokens, cookies and tunnel credentials.
Access authentication never approves fleet operations; each node checks the
owner's passkey. Restore covers local disk only, never pushes, messages or spend.
