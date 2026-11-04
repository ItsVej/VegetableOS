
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

Workspace deletion forgets every incoming and outgoing workspace-access pair
before deleting the VM, in the existing lifecycle lock. Policy removal and its
`workspace-deleted-policy-forgotten` audit event are one SQLite transaction.
Unrelated pairs and their incarnation bindings survive. A later deletion failure
leaves the removed permissions revoked; pending approvals bind the previous
policy digest and must be prepared again.

Audit rows are immutable during their retention window. A dedicated SQLite
retention trigger alone prunes rows older than 30 days; the delete guard permits
only those expired rows. Retention is by age only, so a flooding workspace cannot
evict recent events; the per-source rate caps bound the table's size. Retention
follows the node clock: a forward clock jump of more than 30 days would prune
every row at the next insert.
Updates remain forbidden. Invalid pairs and requests beyond 30 per source per
minute are refused before audit writes. Requests within that bound, including
other refusals, are audited; this bounds refusal spam per source. Policy writes
and their `policy-applied` event (previous digest and pairs) commit atomically.
Retention is local application storage, not protection against root tampering.

Commands run as ubuntu in the target, so the source gets everything the target can do: its `/run/veg-task-token` (model access and budget, tenant tools, outgoing workspace permissions), its approved egress and T3 sign-in in opted-in workspaces, and its files and any credentials stored in it. Access chains: A → B plus B → C lets A reach C. Revoke every remaining path to remove reach; revocation does not undo copied tokens or external effects.
