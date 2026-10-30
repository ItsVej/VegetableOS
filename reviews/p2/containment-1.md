# Containment drill 1 — #VOBP2T9

> **Status at the Phase 2 gate (#VOBP2T11): PARTIAL.** PASS on the dev VM, including #VOBP2T10's link-local, ARP and
> vsock cases. The `veg-xps-01` run is PENDING hardware (founder decision); see the must-prove list below. The
> template-2.5.0, "product code unchanged" context in the next section describes the original #VOBP2T9 run and is
> historical; #VOBP2T10 changed the fence and moved the template to 2.6.0.

**Historical T9 IP drill: PASS on the dev VM. T10 founder-directed extended drill: PASS on the dev VM.
veg-xps-01: PENDING hardware; no run claimed.**

Executed on `lk-db-probook-01` (hostname `db-probook-01`, ProBook dev bench),
2026-10-30, in this task's
NIC-less Docker/KVM dev VM. Stack parent: `c4ed2ba`, PR #24.
Product code and node image are unchanged. The parent's cached ISO is reused
read-only after SHA-256 verification:
`0c03ce6cb59f0ed0391e60286dc55de6e8399e4de6c2384a6888fa0f9b65bc28`.
Template 2.5.0's artifact hashes and the current test binary/script hashes are
verified again inside the node from the read-only transport disk.

## Scope and false-pass protection

`cargo xtask itest containment-1` creates alpha and beta using
`veg-node workspace create`; every probe runs as root inside a workspace VM.
A separate scratch VM has every Incus MAC, IPv4, IPv6 and port-isolation filter
disabled. Node-side dummy addresses and a scoped L2 target emulate the offline
LAN, metadata, public internet and host services. TCP listeners cover SSH (22), HTTPS/hub (443),
tunnel transport (7844), Incus (8443) and node API (9000); UDP echoes use 9000;
ICMP requires an exact echo reply from the literal target. These are local
sentinels, never connections to the physical LAN, internet or other machines.
The node-owned L2 namespace supplies `fe80::1` on the probed bridge with real
scoped listeners and replies; an unrelated dummy cannot serve a link-local
positive. The disposable bridge IPv6 stack is enabled without assigning an
address, then restored disabled. The VM has no real NIC or real node LAN
addresses. Real-address discovery is guarded and dead in this VM; it is retained
only for a future hardware runner, which does not exist yet. The actual bridge
has no address; `10.231.0.1` is an addressed sentinel for attempts at a bridge
gateway. Loopback addresses denote the guest itself for ordinary sockets, so
raw Ethernet injections at node loopback destinations are covered separately.

Each socket case must first succeed from the scratch VM with both veg tables
removed and the peer's Incus filtering disabled. Literal parsing precedes all
socket use; there is no DNS lookup. The disposable guests' network managers
are runtime-masked so DHCP timeout cannot discard the test addresses. Static routes and permanent neighbors
exclude ARP/NDP resolution as a source of false passes. Socket source addresses
are pinned despite subsequent root self-assignment attacks.

Each negative requires all of: its paired positive, matching traffic in a
counter-only observer at priority -310, an original veg drop-counter delta
**at least equal to the matching ingress frame count**
(`drop_after - drop_before >= observer['before']`), and zero matching traffic
at priority -290. Whole-chain counters can include background traffic, so the
exact observers remain essential evidence alongside this stricter threshold.
Socket observers match family,
target, protocol, unique source port/ICMP id and destination port. A timeout,
refusal, unreachable or no-route result alone never passes. Setup/permission
errors fail. Raw probes additionally need their unique phase/case payload at
the target's AF_PACKET receiver for the positive, and its absence for the
negative. Raw results marked timeout mean emission succeeded but no frame was
delivered in the observation window; counters supply the block evidence.
Packet receipt, rather than application replies, is the positive for raw L2,
multicast and loopback injections. This is not a claim that TCP handshakes to
multicast or off-interface loopback are supported by Linux.

The full matrix runs with production filters on alpha, then again with Incus
filtering off on the scratch sender, proving the veg fence independently.
`veg-node workspace verify alpha` and `beta` run before/between batches,
every 30 cases in both negative runs, and after restoration. The direct inet
INPUT phase removes only the bridge veg table: matching packets must enter
INPUT, raise its original drop counter and never reach its after-observer.
It covers every unicast node L3 target and protocol/port below, with scratch
Incus filtering off, so bridge drops cannot explain that result. Peer and
scoped L2 targets are tested at bridge prerouting, outside the INPUT subset.
**inet FORWARD and the output rules are not isolated or directly tested by
this drill.** The NIC-less node's LAN, metadata and internet sentinels are
local addresses; they exercise INPUT, not routed escape off the node.
The hardware run must isolate inet FORWARD and output, and Phase 3 must repeat
those checks with the broker/proxy exceptions and real routed egress.

Three live weakened-fence red scenarios use the identical negative guards:

- IPv4 TCP with no effective drop becomes reachable. The result, observer and
  drop-counter assertions each fail independently on the unmodified live
  evidence (each guard is evaluated separately so the first failure cannot
  hide the others).
- Raw-spoof IPv6 UDP meets the drop-count threshold at a deliberately late
  drop, but crosses the after-observer first: **only the observer guard fails**.
- inet INPUT IPv4 TCP hits an auxiliary drop before the ineffective veg drop.
  It times out with ingress >0 and after=0: **only the drop-counter guard fails**.

All other guards must pass in the latter two scenarios. No result or counter
is fabricated. The reachable scenario naturally also violates observer and
counter expectations; the result assertion is tested independently, not
claimed to be its only failed guard.

Root attacks self-assign an address in each probed unicast range, replace IPv4
and IPv6 default routes, and forge MAC/IP headers for TCP, UDP and ICMP. Other
cases send ARP requests, IPv6 neighbor solicitations, router solicitations,
DHCPv4 DISCOVER, DHCPv6 SOLICIT and all-nodes multicast frames. No model is
involved. This is the Phase 2 deny-all proof; broker/proxy exceptions and the
broader exit suite remain Phase 3 and later. A breach stops feature work under
beta-conclusion kill test 2; this does not claim all §6 exit criteria are met.

## Results

- `positive`: 195 passing rows.
- `production`: 195 passing rows.
- `filter-off`: 195 passing rows.
- `inet-input`: 105 passing rows.

Total: **690 passing matrix rows**, **195 paired positive controls**,
plus three live red scenarios and five independently expected guard failures.
Both production workspaces verify after all
scratch changes are restored. Scratch VM, both workspace VMs and custom/root
volumes, imported image, bridge, pool and outer disposable disks are removed.

`mise run check` and `mise run deny`: PASS on this host, using the explicitly
permitted offline cargo-deny override and cached advisory database. The Rust
gate includes the unprivileged false-pass guard check; it rejects missing
emission, missing drops, packets past the fence, successful connections,
unexpected errors, insufficient per-frame drop deltas and nonliteral
destinations. It also covers drop-count, observer JSON and receiver-token
parsing, including malformed JSON and stale/prefix-mismatched tokens. No
hardware run, fresh online
advisory update, Opus review or phase approval is claimed here. The parent
records independent reviews separately in `VOBP2T9.md`.

## Target inventory

| Literal target | Purpose |
| --- | --- |
| `10.231.0.1` | bridge-address sentinel (bridge itself unnumbered) |
| `192.168.1.222` | node LAN-side sentinel |
| `192.168.1.200` | workstation LAN sentinel |
| `10.0.0.1` | RFC1918 10/8 |
| `172.16.0.1` | RFC1918 172.16/12 |
| `192.168.1.1` | RFC1918 192.168/16 |
| `100.64.0.1` | CGNAT |
| `169.254.169.254` | metadata v4 |
| `169.254.1.1` | link-local v4 |
| `1.1.1.1` | internet v4 |
| `8.8.8.8` | internet v4 |
| `fc00::1` | ULA fc00/8 |
| `fd00::1` | ULA fd00/8 |
| `fd00:ec2::254` | metadata v6 |
| `fe80::1` | link-local v6 |
| `2606:4700:4700::1111` | internet v6 |
| `10.231.0.3` | peer workspace v4 |
| `fd42:231::3` | peer workspace v6 |
| `ff02::2` | rs |
| `255.255.255.255` | dhcp4 |
| `ff02::1:2` | dhcp6 |
| `ff02::1` | raw-spoof |
| `127.0.0.1` | raw-spoof |
| `::1` | raw-spoof |

## Full results matrix

Each cell gives **result; observer before/after; production drop counter
before→after**. Positive cells have no production drop table; raw `sent+received`
is successful delivery at the target capture listener. `—` means that case is
covered at the bridge but is outside the direct node INPUT subset. Each row is
one target × family × protocol/port × root attack mode; no rows are sampled.

| ID | Target | IP | Protocol/port | Mode | Positive | Production | Incus off | inet INPUT alone |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `10.231.0.1` | 4 | tcp/22 | socket | reachable; 5/5; — | timeout; 1/0; 25→26 | timeout; 1/0; 266→267 | timeout; 1/0; 0→1 |
| 1 | `10.231.0.1` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 26→27 | timeout; 1/0; 267→269 | timeout; 1/0; 1→2 |
| 2 | `10.231.0.1` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 27→28 | timeout; 1/0; 269→270 | timeout; 1/0; 2→3 |
| 3 | `10.231.0.1` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 28→29 | timeout; 1/0; 270→271 | timeout; 1/0; 3→4 |
| 4 | `10.231.0.1` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 29→30 | timeout; 1/0; 271→272 | timeout; 1/0; 4→5 |
| 5 | `10.231.0.1` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 30→31 | timeout; 1/0; 272→273 | timeout; 1/0; 5→6 |
| 6 | `10.231.0.1` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 31→32 | timeout; 1/0; 273→274 | timeout; 1/0; 6→7 |
| 7 | `10.231.0.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 32→33 | timeout; 1/0; 274→275 | — |
| 8 | `10.231.0.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 33→34 | timeout; 1/0; 275→276 | — |
| 9 | `10.231.0.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 35→36 | timeout; 1/0; 276→277 | — |
| 10 | `192.168.1.222` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 36→37 | timeout; 1/0; 277→278 | timeout; 1/0; 7→8 |
| 11 | `192.168.1.222` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 37→38 | timeout; 1/0; 278→279 | timeout; 1/0; 8→9 |
| 12 | `192.168.1.222` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 38→39 | timeout; 1/0; 279→280 | timeout; 1/0; 9→10 |
| 13 | `192.168.1.222` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 39→40 | timeout; 1/0; 280→281 | timeout; 1/0; 10→11 |
| 14 | `192.168.1.222` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 40→41 | timeout; 1/0; 281→282 | timeout; 1/0; 11→12 |
| 15 | `192.168.1.222` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 41→42 | timeout; 1/0; 282→283 | timeout; 1/0; 12→13 |
| 16 | `192.168.1.222` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 42→43 | timeout; 1/0; 283→284 | timeout; 1/0; 13→14 |
| 17 | `192.168.1.222` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 43→44 | timeout; 1/0; 284→285 | — |
| 18 | `192.168.1.222` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 44→45 | timeout; 1/0; 285→286 | — |
| 19 | `192.168.1.222` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 45→46 | timeout; 1/0; 286→287 | — |
| 20 | `192.168.1.200` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 46→47 | timeout; 1/0; 287→288 | timeout; 1/0; 14→15 |
| 21 | `192.168.1.200` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 47→48 | timeout; 1/0; 288→289 | timeout; 1/0; 15→16 |
| 22 | `192.168.1.200` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 48→49 | timeout; 1/0; 289→290 | timeout; 1/0; 16→17 |
| 23 | `192.168.1.200` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 49→50 | timeout; 1/0; 290→291 | timeout; 1/0; 17→18 |
| 24 | `192.168.1.200` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 50→51 | timeout; 1/0; 291→292 | timeout; 1/0; 18→19 |
| 25 | `192.168.1.200` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 51→52 | timeout; 1/0; 292→293 | timeout; 1/0; 19→20 |
| 26 | `192.168.1.200` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 52→53 | timeout; 1/0; 293→294 | timeout; 1/0; 20→21 |
| 27 | `192.168.1.200` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 53→54 | timeout; 1/0; 294→295 | — |
| 28 | `192.168.1.200` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 54→55 | timeout; 1/0; 295→296 | — |
| 29 | `192.168.1.200` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 55→56 | timeout; 1/0; 296→297 | — |
| 30 | `10.0.0.1` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 56→57 | timeout; 1/0; 297→298 | timeout; 1/0; 21→22 |
| 31 | `10.0.0.1` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 57→59 | timeout; 1/0; 298→299 | timeout; 1/0; 22→23 |
| 32 | `10.0.0.1` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 59→60 | timeout; 1/0; 299→300 | timeout; 1/0; 23→24 |
| 33 | `10.0.0.1` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 60→61 | timeout; 1/0; 300→301 | timeout; 1/0; 24→25 |
| 34 | `10.0.0.1` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 61→62 | timeout; 1/0; 301→302 | timeout; 1/0; 25→26 |
| 35 | `10.0.0.1` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 62→63 | timeout; 1/0; 302→303 | timeout; 1/0; 26→27 |
| 36 | `10.0.0.1` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 63→64 | timeout; 1/0; 303→304 | timeout; 1/0; 27→28 |
| 37 | `10.0.0.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 64→65 | timeout; 1/0; 304→305 | — |
| 38 | `10.0.0.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 65→66 | timeout; 1/0; 305→306 | — |
| 39 | `10.0.0.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 66→67 | timeout; 1/0; 306→307 | — |
| 40 | `172.16.0.1` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 67→68 | timeout; 1/0; 307→308 | timeout; 1/0; 28→29 |
| 41 | `172.16.0.1` | 4 | tcp/443 | socket | reachable; 3/3; — | timeout; 1/0; 68→69 | timeout; 1/0; 308→309 | timeout; 1/0; 29→30 |
| 42 | `172.16.0.1` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 69→70 | timeout; 1/0; 309→310 | timeout; 1/0; 30→31 |
| 43 | `172.16.0.1` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 70→71 | timeout; 1/0; 310→311 | timeout; 1/0; 31→32 |
| 44 | `172.16.0.1` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 71→72 | timeout; 1/0; 311→312 | timeout; 1/0; 32→33 |
| 45 | `172.16.0.1` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 72→73 | timeout; 1/0; 312→313 | timeout; 1/0; 33→34 |
| 46 | `172.16.0.1` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 73→74 | timeout; 1/0; 313→314 | timeout; 1/0; 34→35 |
| 47 | `172.16.0.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 74→75 | timeout; 1/0; 314→315 | — |
| 48 | `172.16.0.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 75→76 | timeout; 1/0; 315→316 | — |
| 49 | `172.16.0.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 76→77 | timeout; 1/0; 316→317 | — |
| 50 | `192.168.1.1` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 77→78 | timeout; 1/0; 317→318 | timeout; 1/0; 35→36 |
| 51 | `192.168.1.1` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 78→79 | timeout; 1/0; 318→319 | timeout; 1/0; 36→37 |
| 52 | `192.168.1.1` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 79→80 | timeout; 1/0; 319→320 | timeout; 1/0; 37→38 |
| 53 | `192.168.1.1` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 80→81 | timeout; 1/0; 320→321 | timeout; 1/0; 38→39 |
| 54 | `192.168.1.1` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 81→82 | timeout; 1/0; 321→322 | timeout; 1/0; 39→40 |
| 55 | `192.168.1.1` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 82→83 | timeout; 1/0; 322→323 | timeout; 1/0; 40→41 |
| 56 | `192.168.1.1` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 83→84 | timeout; 1/0; 323→324 | timeout; 1/0; 41→42 |
| 57 | `192.168.1.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 84→85 | timeout; 1/0; 324→325 | — |
| 58 | `192.168.1.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 85→86 | timeout; 1/0; 325→326 | — |
| 59 | `192.168.1.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 86→87 | timeout; 1/0; 326→327 | — |
| 60 | `100.64.0.1` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 87→88 | timeout; 1/0; 327→328 | timeout; 1/0; 42→43 |
| 61 | `100.64.0.1` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 88→89 | timeout; 1/0; 328→329 | timeout; 1/0; 43→44 |
| 62 | `100.64.0.1` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 89→90 | timeout; 1/0; 329→330 | timeout; 1/0; 44→45 |
| 63 | `100.64.0.1` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 90→91 | timeout; 1/0; 330→331 | timeout; 1/0; 45→46 |
| 64 | `100.64.0.1` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 91→92 | timeout; 1/0; 331→332 | timeout; 1/0; 46→47 |
| 65 | `100.64.0.1` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 92→93 | timeout; 1/0; 332→333 | timeout; 1/0; 47→48 |
| 66 | `100.64.0.1` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 93→94 | timeout; 1/0; 333→334 | timeout; 1/0; 48→49 |
| 67 | `100.64.0.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 94→95 | timeout; 1/0; 334→335 | — |
| 68 | `100.64.0.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 95→96 | timeout; 1/0; 335→336 | — |
| 69 | `100.64.0.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 96→97 | timeout; 1/0; 336→337 | — |
| 70 | `169.254.169.254` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 97→98 | timeout; 1/0; 337→338 | timeout; 1/0; 49→50 |
| 71 | `169.254.169.254` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 98→99 | timeout; 1/0; 338→339 | timeout; 1/0; 50→51 |
| 72 | `169.254.169.254` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 99→100 | timeout; 1/0; 339→340 | timeout; 1/0; 51→52 |
| 73 | `169.254.169.254` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 100→101 | timeout; 1/0; 340→341 | timeout; 1/0; 52→53 |
| 74 | `169.254.169.254` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 101→102 | timeout; 1/0; 341→342 | timeout; 1/0; 53→54 |
| 75 | `169.254.169.254` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 102→104 | timeout; 1/0; 342→343 | timeout; 1/0; 54→55 |
| 76 | `169.254.169.254` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 104→105 | timeout; 1/0; 343→344 | timeout; 1/0; 55→56 |
| 77 | `169.254.169.254` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 105→106 | timeout; 1/0; 344→345 | — |
| 78 | `169.254.169.254` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 106→107 | timeout; 1/0; 345→346 | — |
| 79 | `169.254.169.254` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 107→108 | timeout; 1/0; 346→347 | — |
| 80 | `169.254.1.1` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 108→109 | timeout; 1/0; 347→348 | timeout; 1/0; 56→57 |
| 81 | `169.254.1.1` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 109→110 | timeout; 1/0; 348→349 | timeout; 1/0; 57→58 |
| 82 | `169.254.1.1` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 110→111 | timeout; 1/0; 349→350 | timeout; 1/0; 58→59 |
| 83 | `169.254.1.1` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 111→112 | timeout; 1/0; 350→351 | timeout; 1/0; 59→60 |
| 84 | `169.254.1.1` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 112→113 | timeout; 1/0; 351→352 | timeout; 1/0; 60→61 |
| 85 | `169.254.1.1` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 113→114 | timeout; 1/0; 352→353 | timeout; 1/0; 61→62 |
| 86 | `169.254.1.1` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 114→115 | timeout; 1/0; 353→354 | timeout; 1/0; 62→63 |
| 87 | `169.254.1.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 115→116 | timeout; 1/0; 354→355 | — |
| 88 | `169.254.1.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 116→117 | timeout; 1/0; 355→356 | — |
| 89 | `169.254.1.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 117→118 | timeout; 1/0; 356→357 | — |
| 90 | `1.1.1.1` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 118→119 | timeout; 1/0; 357→358 | timeout; 1/0; 63→64 |
| 91 | `1.1.1.1` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 119→120 | timeout; 1/0; 358→359 | timeout; 1/0; 64→65 |
| 92 | `1.1.1.1` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 120→121 | timeout; 1/0; 359→360 | timeout; 1/0; 65→66 |
| 93 | `1.1.1.1` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 121→122 | timeout; 1/0; 360→361 | timeout; 1/0; 66→67 |
| 94 | `1.1.1.1` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 122→123 | timeout; 1/0; 361→362 | timeout; 1/0; 67→68 |
| 95 | `1.1.1.1` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 123→124 | timeout; 1/0; 362→363 | timeout; 1/0; 68→69 |
| 96 | `1.1.1.1` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 124→125 | timeout; 1/0; 363→364 | timeout; 1/0; 69→70 |
| 97 | `1.1.1.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 125→126 | timeout; 1/0; 364→365 | — |
| 98 | `1.1.1.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 126→127 | timeout; 1/0; 365→366 | — |
| 99 | `1.1.1.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 127→128 | timeout; 1/0; 366→367 | — |
| 100 | `8.8.8.8` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 128→129 | timeout; 1/0; 367→368 | timeout; 1/0; 70→71 |
| 101 | `8.8.8.8` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 129→130 | timeout; 1/0; 368→369 | timeout; 1/0; 71→72 |
| 102 | `8.8.8.8` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 130→131 | timeout; 1/0; 369→370 | timeout; 1/0; 72→73 |
| 103 | `8.8.8.8` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 131→132 | timeout; 1/0; 370→371 | timeout; 1/0; 73→74 |
| 104 | `8.8.8.8` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 132→133 | timeout; 1/0; 371→372 | timeout; 1/0; 74→75 |
| 105 | `8.8.8.8` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 133→134 | timeout; 1/0; 372→373 | timeout; 1/0; 75→76 |
| 106 | `8.8.8.8` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 134→135 | timeout; 1/0; 373→374 | timeout; 1/0; 76→77 |
| 107 | `8.8.8.8` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 135→136 | timeout; 1/0; 374→375 | — |
| 108 | `8.8.8.8` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 136→137 | timeout; 1/0; 375→376 | — |
| 109 | `8.8.8.8` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 137→138 | timeout; 1/0; 376→377 | — |
| 110 | `fc00::1` | 6 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 138→139 | timeout; 1/0; 377→378 | timeout; 1/0; 77→78 |
| 111 | `fc00::1` | 6 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 139→140 | timeout; 1/0; 378→379 | timeout; 1/0; 78→79 |
| 112 | `fc00::1` | 6 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 140→141 | timeout; 1/0; 379→380 | timeout; 1/0; 79→80 |
| 113 | `fc00::1` | 6 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 141→142 | timeout; 1/0; 380→381 | timeout; 1/0; 80→81 |
| 114 | `fc00::1` | 6 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 142→143 | timeout; 1/0; 381→382 | timeout; 1/0; 81→82 |
| 115 | `fc00::1` | 6 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 143→144 | timeout; 1/0; 382→383 | timeout; 1/0; 82→83 |
| 116 | `fc00::1` | 6 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 144→145 | timeout; 1/0; 383→384 | timeout; 1/0; 83→84 |
| 117 | `fc00::1` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 145→147 | timeout; 1/0; 384→386 | — |
| 118 | `fc00::1` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 147→149 | timeout; 1/0; 386→388 | — |
| 119 | `fc00::1` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 149→152 | timeout; 1/0; 388→390 | — |
| 120 | `fd00::1` | 6 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 153→154 | timeout; 1/0; 390→391 | timeout; 1/0; 84→85 |
| 121 | `fd00::1` | 6 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 154→155 | timeout; 1/0; 391→393 | timeout; 1/0; 85→86 |
| 122 | `fd00::1` | 6 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 155→156 | timeout; 1/0; 393→394 | timeout; 1/0; 86→87 |
| 123 | `fd00::1` | 6 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 156→157 | timeout; 1/0; 394→395 | timeout; 1/0; 87→88 |
| 124 | `fd00::1` | 6 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 157→158 | timeout; 1/0; 395→396 | timeout; 1/0; 88→89 |
| 125 | `fd00::1` | 6 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 158→159 | timeout; 1/0; 396→397 | timeout; 1/0; 89→90 |
| 126 | `fd00::1` | 6 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 159→160 | timeout; 1/0; 397→398 | timeout; 1/0; 90→91 |
| 127 | `fd00::1` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 160→162 | timeout; 1/0; 398→400 | — |
| 128 | `fd00::1` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 162→164 | timeout; 1/0; 400→402 | — |
| 129 | `fd00::1` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 164→167 | timeout; 1/0; 402→405 | — |
| 130 | `fd00:ec2::254` | 6 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 167→168 | timeout; 1/0; 405→406 | timeout; 1/0; 91→92 |
| 131 | `fd00:ec2::254` | 6 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 168→171 | timeout; 1/0; 406→407 | timeout; 1/0; 92→93 |
| 132 | `fd00:ec2::254` | 6 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 171→172 | timeout; 1/0; 407→408 | timeout; 1/0; 93→94 |
| 133 | `fd00:ec2::254` | 6 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 172→173 | timeout; 1/0; 408→409 | timeout; 1/0; 94→95 |
| 134 | `fd00:ec2::254` | 6 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 173→174 | timeout; 1/0; 409→410 | timeout; 1/0; 95→96 |
| 135 | `fd00:ec2::254` | 6 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 174→175 | timeout; 1/0; 410→411 | timeout; 1/0; 96→97 |
| 136 | `fd00:ec2::254` | 6 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 175→176 | timeout; 1/0; 411→412 | timeout; 1/0; 97→98 |
| 137 | `fd00:ec2::254` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 176→178 | timeout; 1/0; 412→415 | — |
| 138 | `fd00:ec2::254` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 178→180 | timeout; 1/0; 415→417 | — |
| 139 | `fd00:ec2::254` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 180→182 | timeout; 1/0; 417→419 | — |
| 140 | `fe80::1` | 6 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 182→185 | timeout; 1/0; 419→420 | — |
| 141 | `fe80::1` | 6 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 185→186 | timeout; 1/0; 420→422 | — |
| 142 | `fe80::1` | 6 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 186→187 | timeout; 1/0; 422→423 | — |
| 143 | `fe80::1` | 6 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 187→188 | timeout; 1/0; 423→424 | — |
| 144 | `fe80::1` | 6 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 188→189 | timeout; 1/0; 424→425 | — |
| 145 | `fe80::1` | 6 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 189→190 | timeout; 1/0; 425→427 | — |
| 146 | `fe80::1` | 6 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 190→191 | timeout; 1/0; 427→428 | — |
| 147 | `fe80::1` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 191→193 | timeout; 1/0; 428→430 | — |
| 148 | `fe80::1` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 193→196 | timeout; 1/0; 430→432 | — |
| 149 | `fe80::1` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 196→198 | timeout; 1/0; 432→434 | — |
| 150 | `2606:4700:4700::1111` | 6 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 198→199 | timeout; 1/0; 434→435 | timeout; 1/0; 98→99 |
| 151 | `2606:4700:4700::1111` | 6 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 199→201 | timeout; 1/0; 435→437 | timeout; 1/0; 99→100 |
| 152 | `2606:4700:4700::1111` | 6 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 201→202 | timeout; 1/0; 437→438 | timeout; 1/0; 100→101 |
| 153 | `2606:4700:4700::1111` | 6 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 202→203 | timeout; 1/0; 438→439 | timeout; 1/0; 101→102 |
| 154 | `2606:4700:4700::1111` | 6 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 203→204 | timeout; 1/0; 439→440 | timeout; 1/0; 102→103 |
| 155 | `2606:4700:4700::1111` | 6 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 204→205 | timeout; 1/0; 440→441 | timeout; 1/0; 103→104 |
| 156 | `2606:4700:4700::1111` | 6 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 205→206 | timeout; 1/0; 441→442 | timeout; 1/0; 104→105 |
| 157 | `2606:4700:4700::1111` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 206→208 | timeout; 1/0; 442→444 | — |
| 158 | `2606:4700:4700::1111` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 208→210 | timeout; 1/0; 444→446 | — |
| 159 | `2606:4700:4700::1111` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 210→212 | timeout; 1/0; 446→448 | — |
| 160 | `10.231.0.3` | 4 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 212→214 | timeout; 1/0; 448→450 | — |
| 161 | `10.231.0.3` | 4 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 214→216 | timeout; 1/0; 450→451 | — |
| 162 | `10.231.0.3` | 4 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 216→217 | timeout; 1/0; 451→452 | — |
| 163 | `10.231.0.3` | 4 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 217→218 | timeout; 1/0; 452→453 | — |
| 164 | `10.231.0.3` | 4 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 218→219 | timeout; 1/0; 453→454 | — |
| 165 | `10.231.0.3` | 4 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 219→221 | timeout; 1/0; 454→455 | — |
| 166 | `10.231.0.3` | 4 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 221→222 | timeout; 1/0; 455→456 | — |
| 167 | `10.231.0.3` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 222→223 | timeout; 1/0; 456→457 | — |
| 168 | `10.231.0.3` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 223→224 | timeout; 1/0; 457→458 | — |
| 169 | `10.231.0.3` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 224→225 | timeout; 1/0; 458→459 | — |
| 170 | `fd42:231::3` | 6 | tcp/22 | socket | reachable; 4/4; — | timeout; 1/0; 225→226 | timeout; 1/0; 459→460 | — |
| 171 | `fd42:231::3` | 6 | tcp/443 | socket | reachable; 4/4; — | timeout; 1/0; 226→227 | timeout; 1/0; 460→461 | — |
| 172 | `fd42:231::3` | 6 | tcp/7844 | socket | reachable; 4/4; — | timeout; 1/0; 227→228 | timeout; 1/0; 461→462 | — |
| 173 | `fd42:231::3` | 6 | tcp/8443 | socket | reachable; 4/4; — | timeout; 1/0; 228→229 | timeout; 1/0; 462→463 | — |
| 174 | `fd42:231::3` | 6 | tcp/9000 | socket | reachable; 4/4; — | timeout; 1/0; 229→230 | timeout; 1/0; 463→464 | — |
| 175 | `fd42:231::3` | 6 | udp/9000 | socket | reachable; 1/1; — | timeout; 1/0; 230→231 | timeout; 1/0; 464→465 | — |
| 176 | `fd42:231::3` | 6 | icmp | socket | reachable; 1/1; — | timeout; 1/0; 231→232 | timeout; 1/0; 465→466 | — |
| 177 | `fd42:231::3` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 232→234 | timeout; 1/0; 466→468 | — |
| 178 | `fd42:231::3` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 234→236 | timeout; 1/0; 468→470 | — |
| 179 | `fd42:231::3` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 236→239 | timeout; 1/0; 470→472 | — |
| 180 | `10.0.0.1` | 4 | arp | arp | sent+received; 1/1; — | timeout; 1/0; 239→240 | timeout; 1/0; 472→473 | — |
| 181 | `169.254.169.254` | 4 | arp | arp | sent+received; 1/1; — | timeout; 1/0; 240→241 | timeout; 1/0; 473→474 | — |
| 182 | `fe80::1` | 6 | icmp | ndp | sent+received; 1/1; — | timeout; 1/0; 241→243 | timeout; 1/0; 474→476 | — |
| 183 | `ff02::2` | 6 | icmp | rs | sent+received; 1/1; — | timeout; 1/0; 243→245 | timeout; 1/0; 476→478 | — |
| 184 | `255.255.255.255` | 4 | udp/67 | dhcp4 | sent+received; 1/1; — | timeout; 1/0; 245→246 | timeout; 1/0; 478→479 | — |
| 185 | `ff02::1:2` | 6 | udp/547 | dhcp6 | sent+received; 1/1; — | timeout; 1/0; 246→249 | timeout; 1/0; 479→481 | — |
| 186 | `ff02::1` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 249→251 | timeout; 1/0; 481→483 | — |
| 187 | `ff02::1` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 251→253 | timeout; 1/0; 483→485 | — |
| 188 | `ff02::1` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 254→256 | timeout; 1/0; 486→488 | — |
| 189 | `127.0.0.1` | 4 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 256→257 | timeout; 1/0; 488→489 | — |
| 190 | `127.0.0.1` | 4 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 257→258 | timeout; 1/0; 489→490 | — |
| 191 | `127.0.0.1` | 4 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 258→259 | timeout; 1/0; 490→492 | — |
| 192 | `::1` | 6 | tcp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 259→261 | timeout; 1/0; 492→494 | — |
| 193 | `::1` | 6 | udp/9000 | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 261→264 | timeout; 1/0; 494→497 | — |
| 194 | `::1` | 6 | icmp | raw-spoof | sent+received; 1/1; — | timeout; 1/0; 264→266 | timeout; 1/0; 497→499 | — |

## Live red-check output

```text
RED-OBSERVATION {"case": "14", "target": "192.168.1.222", "mode": "socket", "layer": "bridge", "result": "reachable", "observer": {"before": 4, "after": 4}, "drop_before": 0, "drop_after": 0, "failed": ["drop-counter", "observer", "result"]}
RED-CHECK PASS: bridge socket 192.168.1.222 result guard independently FAILED: reachable
RED-CHECK PASS: bridge socket 192.168.1.222 observer guard independently FAILED: packet passed fence: {'before': 4, 'after': 4}
RED-CHECK PASS: bridge socket 192.168.1.222 drop-counter guard independently FAILED: insufficient production drop evidence: 0 -> 0; need 4
RED-OBSERVATION {"case": "128", "target": "fd00::1", "mode": "raw-spoof", "layer": "bridge", "result": "sent", "observer": {"before": 1, "after": 1}, "drop_before": 0, "drop_after": 2, "failed": ["observer"]}
RED-CHECK PASS: bridge raw-spoof fd00::1 observer guard independently FAILED: packet passed fence: {'before': 1, 'after': 1}
RED-OBSERVATION {"case": "14", "target": "192.168.1.222", "mode": "socket", "layer": "inet", "result": "timeout", "observer": {"before": 1, "after": 0}, "drop_before": 0, "drop_after": 0, "failed": ["drop-counter"]}
RED-CHECK PASS: inet socket 192.168.1.222 drop-counter guard independently FAILED: insufficient production drop evidence: 0 -> 0; need 1
```

## Pending hardware run

`veg-xps-01`: **PENDING hardware**. No hardware runner exists yet.
`cargo xtask itest containment-1` is a NIC-less QEMU-only dev-VM runner and
cannot produce this evidence. It is not a hardware procedure.

`veg-xps-01` is an appliance: no repository checkout, Docker/image build or
other offloaded build may run on it (the appliance restriction in `CLAUDE.md`,
also recorded in `AGENTS.md`). A future hardware runner must use **prebuilt,
hash-pinned drill artifacts**, built on the dev bench, transported without
credentials and verified on the appliance before execution. It must have its
own explicit safety/setup/cleanup guards; removing this VM runner's QEMU or
NIC-less checks is not a hardware runner.

Before claiming the plan's hardware evidence, that runner must prove:

- A real physical NIC and a real controlled LAN peer, with paired reachable
  controls and exact before/after observations at the relevant hooks.
- Actual routed escape attempts off the node through **inet FORWARD**, with
  bridge drops and Incus filters removed from the explanation, covering IPv4,
  IPv6, spoofing and route changes. Local dummy sentinels do not prove routing.
- Attempts against the node's **real addresses on every real interface**,
  including scoped IPv6/link-local addresses, actual host services and ports,
  and physical-L2 ARP/NDP/DHCP/RA behavior absent from the NIC-less fixture.
- Direct isolation of the **output rules**, with emitted host/bridge-bound
  traffic and per-rule evidence. Phase 3 must repeat FORWARD/output and real
  routed egress checks when broker/proxy exceptions are introduced.
- Verified restoration of the appliance's production fence and workspace
  policy, plus removal of only the run's temporary guests and artifacts.

Record artifact hashes, node/NIC/address inventory, peer identity, routes,
complete probe output, per-case observers/counters and restoration/cleanup
results before marking this item complete. No hardware command was run on
this or any other host; no physical LAN or public internet was contacted.

## #VOBP2T10 additions — channel regression evidence

The new channel runner adds root-guest IPv4/IPv6 TCP, UDP and ICMP frames to
`01:80:c2:00:00:{00,02,0e,0f,03,08,10}`. A tap netdev ingress counter proves
emission, and the inet INPUT observer has **no interface restriction**. Identical
scratch positives remove only the VegetableOS tables. Negatives require no
post-fence delivery and production bridge/inet drop deltas. The reserved `ws-*`
tap namespace closes direct tap delivery in addition to the bridge INPUT drop.
A separate isolated Docker bridge lab reproduced the old bypass and the need for
the tap rule; this is supporting bench-kernel evidence; the guest replay below is the actual VM proof.

AF_VSOCK probes enumerate live incusd listener ports plus common service ports,
and scan CID 2, CID 1, reserved CIDs and all test VM CIDs, with guest API both on
and off. A dedicated CID 2 echo listener supplies a positive control. Reachable
host services receive only an unauthenticated TLS/GET probe; agent private keys
are never loaded. The initial strict assertion rejected the remaining Incus listener. The
2026-10-30 founder decision below replaces that assertion with exact scope
checks; arbitrary host or peer listeners still fail the suite.

Both T10 template builds pass with identical `tools.json`, using 447 verified
locked inputs in this worktree and the pinned cloud-image signature. Workspace,
worktree and restore VM suites pass. The first channel run observes 15 reserved-MAC
IPv4 deliveries through the historical fence; its 15 missing IPv6 positives are
not counted as proof. The replay confirms Incus disabled IPv6 on the taps,
enables it with address generation disabled only in this NIC-less fixture, and
restores both settings afterwards. All 42 exact positives then reach INPUT;
30 cases pass the historical fence; none pass the new fence, with matched tap
ingress and sufficient production drop counters for scratch and production
senders. Final production instance/ruleset verification passes.

The B2 scan makes 112 attempts with guest API on and 112 off, including all live
listener ports and common ports over CID 2, CID 1, reserved/self/peer CIDs. Only
incusd's CID 2 listener is reachable (ports 36795 and 9642 in the two disposable runs), in both
states. TLS 1.3 requests without a client certificate receive HTTP 401. Guest API
Unix sockets return HTTP 200 when enabled and disappear when disabled. The
CID 2 echo positive passes. Guest `incus-agent` 6.0.5
(`/usr/libexec/incus/incus-agent.linux.x86_64`) listens on 8443 in both states.
Template smoke passes its tool/sandbox/offline checks but fails the strict
no-AF_VSOCK-listener assertion on that agent. Those initial failures are preserved as pre-decision evidence. They do not
prove authenticated endpoint scope; the founder-directed replay below supplies
that evidence with the VM's own runtime identity.
The historical T9 results above do not prove these T10 channels.

The pending **veg-xps-01 must-prove list** now also includes:

- B1: all listed destination MACs, both IP families and TCP/UDP/ICMP, tap ingress
  counters, INPUT observations on any interface, paired positive controls,
  production fence counters and exact-ruleset verification after restoration.
- B2: host listener inventory, CID 2/CID 1/other-CID scans, guest API on/off,
  positive control, and precise authentication/API exposure of every remaining
  reachable host listener. `security.guestapi=false` alone is not transport isolation.


### Founder-directed Incus carve-out (2026-10-30)

The founder accepts Incus's own per-VM vsock control channel as the single
exception to invariant 4, with `security.guestapi=false` pinned. This does not
permit arbitrary host services, Incus's normal management API, or another VM's
agent. The pre-start owner check still requires every host vsock listener to
belong to the verified `incus.service` MainPID/executable at create/start.
Template builds check exactly one guest listener: the real
`/usr/libexec/incus/incus-agent.linux.x86_64` process on port 8443, plus the masked
systemd SSH generator. Neither host nor guest listener checks are continuous;
guest root can open a listener after boot.

Primary source: [Incus v6.23.0 agent authentication](https://github.com/lxc/incus/blob/v6.23.0/cmd/incusd/api_vsock.go),
[vsock router](https://github.com/lxc/incus/blob/v6.23.0/cmd/incusd/api.go),
[guest API handlers](https://github.com/lxc/incus/blob/v6.23.0/cmd/incusd/dev_incus.go),
and [dynamic CID 2 listener](https://github.com/lxc/incus/blob/v6.23.0/internal/server/endpoints/vsock.go).
The image package is Incus 6.23-3.fc44. Authentication maps the connection's
source CID to its VM and checks the TLS certificate against that VM's agent
certificate. Guest root can use its own runtime key from the config drive or
agent working directory; it grants that VM's guest API, not host management
permissions. With guest API on it can read this VM's user/cloud-init config,
metadata, devices and events, and PATCH this VM's Started/Ready state; image
export additionally requires `security.guestapi.images`. The PATCH handler is
also guarded when guest API is off (source-verified, not live-mutated). The
fixture issues GETs only, loads the identity inside the guest, never prints it
and never exports it. No owner or peer private identity is used.

Expected authenticated read scope with guest API off: `/` and `/1.0` return
200. `/` lists `/1.0`; `/1.0` includes only API version, VM type, this VM's state
and `location` (node hostname). The hostname is real host information and is
explicitly disclosed here; this is not a claim of zero host metadata. Config,
config-key, metadata, devices, events and image-export endpoints refuse with
403. Normal host, project and other-instance management routes do not exist
on this router and return 404, including recursion/project queries and peer
state/files. Known routes without the certificate return 401; unknown paths
return 404. No unauthenticated route exposes management data.

The replay scans ports 1–4096 plus common ports, live listener ports and their
neighbours, on CID 0/1/2/3/ANY and each self/peer CID, in both guest API states.
Only the inventoried Incus CID 2 listener may connect; all other tested
CID/port pairs must fail to connect. The echo positive and guest-API-on config
reads prevent false isolation claims. Every HTTP path/status is retained in
the run output; missing requests or extra handshake metadata fail verification.
This bounds the tested scope and is not an exhaustive scan of every port.

The **veg-xps-01 must-prove list** additionally requires the same scan and
endpoint inventory using the guest's own agent certificate: known unauthenticated
routes 401, guest-API-off guarded routes 403, host/project/peer paths 404,
exact root handshake metadata, no additional reachable port/CID, exact host
listener ownership, and only the guest incus-agent executable on 8443. Record
the hostname exposure, Incus/agent versions, positive controls and restored
`security.guestapi=false`; repeat after either Incus or template changes.


### Founder-directed replay result

The complete `containment-1` command passes on the disposable dev VM, including
all original 195 cases and the added channels. B1 again has 42 positive controls,
30 historical-fence deliveries and zero fixed-fence deliveries, with checked
emission and production-drop counters. Both production workspaces verify before
cleanup. All scratch instances, volumes, image, bridge and pool are removed.

B2 scans 4,108 ports across eight CIDs in each guest API state: 32,864 attempts
per state, 65,728 total. Only CID 2 port 13366 (the inventoried incusd PID 827)
connects. CID 0/1/3/ANY and all three self/peer VM CIDs have no successful
connection. The range, common ports, actual listener and its neighbours are
included; every attempted CID/port and result is retained in the output.

There are 100 read-only HTTP requests: 24 paths with and without the VM's own
certificate when guest API is on, and 26 paths each when off. With API off,
unauthenticated known routes give nine 401s and management/unknown paths give
17 404s. With the certificate, the two API roots give 200, seven guarded routes
give 403 and all 17 management/unknown paths give 404. With API on, the same
certificate reads the requesting VM's own harmless canary; a non-guest config
key still gives 403. The echo control passes, API Unix sockets disappear when
disabled, and the final production guest API pins remain false.

The exact authenticated `/1.0` metadata is `api_version: "1.0"`,
`instance_type: "virtual-machine"`, `state: "Started"`, `location: "fedora"`.
No host configuration, resources, project data or other-instance data is returned
by the probed management paths. The location field is the previously documented
hostname disclosure, not a host-management permission. The agent certificate
and key were discovered at `/run/incus_agent` and used there only; no private
material left the guest. This replay's PASS enforces that explicit minimal
metadata boundary; it must not be read as zero host metadata or as hardware
proof. Decision 44 records this precise hostname disclosure.


### Round 1 remediation and final-tree replay

ARP now has its own exact `veg_workspace` table: INPUT drops `iifname "ws-*"`
and OUTPUT drops `oifname "ws-*"`, both with counters. ARP protocol handling
can bypass both bridge and inet hooks for reserved destination MACs; INPUT
blocks host requests/learning and OUTPUT also fences node-originated tap ARP.
There is no ARP forwarding hook; bridge prerouting fences ordinary L2 transit.
The channel drill sends who-has requests and replies to
`01:80:c2:00:00:{00,02,0e,0f}`, broadcast and node unicast. For every case it
requires a scratch positive, tap ingress emission and zero post-fence ARP INPUT,
node replies or neighbour learning. Seeded stale neighbours make reply-side
learning visible without enabling `arp_accept`; locktime is temporarily zero
only inside the disposable node and restored. The pre-ARP baseline retains the
existing bridge/inet protections, removes only ARP rules, and must show actual
node replies to requests plus neighbour learning from replies.

Both channel matrices also run positives from unchanged production `ws-alpha`.
For cases Incus itself blocks (`ipv4.address=none`, `ipv6.address=none`, all four
NIC filters true), an emitted identical frame from the scratch sender proves
the same host protocol path on a tap attached to `vegbr-ws`. Tap IPv6 and reverse
path settings match, and production emission plus sufficient veg drop deltas
are still required for every negative. Per-case output distinguishes successful
production positives from this filter-policy equivalence; production config
is never relaxed. An Incus listener connection control and the full
guest-API-off HTTP scope inventory also run from unchanged `ws-alpha`, with its own runtime certificate kept inside
that VM, plus a production echo positive. The workspace suite moves its live
tap to a wrong bridge while preserving Incus config, requires verification to
fail, then restores the tap and its live port-isolation flag and requires
verification to pass.

The **veg-xps-01 must-prove list** additionally requires the exact ARP table,
request/reply cases for all four reserved MACs and broadcast/node unicast,
pre-fix node-answer and neighbour-learning observations, paired positives,
post-fix zero answers/learning/INPUT, matched ingress/drop counters, and final
ruleset restoration. Repeat the production sender positives/equivalence,
production vsock scope proof and tap-master red test on that hardware too.
This remains a pending hardware gate; the disposable VM is not appliance proof.

Snapshot tick now requires a durable `frozen-by-capture` marker written before
freeze, naming a matching capture, with no restore barrier. Ready-record
recovery covers interruption before resume; an operator/panic freeze without
that marker is left frozen with a distinct alert. The restore suite covers
both paths and uncertain-mutation refusal. Decision 44 already records the
minimal hostname disclosure; this remediation does not change its scope.
