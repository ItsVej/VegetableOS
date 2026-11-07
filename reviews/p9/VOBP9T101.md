# #VOBP9T101 — Provider callback sign-in result

Branch: `vob/p9/t101-provider-login`; base `3bbf542512485402baf3337e0c5fe8c0ce1de7ef`.
The delivery PR is filed from this task branch. Implementer: GPT-6.1 Sol in T3 Code.

## Problem and resolution

The owner pasted the Claude localhost callback URL and the page reported failed
sign-in even though CLIProxyAPI had stored the account. The pinned CLIProxyAPI
v8.0.48 prompt uses `fmt.Print` without a newline. With piped stdin, the following
SDK success line is appended to that prompt; the worker's exact bare-line match
therefore missed it. Antigravity uses the same manual-prompt mechanism.

The worker now also accepts each provider's exact prompt-plus-success line and
Antigravity's bare command success variant. Existing bare markers remain valid.
It still requires successful child exit and host credential-store validation;
callback owner, nonce, path, query, single-use, deadline and generation guards
are unchanged. Output stays bounded and is never logged or persisted.

Upstream evidence:

- [Prompt implementation](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/internal/cmd/login_prompt.go).
- [Claude SDK flow](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/auth/claude.go).
- [Antigravity SDK flow](https://github.com/router-for-me/CLIProxyAPI/blob/v8.0.48/sdk/auth/antigravity.go).

## Validation

Host: `db-xps-02`; checkout `/home/lode/.t3/projects/vegetableos`.

- Reproduced the Claude bug before the fix using the real prompt/read/success
  output shape: expected verified, observed failed.
- `cargo test -p veg-node --locked model_login:: -- --test-threads=1`: seven tests
  pass. The callback test exercises Claude and Antigravity, prompted and bare
  markers, callback stdin delivery and single use. Negative cases reject arbitrary
  prefixes and mixed-provider prompt/marker combinations. Existing exit-failure,
  store-failure, expiry and stale-generation checks remain.
- `mise run check`: exit 0, 121.15 seconds, including 327 UI tests. Log:
  `/tmp/vegetableos-t101-check-final.log`.
- An earlier concurrent focused run hit the existing account-lock test race;
  the serial focused run and full gate passed. No production lock changes were made.
- Live hub probe reached the Claude authorization URL through the real service.
  Only state and URL-presence booleans were emitted; OAuth URLs/codes and credentials
  were not printed. Account metadata showed a newly saved Claude entry. The existing
  preflight check passed; `veg-model-login finish` restored readiness without
  starting the adapter or changing passkey-protected model-route grants. No repeated
  consent was requested. The parser change itself still needs image deployment.

## Independent Opus review

T3 Code `delegate_task`, provider `claudeAgent`, model `claude-opus-5-5`,
`options={effort:high}`, role review, async. Skills: `code-review` (separate
Standards and Spec axes) and `ponytail` full. These are the T3 equivalents of the
repository's CLI Opus review invocation; no shell Claude command was run.

Both reviewers inspected the uncommitted `model_login.rs` diff (+87/-19) against
base/HEAD `3bbf5425`. The committed implementation is that exact reviewed diff.

Round 1: both axes blocked the Claude-only change because Antigravity shares the
same defect. Added Antigravity handling and parameterized callback cases, restored
bare Claude coverage and added mixed-provider negatives.

Round 2 verdicts: Standards **CLEAN REVIEW**; Spec **CLEAN REVIEW**. No blockers.
Accepted nonblocking notes: marker matching remains shared across provider types,
as before; exact upstream prompt text must be reviewed on CLIProxyAPI upgrades;
Antigravity's command-level exclamation-mark variant is redundant with its SDK
success output but safe. Reviewers did not independently run the final gate.
