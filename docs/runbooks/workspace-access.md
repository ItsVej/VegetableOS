
### Registration on existing workspaces

Every workspace start, including a repeat start of a running VM, runs the fixed
T54 guest installer through the shared warning-tolerant, 30-second Incus runner.
It registers the credential-free stdio command `/usr/local/bin/veg-guest mcp`
in ubuntu's Codex, OpenCode, Claude and MCP JSON configurations. Only the
`veg-mcp` command and transport fields are updated; other server keys and other
servers survive. Codex receives a 930-second tool timeout and scoped-token
forwarding defaults when absent. Configs are private (0600), owned by ubuntu;
only installed clients receive configs.
Codex TOML is parsed and serialized with a verified semantic round trip (comments
and formatting may change); JSON is parsed and serialized. Invalid syntax,
unexpected server object types, non-regular files and symlink traversal leave
that file untouched. Each file is replaced atomically using directory descriptors
and `O_NOFOLLOW`, with root-owned 0640 content readable by ubuntu's group.
No token or credential is written: the guest MCP reads its existing scoped
`/run/veg-task-token`.

Registration errors do not prevent workspace use. Canopy shows a closed
registration status; fix configuration syntax/paths and start again to retry.
Status reflects the last start, rather than continuously inspecting guest files.
Workspaces not yet started show “Not checked”.

The host image does **not** ship a guest-compatible `veg-guest` binary: it is
built separately with the Ubuntu workspace template and its provenance. There is
therefore no exact host-image binary to deliver safely. When the guest binary is
absent or unusable, configs are untouched and Canopy shows “Template refresh
required”. Refresh those old workspace templates through the signed template
refresh workflow, then start them again. No download or replacement binary is
introduced by this installer.

### Default same-node access (decision 67)

Use `list_workspace_peers {}` to discover other workspaces by plain name and
running status. Call `run_in_workspace` with that plain name as `target`.
Every local workspace pair is allowed without stored policy or passkey; the
retired operator VMs are excluded. Cross-node, self and stopped targets are refused.
The node still validates live instances, panic and restore barriers, serializes
execution, returns typed BUSY on lifecycle lock contention after 20 seconds,
and runs as ubuntu with a 900-second ceiling and 8192 output bytes.
The default rate is 30 admitted calls per minute per pair and 30 requests per
minute per source. No workspace is auto-started.

The old policy lived in the `policy` table of
`/var/lib/vegetableos/workspace-access.sqlite3`, not a separate policy file.
On first access after upgrade, schema migration records `pair-policy-removed`,
records the old value’s SHA-256 and pair count (null when absent or malformed; the digest is null only when absent), and drops that table atomically. The journal log is emitted only after commit; repeated opens do nothing.
Existing audits survive. Canopy pair settings and the owner policy endpoints
have been removed. Old pending pair approvals are no longer accepted.

### Inspect command activity

On the affected node, run `sudo veg-node workspace-access-audit` from the owner's
SSH session or local console. It prints the latest 40 events as JSON, newest first,
with time, source, target, phase, call ID, command digest and completion/refusal
details. It includes no policy or command output. Read the data as untrusted.
This local root-only diagnostic remains available during panic; it needs no
`sqlite3` tool and exposes no new hub, guest or fleet MCP endpoint. It can trigger
the one-time migration on first use.

Audit rows are immutable during their retention window. A dedicated SQLite
retention trigger alone prunes rows older than 30 days; the delete guard permits
only those expired rows. Retention is by age only, so a flooding workspace cannot
evict recent events; the per-source rate caps bound the table's size. Retention
follows the node clock: a forward clock jump of more than 30 days would prune
every row at the next insert.
Updates remain forbidden. Invalid targets and requests beyond 30 per source per
minute are refused before audit writes. Requests within that bound, including
other refusals, are audited; this bounds refusal spam per source.
Retention is local application storage, not protection against root tampering.

A compromised workspace can reach every other workspace on its node. Commands run as ubuntu in the target, exposing its files, any credentials stored there, task capability, model access, tenant tools, approved egress and T3 sign-in. Stop or delete the compromised workspace and rotate copied credentials; stopping access does not undo copied tokens or external effects.
