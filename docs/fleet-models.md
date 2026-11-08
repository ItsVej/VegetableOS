# Shared fleet model access

Sign into providers once in Canopy on the hub. Its initial model-connection
approval remains required. All workspaces use those accounts through their own
node broker; no provider login or provider key belongs inside a workspace or on
a second node. Harnesses keep their native provider-family model lists and the
hub's native session-affinity settings apply across the fleet.

An adopted node starts `vegetableos-model-relay.service`. Its existing broker
keeps workspace authentication, revocation, pause, restore barriers and usage
accounting. The broker forwards to loopback port 8318 without a vendor key. A
separate root host relay discovers the hub, verifies its pinned fleet CA and
connects with the node's existing TLS client identity. It never retries an
inference request after sending it.

The hub's existing node ingress verifies both enrollment and the node ID in the
request path, and rechecks enrollment during open connections. Only inference
and model-list paths reach the root-owned model-ingress Unix socket. The serving
hub process cannot read the provider key; the separate root ingress inserts it
for the fixed loopback CLIProxyAPI origin. Native request bodies and session
headers pass through, while guest authorization, cookies and arbitrary headers
do not. Provider model availability and request limits remain CLIProxyAPI's job.
Dropping a stream closes its upstream driver. Cancellation cannot undo usage
already accepted by a provider.

## Joining machines

A personalised fleet stick discovers its pinned hub and lists the machine as
awaiting approval. An unpersonalised installation advertises a discovered node;
compare its console fingerprint and enter its console pairing secret in Canopy.
Both paths finish with a node-verified owner passkey approval. Sharing a LAN or
holding a stick's join credential never approves a machine.

Generic/manual hubs also run LAN discovery after their owner is configured.
They generate a stable local discovery identity without a fleet join credential;
this does not make an unrelated personalised stick belong to that fleet. Existing
fleet sticks retain their ID, pinned hub key, expiry and remaining-use checks.
Regenerate expired or unrelated fleet media for the intended hub, or use the
console-pairing path. A timer reconciles the adoption firewall and listener.

Remote models require an installed version containing the relay services. Older
nodes must update first. Existing incompatible model configurations are refused
rather than overwritten or silently copying provider credentials. Hub downtime
fails requests closed; it never switches to metered credentials. Provider sign-in
is managed on the hub, not repeated on each node.
