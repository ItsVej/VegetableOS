# Workspace MCP servers (#VOBP9T67)

Signed-in owners can add, remove and list workspace MCP servers in Canopy or with
`veg workspace mcp list NODE/WORKSPACE`, `add NODE/WORKSPACE NAME ENTRY.json`, and
`remove NODE/WORKSPACE NAME`, using the same `--hub` and private `--session` file as
skills and AGENTS.md. The session-only `/owner/instructions` API accepts
`workspace_mcp`, keyed by `node/workspace`, with named entries:

```json
{
  "docs": { "type": "remote", "url": "https://example.com/mcp", "env_names": ["API_KEY"] },
  "local": { "type": "stdio", "command": "/usr/bin/python3", "args": ["/workspace/server.py"], "env_names": [] },
  "clock": { "type": "catalog", "package": "clock" }
}
```

`veg-mcp` is reserved and always registered. Managed entries use `veg-owner-NAME`
in each harness, reserving that namespace for VegetableOS; unrelated T3 Code MCP
entries survive. Codex uses `mcp_servers`, OpenCode `mcp`, and Claude-compatible
configs `mcpServers`; no new harness or model route is enabled by this task.
Custom stdio commands must already be executable in the guest; missing commands
are skipped with a warning while other entries and removals still apply. Owner changes use
the revisioned instruction push on save and workspace start. Root-only node control
verbs are `workspace-mcp-list WORKSPACE`, `workspace-mcp-add WORKSPACE NAME JSON`
and `workspace-mcp-remove WORKSPACE NAME`; the hub normally uses `instructions-sync`.
Direct node edits are local recovery controls: the hub remains authoritative and
the next owner save replaces local overrides. Use the owner CLI/API for lasting
changes. None are exposed through fleet MCP, tenant MCP, guests or the Assistant.

## Secrets and network

VegetableOS never accepts env or header values. Unknown fields are rejected.
Only uppercase environment variable names are accepted. Set these in T3 Code for
this workspace. Codex stdio passes named variables through; OpenCode and
Claude-compatible stdio use their environment interpolation syntax. Remote entries accept at most one environment name, which supplies a bearer token via harness
environment interpolation; authenticated entries require HTTPS. Set the value
entirely within T3 Code. Optional
`sse: true` explicitly selects legacy SSE in Claude-compatible harnesses.
OpenCode negotiates its remote transport automatically.
Codex supports streamable HTTP only: SSE entries are skipped there with a delivery
warning; use HTTP endpoints when configuring all harnesses.

The conservative literal heuristic rejects URL userinfo, queries, fragments,
percent escapes, whitespace and path components longer than 64 characters.
Arguments reject assignments, URL-like strings, header syntax, credential-related
flags/words (including key, auth and bearer), control characters and long opaque components. Both
paths and arguments reject common credential prefixes (sk-, GitHub/GitLab/Slack
tokens, AWS/Google keys and JWTs) and opaque letter-and-digit strings of 24 or more
characters. These conservative rules may reject legitimate opaque IDs. This catches common embedded credentials; it cannot
recognize every possible secret disguised as an ordinary path or argument.
Malformed MCP configs or missing template binaries produce delivery warnings and
leave affected files untouched; they never prevent workspace startup.
Rejected input and guest configuration content are never echoed in diagnostics.
Remote HTTP endpoints need internet access for this workspace. Adding an entry
never changes egress policy; T68 supplies the internet checkbox. No guest package
manager or installer is run.

## Catalog maintenance

The static [catalog](../../catalog/mcp/catalog.json) currently includes two small
first-party, Apache-2.0 reference tools: UTC clock and workspace isolation guidance.
Their [package](../../catalog/mcp/reference.py) uses only Python's standard library
and performs no network access or filesystem reads. Packages are fetched from the
repository into the host binary at build time, with an exact version and SHA-256;
the node checks the payload before pushing it through the same stdin delivery as
skills. There is no runtime download or transitive dependency resolution.

To add a package, review source and dependency licences against `deny.toml`, vendor
its complete offline payload, pin a version and SHA-256 in the catalog, extend the
host package resolver and API package enum, and add a protocol/integrity test.
Never replace this with guest-side `npx` or `uvx` downloads. Changing reference.py
requires updating its version, catalog hash and host version check together.

## Audit and migration

Missing `workspace_mcp` defaults to empty; older clients preserve the map when
omitting it. Saves record a write-ahead revision event (no secrets) in the private
hub `workspace-mcp-audit.jsonl`. Node instruction sync records the revision in
`instructions.audit.jsonl` before persisting and delivering it. Failed attempts
can be present in these journals; successful revision acknowledgements remain in
the existing instruction delivery status. This deliberately audits before writing
so a filesystem failure never allows an unaudited mutation.

```mermaid
flowchart LR
    Owner[Owner session] --> API[Revisioned instruction API]
    API --> Audit[Private audit journal]
    API --> Node[Root node control]
    Catalog[Pinned offline catalog] --> Node
    Node --> Push[Scoped instruction push]
    Push --> Guest[Agent MCP configs]
    T3[T3 Code environment] --> Guest
```
