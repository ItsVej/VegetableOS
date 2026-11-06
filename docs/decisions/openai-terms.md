# ChatGPT subscription through CLIProxyAPI

Decision: #VOBP3T3, founder decision of 2026-10-31. Checked anonymously on
2026-10-31; no account login, OAuth grant or inference was performed.

## Terms evidence and accepted risk

The [Europe Terms of Use](https://openai.com/policies/eu-terms-of-use/), updated
January 16, 2026, apply to EEA residents (including Belgium). Under “Registration
and access”: “You may not share your account credentials or make your account
available to anyone else”. Under “Using our Services” they prohibit
“Automatically or programmatically extracting data or Output”. That section also
restricts reverse engineering and bypassing rate limits or protective measures.
The [non-European Terms of Use](https://openai.com/policies/terms-of-use/), effective
January 1, 2026, contain corresponding restrictions under the same headings.
Neither page expressly grants permission for this subscription proxy deployment.

The [Service Terms](https://openai.com/policies/service-terms/), updated October
16, 2026, §1(a), require API use according to the applicable documentation.
They do not establish blanket permission to repackage a consumer subscription
through an unofficial proxy. All three pages above were readable; no conclusion
is inferred from inaccessible pages.

**Subscription proxying remains unclear and carries account suspension,
revocation, compatibility and terms-compliance risk.** Working OAuth code and an
MIT licence do not establish OpenAI's permission. The founder explicitly accepts
that risk and keeps CLIProxyAPI. This is a recorded engineering decision, not a
claim of legal approval. Do not share the account or evade provider limits.

The founder also removes the old metered-key fallback. The broker's only upstream
is the founder's ChatGPT subscription on the host. If unavailable, models pause.
`metered` remains a host-config vocabulary value but cannot contact any upstream.
There is no automatic route switching. This is decision 47 in
`research/council/beta-conclusion.md`, which amends the fallback language there.

## Sanctioned alternative

OpenAI's official [Sign in with ChatGPT](https://developers.openai.com/siwc) is the
sanctioned alternative if the founder switches. The founder identifies its launch
as DevDay, September 29, 2026; the fetched overview does not independently state
that launch date. Its [open-source app flow](https://developers.openai.com/siwc/token-sharing-open-source)
documents consent for eligible Responses API requests using the user's ChatGPT
plan, dynamic client registration and stable host IDs. The
[self-hosted VM guide](https://developers.openai.com/siwc/token-sharing-open-source/self-hosted-vms)
documents local OAuth and protected session transfer. A future integration must
adapt those requirements to VegetableOS: credentials remain on the trusted host,
never in a workspace guest. This task deliberately keeps CLIProxyAPI's Codex
device flow; it does not claim that flow is the sanctioned SIWC integration.

## Deployment and login

See [the deployment runbook](../../deploy/cliproxyapi/README.md) for provenance,
pinning, headless owner login and explicit enablement. Only Codex OAuth files are
accepted. Decision 57 supersedes this provider restriction: supported provider credentials
stay on the hub, never in guests. T70 implements the initial multi-provider route.
