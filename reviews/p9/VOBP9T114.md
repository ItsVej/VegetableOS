# VOBP9T114 — Native account routing

PR [#115](https://github.com/ItsVej/VegetableOS/pull/115), branch
`vob/p9/t114-session-affinity`, base/HEAD at review
`17ed026d1d5acccac11361f2f075f5cc99c87dcb`. Verify the created PR number before merge. User requested affinity by default and UI
configuration. Decision 76 records this extension of native CLIProxyAPI policy.

Defaults: affinity enabled, parent-account inheritance enabled, retention 60
minutes, rebind-on quota/access failures. Owner preferences are strictly typed,
root-only, persisted separately from credentials, and override the immutable
template including explicit false. Existing login daemon and shared account lock
serialize updates. The owner-only API stays hub-local; no remote-node relay or
passkey, new model grant, provider credential, or custom selector is added.

The existing checker writes the validated derived config to its current inode;
CLIProxyAPI's own watcher applies it. No workspace restart is needed. Inactive
adapters retain preferences for the next connection. The broker forwards only
specific native session/parent headers, retaining host credential injection and
original bodies. These IDs are routing hints, never authorization.

Tests cover defaults, saved false values, regeneration, unsafe stores and invalid
preferences, owner action validation, UI save behavior and real broker HTTP
header forwarding alongside host-key replacement. Source validation and review
are complete; live rollout is pending; cache improvements and cross-account failover cannot be claimed
without live multi-account traffic. Evidence: `/home/lode/.cache/vob-t114`.


Independent review: T3 `delegate_task`, title `T114 Opus account routing review`,
role `review`, mode `wait`, target provider `claudeAgent`, model
`claude-opus-5-5`, options `{effort: "high"}`. This replaces the local CLI
invocation with the same named Opus model through the project harness. The brief
requested read-only Standards and Spec review using code-review criteria and
ponytail full, no children, remote actions or credential access. Task suffix
`a36e916c-b70e-4e22-8b93-305cfd5483b9`, reviewed staged tree
`c7f21c470481df6bd880110d3727bfd160eeeca1`.

Raw verdict: **CLEAN REVIEW**, no blockers. Opus verified the native config keys,
selector hot reload, explicit false persistence, shared account lock and owner
boundary, host-only credentials and authenticated header forwarding. Its six
optional nits and disposition:

- Corrected the routing POST OpenAPI response to `{routing, active}` and
  regenerated the specification and client together.
- Added `thread-id` and `thread_id` for native Codex child identity. Expanded
  the actual broker HTTP test to cover both, Codex parent/session and generic
  affinity headers alongside the Claude headers and host-key replacement.
- Fixed clearing retention then disabling affinity: disabled fields now retain
  the last valid saved retention, with a UI regression. The reviewer inspected
  the earlier tree; this small fix was independently validated by the parent.
- A corrupt root-only routing store remains fail-closed; it requires operator
  repair. Atomic writes reduce the risk. No speculative recovery policy added.
- The closed CLI argv mapping was inspected; no separate fake-helper test added.
- Saving during adapter activation can report inactive and take effect at its
  next config check. Active adapters hot-reload; first connection validates the
  generated config before activation. No extra lifecycle watcher added.

Final source gate: `mise run check` on db-xps-02 passed, exit 0 in **135.55 s**,
including 331 UI tests and 116 script tests, at staged source tree
`431438c52c908e717b7b780bf2fc16130d1a5b9c`. The remaining change is this review
record and plan status. `cargo build --release --locked -p veg-hub -p veg-broker
-p veg-node` also passed. Earlier final2 gate passed in 117.37 s; a subsequent
rerun failed because client generation was invoked from the wrong package.
The project `pnpm --filter ui generate` command corrected that, followed by the
complete passing gate above. Logs are retained under the evidence directory.

Final verdict: **CLEAN REVIEW**. Defaults and UI behavior are verified by tests;
real multi-account cache reuse and quota failover remain unmeasured. Native Codex
header extraction is confirmed in pinned source, while actual Codex wire-header
capture remains unverified. Deployment will record public binary/override hashes,
config-inode preservation and service/workspace checks in the local operational
receipt without copying credentials.
