# Assistant and Rakazo removal

Founder decisions 69 and 70 remove the Canopy operator assistant and Rakazo team bot.
Agents run in T3 Code workspaces. Workspace OpenCode, its upstream MIT notice,
recipe verification, runtime profiles, tenant MCP and workspace model routes remain shared infrastructure.

Upgrades retire the host renewal and proxy units without deleting VM disks or state.
`sudo veg-node workspace list` reports leftover `op-operator` and `bot-rakazo` VMs,
with the exact `sudo incus delete --force NAME` command. This command deletes data;
the owner decides when to run it. No VM or data is automatically deleted.
Legacy config fields remain parseable but are ignored. Legacy operator MCP tokens are rejected.
Deny-only fences remain for old VM bridges and do not read old ingress state.

The complete ledger remains available through `sudo veg-node ledger read <UTC-day-since-1970-01-01>`.

Owners may revoke the old Cloudflare operator service token and its dedicated `/mcp` Service Auth app if no manual fleet MCP clients use it. Remove the former Rakazo guest-domain Access app and DNS route if present. After inspecting retained data, owners may delete the old secrets under `/etc/vegetableos/assistant` and the unused operator Access identity files. No automatic external changes or secret deletion occur. Old verified installation media retain their public fleet MCP route solely to preserve the verified tunnel digest; the retired secret is never imported.

The old Rakazo comment in the fleet tunnel template is deliberately retained byte for byte: verified installation media hash the complete rendered file, including comments. Golden digest tests cover old media with and without a public MCP route. The comment does not enable any guest-domain route.
