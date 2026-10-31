# Review record: #VOBP3T4 (broker-and-proxy-only egress)

- **Branch:** `vob/p3/t4-egress`, stacked on #VOBP3T3 (`vob/p3/t3-cliproxy`). Reviewed on an earlier ledger revision, then restacked and re-reviewed.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T4; …)` line);
  skills: `code-review`, `security-review`; focus: nftables and IPv6 coverage, allowlist enforcement, invariant 4.
- **Implementation:** GPT-6.1 Sol (high reasoning) on `db-xps-02`; the round 3 fix by the parent (Claude Opus); the restack and broker reachability by Sol.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T4.round1.opus.txt) | NOT CLEAN (3 high, 5 medium, 5 low) | the proxy died after every boot; dual-stack hosts were denied; the exact nft comparison would likely fail on a real kernel; Incus routing defaults; the itest could not prove the fence |
| Opus 2 | [`round2`](VOBP3T4.round2.opus.txt) | NOT CLEAN (1 high, 2 medium, 5 low) | the itest wrote into read-only `/usr`; normalisation hid a missing `ip protocol tcp`; the IPv6 control raced DAD |
| Opus 3 | [`round3`](VOBP3T4.round3.opus.txt) | NOT CLEAN (1 medium) | SELinux would block systemd from running the guard copy under `/run` |
| Opus 4 | [`round4`](VOBP3T4.round4.opus.txt) | **CLEAN REVIEW** | none |
| Restack | [`restack`](VOBP3T4.restack.opus.txt) | **CLEAN REVIEW** | the broker listens directly on `10.231.0.1:8444`, its unit allows `localhost` plus `10.231.0.0/16`; two optional nits (cheaper bind retries, the listen address pinned only in docs) |

## Final verdict

**CLEAN REVIEW** (Opus round 4 and the restack review, at `747c136`). Merge waits for the bench evidence below.

## Follow-ups

- Bench evidence before merge: `cargo xtask iso`, `cargo xtask itest egress`, `cargo xtask itest workspace`, `cargo xtask itest containment-1` on the ProBook against an ISO built from the final Phase 3 stack; keep the `WORKSPACE-NFT` dump and re-pin the nft fixture if Fedora 44 lists rules differently.

## Implementation and remediation log

Round 1 fixes were made only in the assigned checkout on db-xps-02, from
b3db8a4 (parent ee77d9e), on vob/p3/t4-egress-r1. No SSH, credentials,
pushes, PRs, Incus integration runs or host networking changes were used.
This is an implementation record, not a clean independent review or bench pass.

## Findings addressed

| Finding | Implementation |
| --- | --- |
| H1 | Locations: `deploy/smokescreen/guard.py:142`; `deploy/smokescreen/vegetableos-egress.service:6`; `xtask/itest/egress.sh:23`. guard.py Server.server_bind uses IP_FREEBIND; the service disables start limiting and retains failure restart. egress.sh starts the guard with Incus stopped and the bridge absent, then exercises CONNECT without restarting it. |
| H2 | Locations: `deploy/smokescreen/guard.py:62`. guard.py resolve requests AF_INET, ignores AAAA and validates every IPv4 answer. Resolver-stub unit test and dual-stack /etc/hosts integration case. |
| H3 | Locations: `crates/veg-node/src/net.rs:140`; `crates/veg-node/src/net.rs:383`; `crates/veg-node/tests/egress-nft.json:1`. net.rs normalizes redundant protocol dependencies and singleton conntrack state membership, preserving exact objects, expressions and per-chain rule order. Real unprivileged-netns nft output is pinned in crates/veg-node/tests/egress-nft.json. Dynamic connection-count entries are validated before discarding runtime state. |
| M1 | Locations: `crates/veg-node/src/net.rs:277`; `crates/veg-node/src/net.rs:324`; `xtask/itest/egress.sh:204`. Bridge config pins ipv4.routing=false, ipv6.routing=false and both NAT flags false. check_bridge asserts vegbr-ws forwarding=0. all.forwarding may serve unrelated networks; a global toggle that enables this bridge is caught. The integration test asserts production OFF before temporarily enabling only the synthetic path's two ingress interfaces for routed controls, then restores OFF. |
| M2 | Locations: `xtask/itest/egress.sh:76`; `xtask/itest/egress.sh:123`; `xtask/itest/egress.sh:167`; `xtask/itest/egress.sh:216`. egress.sh separates accept/drop deltas, removes endpoint-free socket negatives, and pairs TCP, UDP/DNS and ICMP negatives with real no-fence positives. It adds public+AAAA, private, loopback, metadata and mixed DNS names, pre-bridge guard startup and a second workspace denied without its identity file. |
| M3 | Locations: `xtask/itest/workspace.sh:157`; `xtask/itest/containment.py:259`; `xtask/itest/containment.py:323`; `xtask/itest/containment-channels.py:406`. workspace.sh counts drops only; containment.py reads reservations instead of duplicating the hash, avoids duplicating the bridge address and strips dynamic set state on restoration. containment-channels.py checks the production address against the same reservation registry. Bench reruns below remain mandatory. |
| M4 | Locations: `deploy/smokescreen/guard.py:67`; `deploy/smokescreen/guard.py:82`; `deploy/smokescreen/guard.py:146`. Ten-second overall client/backend header deadlines, eight handlers per source by default, one-hour total tunnel lifetime configurable with EGRESS_TUNNEL_SECONDS. Unit tests cover slow headers, active tunnel expiry and source admission. |
| M5 | Locations: `crates/veg-broker/src/egress.rs:10`; `crates/veg-common/src/ledger/mod.rs:198`. request_egress binds authenticated workspace/task and stores the recoverable preimage as Untrusted records. Ledger append_egress atomically checks eight requests per workspace per rolling minute and appends the batch. No ledger schema or migration changes. Tests cover provenance, recovery of a long host, digest binding and rate enforcement across tasks. |
| L1 | Locations: `deploy/smokescreen/guard.py:34`; `deploy/smokescreen/guard.py:126`. Policy must be a list of strings; malformed backend/identity shapes fail closed, including IndexError/TypeError. |
| L2 | Locations: `deploy/smokescreen/guard.py:44`; `crates/veg-broker/src/egress.rs:29`. Both destination validators reject decimal and 0x-prefixed hexadecimal final labels, with regression tests. |
| L3 | Locations: `crates/veg-node/src/workspace.rs:23`; `crates/veg-node/src/pool.rs:441`. workspace and pool share runtime_directory with explicit 0755 creation and ownership/mode checks. The error names /run/vegetableos as the lock directory. |
| L4 | Locations: `crates/veg-node/src/net.rs:116`. Inet INPUT uses a dynamic IPv4-source set with ct count over 64 before TCP admission, shared across both permitted ports. Exact set/limit forms and populated runtime entries are tested. |
| L5 | Locations: `crates/veg-common/src/egress.rs:14`; `crates/veg-node/src/workspace.rs:200`; `crates/veg-node/src/workspace.rs:443`. Address exclusion test exhausts all 64,516 usable slots. Collision reservations deterministically probe the next slot under the workspace lock and persist after deletion; node tests cover occupied-slot probing and stable reuse. Both containment scripts use the node's reservations. |

The preimage uses existing closed payload grammars, without changing schema v3:
the Untrusted Pending Approval has task, expiry and digest; actor is workspace.
Digest-linked Decision records hold ordered 128-byte host chunks in detail,
with request labels egress-host-N-port-443. The proxy README specifies recovery
and the NUL-separated digest. These observations never modify policy or approve.

## Local validation

Final results: mise run check PASS (261 Rust tests, 2 ignored; 1 UI test;
6 repository script tests), standalone mise run deny PASS, 10 guard tests PASS,
containment self-tests PASS, shell syntax PASS and captured nft comparison PASS.
The full gate log is /tmp/vob-p3t4-verified-check.log; standalone deny is
/tmp/vob-p3t4-deny.log. No dependency or lockfile changes.

Commands run in this checkout on db-xps-02:

- mise run install (frozen lockfile; restored project-local dependencies).
- mise run check (full repository gate).
- mise run deny (standalone licence/advisory/source/ban check).
- python3 -m unittest discover -s deploy/smokescreen -p 'test_*.py' (10 tests).
- python3 xtask/itest/containment.py self-test (parser, false-pass and channel regression checks).
- bash -n xtask/itest/egress.sh xtask/itest/workspace.sh.
- cargo test -p veg-broker egress (preimage/provenance/rate scenario).
- VEG_NFT_DUMP=/tmp/vob-egress-nft.json cargo test -p veg-node kernel_listing_fixture.
- unshare -rn sh -c 'nft -j -f /tmp/vob-egress-nft.json && nft -j list ruleset'
  (captured fixture: nft 1.1.7, Linux 7.3.0-2-cachyos-server).
- cargo test -p veg-node kernel_listing_fixture (captured listing comparison).
- A separate unshare -rn Python socket exercise captured populated ct-count set
  JSON, including count/elem fields; the fixture test covers that observed form.

Initial gate attempts found missing local JS dependencies, fixture formatting
and Rust lint issues; these were corrected. Existing cargo-deny duplicate-version
warnings and Biome informational diagnostics are not failures.

## Required bench evidence

The parent must run these on the ProBook dev bench, in the existing disposable
offline dev-VM harness, with this amended commit's binaries and scripts:

1. cargo xtask itest egress: complete CONNECT, startup-before-bridge, dual-stack,
   denied-name/private/mixed answers, no-identity, TCP/UDP/ICMP, independent
   bridge/inet drops and separate verdict counters, paired positive controls,
   forwarding restoration and final node verification. Retain actual Fedora
   nft JSON, systemd/smokescreen runtime evidence and wire-counter output.
2. cargo xtask itest workspace: lifecycle, static addressing, tap-master checks,
   node/peer isolation, paired controls and exact production restoration.
3. cargo xtask itest containment-1: complete root-guest matrix, all VOBP2T10
   false-pass regressions, reserved-MAC/ARP link-local probes and both guest-API
   states, authenticated/unauthenticated vsock scope and extra-listener checks.

No integration result is claimed here. The netns fixture proves kernel listing
compatibility on this host, not Fedora/Incus production behavior. Existing
unnumbered Phase 2 bridges require a deliberate migration with guests stopped;
the exact production config check fails closed until then.

## Round 2 implementation fixes

Implemented from 0835c61 on db-xps-02 in the assigned checkout, branch
vob/p3/t4-egress-r2. This records fixes to the independent review, not a clean
review verdict or an Incus bench pass. No SSH, credentials, pushes, PRs,
Incus integration tests or host-network changes were used.

| Finding | Fix and regression evidence |
| --- | --- |
| R1 | `xtask/itest/egress.sh:24`: require executable /usr/bin/smokescreen and loaded installed units, with an explicit ISO-rebuild error. Stage guard in /run/egress-bin and override guard ExecStart and backend ExecStartPre through /run/systemd/system drop-ins; reload systemd and start both services afresh. No writes into read-only /usr (veg-node uses the existing bind-mount pattern). The dev-VM ISO MUST be rebuilt from this commit. |
| R2 | `crates/veg-node/src/net.rs:141`: remove normalization of ip protocol tcp, retaining that bridge protocol guard in exact comparisons. `crates/veg-node/src/net.rs:443`: first validate the captured fixture, remove just the bridge ip protocol match, then require rejection. |
| R3 | `xtask/itest/egress.sh:245`: host IPv6 address uses nodad. The ss readiness helper at line 57 waits for the IPv6 listener before probes (line 263); startup checks also cover guard, backend, upstream namespace, broker, forbidden TCP/UDP and guest listeners. |
| R4 | `xtask/itest/egress.sh:45`: explicit if/exit fails when the bridge already exists, including retained-disk reruns. |
| R5 | `crates/veg-node/src/net.rs:348`: disable_forwarding writes 0 and reads it back; ensure calls it after bridge creation (line 388), before the full check. The temp-file regression at line 467 covers inherited 1, repeated application and write failure without touching host sysctls. |
| R6 | `xtask/itest/egress.sh:158` and line 260: Event().wait() keeps TCP/UDP and IPv6 listeners alive until explicit cleanup; upstream already serves forever. Before final probes (line 303), verify all three PIDs and relevant ss listeners, keeping the IPv6 socket alive through production address restoration. |
| R7 | `deploy/smokescreen/README.md:65` and `docs/operations/ledger.md:88`: all guest-authored egress observations, including egress-host-* Decision chunks, are Untrusted. Consumers must filter trust before interpreting policy decisions. Deny/ApprovalRequired remain the closest existing closed encoding of a pending request; neither Allow nor another existing rule improves the semantics. No schema change. |
| R8 | `crates/veg-node/src/net.rs:116`: ct state new precedes add @egress_sources. Singleton-state normalization and the membership fixture test now handle new and established independently. Re-captured `crates/veg-node/tests/egress-nft.json:1` with nft 1.1.7, Linux 7.3.0-2-cachyos-server in unshare -rn. Keep atomic table replacement: the set resets on ensure; older connections survive uncounted, so the cap bounds new connections since replacement. Document this limit in net.rs:364 and the proxy README:50. |

### Round 2 local validation

Commands run only in this checkout on db-xps-02:

- mise run install (frozen project lockfile).
- VEG_NFT_DUMP=/tmp/vob-p3t4-r2-nft-input.json cargo test -p veg-node kernel_listing_fixture.
- unshare -rn sh -c 'nft -j -f /tmp/vob-p3t4-r2-nft-input.json && nft -j list ruleset'
  captured to /tmp/vob-p3t4-r2-nft-captured.json, copied into the fixture and formatted with Biome.
- nft --version (1.1.7).
- cargo test -p veg-node net::tests (five tests passed, including the captured listing and both new regressions).
- python3 -m unittest discover -s deploy/smokescreen -p 'test_*.py' (10 passed).
- bash -n xtask/itest/*.sh (passed).
- python3 xtask/itest/containment.py self-test (passed: 19 channel rejection cases and containment parser/control checks).
- mise run check PASS (263 Rust tests passed, 2 ignored; 1 UI test; 6 repository script tests; formatting, lint, typecheck, builds, dependency policy and Markdown links passed).
- mise run deny PASS (advisories, bans, licences and sources).

Logs: /tmp/vob-p3t4-r2-check.log, /tmp/vob-p3t4-r2-deny.log,
/tmp/vob-p3t4-r2-net-tests.log and /tmp/vob-p3t4-r2-nft-dump.log.

### Exact bench commands still required (parent only)

On the ProBook dev bench at this amended commit, rebuild the dev-VM ISO first;
an older cached ISO without smokescreen and the two units cannot supply evidence.
Run in the existing disposable offline harness, retaining Fedora nft JSON,
systemd logs, paired controls, verdict counters and the full VOBP2T10 regressions:

```sh
cargo xtask iso
cargo xtask itest egress
cargo xtask itest workspace
cargo xtask itest containment-1
```

These commands were NOT run here. The local netns listing is kernel evidence
for this host only, not Fedora/Incus fence evidence.

## Round 3 remediation

Opus round 3 on `ea3ec33` (skills `code-review`, `security-review`; it ran `cargo test -p veg-node`, 52
passed, and the guard unit tests, 10 passed): every round 2 finding fixed, no product regressions, one
Medium in the test harness.

- **M1, SELinux and the `/run` guard copy:** `xtask/itest/egress.sh` now gives the copy the shipped guard's
  label (`chcon --reference=/usr/libexec/vegetableos-egress-guard`) and starts it through
  `/usr/bin/python3` in both drop-ins, so systemd never executes a `var_run_t` file directly. The ERR trap
  also dumps recent AVC denials and the two units' journals.
- **Low, Fedora nft listing:** the fixture comes from nft 1.1.7 on CachyOS; keep the `WORKSPACE-NFT` dump
  from the bench run and re-pin the fixture if Fedora 44 lists the bridge `ip protocol` match differently.

## Restack

Restacked `89077cd` onto CLIProxyAPI `b74f3cb`. Kept the newer broker and its
dependencies, adding its egress module; retained both ledger actor reads and
atomic egress appends. Combined console and egress image enablement/allowlists.
No ledger schema changes were introduced by broker or egress (schema v3).

The documented broker listener is now `10.231.0.1:8444`, matching BROKER_PORT,
with guest_bridge_address `10.231.0.1`. Direct TCP preserves guest source IPs;
there is no DNAT or peer-collapsing relay. The unit allows exactly localhost and
`10.231.0.0/16`. Existing hardening, limits, SIGKILL and filesystem binds remain.
The existing normal bind fails closed before bridge creation. Ordering after
Incus plus Restart=on-failure every two seconds and StartLimitIntervalSec=0
ensures eventual binding when the on-demand bridge appears, even after a long
wait. No new dependency or freebind implementation is needed. Offline regression
checks pin the config endpoint and unit retry/network policy; actual bridge
reachability remains for the parent's bench Incus integration tests.
