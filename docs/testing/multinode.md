# Multi-node operation (#VOBP8T3)

Run `CARGO_INCREMENTAL=0 cargo xtask itest multinode --hermetic` locally.
This executes two in-process node principals through the production ingress,
independent command delivery/replies, per-node task and metrics aggregation,
offline/unknown refusal, and a real TLS stolen-certificate test against the
production accept loop. Credential activation tests reject substituted keys,
issuers and node identities. The hub also delivers to the real node console listener using the correct pairing
secret and verifies its durable receipt and Delivered state. This uses only the
`test-support` Cargo feature; production builds expose no hook. No VM or physical
LAN is exercised.

On the installed fleet, after adoption and activation, verify in Canopy that
both machines have their selected names and state. Call fleet MCP `status`,
`list_workspaces` and a workspace-scoped `start_work` for each exact internal node ID.
Verify the selected node executes and the other node remains unchanged. Submit
an owner assertion to the other node and verify its node-side verifier refuses.
Disconnect one machine for 120 seconds: Canopy must show Offline and control
must refuse. Reconnect it: telemetry restores Ready, including if adoption's ack
was lost. Reboot each node and verify receipt activation and hostname retry.

After the nightly export timer runs, `/owner/ledgers` must contain seven daily
exports for each node. Exports are node-attributed, untrusted data; their embedded
trust fields never grant authority. The hub retains a seven-day window.

Use a disposable credential copy on the host to check that it can submit only
its own reports and poll only its own command queue. It must not access owner
routes, another node's reports/results or any approval route. Never put this
credential in a guest. Probe ports 443 and 9443 from a workspace and runner;
both must remain unreachable. Check LAN-only bootstrap binding and nft rules.

Physical multicast, DHCP/address changes, installed systemd ordering, host
hostname application, firewall packet controls, hardware passkeys and power-loss
recovery remain live-only. Hermetic success does not claim these checks passed.

## Legacy receipt reissuance

Receipts issued with a remote server leaf for `veg-hub.local` must be reissued
through owner-approved adoption before that node reconnects. The hub cannot
detect such receipts from the client certificate (client leaves never carry
`veg-hub.local`), so it relies on that reissuance: a legacy node could otherwise
present its `veg-hub.local` server leaf to other nodes. No beta node was issued
one. Only the hub keeps a server leaf for that name.
