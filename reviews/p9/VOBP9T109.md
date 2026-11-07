# #VOBP9T109 — Keep connected models available during provider sign-in

- Branch: `vob/p9/t109-provider-signin`.
- Base: `e1eca3a05d985f76d49babe36cbbf9a8a74b9618`.
- PR: [#110](https://github.com/ItsVej/VegetableOS/pull/110).
- Reviewed SHA: `a77558ed98a92c750957822f0e164a1d810e4b92`.
- Independent Opus review: **CLEAN REVIEW**, both Standards and Spec.
- Full gate: PASS, exit 0, 123.82s, 327 UI tests, 112 script tests
  (`/tmp/vegetableos-t109-check-final.log`).
- Three focused shell/image fixture checks: PASS.
- Skills: diagnosing-bugs, ponytail full, code-review, file-pr.

## Problem and scope

After the founder requested automatic subscription models, the shared login
helper still stopped CLIProxyAPI and cleared readiness before every provider
sign-in. Thus adding an account could disconnect every existing model and leave
the connection stopped after cancellation. This is separate from T108's request
forwarding, which is merged and live: native Claude Haiku 5.5 Medium and Gemini
both returned real responses, and all 19 Lode skills were installed and verified.

The shared browser/console helper now checks whether the adapter is active.
An active connection keeps its service, ready marker, key and served configuration.
Preparation does not rewrite active derived config. Finish keeps the existing
store/config checker, including its image-template drift repair. A stopped adapter retains the original
key/config preparation and readiness clearing. Successful finish still validates
the host store before touching readiness. Nothing starts a service, creates a
broker route, changes passkey policy, accepts a callback differently or supplies
credentials to a guest. Initial connection setup still requires the owner passkey.
The UI and opt-in startup probe text describe the distinction accurately.

## Evidence

The actual shell helper runs in a private local fixture with systemctl/checker
stubs. Before the fix the active case fails because readiness disappears. After
it, active prepare/finish preserve configuration and readiness, while inactive
prepare generates config without readiness; finish validates then marks ready.
No start/stop command is issued in either case. Red and green logs:
`/tmp/vegetableos-t109-red.log` and `/tmp/vegetableos-t109-green.log`.

The existing Rust owner/generation/deadline, shared-login lock, callback nonce,
child exit and host-store checks are unchanged. This task changes no Rust code,
provider pin, guest networking, host credential location or initial approval.

## Reviews and deployment

Opus 5.5, high effort, T3 `delegate_task`, provider `claudeAgent`, role `review`,
`mode: wait`, `options: {effort: "high"}`. One independent reviewer covered both
Standards and Spec itself because this shared-helper change is small; no child
agents. It loaded `ponytail` full and the `code-review` criteria, read applicable
CLAUDE.md and review requirements, and ran the 3 focused checks itself: PASS.
Exact diff: `git diff e1eca3a05d985f76d49babe36cbbf9a8a74b9618...a77558ed98a92c750957822f0e164a1d810e4b92`.
Verdict: **CLEAN REVIEW**, no blockers and no scope creep.

Nits resolved locally: create fixture directly under the existing home directory
(no missing `.cache` parent on fresh runners, while keeping temporary data on
this host's home filesystem); match service verbs as words rather than loose
substrings. Focused checks rerun after these test-only changes: PASS.

The pinned upstream CLI may publish an account file that the active adapter
hot-loads before the final checker runs. On this active path a checker failure
does not stop existing serving. The file comes from the pinned host-only CLI
into the root-only store, owner callback checks are unchanged, and restarts still
require the existing preflight. This follows decisions 57/73's owner sign-in and
automatic-model policy; the checker is not a new per-model approval boundary.

Deployment is pending. Live acceptance will start and cancel only a synthetic-owner login,
without completing consent, and verify that adapter/broker availability and the
existing ready/config hashes remain intact. It must not cancel a real owner's
session. T108's binaries and signed beta.5 media remain unchanged.
