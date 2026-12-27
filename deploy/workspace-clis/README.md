# Workspace CLIs

The [supported workspace workflow](../../docs/start-work.md) uses upstream CLI installs and updates.
each workspace CLI comes from its vendor's ordinary installer, and the vendor's
own update command maintains it. VegetableOS runs no updater of its own and does
not redistribute proprietary binaries. Provider credentials stay on the hub
(decision 77); a CLI reaches the subscription only through the workspace broker
with the short-lived capability in `/run/veg-task-token`. Decision 73 still
applies: every served model is available, and CLIProxyAPI handles provider
validation and limits.

## Install and update

On each workspace start the node does two things for every CLI:

1. It writes a root-owned wrapper in `/usr/local/bin`. The wrapper supplies the
   broker URL, the workspace capability and the native model list, then runs the
   vendor's install. It doesn't pin versions, turn off updates or refuse update
   commands.
2. As `ubuntu`, it runs [`install.sh`](install.sh), which runs the vendor
   installer **only if that CLI is missing**. A present CLI is never reinstalled
   or downgraded. The owner's later updates, settings and data stay untouched.

| CLI | Vendor installer | Native install | Update |
|---|---|---|---|
| Claude Code | `https://claude.ai/install.sh` | `~/.local/bin/claude` | background, `claude update` |
| Codex | `https://chatgpt.com/codex/install.sh` | `~/.local/bin/codex` | `codex update` |
| Grok | `https://x.ai/cli/install.sh` | `~/.grok/bin/grok` | `grok update` |
| Antigravity CLI | `https://antigravity.google/cli/install.sh` | `~/.local/bin/agy` | background, `agy update` |
| Muse Code | `https://dev.meta.ai/install.sh` | `~/.local/bin/muse` | Meta's launcher, hourly |
| OpenCode | `https://opencode.ai/install` | `~/.opencode/bin/opencode` | `opencode upgrade` |

The installers run with their install directories already on `PATH`, with
`SHELL=/bin/sh`, `CODEX_NON_INTERACTIVE=1`, `MUSE_NO_MODIFY_PATH=1` and OpenCode's
`--no-modify-path`. Some installers still prepend `~/.local/bin` in `~/.profile`.
After each install or presence check, the node restores `/usr/local/bin` to
the front of `PATH` in the login profile and any existing Fish user config.
T3 uses `/usr/local/bin/codex` explicitly
unless the owner disabled Codex or chose another binary.
Running a vendor binary directly bypasses the broker. It then asks for the
vendor's own sign-in, which VegetableOS doesn't supply.

A failed install is recorded as `unavailable` and doesn't stop the workspace
or the other CLIs. Optional installs share a two-minute startup budget; when it
runs out, startup continues with the installed clients. Broker wrappers still
refresh. The next start retries missing clients, or you can use the vendor's
installer inside the workspace. Installs need workspace internet access.

### Existing workspaces

Older workspaces carry pinned copies under `/usr/local/libexec` (Claude, Grok and
Muse were node-delivered; the template baked in Codex and OpenCode). Each wrapper
uses the native install when it exists and falls back to that older copy
otherwise. The first start after this change installs the native CLI, and the old
copy then goes unused. Nothing is deleted, and the old files stay on disk until
the system disk is replaced.

## Antigravity in T3

T3 0.1.10 and later run the native `agy` CLI in ACP mode,
`agy acp --gemini-dir DIR --app-data-dir antigravity-acp`, and refuse the older
ACP server 1.4.1. T3's settings point its Antigravity instance at
`/usr/local/bin/agy` ([`agy-launch.py`](agy-launch.py)); T3 requires that the
executable be named `agy`. The launcher's `acp` mode runs the user-owned native
`~/.local/bin/agy` that `install.sh` installed. Nothing else is downloaded, and
Google's ACP server and `localharness_external` are no longer delivered.
`t3-provider-settings.py` moves an earlier managed `agy_acp_server.par` path to the
new launcher and keeps any other owner override.

agy accepts a plain-HTTP model gateway only on loopback. In ACP mode the launcher
listens on a private `127.0.0.1` port and forwards each connection to the broker at
`10.231.0.1:8444`, which every workspace process can already reach.

T3 eagerly requests `oauth-personal` and can't select `gateway`. The launcher
changes only the ACP `authenticate` parameters to `methodId: gateway` and
passes the native response through unchanged. It supplies the capability through
the runtime's gateway environment. Other ACP lines pass through as opaque bytes.
A private profile under T3's `GEMINI_HOME` keeps native history for resume.
Antigravity discovers all served `gemini-*` models.

[`agy-launch.py`](agy-launch.py) reuses that launcher's discovery and gateway
environment for the terminal `agy` CLI. The CLI binary reads the same
`AGY_LLM_GATEWAY_*` variables, but its broker turns haven't been exercised live.

## Per-CLI broker notes

- **Claude:** `ANTHROPIC_BASE_URL` points at the broker and `ANTHROPIC_AUTH_TOKEN`
  carries the capability. Model tiers map to the served `claude-*` models. Native
  auto-updates and `claude update` work. `login` and `auth` are refused.
- **Codex:** the wrapper applies `/etc/vegetableos/codex.toml` as `-c`
  overrides, including `check_for_update_on_startup = true`. That overrides older
  home configs that turned update checks off. Provider/profile overrides and
  `login` are still refused.
- **Grok:** a private `~/.veg-grok` profile defines broker Responses models for
  every served `grok-*` model, with `XAI_API_KEY` set to the capability. The
  `update`, `upgrade`, `install` and `uninstall` commands run the native binary
  unchanged in the vendor's own home. Account, endpoint and config overrides are
  refused.
- **Muse:** private XDG directories under `~/.veg-muse` hold a capability-only
  bearer profile. Meta's launcher keeps its binary beside itself in `~/.local/bin`
  and updates it hourly. T3's own driver sets `MUSE_NO_AUTO_UPDATE=1` for its
  sessions; terminal use still updates.
- **OpenCode:** the broker providers come from the served `opencode/*` and
  `opencode-go/*` models. Native auto-update is no longer disabled.

T3 registration ([`t3-provider-settings.py`](../../templates/ubuntu-26.04/t3-provider-settings.py))
still points T3 at the `/usr/local/bin` wrappers and preserves owner opt-outs and
binary overrides.

## Checks

- `python3 deploy/workspace-clis/test-runtime.py`, `test-antigravity.py` and
  `test-muse.py`, and `node --test scripts/workspace-{claude,grok,muse,antigravity}.test.mjs`:
  wrapper environments, argument handling and native-first binary selection.
  They also check that `install.sh` skips a CLI that is already present.
- `python3 recipes/codex/test_codex.py`: Codex wrapper and recipe digests.
- Opt-in native probes run a real binary against synthetic local endpoints, with
  no provider account. Examples are
  `probe-grok.py --binary ~/.grok/bin/grok`,
  `probe-antigravity.py --binary ~/.local/bin/agy` (native `agy acp`),
  and `probe-muse.mjs --binary … --sdk …`. The broker replay tests
  (`gemini_replays_real_native`, `muse_replays_real_native`) are unchanged.

None of these establish a live subscription turn. After deployment, start a
workspace with internet enabled. Confirm each CLI's native install and its
`… update` or `… --version`, and run one T3 turn through the broker.

Pi is installed with the workspace’s existing npm/Volta toolchain. Update the CLI
with `npm install --global @earendil-works/pi-coding-agent`; `pi install`, `pi update`
and `pi remove` manage its native packages. Package and extension settings survive
broker configuration refreshes. The template copy remains an offline fallback.
