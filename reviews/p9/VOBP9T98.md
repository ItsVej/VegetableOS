# #VOBP9T98 — Workspace Pi agent review record

Implementer: GPT-6.1 Sol; original commit `92b834fc` on `80af90d3`, fix round `5c72d58c`.
Rebased by the parent onto `master` at `f30607e8` (after #VOBP9T95 and #VOBP9T96): template
conflicts resolved to 3.6.0, both 3.5.1 and 3.6.0 egress policies shipped (identical to 3.5.0),
both README sections kept, and `pi` added to #VOBP9T95's provider table.

## Problem

Workspaces need the pinned Pi agent through the existing broker, preserving T3 RPC,
sessions and injected extensions without guest provider accounts or new egress.
Round 1 lacked evidence that Pi expands the capability reference before sending it.

## Change

Template 3.6.0 installs Pi 0.84.1 and its 144 integrity-pinned, licence-checked npm
packages offline. The wrapper supplies broker-only models, capability interpolation,
offline startup and environment filtering. Fix-ups retain sessions in private
`~/.veg-pi`, atomically rewrite configuration, refuse profile/config symlinks, remove
`GH_TOKEN`, correct argv value scanning and document the actual discovery behavior.
Model context/output limits are now 500,000/128,000 (GPT subscription default) and
200,000/64,000 (Claude GA); sources are linked in the template README.

## Verification

- Host: `db-xps-02`; local worktree `/home/lode/.t3/worktrees/vegetableos/t3-8ac22dd3`.
- `python3 templates/ubuntu-26.04/test-pi.py`: five tests pass, also run by the JS
  script suite in `mise run check`. Covers environment, argument policy, generated
  model limits, stable sessions, permissions, ownership and symlink refusal, and
  offline installation integrity.
- Real-package probe command:
  `python3 templates/ubuntu-26.04/probe-pi.py /home/lode/.cache/vob-pi-t98 /home/lode/.volta/tools/image/node/24.19.0/bin/node`.
  It freshly verifies/extracts all pinned tarballs, runs the actual wrapper with
  test-only Python patches (no production override), and guards all Node TCP
  connections. The cache is not present in CI, so this reproducible probe is separate
  from the normal gate. Raw output archived as `VOBP9T98.header-probe.log` in the delivery review archive.

```text
Pi 0.84.1 gpt-6.1-sol: POST /v1/responses Authorization: Bearer synthetic-pi-capability (exact match)
Pi 0.84.1 claude-sonnet-4-5-20250929: POST /v1/messages Authorization: Bearer synthetic-pi-capability (exact match)
STDIN: open pipe waits; closing it delivers the print prompt
NETWORK: exactly 2 loopback connections; no other destinations attempted
PROBE_EXIT=0
```

Pi's `dist/main.js:readPipedStdin` waits for EOF before sending a print-mode
prompt. The probe verifies that an open input pipe waits without a request, then closes
stdin using `communicate(input='')`;
a harness keeping its input pipe open can hang without making an HTTP request.
The wrapper also supplies `settings.json`, offline environment flags and
`--no-approve --no-extensions`; the probe exercises all of these together.
Both mock responses are 401; success is asserted from captured headers and paths,
not the rejection status. No real capability, vendor account or live inference is used.

Full gate: `CARGO_INCREMENTAL=0 mise run check`, `GATE_EXIT=0`.
Log archived as `VOBP9T98.sol-gate.log`. After the rebase the parent reran it: `GATE_EXIT=0`
(`VOBP9T98.gate.log`). No SSH, pushes or PRs. Live T3 integration, VM
firewall acceptance and the template build remain parent bench acceptance.

## Opus round 1 review

Command: `claude -p "<independent reviewer prompt for 92b834fc, code-review + security-review checklists>" --model opus`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T98.round1.opus.txt`.
The archived output does not preserve the exact prompt/command; the invocation above
records the review convention, not a newly executed review.

Verdict: not yet clean, one Medium evidence gap and Low findings. Resolution:

- **Medium, capability delivery:** real Pi 0.84.1 probe captures exact synthetic
  Bearer headers on both `/v1/responses` and `/v1/messages`, asserts models and
  request count, and refuses/logs any other TCP destination. Output above and in
  the commit body; script and reproduction instructions committed.
- **Low, per-launch profile:** stable mode-0700, owner-checked, symlink-refusing
  profile; atomic mode-0600 config replacement preserves the session directory.
  Tests exercise repeated launches, permissions, wrong owner and symlinks.
- **Low, Copilot env:** strip `GH_TOKEN` and test it. Retain deny-list to preserve
  T3/MCP and unknown injected extension environment. README acknowledges RPC
  built-in model selection carries no supplied credentials or vendor egress.
- **Low, project discovery:** Pi 0.84.1 `cli/args.js` maps `--no-approve` to false
  project trust; `core/settings-manager.js:loadFromStorage` returns empty project
  settings in that state. README now limits its claim to ignoring project settings
  and automatic extensions; skills/prompts/context remain data discovery.
- **Low, context limits:** use conservative subscription/GA windows and documented
  output limits with linked primary provider sources; tests lock the values.
- **Nits:** skip recognized option values and print prompts during argv checks;
  readiness remains an exact command match, real auth/package commands remain
  refused. Rename the stale refresh test to `previous_template_can_refresh_to_current`.
  Leave upstream extra-platform clipboard binaries untouched.

This record resolves the round 1 findings; round 2 below is the re-review.

## Opus round 2 review (parent, after the rebase)

Command: `claude -p "<round 2 reviewer prompt for 17dfce44: round-1 resolutions, ~/.veg-pi profile, rebase consistency, no binaries; code-review + security-review checklists>" --model opus`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T98.round2.opus.txt` (below).

Verdict: no Medium/High; every round-1 finding resolved; profile handling sound; rebase
consistent (`git diff f30607e8 HEAD -- recipes/` empty); no binaries. Four Low doc/record
findings, fixed by the parent: `docs/updates.md` refresh list now includes 3.5.1; this record
names the rebased commit and archives logs; commit body and plan entry say T98 adds the `pi`
provider row and depends on #VOBP9T95/#VOBP9T96; README says the 3.5.0/3.5.1 policy. The reviewer
stated these "can be checked by eye; they don't need another full review round", so the round 2
result is treated as **CLEAN REVIEW** after these edits. Nits left: `-p install` relies on Pi
treating it as the prompt (contained by the firewall and `PI_OFFLINE`); a bare `auth`/`config`
prompt word is refused; `docs/workspaces.md` 3.5.0 mentions predate this PR.

<details><summary>Raw Opus round 1 output</summary>

I wouldn't mark this a clean review yet. I found nothing blocking for security or credentials, but one medium gap in the evidence should be closed before merge.

**What I could not check:** this session wasn't allowed to open the cached Pi tree in `~/.cache/vob-pi-t98/` (beyond hashing the tarballs), download the npm tarball, or run `test-pi.py`. So anything below that depends on how Pi itself behaves is marked "verify". Everything else comes from reading the diff and the code around it.

## Findings

**Medium: the tests don't show that Pi sends the real capability** (`templates/ubuntu-26.04/pi-launch.py:65`, `test-pi.py:78`)
- `models.json` sets `apiKey: '$VEG_TASK_TOKEN'`, and the test only checks that literal string.
- The commit's evidence ("fail-closed 401s" with a synthetic capability) can't tell the two cases apart. If Pi 0.84.1 doesn't expand the `$` form (some Pi versions read apiKey as a bare env-var name, a `!command`, or a literal), it sends the text `$VEG_TASK_TOKEN` and the broker returns 401 — the same result.
- This fails safely (nothing leaks), but Pi would be broken.
- Fix: before merge, check that the broker receives `Authorization: Bearer <synthetic>`, either with a local mock in the test or with the bench check that matches turns to broker usage.

**Low: the temp profile is per launch, so directories pile up and sessions aren't kept** (`pi-launch.py:505`)
- Every launch creates a new `/tmp/veg-pi-*`, including every T3 `auth check` readiness probe, and nothing removes them.
- Pi's default session store lives under that directory, so `pi --continue` or `--resume` in a terminal never finds an earlier session. T3 is fine because it passes `--session`.
- Fix: use a stable per-user directory and rewrite the identical config each launch. `auth.json` is `{}` anyway, so sharing it carries no secret.

**Low: env cleaning uses a deny-list and misses `GH_TOKEN`** (`pi-launch.py:470`)
- The deny-list strips `GITHUB_` and `COPILOT_` but not `GH_TOKEN`, which Pi's Copilot provider reads.
- RPC `set_model` can pick built-in providers at runtime. Real impact is minimal: guests shouldn't hold such tokens (invariant 2) and egress blocks vendor hosts.
- Fix: add `GH_TOKEN`. Also consider rejecting or ignoring non-`vegetableos` providers in RPC, or note that this is accepted.

**Low: the README promises more than the wrapper enforces** (`README.md:288`)
- It says "Project resource discovery is disabled", but the wrapper only passes `--no-extensions` and `--no-approve`.
- Verify: that `--no-approve` stops Pi loading project `.pi/settings.json` (packages, `shellPath`), skills and prompts. If it doesn't, reword the README or add the matching `--no-*` flags.
- This can't redirect the broker URL or leak the capability, since only the `vegetableos` provider carries it and its URLs are hard-coded.

**Low: `contextWindow: 32768` for both models** (`pi-launch.py:479`)
- With `reserveTokens: 8192`, Pi compacts at about 24k tokens, which is far below what either model can take.
- This hurts quality, not security.

**Nits**
- The argv scanner checks values and prompt words as if they were flags. For example, `pi -p install` and `--session login` are refused (`pi-launch.py:443`). It also puts the injected flags before any subcommand.
- Every platform's prebuilt clipboard binary is installed (darwin, win32, arm64, musl, riscv). They're harmless but unused.
- The test name `previous_template_can_refresh_to_350` (`workspace.rs:1404`) is out of date now that `TEMPLATE` is 3.6.0.

## What checks out

- **Credentials:** the capability lives only in the environment, never on disk. `auth.json` is `{}`, the directory is mode 0700 from `mkdtemp`, files are 0600, and login, logout, `--api-key`, install/update and `auth` (except the exact readiness probe) are refused. No vendor credentials are stored, which fits invariant 2.
- **Redirecting the broker:** `--provider` must be `vegetableos`, and `--model` must be one of the two catalog IDs (with an optional `vegetableos/` prefix or `:thinking` suffix). `PI_*` and `NODE_*` overrides are stripped, and `PI_CODING_AGENT_DIR` is always replaced. The broker URLs are hard-coded. Extensions passed with `-e` could still read the env, but that is the same as any guest code (out of scope).
- **Broker match:** the broker accepts `POST /v1/responses` and `/v1/messages`, plus `?beta=true` (`crates/veg-broker/src/proxy.rs:232`). It authenticates on `Authorization: Bearer`, which `authHeader: true` provides for the Messages path. `claude-sonnet-4-5-20250929` is already approved in `veg-common`.
- **T3 launch:** RPC, session and `-e` arguments pass through unchanged, and `T3_*` and `MCP_*` env vars are kept (`PI_` doesn't match `T3_PI_`).
- **Supply chain:**
  - There are 144 entries with unique paths and names. All 144 cached tarballs match their SHA-256 pins.
  - `build.sh:22` re-checks SHA-256 inside the build container, and `install-pi.py` checks SHA-256 and SHA-512 for the whole set before writing anything.
  - Extraction uses `filter='data'`, refuses symlinks, `..` and absolute paths, and runs no install scripts.
  - Licences are 70 MIT, 47 Apache-2.0, 13 BSD-3-Clause, 8 ISC, 5 BlueOak-1.0.0 and 1 0BSD, all on the existing allowlist.
  - I couldn't compare the closure against upstream's shrinkwrap myself.
- **Version bump:** the template, tools inventory, notices (via xtask), `TEMPLATE`, the runner base, docs, the Containerfile COPY, egress test and `recipe-codex.sh` all moved to 3.6.0. The 3.6.0 egress policy is byte-identical to 3.5.0, so there is no new egress (invariant 4). The remaining 3.5.0 references are test fixtures or history.
- **Scope:** the change fits the task. Provider registration is correctly left to #VOBP9T95. The `reviews/p9/VOBP9T98.md` record isn't in this commit yet.

Once the capability-delivery evidence exists, as a test or the bench usage match, I'd call it clean apart from the Low items.

</details>

<details><summary>Raw Opus round 2 output</summary>

I found nothing at Medium or High, and no code changes are needed. I'm still not calling this a **CLEAN REVIEW**: four Low findings remain, all stale docs or a stale review record left by the rebase, and they should be fixed before merge.

**What I couldn't check:** I wasn't given permission to run `test-pi.py`, read the round-1 archive file or open the Pi tarball cache. So I judged the round-1 fixes against your summary of round 1. I read the code and the probe, but I did not re-run anything.

## 1. Round-1 findings: all resolved
- **Medium, Pi sends the real capability:** resolved. `probe-pi.py:68-112` runs the real Pi through the production wrapper. Its patches are test-only and limited to the Node path, the CLI path, the broker URL and an injected `NODE_OPTIONS` guard; the installed wrapper gets no override. It asserts the exact path, `Authorization` header and model on both `/v1/responses` and `/v1/messages`, the cumulative request counts (1, then 2), and that only 2 loopback connections were made. `models.json` keeps the literal `$VEG_TASK_TOKEN` (`pi-launch.py:77`), so the probe also shows Pi expands it.
- **Low, per-launch temp profile:** resolved. See section 2.
- **Low, `GH_TOKEN`:** resolved. It is removed at `pi-launch.py:61` and tested at `test-pi.py:45`, and the T3/MCP variables are kept.
- **Low, README project discovery:** resolved. `README.md:802-806` now claims only that project settings are ignored and automatic extension discovery is off.
- **Low, `contextWindow`:** resolved. The limits are 500,000/128,000 and 200,000/64,000, the sources are linked and the values are locked by a test (`test-pi.py:83-84`).
- **Nits:** resolved. The argv scan skips option values and print prompts (`pi-launch.py:47-49`), and the test is renamed to `previous_template_can_refresh_to_current`.

## 2. The stable `~/.veg-pi` profile: sound
- `profile()` (`pi-launch.py:87-93`) uses `lstat`, so a symlinked directory is refused even though `mkdir(exist_ok=True)` accepts it; the test covers this at `:116-121`. A dangling symlink raises `OSError` and the wrapper exits. The owner and the exact `0700` mode are checked.
- `write_config` writes a `0600` temp file in the same directory and swaps it in with `os.replace`. That swaps a symlink rather than following it, so the `is_symlink` check is extra protection, not the only defence. No token is written to disk, and `auth.json` is reset to `{}` on every launch.
- The remaining time-of-check gap could only be used by the same user in the same guest, so it doesn't cross a security boundary (invariant 1).

## 3. Rebase resolution
- `git diff f30607e8 HEAD -- recipes/` is **empty**, so the #VOBP9T96 Codex wrapper is intact.
- The 3.6.0 egress policy is byte-identical to 3.5.1, and 3.5.1 is identical to 3.5.0. Both policies are shipped (`image/Containerfile:169-170`, `scripts/egress-policies.test.mjs:13`).
- `TEMPLATE`, runner, `tools.json`, `template.json`, notices and the snapshot test all say 3.6.0. `upgrade_direction` compares versions generically, so 3.5.1 workspaces will upgrade.
- Pi was added correctly to the #VOBP9T95 provider table (`t3-provider-settings.py:13`).

## 4. No vendor tarballs or binaries committed
`git show --stat HEAD` lists only text files; the largest is `downloads.json` (+1299 lines).

## Low findings (docs and records, fix before merge)
1. **`docs/updates.md:59`**: the list of workspaces 3.6.0 refreshes omits **3.5.1**, the template that is current on master. Fix: "3.2.0, 3.3.0, 3.4.0, 3.5.0 and 3.5.1".
2. **`reviews/p9/VOBP9T98.md:3`**: it still names the pre-rebase commit `92b834fc` and base `80af90d3`. It should name `17dfce44` on `f30607e8` and mention the conflict resolution.
   - Lines 33 and 53 point to raw logs under `/tmp`, which won't last.
   - Per the review-archive convention, the raw round-1 Opus output should be committed into this record, not just linked by path.
3. **The commit body says "defer T3 instance registration to #VOBP9T95"**, but this commit now adds Pi to T95's table itself. The same goes for "Coordinate this template bump with concurrent #VOBP9T96 in the parent", which is now done.
   - `plans/beta-phased-plan.md` (T98 entry) has the same problem: "#VOBP9T95 owns the enabled Pi provider-instance entry" should say T98 adds the row.
   - The entry should also list #VOBP9T95 and #VOBP9T96 as dependencies.
4. **`templates/ubuntu-26.04/README.md:808`**: "3.6.0 keeps the exact 3.5.0 policy" should say 3.5.1 (or "3.5.0/3.5.1"). The files are identical, so this is only about accuracy.

## Nits (not blocking)
- **`pi-launch.py:65` with `test-pi.py:65`**: `['-p', 'install']` is allowed because the word is treated as the prompt. That's correct only if Pi 0.84.1 never reads a later positional `install` as a subcommand. If the parent has the cache, a quick probe would confirm it. Either way the firewall and `PI_OFFLINE` contain it.
- **`pi-launch.py:39`**: a bare positional `auth` or `config` anywhere in argv is refused, for example as a prompt word without `-p`. This only affects usability.
- **`docs/workspaces.md:82,505,507`** still say 3.5.0. That was already stale on master before this PR, so it's not a regression.

Once items 1–4 are fixed, they can be checked by eye; they don't need another full review round.

</details>
