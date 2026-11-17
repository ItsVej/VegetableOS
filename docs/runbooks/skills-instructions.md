# Fleet skills and instructions

In Canopy Settings, **Global instructions** is available only to the signed-in
owner, and each workspace's **Instructions** tab links to it. Global instructions
are the fleet AGENTS.md. Add a skill by HTTPS GitHub repository URL; the hub pins
the current commit when you save. **Update to latest** re-pins on the next save,
and **Remove** drops it; branches never float. Saving reports **Saved on the hub**;
each machine's delivery is shown separately as delivered, waiting or not delivered
with its reason.

The UTF-8 fleet AGENTS.md is limited to 64 KiB. The hub stores the complete
configuration and fetched contents atomically, mode 0600, under
`/var/lib/vegetableos-hub/instructions.json`, owned by its service user. GitHub's
commit/tree APIs bind the selected tree to the exact commit; every selected tree and downloaded
blob is independently checked against its Git SHA-1 object digest. The commit
metadata remains trusted over authenticated GitHub TLS. No repository code,
hooks, Git subprocesses, submodules, LFS smudge filters or executables run.
Repository URLs accept only `github.com` and `codeload.github.com`; transport uses
only `api.github.com`, refuses all redirects and sends no credentials.

There are at most 16 skills, 128 files per skill, 32 KiB per file, 128 KiB per
fetched skill and 192 KiB of total configuration content. Paths are restricted to
safe printable relative components (including spaces and `+` within skill files).
Source subdirectories cannot contain leading-dot components. Symlinks, submodules, traversal, binary/non-UTF-8
content, LFS pointer files, `.git` and `.gitmodules` are rejected. SKILL.md must
have YAML frontmatter with nonempty string name and description. Executable
mode is ignored: installed files are regular 0644 files.

Each adopted node receives the durable revision over the existing certificate
bound polling relay. Offline nodes catch up on reconnect; errors retry with
exponential backoff from 30 seconds to 30 minutes, including the local hub node. The
combined hub/node receives it through the local owner control socket. The node
stores `/var/lib/vegetableos/instructions.json` mode 0600, refreshes every running
workspace, and reapplies on each start (including repeated starts). Stopped
workspaces apply on start. A failed start delivery fails the start. A lost reply
can replay this idempotent operation. The UI reports acknowledgement of the
whole configuration per machine; each skill shares that revision/status.

The template's `/usr/share/vegetableos/AGENTS.md` is always the fixed header.
Fleet text is appended under **Owner fleet instructions**. The composed file is
root-owned 0644 at `/etc/vegetableos/fleet-instructions/AGENTS.md`, linked from
`/workspace/AGENTS.md` and `/workspace/CLAUDE.md` only when no repository-owned file
exists there. Existing files at those two paths are never displaced, and a file an
earlier release displaced as `.veg-displaced-<timestamp>-<name>` is moved back. Skills use the dedicated
`fleet-<folder-name>` namespace under `/etc/vegetableos/skills/`, with CLI links
only when that CLI's `/usr/local/bin` executable exists:

| CLI | Global instructions | Skills | Documentation reference |
| --- | --- | --- | --- |
| Codex | `/home/ubuntu/.codex/AGENTS.md` | `/home/ubuntu/.agents/skills/` and compatibility `/home/ubuntu/.codex/skills/` | [Instructions](https://developers.openai.com/codex/guides/agents-md), [skills](https://developers.openai.com/codex/skills) |
| Claude Code (if installed) | `/home/ubuntu/.claude/CLAUDE.md` | `/home/ubuntu/.claude/skills/` | [Memory](https://code.claude.com/docs/en/memory), [skills](https://code.claude.com/docs/en/skills) |
| OpenCode (if installed) | `/home/ubuntu/.config/opencode/AGENTS.md` | `/home/ubuntu/.config/opencode/skills/` | [Rules](https://opencode.ai/docs/rules/), [skills](https://opencode.ai/docs/skills/) |

| Grok | `/home/ubuntu/.veg-grok/AGENTS.md` (`GROK_HOME`) | `/home/ubuntu/.veg-grok/skills/` | [Rules](https://docs.x.ai/build/features/project-rules) |
| Pi | `/home/ubuntu/.veg-pi/AGENTS.md` (`PI_CODING_AGENT_DIR`) | `/home/ubuntu/.veg-pi/skills/` | [Resource loader](https://github.com/earendil-works/pi-mono/blob/main/packages/coding-agent/src/core/resource-loader.ts) |
| Muse | `/home/ubuntu/.veg-muse/config/muse/AGENTS.md` (private XDG config) | `/home/ubuntu/.veg-muse/config/muse/skills/` | [Context](https://dev.meta.ai/docs/muse-code/configuration) |
| Antigravity | `/home/ubuntu/.gemini/GEMINI.md`; ACP receives composed text through its native append extension | `/home/ubuntu/.gemini/config/skills/` | [Rules](https://antigravity.google/docs/rules) |

The installer checks every installed service, including private launcher profiles.
Private Grok, Pi and Muse directories remain user-owned mode 0700. Existing files
are displaced rather than discarded; project instructions remain in the repository.

The pinned Antigravity ACP 1.4.1 does not inject its linked global `GEMINI.md` into
model requests. On `session/new`, `session/load` and `session/resume`, the gateway
therefore reads the composed file and supplies it through the native
`_meta.antigravity.systemPrompt.append` extension. Existing client append text,
MCP definitions and unrelated metadata are preserved. No prompt is sent to the
host or a separate provider. New/resumed sessions load the latest installed text;
already-running sessions follow their native context-refresh behavior.

The opt-in native probes for Antigravity, Grok and Muse assert synthetic instruction
markers in actual coding requests as well as exercising file/MCP tools, cancellation
and resume where supported. Auxiliary title/reminder requests are separate from
coding turns. These probes use synthetic loopback model responses, not real accounts.

Canonical files/directories are root-owned and not writable by ubuntu. Home and
workspace directories remain writable, so an agent can replace a link for its
current session; every start restores it. Delivery traverses paths with directory
descriptors and `O_NOFOLLOW` to refuse guest symlink redirection. This guidance
is not a security boundary and grants no envelope expansion. Fleet MCP,
Assistant, guests and tenant MCP have no configuration mutation route; existing
`add_skill` remains a catalog proposal subject to its existing approval path.

No live GitHub requests, VM provisioning, image builds or fleet tests were run
for this implementation. Local fixtures exercise delivery and hostile paths.

Outside `/workspace`, non-link entries at managed link destinations are moved beside the
destination as `.veg-displaced-<timestamp>-<name>`. Inspect these copies to recover local guidance.
Home/workspace link failures produce bounded warnings; canonical `/etc` failures
refuse delivery. Managed files are replaced on each sync; this is intentional.

Starts wait up to about 60 seconds for the Incus agent and mounted workspace disk
before guest configuration and token delivery. Runtime VMs do not use this path.
GitHub fetches walk to the selected directory first, then visit only its subtree;
there are at most 128 subtree directories. Canopy refreshes configuration once a minute.
GitHub allows 60 unauthenticated API requests an hour per IP address. A new skill
costs about one request for its commit, one per directory from the repository root
down to it, one per subtree directory and one per file, so a deeply nested skill, or several new skills saved together, can reach that
limit. Canopy then shows GitHub's refusal; save again after the hour resets. Skills
already fetched at the same commit are reused and cost no requests.
After a delivery failure a machine retries with growing delays, up to 30 minutes.
A newly saved revision skips the earlier revision's backoff and is sent once any
in-flight delivery finishes.


## Workspace skills (decision 65)

Settings keeps the fleet editor. Each workspace's Set up section can add a pinned
skill targeting that workspace. A skill's optional `workspaces` list contains
`node-id/workspace-name` identities. Omitted or null means all workspaces (including
existing settings); `[]` means none. Changing targets removes the managed skill
from former targets on sync or their next start. Built-ins remain included.

On the owner's computer, use `veg workspace skills list|add <source.json>|update
<source.json>|remove <name> --hub https://canopy.example --session <cookie-header-file>`.
The session file contains the Cookie header value from the owner's existing Canopy
session, including Cloudflare Access when required. Protect it as a credential and
remove it after use; sessions expire and the CLI does not create another login path.
The hub refuses redirects and the CLI never sends credentials to guests. Source JSON
contains `name`, `repo`, `subpath`, exact `commit`, `enabled`, and optional `workspaces`;
`files` are fetched and verified only on the hub. Update replaces that skill's source
and preserves omitted target/exclusion fields; explicit fields replace them; remove deletes it fleet-wide. No passkey or new guest egress is required.


Per-workspace toggles can exclude a workspace from an all-workspaces skill using
`excluded_workspaces` (default empty). Explicit exclusions win over inclusion.
Workspace Set up changes only this workspace; Settings manages the source/pin and
fleet-wide removal. Drafts retain their original revision and stale saves return
409; reload before retrying. Target lists are stripped from guest deliveries.

Upgrade every node to this release before saving targets or exclusions. Older
nodes deliberately reject unknown configuration fields and report pending sync;
they retain their last applied configuration until upgraded. This task starts on
T61 as assigned; restacking after T64 must combine this Set up with T63's section.
Session cookie files must be private (`chmod 600`) and contain only the header
value, without the `Cookie:` prefix. CLI list omits cached skill contents.


## Direct GitHub work

For owner-requested repository work, an authorized workspace GitHub account can
use `git push` and `gh pr create` directly. A tenant `request_publish` proposal is
for the separate host-managed publisher and does not block these direct commands.
The publisher keeps its existing exact-change approval and binding checks.
Inherited template tool descriptions are migrated without changing owner text.

## Workspace AGENTS.md (decision 65)

Canopy's workspace **Instructions** tab includes the optional workspace addition and a
preview of the composed text. The installed file
combines the unchanged built-in guidance, fleet text, then workspace text, with
separate headings. Save pushes to running workspaces through the existing node
sync, and stopped workspaces apply on start. Clear removes only the workspace
addition; built-ins and fleet text remain. The fleet editor stays in Settings.
Markdown is plain text, rendered as escaped text in previews, with the same safe
file delivery as fleet guidance. Each workspace file has the fleet file's 65,536
UTF-8 byte limit. The existing aggregate 196,608-byte content/400,000-byte wire
limits still apply, with at most 256 workspace entries. Only the selected text is
sent to a guest; node/workspace keys are stable across same-name recreation.

On the owner's computer:

```sh
veg workspace agents-md show node-id/workspace --hub https://canopy.example --session /private/cookies
veg workspace agents-md set node-id/workspace ./AGENTS.md --hub https://canopy.example --session /private/cookies
veg workspace agents-md clear node-id/workspace --hub https://canopy.example --session /private/cookies
```

These use the same signed-in owner cookie file as skills commands, without another
passkey. Show prints only the optional workspace addition. Omitted `workspace_agents`
in old owner edits preserves saved additions; an explicit empty map clears them.
Old configurations migrate with an empty map and unchanged revision. Update all
nodes before editing workspace text, as with targeted skills. Fleet MCP, Assistant,
guests and tenant MCP cannot edit either file. No guest egress or credential flow
is added. Existing guest instruction links are refreshed by the host-delivered
script; image builds and live fleet validation remain parent bench work.

## Installed workspace skills

The workspace Skills page also lists skills installed directly by the owner or
an agent, including `npx skills add` installations. It reads skill names,
descriptions and locations from the running workspace's standard global skill
directories and standard `/workspace` project skill directories as the `ubuntu` user. Links shared between clients appear once.
This inventory does not execute skills or import them into fleet configuration.
Start a stopped workspace to inspect its installed skills. Managed skill settings
and their existing save/apply behavior remain separate.
