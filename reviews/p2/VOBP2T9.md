# Review record: #VOBP2T9 (containment drill 1)

- **Branch:** `vob/p2/t9-containment-1`, stacked on #VOBP2T8 (PR #24). The commit was kept local and amended until
  clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T9; …)` line);
  skills: `code-review`, `security-review`, `tdd`; focus: probe completeness, false-pass risks.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench (`lk-db-probook-01`).
- **Results:** [`containment-1.md`](containment-1.md).
- **Pending:** the plan's run on `veg-xps-01` waits for hardware (founder decision). No hardware runner exists yet;
  `containment-1.md` lists what it must prove, using prebuilt, hash-pinned artifacts, with no checkout or build on the
  appliance.

## What it does

`cargo xtask itest containment-1` runs as root inside a workspace VM created by `veg-node workspace create` and probes,
by literal IP only, over IPv4 and IPv6 with TCP, UDP and ICMP: the node (bridge and node addresses, Incus and SSH ports),
RFC1918 and ULA/link-local ranges, CGNAT, metadata addresses, the peer workspace and internet addresses. As root the
guest also tries to escape: self-assigned addresses, MAC/IP spoofing, routes, ARP, NDP, DHCPv4/v6, router solicitations
and raw frames.

Because the dev VM has no NIC, a blocked probe proves nothing by itself. Every probed range gets a reachable target on
the node, and each case must first be shown reachable from a scratch guest with the veg tables removed and Incus
filtering off. In the real run, observers on either side of the fence must show the packet arriving and not leaving, and
the fence's drop counter must rise by at least the frames sent. `veg-node workspace verify` runs throughout, and an inet
INPUT phase tests that rule alone. Product code is unchanged.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T9.round1.opus.txt) | NOT CLEAN (1 medium, 4 low) | the pending hardware procedure pointed at a VM-only command (and a build on an appliance); FORWARD and output coverage overstated; any counter rise counted; the red check exercised one guard |
| Opus 2 | [`round2`](VOBP2T9.round2.opus.txt) | **CLEAN REVIEW** | none |

## Final evidence

ProBook dev bench, Docker and the disposable dev VM, at `5bd6766`. `cargo-deny` ran `--offline` against the cached
advisory database there; `mise run check` and `mise run deny` also pass on the workstation with a fresh one.

- The drill passes: 195 positive controls, 195 production, 195 filter-off and 105 inet INPUT rows (690); all 495 blocked
  cases have observer evidence and a sufficient drop count.
- **Red checks:** three live scenarios weaken the fence (an accept rule, a drop past the observer, a drop before the
  fence); the drill fails with exactly the expected guard failures each time.

## Final verdict

**CLEAN REVIEW** (Opus round 2).

## Follow-ups

- Hardware run on `veg-xps-01` once a hardware runner exists: real NIC and LAN peer, routed escape through inet FORWARD,
  the node's real addresses, the output rules.
- Phase 3: when broker and proxy exceptions open the bridge chains, test inet FORWARD and output directly.
