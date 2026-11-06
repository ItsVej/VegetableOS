# #VOBP9T68 review

- Branch: `vob/p9/t68-egress-boxes-v2` (original: `vob/p9/t68-egress-boxes`); no PR (delivery brief forbids external writes).
- Spec: `/home/lode/.t3/vob-delivery/briefs/p9-workspace-common.md`, decision 65 and the #VOBP9T68 task.
- Transport: T3 `delegate_task`, provider `claudeAgent`, model `claude-opus-5-5`, effort `high`, read-only review. The harness requires this transport for another provider rather than a CLI subprocess.
- Review instructions: read AGENTS.md, the common brief and `code-review/SKILL.md`; apply Rust, TypeScript and security practice; review `git show HEAD` on Standards and Spec axes; report findings by severity or `CLEAN REVIEW`. No nested agents.

## Round 1

Reviewed `5f22a991e6a1991a04e9ba72d888fb8bd51f5ccb`. Verdict: **not clean**.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T68.opus.txt`.

- C1/H1: removed conflicting protocol-set matches; use nft's canonical guest-network range. Compile candidate rules with `nft -c` before persistence, restore the previous grant on installation failure, and load/list every combination in isolated kernel namespaces.
- H2: derive the hub's current IPv4 addresses and pinned adoption bind through a local-only root control verb. The browser cannot set these addresses. Store them with each grant and exclude them on all ports, including 443.
- H3: prohibit non-workspace transit forwarding. A fixed NetworkManager dispatcher reapplies hardware forwarding after reconnects without relaxing the fence.
- M1: read-only Network show runs before the exclusive workspace lock; contention regression test added.
- M2: confirm before a settings change stops the workspace and its sessions.
- M3: added real `unshare -rn nft` load/list tests for all eight combinations, with private and public hub exclusions; skip only when isolation is unavailable.
- L1/L2: admit only scoped related ICMP routing errors; remove bridge-forward exceptions and exclude the host gateway at the bridge layer.
- L3/L4/L5/L6: DNS resolvers only with internet enabled; bench process notes live in the plan; format CLI matching; disclose SSH port blocking in Canopy.
- L7: outgoing peer permission intentionally permits connections into a peer whose own outgoing boxes remain off.
- Added explicit OpenAPI response schemas. Named destination categories replace magic integers.

Validation: `CARGO_INCREMENTAL=0 mise run check` passed on db-xps-02 (197.35 s). Narrow kernel load/list, hub root-address provenance, rollback, ledger, status contention and UI confirmation checks passed. Host firewall untouched; fleet packet and reconnect validation remains for the parent bench.

## Round 2

Reviewed `a3abecc49adb423a27a8f263746e58a5ef24606a`. Verdict: **NOT CLEAN**.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T68.round2.opus.txt`.
Every critical/high/medium round-1 finding was confirmed fixed. One new high
finding: T3 Connect's explicit edge routes rejected the /32 guest gateway.

- Removed the redundant route replacements; the existing on-link default route covers the edge ranges. Added a real namespace test provisioning and disabling T3 Connect with a /32 dummy link. Pending T3 approvals bound to the old script digest become stale, as intended.
- Related ICMP errors now allow only destination-unreachable, time-exceeded and parameter-problem; redirects are excluded.
- Direct workspace permission matches only the allocator range, excluding the bot subnet.
- Routing is conditional on grants, restores forwarding=0 when all boxes are off, and supports VLAN/bond host uplinks. Tests cover off, peers, LAN, internet and revocation.
- Document the hub's DHCP reservation/static-address requirement and refresh procedure; disclose SSH blocking on every box.
- The required bench `test:netns` target now includes both T3 packet and workspace rule round trips.

## Round 3

Reviewed `85a9cd5528ec4e53a8708e4d79d8dae4c581b537`. Verdict: **not clean, one low finding only**.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T68.round3.opus.txt`.
All prior critical/high/medium findings were confirmed fixed. The reviewer also
passed five script tests, eight targeted kernel tests, and both exact netplan
resolver variants in a disposable Ubuntu 26.04 container.

The remaining low finding was a NetworkManager/oneshot race: `systemctl start`
could join a helper run that read older grants. Policy application now uses
`systemctl restart` to force a fresh read; the dispatcher retains `start`.
The per-verb service-effects audit reflects the restart.

## Round 4

Reviewed `9716ae2c0c96b0cb5f10959f6d747ba1f4d79033`. Final verdict:

> CLEAN REVIEW

No critical, high, medium or low findings remain. Raw output:
`/home/lode/.t3/vob-review-archive/VOBP9T68.round4.opus.txt`.

Final validation on db-xps-02:

- `CARGO_INCREMENTAL=0 mise run check`: passed (128.35 s), archived as `VOBP9T68.round4.gate.txt`.
- Required `mise run test:netns`: both isolated-kernel tests passed, including all eight workspace combinations and the T3 packet path. Host firewall untouched.
- Opus independently passed nine targeted Rust tests with `CARGO_INCREMENTAL=0 VEG_REQUIRE_NETNS=1` and fifteen script tests. Neither namespace test skipped. A disposable user unit confirmed repeated systemd restarts succeed and was removed.
- The final amendment records this verdict and the plan completion only; reviewed production code is unchanged.

Rollout: install the new root routing service/helper and NetworkManager dispatcher
with the node binary. No database migration or new dependency. Pending T3 Connect
approvals bound to the previous script digest must be prepared again. Keep the hub
address reserved/static; refresh workspace settings before using a changed hub IP.

Parent bench validation remains: real fleet VM packet paths, revocation, boot and
NetworkManager reconnect. Opus noted a non-blocking availability window if a
reconnect dispatcher `start` merges into an already-running ensure helper; nftables
still enforces the intended policy and the next event/start reapplies forwarding.
No unresolved invariant conflict beyond the explicit decision-65 exceptions.

## Restacked confirmation

Base: `f4e0001a` (#VOBP9T67 atop T61 → T62 → T63 → T64 → T65 → T66).
Reapplied original `a15fdf2599cfd8ce971a9277e87a830cbe6ed8d3` in the same worktree.
Both sides were retained: Models, Set up T3 Code, default same-node tenant MCP,
skills, AGENTS.md, custom MCP servers, and Network. Removed legacy pair-policy
APIs/UI stay removed. The control-effects inventory preserves T67's MCP verbs,
adds the network verbs and routing service effects, and regenerates its grammar digest.
OpenAPI JSON and the TypeScript client were regenerated from merged source.

The T67 public-remote hint points at “Allow internet” in Network; documentation
also distinguishes the default broker-mediated tenant MCP path from direct peer
traffic and explains destination-specific proxy bypass for remote MCP clients.
No transport secrets are handled by VegetableOS.

Reviewed rebased commit `7204dafa7e1ea78435e33daa815c55a321384010`.

> CLEAN REVIEW

No Standards or Spec findings. Full `CARGO_INCREMENTAL=0 mise run check` passed
on db-xps-02 in 163.12 s. Opus independently passed twelve node network tests,
two required isolated-kernel round trips (including all eight combinations),
one hub network test and five script tests. T62–T67 were confirmed preserved;
network enforcement and lifecycle behavior are unchanged from the reviewed original.

Raw verdict: `/home/lode/.t3/vob-review-archive/VOBP9T68.rebase.opus.txt`.
Gate log: `/home/lode/.t3/vob-review-archive/VOBP9T68.rebase.gate.txt`.
Range diff: `/home/lode/.t3/vob-review-archive/VOBP9T68.rebase.range-diff.txt`.
The final amendment records this confirmation only; production code is unchanged.
Parent fleet packet, revocation and reconnect validation remains pending as before.
