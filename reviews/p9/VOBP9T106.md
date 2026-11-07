# #VOBP9T106 — Antigravity callback consent metadata

Branch `vob/p9/t106-google-callback`, base
`1e252fa1fcf4a2c88aec7aba72f2a5b46a47df23`. PR/reviewed commit pending.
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

Allow only the four documented metadata fields, only for Antigravity. Continue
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
