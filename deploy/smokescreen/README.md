# Workspace egress

The guest endpoints are pinned in `veg_common::egress`: `10.231.0.1:8444`
(broker integration seam) and `10.231.0.1:4750` (CONNECT proxy). Broker must
bind that address directly (`listen: "10.231.0.1:8444"`,
`guest_bridge_address: "10.231.0.1"` in the host config) and authenticate the task independently.
Its unit permits exactly localhost and `10.231.0.0/16`, orders after Incus, and
retries failed binds every two seconds without a start limit. It can therefore
start before or after on-demand bridge creation; before creation it remains
unavailable until a retry succeeds. There is no DNAT or broker relay: guest
source IPs reach the broker unchanged for its per-peer header limits. No secrets
or approval capability are attached to these addresses.

The bridge is `10.231.0.1/16`; DHCP, DNS, NAT and IPv6 remain disabled. A project
name deterministically chooses a guest IPv4 address. Host-owned source mappings
in `/var/lib/vegetableos-egress` reserve addresses, including after deletion;
collisions linearly probe the next free slot in a fixed 254 × 254 pool, under
the workspace lock. Permanent reservations keep that choice stable on restart. Incus pins each
NIC's address, MAC and port isolation. The node provisions a persistent static
netplan file through Incus's existing agent vsock channel on start. There is no
default route, resolver, extra vsock listener or cloud-init datasource. A root
guest can alter its own routes; nftables still enforces the boundary.

The `vegetableos-egress` service exposes only the bridge listener. Its guard
reads a host-owned exact-domain JSON list per template from
`/etc/vegetableos/egress/<template>.json` and selects the template using the
source mapping, never a guest header. The shipped template list is empty.
Missing identity/policy files deny. Owner policy provisioning must write lists
atomically; `request_egress` never writes them. Passkey application is node-local through `veg-node approve egress` (see below).

Only CONNECT to exact lowercase DNS names on port 443 is supported. Plain HTTP
is deliberately unavailable; no beta template requires it. Resolution requests only A records; AAAA is ignored, so dual-stack names work.
Every returned IPv4 answer must be public. Private, loopback, CGNAT, link-local/metadata,
reserved and multicast answers deny the entire request. The checked numeric IP
is passed to smokescreen, eliminating a second DNS lookup/rebinding window.
TLS remains end to end. The guard discards all guest headers, including roles
and proxy credentials. Smokescreen's own public-address checks remain enabled;
it listens only on loopback port 4751 behind the guard. This split allows source
identity policy and CONNECT-only enforcement without a smokescreen fork. The
systemd guard permits resolver traffic only through localhost; nodes must use
the local resolver stub. Neither service has credentials or capabilities.

**An allowed host can still receive uploaded data.** An allowlist is destination
control, not data loss prevention. CONNECT does not validate the protocol inside
the tunnel. No claim is made that allowed HTTPS content is safe.

`python3 -m unittest discover -s deploy/smokescreen -p 'test_*.py'` tests the guard.
`cargo xtask itest egress` runs only on the dev bench with a dev-VM ISO rebuilt from this commit and the
workspace template. It mutates only the disposable offline dev VM, including a
fake public-IP upstream; it must never run against an appliance or this host.

The guard uses IP_FREEBIND so it can start before Incus creates the bridge, and
systemd retries failures without a start limit. Headers have a ten-second total
deadline. Each source has at most eight concurrent handlers (EGRESS_SOURCE_LIMIT);
active tunnels end after one hour (EGRESS_TUNNEL_SECONDS). Inet INPUT also caps
confirmed connections at 64 per source across the broker and proxy ports, evaluated
only on new connections. Each ensure() atomically replaces the fence tables,
resetting the dynamic egress_sources set; existing connections survive and are
not counted again. The cap therefore bounds new connections since the latest
ensure(), not all connections still alive across workspace create/start calls.

Pending egress requests are Untrusted and capped at eight per workspace per
rolling minute, atomically in the ledger. No schema version changes: the
Approval carries task, expiry and digest; its actor is the authenticated
workspace. Digest-linked Decision records store ordered host chunks (up to 128
ASCII bytes in detail) with request labels egress-host-N-port-443. Concatenate
chunks in numeric order to recover the exact host. The digest preimage is
vegetableos/egress/v1, workspace, task, host, decimal port and decimal expiry,
separated by NUL bytes. The node recomputes it before issuing an approval.

All guest-authored egress request records are `Untrusted`, including the
`egress-host-*` Decision chunks. Their `Deny` / `ApprovalRequired` fields encode
pending request metadata in the existing schema, not host policy decisions.
Rollups, Vej scoring and other decision consumers must filter on trust before
interpreting policy decisions; the label identifies chunks for preimage recovery.

## Node-verified workspace grants

`veg-node approve egress WORKSPACE REQUEST_LEDGER_ID --prepare` validates the untrusted
preimage and issues a canonical pending operation. The matching `--approval FILE` consumes
an owner assertion before appending a Trusted Consumed approval to the per-node ledger and
atomically writing `/etc/vegetableos/egress/workspaces/WORKSPACE.json`. This file maps exact
hostnames to Unix-second expiry values. The guard uses the host source mapping's `workspace`,
adds only that workspace's unexpired grants to the template list, and rechecks on each CONNECT.
Missing workspace grants add nothing; malformed grants fail closed. Existing tunnels keep their
one-hour cap. Pending requests, guest headers and ledger records alone cannot change policy.
Expired/replayed/mismatched/unpinned assertions cannot write grants. Removal stays a local root
edit, serialized with `workspaces/policy.lock` and written atomically. See
[owner authorisation](../../docs/owner-authorisation.md) for the command and signed fields.

## Owner-selected network access

The root-owned workspace network grant is also consumed by the sandboxed proxy.
It contains only permissions and protected IPv4 addresses, and is readable (0644
under a 0755 directory), never writable, by its DynamicUser. Legacy settings are
migrated by tmpfiles. With internet enabled, arbitrary public IPv4 destinations
and ports need no hostname approval. With LAN enabled, RFC1918 devices are
reachable too. The guard checks every DNS answer, rejects known appliance/control
addresses and other guest classes, and pins the selected numeric address. Public
connections use smokescreen; explicitly approved LAN traffic connects directly
under the guard's scoped sandbox. HTTP forwards origin-form requests and removes
proxy credentials; CONNECT preserves end-to-end bytes. Without the selected
permission, existing exact hostname grants retain their original scope.
