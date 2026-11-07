# #VOBP9T106 — Antigravity callback consent metadata

Branch `vob/p9/t106-google-callback`, base
`1e252fa1fcf4a2c88aec7aba72f2a5b46a47df23`. PR [#107](https://github.com/ItsVej/VegetableOS/pull/107); reviewed source
`1d24b08b4c9157244f365a25738dfd9511cd51ff`, issuer follow-up `fbfe2ed8`.
Parent implementation: GPT-6.1 Sol.

## Report and reproduction

The owner sees "Sign-in unavailable. Check the hub and try again." immediately
after pasting the Antigravity localhost callback. The UI clears the input before
the POST and maps the callback API error to that message. The hub maps the node's
`callback refused` error to its generic login-unavailable error. The live daemon
was healthy (TasksMax64, no restarts/failures, 16 current tasks), so the earlier
startup task-cap fault does not explain this failure.

The callback validator accepted only code/state. Google's first-party
[code-flow example](https://developers.google.com/identity/oauth2/web/guides/use-code-model)
also includes scope, authuser, prompt and hd. The pinned CLIProxyAPI callback
parser extracts code/state and ignores that metadata. A synthetic equivalent
callback is rejected by the real Rust callback function before it writes stdin.
No actual owner URL/code was captured, inspected, logged or stored. An optional
question asks only whether those parameter names occur; a response is pending.
The user's active flow was not cancelled or restarted for diagnostics.

Red command on db-xps-02, repository `/home/lode/.t3/projects/vegetableos`:
`cargo test -p veg-node model_login::callback_prompts_deliver_stdin_once_and_verify_success -- --nocapture`.
Log `/tmp/vegetableos-t106-callback-red.log`: 1 failed, unwrap of callback Err.
The plain callbacks preceding the metadata fixture passed in the same test.

## Fix and boundaries

Allow only the four documented Google metadata fields and the standard OAuth issuer metadata (`iss`), only for Antigravity. Continue
to require exact localhost54545/oauth-callback, matching live owner/session nonce,
unique nonempty code/state, no fragment, no other parameter and single-use
stdin delivery. Claude retains its original narrow code/state schema. The child
must still print its exact success marker, exit successfully and pass the host
store verification before the UI reports verified. No passkey/envelope or
credential policy change is involved.

Regression uses real piped fake children and the actual callback/worker path.
Both plain and Google-shaped URLs work with the bare/prompt-concatenated markers;
all refusals happen before a subsequent valid callback verifies. This catches
accidental stdin consumption on invalid requests as well as weakened matching.
`cargo test -p veg-node model_login:: -- --nocapture` passed all seven tests in
0.09s; `/tmp/vegetableos-t106-callback-green.log`.
Full gate and independent Opus review pending.

## Deployment acceptance

Live Google token exchange, subscription entitlement and a model turn remain
owner acceptance. Deployment must preserve any active consent flow: check the
shared login lock before replacing/restarting its daemon or rebooting. The
owner may retry a still-valid URL containing only code/state as a temporary
workaround; no authentication value should be pasted into chat.


## Independent review and issuer follow-up

Both axes reviewed immutable commit
`1d24b08b4c9157244f365a25738dfd9511cd51ff`, base `1e252fa1`.
Invocation: T3 Code `delegate_task`, provider `claudeAgent`, model
`claude-opus-5-5`, `options: {effort: high}`; read-only, no checkout changes,
remote actions or child agents. Skills: `code-review` Spec or Standards/smell
criteria respectively, and `ponytail` full. No shell CLI invocation is claimed.

Spec returned **"CLEAN REVIEW"**, with no blockers. It traced UI, hub, node and
pinned upstream parsing, owner/nonce/code/origin/single-use gates, sibling Claude
behavior and the real-child regression. It correctly left live owner URL shape,
whitespace handling and token exchange unverified.

Standards returned **"not clean yet. There is one blocker"**: add `iss`, a
standard OAuth issuer response field that could still cause the same rejection.
Its conclusion explicitly makes the review clean after that key, fixture and
record are updated and the full gate passes. The parent made that small fix
without commissioning another review.

The parent found primary confirmation stronger than the review's third-party
citation: Google's [discovery document](https://accounts.google.com/.well-known/openid-configuration)
advertises `authorization_response_iss_parameter_supported: true` and issuer
`https://accounts.google.com`. [RFC 9207](https://www.rfc-editor.org/rfc/rfc9207.html)
defines that response parameter. The pinned child ignores it, like the other
consent metadata; this adapter does not claim to implement RFC 9207 issuer
validation. The selected provider, fixed exchange endpoint, callback path and
live owner nonce remain bound. No model grant is widened.

The original complete gate passed, exit 0, 151.38 s, all 329 UI tests:
`/tmp/vegetableos-t106-check-r2.log`. The final gate including `iss` is running:
`/tmp/vegetableos-t106-check-final.log`. No final gate pass or live authentication
success is claimed until its result is observed.


## Final validation and delivery

The issuer follow-up is commit
`fbfe2ed82d06d45b5c2ef90d42accd5b09330abd`. The final full gate including
that fix passed, exit 0, 122.17 s, all 329 UI tests:
`/tmp/vegetableos-t106-check-final.log`. The small Standards condition is met:
`iss` is allowlisted, included in the real-child fixture, supported by primary
Google discovery metadata and documented here. Final source-delivery verdict:
**CLEAN REVIEW**. The Spec axis independently returned that verdict above;
Standards explicitly made it conditional on these edits and the passing gate.
No new independent recheck is claimed for the one-key follow-up.

The ProBook isolated task `/home/lode/Projects/_agent-work/vegetableos/T106-callback`
builds the exact veg-node-only runtime delta on the original T104 Docker compiler
and dependency stage. Other source code, compiler, lockfile and build flags are
unchanged. Built source `fbfe2ed8`; executable SHA-256
`96ab38c42f36e39f1683a3b38bf040859ee80e3daf16d329b95bc20a9f2a5f2e`.
The vendor CLI is never executed on the host.

A synthetic daemon comparison runs the actual old and fixed release executables
inside a disposable container with no network, fake CLI and fake prepare/finish
helper. The old daemon refuses the Google callback; the fixed daemon accepts it,
reaches verified through its success/exit/finish gates, refuses unknown metadata
and refuses replay. No real provider session, URL, code or credential is used.
Log `/home/lode/.cache/vob-t106-deploy/daemon-smoke.log`.

The temporary service hotfix uses a root-owned executable and an ExecStart-only
unit drop-in, preserving the complete existing sandbox and finite TasksMax.
It must acquire the shared login lock before service replacement, so it cannot
interrupt owner consent. Deployment/PR metadata are completed before handoff.
The base OS and signed beta.5 media stay at their published digest; the service
hotfix is separately identified by this reviewed commit and executable checksum.


Deployment uses `/var/lib/vegetableos/model-login-runtime/veg-node-t106`, a
root-owned directory outside the daemon's writable credential-store paths.
Only ExecStart is overridden; ProtectSystem=strict keeps that runtime path
read-only inside the service. The original OS executable stays available for
rollback. Exact override and executable hashes are retained in the local
operational record and below; remove only the owned override when an image containing
this source is deployed. The PR is squash merged to retain one delivered task
commit.


## Verified live hotfix (#VOBP9T107 provenance correction)

T106 merged in PR #107 as `cb3e54b40fb29137cdef431a2395ba15fffa054f`.
The initial artifact checksum in this record was mistakenly a Docker container
ID. The pre-install checksum check rejected it before any service replacement.
The executable then matched the builder's checksum file independently on the
ProBook, db-xps-02 and the hub: `96ab38c42f36e39f1683a3b38bf040859ee80e3daf16d329b95bc20a9f2a5f2e`.
This corrects provenance only; the reviewed and tested executable did not change.

The hotfix is active on `veg-hub-01`, using the exact runtime path
above. Installed root-owned ExecStart-only drop-in:
`/etc/systemd/system/vegetableos-model-login.service.d/90-t106-callback.conf`,
SHA-256 `ac71413cc98e63429d9c6c18c6ab09dea2935089b2030ac57be8787db3fb99ac`.
The deployment script acquired the shared login flock before stopping the idle
daemon and held it through startup verification. These are deploy-script checks,
not independently established by the retained service-property output. No active
consent was interrupted.
The live RPC returned idle for a synthetic unrelated owner; no provider sign-in
was started by the verification. TasksMax64, MemoryMax128MiB,
ProtectSystem=strict, NoNewPrivileges=yes and an empty capability set remain.
The runtime directory is outside the service's writable paths. No workspace
restart or OS reboot was required, and no live Google code/token was inspected.

Operational logs and artifact manifest are retained under
`/home/lode/.cache/vob-t106-deploy` on db-xps-02. The signed beta.5 OS/media
remain byte-for-byte unchanged; this separately identified service override
must be removed by exact ownership hash when an image containing T106 is
installed. The original `/usr/bin/veg-node` provides service rollback.
Live owner token exchange and entitlement remain unverified.
