# VOBP9T111 — OpenCode Go selection and provider errors

PR [#112](https://github.com/ItsVej/VegetableOS/pull/112); verify the created number before merge. Branch `vob/p9/t111-opencode-go-routing`, base `480c5496`.

The owner configured OpenCode Go but a Big Pickle conversation showed “models
paused: subscription unavailable”. Read-only inspection confirmed the root hub
store has a Go key and CLIProxyAPI serves 32 Go aliases. The selected model was
`opencode/big-pickle`, the independent Console/free route, which CLIProxyAPI
reported in a quota cooldown. A real native GLM-5.3-Flash Go request succeeded
before changes, using only the guest capability; no key was copied to the guest.

The launcher previously chose Console first even when Go was available. It now
prefers a served Go model for the initial default, uses native GLM-5.3-Flash when
available and otherwise a deterministic served Go entry. Explicit model choices
remain untouched. Big Pickle is labelled Free; no alias or credential is changed
and no model/subscription fallback is added.

The broker previously turned 400 into 502 and quota/auth errors into generic 503.
It now preserves 4xx/5xx status with a safe standard HTTP reason. It still hides
private upstream error bodies/headers and refuses redirects. Existing auth-failure
accounting and all envelope, token, credential and transport guards are unchanged.
The UI correctly says to restart the OpenCode provider in T3, since its shared
server retains startup configuration across new conversation threads.

Evidence on db-xps-02 in `/home/lode/.cache/vob-t111`:

- `default-red.log`: expected Go, got Console/free Big Pickle.
- `status-red.log`: expected upstream 400, got 502.
- Python launcher regression passes, including free-only and preferred-Go cases.
- Broker integration tests pass, including 400/401/403/429/500/503 status and
  private-body suppression. No external provider requests are made by the tests.
- `live-go-before.log`: native pinned OpenCode 2.2.5 Go GLM-5.3-Flash returned OK,
  exit 0. Provider credentials remain on the hub. Big Pickle remains quota blocked;
  no cooldown was cleared or quota bypass attempted.

Full gate: `mise run check` passed, exit 0 in 117.53 s, including 329 UI
and 114 script tests (`check-final2.log`). An earlier concurrent build run hit a
5 s workspace-page test timeout; its focused rerun passed 11/11, followed by
the successful complete gate. Release node/broker build passed in 70 s.

Independent Opus review examined staged tree
`0f1b46848386e69d3076930d1b8e2507938e2126` over base
`480c5496dce33336c4675d4909f49143ea44aaf9`. Only these record/plan details
changed afterwards. Invocation: T3 `delegate_task`, title `T111 Opus review`,
role `review`, mode `wait`, target `claudeAgent`, model `claude-opus-5-5`,
options `{effort: "high"}`. Brief: review both Standards and Spec read-only;
load `code-review` criteria and `ponytail` full; no children, remote operations,
secrets or writes. Review task ends `d6402259-2ae0-484d-9745-3eb7f0d13955`.

> CLEAN REVIEW: no blockers on either axis.

The reviewer confirmed deterministic Go selection, free-only compatibility,
unchanged explicit choices, closed error responses and preserved accounting.
Its gate-pending condition is satisfied by the final full gate above.
Nonblocking observations: upstream 401/403 intentionally retain their status,
with the safe body identifying CLIProxyAPI; transport failures retain their
existing generic message; free-only fallback is now alphabetical if Big Pickle
is absent. Record spacing was corrected. No runtime follow-up was required.

Live rollout follows merge; artifact and rollback evidence is retained in the
local operational record `/home/lode/.cache/vob-t111-deploy/deployment.json`.
Big Pickle quota availability remains controlled by its upstream provider.
