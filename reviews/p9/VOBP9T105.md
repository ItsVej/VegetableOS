# #VOBP9T105 — Provider sign-in startup thread headroom

PR [#105](https://github.com/ItsVej/VegetableOS/pull/105).
Branch `vob/p9/t105-antigravity-sign-in`, base
`4f549bf441c00b46d28d8d005710a27aebe319f6`.
Parent: GPT-6.1 Sol. PR and independent review pending.

## Report and reproduced cause

The owner reported Antigravity showing “Sign-in failed. Start again.” immediately
after starting sign-in, before any callback. This differs from T101's successful
callback-output parsing bug.

On `veg-hub-01` (`192.168.1.89`), the sign-in service was active with two idle
threads, `TasksMax=16`, 40 recorded cgroup PID denials and no memory/OOM events.
A separate pinned-CLI startup with a private empty account store succeeded,
which ruled out a persistent provider URL/config problem. A first real service
attempt succeeded too. Repeating the actual daemon start/poll/cancel flow then
reproduced **state=failed, url_available=false, pid_denials=20** on its first
attempt. The service's main/timer/worker and preparation helpers share the cap
with the Go provider CLI. The undersized cap can starve Go startup threads.

Only `TasksMax` was changed live with:

```sh
sudo systemctl set-property --runtime vegetableos-model-login.service TasksMax=64
```

The same real service loop then passed **12/12**, each returning waiting with a
Google URL and callback state, and **zero new PID denials**. OAuth URLs/codes
were inspected only in memory as booleans and were never printed or saved.
Every diagnostic session was cancelled; no consent or credential was supplied.
The initial runtime-only fix was followed by the persistent drop-in recorded
below. The next image carries the same permanent unit change. No active owner sign-in was cancelled by the diagnostic: a busy
start aborts without cancellation, and cancellation is owner/session scoped.

## Minimal change and verification

Raise the finite service cap from 16 to 64 with an explanatory unit comment.
All other sandbox properties, memory cap, credentials, owner/generation binding,
callback nonce validation and passkey model-route behavior remain unchanged.

The opt-in `deploy/cliproxyapi/probe-login-startup.py` is the reproducible live
feedback loop. On a hub with the sign-in service running, invoke as root:

```sh
sudo python3 /var/tmp/vob-login-check/probe-login-startup.py --attempts 12
```

It starts and cancels Antigravity login and reports only state/booleans/PID counts.
Preparation stops `cliproxyapi.service` and clears its ready marker. Cancellation
does not recreate the marker or restart the adapter. Models remain unavailable
until sign-in completes and the route is activated. Use this probe only during
sign-in troubleshooting with no other sign-in in progress. It never enables or
edits a model route. Hubs have no source checkout: copy the probe to a private
operator task directory first and invoke that absolute path with sudo.
The original comparison used the equivalent inline Python over root
SSH from `db-xps-02`; no credentials were copied between machines.

No test mirrors the single unit integer. The real daemon/CLI startup loop is
the regression signal. Full local gate and independent Opus review pending.

## Limits

Owner Google consent/callback completion, subscription entitlement and a real
model turn remain unverified. The initial property was runtime-only. A persistent 64-task override is now
active, so the fix survives reboot while the next image is being prepared. The unrelated Muse work
is preserved uncommitted in the main project checkout on `vob/p9/t104-muse`.


## Independent review and parent corrections

Both axes reviewed base `4f549bf4` against immutable tree
`95264bd69501da02a189b21b97177fefe9943514`, through T3 Code `delegate_task`,
provider `claudeAgent`, model `claude-opus-5-5`, `options: {effort: high}`.
Skills: `code-review` assigned axis (Standards with smell baseline), `ponytail`
full, read-only with no child agents. No shell CLI invocation is claimed.

- Spec: **"CLEAN REVIEW"**, no blockers. Independently traced the shared
  Rust/Go cgroup, EOF/failure path, finite cap and unchanged authorization.
- Standards: **"not clean yet"**, one documentation blocker: “pauses” suggested
  the adapter resumes automatically. The parent corrected the probe and record
  to explicitly say that preparation stops the service and removes ready, and
  cancellation does not restore either. No new independent Standards verdict is
  claimed for this wording correction; its sole blocker is resolved directly.
- Parent corrected the appliance usage example, simplified the random owner
  identifier without changing its size/entropy, and clarified inactive/busy
  service recovery in the fixed probe error message.
- Declined the optional integer-only test: the real startup loop is the
  functional regression signal, while the unchanged sandbox properties remain
  covered by existing image unit checks.

Observed on the hub after the live hotfix and 12/12 check: **16 logical CPUs**,
`TasksMax=64`, cgroup **pids.peak=17**, denial count still **60** (40 prior + 20
from the reproduced failure). The measured peak exceeds the former cap of 16.

Adapter lifecycle state was checked: it was **inactive before** our real daemon
diagnostics; the owner's failed attempt had already run preparation. After the
diagnostics it was **inactive**, and `ready` was **absent**. No route or model grant
was changed by the fix or probe. A completed owner sign-in recreates ready;
model-route activation still requires the existing owner passkey flow. A successful
sign-in and a real Google model turn are not claimed here.

The first full gate passed, exit 0, 194.44 s:
`CARGO_TARGET_DIR=/home/lode/.t3/projects/vegetableos/target mise run check`,
`/tmp/vegetableos-t105-check.log`. The final metadata and source head will be
recorded before merge.


## Persistent live deployment

After fixing the documentation blocker, the exact reviewed 64-task setting was
made persistent with `systemctl set-property vegetableos-model-login.service
TasksMax=64`. No service restart or owner sign-in interruption was needed.
Observed `TasksMax=64`, with the generated drop-in:

`/etc/systemd/system.control/vegetableos-model-login.service.d/50-TasksMax.conf`

SHA-256: `a2c77612cd9f67eed8cfffd02531077cd1f55dabbd20f17ea43c6cc755875757`.
That path did not exist before this task. It should be removed only after a
new image's own unit has `TasksMax=64`, and only if this exact file remains
unchanged. Until then it preserves the fix across reboots. The user was told
that startup passed 12/12 and could retry; successful consent was not claimed.


## Final source validation

The final full gate at committed source
`eeceb7e8f7e63c668473befe62f182859019f5d7` passed, exit 0, 117.00 s,
all 329 UI tests: `/tmp/vegetableos-t105-check-final.log`.
This includes the corrected lifecycle wording, probe owner-id simplification
and clearer inactive/busy error. Subsequent changes complete review metadata
only. Final independent Spec verdict: **CLEAN REVIEW**. The Standards review's
sole documentation blocker has been corrected by the parent; its original
verdict and resolution are recorded above without claiming a new review.


PR #105 is squash-merged to retain one delivered commit for this task.
