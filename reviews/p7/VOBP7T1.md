# Review record: #VOBP7T1

- Branch: `vob/p7/t1-garm`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `9d9e8b51e57fb7e94797361ea0f50304c66e7bda`.
- Restacked reviewed SHA before review-record insertion: `a5a8bce3fdbc4e25f323ef587f3c29abb1482f5c` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

Live GARM fixture, SELinux/Quadlet, sustained queue wait, JIT expiry/cancellation, restart recovery and manual fallback. T2 adapter contract is integrated in this stack but live interoperability remains unverified.

Integration changes and their independent review: [restack review](../p8/restack-p6-p8.md) (added by P8T3).

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP7T1.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP7T1 (ItsVej/VegetableOS): commit HEAD (git show HEAD) on 957ddc2. Apply AGENTS.md and the code-review and security-review skills directly (no sub-agents). Contract: the #VOBP7T1 plan entry (GARM on the hub as a podman quadlet with the Incus provider, scoped to the ItsVej org and private repos only — enforced, public repos refused; runner admission respects node headroom, queues when memory is short, prefers the ProBook from P8 via configuration; IT garm). Invariant 2: GARM's GitHub App/PAT and its own secrets stay on the host; runners only ever get GitHub's short-lived job token (row 17). Handoff: /tmp/vob-p7t1-handoff.md. Focus: org/private-repo scoping (can a public repo or another org's job reach the pool; webhook validation; repo visibility checks and their TOCTOU when a repo becomes public), credential handling (GARM App key, webhook secret, JWT/controller secrets, file modes, LoadCredential, nothing in runner config), the podman quadlet hardening and network exposure (GARM's API/webhook listener — how does GitHub reach it? via the Cloudflare tunnel? does that respect decision 15 and invariant 4?), admission math and queueing, pinned images/licences, and tests. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline' and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T1.round1.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **Verdict:** H1 and H2 block a clean review. Both could be resolved together by moving to GARM scale sets or by a founder decision on webhook ingress. M1 needs either a recorded invariant-4/row-17 decision or a T2 requirement that blocks the merge. The plan's live evidence is still to be produced, either on this task or explicitly deferred to the phase gate.

Findings, reviewer-verified fixes and checks (verbatim):

````text
I found two blocking problems and several smaller ones, so this is **not a clean review**.

- **Tests:** `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline` passed on db-xps-02 (exit 0; the lib suite ran 134 tests).
- **Live evidence:** the plan's evidence for this task ("pool registers with the org", "`IT garm`: a job creates a VM / queues on low headroom") has not been produced. The handoff says so itself.

I did not check GARM's upstream behaviour against its v0.2.1 source. Points that depend on it are marked **(verify upstream)**.

## High

**H1. Nothing says how GitHub's job notifications reach GARM, and the likely ways in conflict with decision 15.** `deploy/garm/config.example.toml:13-14`, `README.md:95-96`
- GARM starts runners when GitHub sends it a `workflow_job` webhook. That webhook arrives on the same listener as GARM's management API, and the example binds it to `127.0.0.1:9997`. GitHub cannot reach a loopback address, so with minimum idle 0 no job would ever create a VM.
- The README only says "route only signed `workflow_job` webhooks through the hub". No tunnel route was added and no design is given.
- Publishing it through the Cloudflare tunnel would need either an Access bypass (Rakazo is the only allowed one, row 18 / decision 16) or a Cloudflare service token, which GitHub cannot send.
- Publishing the whole listener would also put GARM's login and management API on the internet, and GARM holds root-equivalent Incus access (see M3).
- Nothing tells the owner to set the webhook secret. In GARM it is set per organisation (`garm-cli org add --webhook-secret`), not in `config.toml`.
- **Fix:** use GARM's scale-set mode if v0.2.1 supports it **(verify upstream)**. It long-polls GitHub over an outbound connection, so nothing is exposed. Otherwise, record a founder decision for a path-limited, HMAC-checked webhook route that never exposes `/api/`, and require a random webhook secret in the README.

**H2. "Public repos refused" is enforced by GitHub's runner-group setting, not by this code, and public-repo jobs can still make the hub create VMs.** `crates/veg-node/src/garm.rs:91-93`, `:22-44`
- For an organisation pool, the request GARM sends always carries `repo_url = https://github.com/ItsVej`. It never says which repository's job caused the runner to be created.
- So admission cannot tell a private job from a public one. It only checks that the runner group is currently private-only.
- Once the public VegetableOS repo exists, a fork PR can ask for the self-hosted labels. GitHub sends the org webhook, and GARM matches it on labels alone, without checking the group's repo list **(verify upstream)**.
- Admission then approves the request and a real VM boots. GitHub will never give the job to that runner, because the group excludes public repos. The VM either sits idle or takes the next private job.
- Result: anyone outside can repeatedly use up hub memory and disk headroom, so real private jobs queue behind them.
- Code execution from public repos is still blocked, because GitHub's group restriction is the real control. That control does hold if a repo later becomes public, as the README claims.
- The bench's "public refused" check (`bench.py:40-42`) only changes the URL string. It never exercises a real public-repo job.
- **Fix:** scale sets also fix this, because GitHub only hands out jobs it has already routed to the set. Failing that, state in the README and the review that public-repo jobs can still trigger VMs, and rate-limit VM creation.

## Medium

**M1. The runner's connection back to GARM is a third guest-reachable endpoint, which invariant 4 does not allow.** `config.example.toml:2-3`, `README.md:34-38`
- `callback_url` and `metadata_url` point guests at `10.232.0.1:9997`. Invariant 4 allows guests to reach only the broker and the allowlisting proxy.
- The guest also receives GARM's `instance-token` in its startup data. Runner jobs (untrusted code) can read it.
- Before T2 builds its relay, check which metadata endpoints that token unlocks. If the runner-registration-token endpoint still answers when JIT is on **(verify upstream)**, a job can register more org runners.
- Row 17's exception covers only GitHub's job token. The JIT runner config and the instance token need either their own recorded exception or a relay that limits them.
- **Fix:** record this as a requirement on T2 that blocks the merge, or route it through the broker.

**M2. Queueing on low memory may stall instead of waiting.** `garm.rs` admit and `provider.sh:17-19`
- When memory is short, the wrapper returns a provider error. GARM marks the instance as errored and retries a limited number of times **(verify upstream)**. Errored instances may also count towards `max_runners`.
- A sustained memory shortage could therefore leave the job queued in GitHub with no new attempts until the owner steps in.
- The "same job starts after memory is released" step in the README has never been run.
- The bench's memory test sets `reserve_bytes = u64::MAX` (`bench.py:44`), so it only exercises the overflow-refusal branch, not the real headroom arithmetic.

**M3. GARM becomes a root-equivalent service, and if H1 is solved by a webhook it is internet-facing.** `garm.container:13,21,27`
- The container has host networking, the full Incus socket and no SELinux label. Its capabilities are dropped, but Incus admin access is root anyway.
- That is acceptable as "trusted controller" only while GARM has no inbound exposure, which feeds back into H1.
- Lesser points: `ProtectSystem` is not set on the service, and `:Z` relabelling with labels disabled needs checking on the bench.

**M4. The admission token will expire and nothing renews it.** `README.md:69-74`
- The README says to use a short-lived App installation token (about one hour) and "refresh on the host", but no timer or unit is shipped.
- After expiry every create fails closed, so all CI queues indefinitely. The README's alternative, a fine-grained PAT, is long-lived.
- **Fix:** ship a host-side renewal unit, or name the PAT option and its expiry explicitly.

## Low

- **L1. Refusal reasons are never logged** (`garm.rs:271`). The `Err(_)` branch discards the cause, yet `bench.py:51` says to "inspect host service journal". The owner cannot tell a public-repo refusal from a memory queue from an expired token. Log the reason with `eprintln!`; the socket reply can stay generic.
- **L2. The group name and group ID are never cross-checked** (`garm.rs:92` against the GitHub fetch path). Admission checks the name from the request and fetches the group by the ID in the policy file. A misconfigured ID would validate the wrong group. Also check that the group's `name` equals `p.runner_group`.
- **L3. Workspace creation and runner admission can race.** The lock lives only inside the container (`provider.sh:8`), so a `veg-node` workspace create can pass its own admission at the same moment. Both use the same memory and disk headroom. This is likely acceptable for the beta but should be stated.
- **L4. The memory-limit parser accepts only `GiB`, `MiB` and plain bytes** (`garm.rs:203`). Incus also accepts `GB`/`MB` and percentages, and any such VM makes all CI queue. Workspaces use `2GiB` (`workspace.rs:117`), so this is fail-closed and fine today.
- **L5. The wrapper test's fake `curl` ignores its arguments** (`test_provider.py:17`). It never checks that the bootstrap body actually reaches admission. Also, `flock`, `bash` and `curl` being present in the reused `fedora:44` base image has not been checked on the bench.
- **L6. ProBook preference is a manual step.** `veg-node garm-priority` prints a number the owner must copy into GARM by hand (`admission.rs:79`). That is "prefer via configuration", but nothing confirms that a refused create on the preferred pool falls back to the other one.

## Checked and fine

- **Credentials stay on the host (invariant 2):** the token goes to curl on stdin with quote and newline checks. Credentials come from `LoadCredential`, directories are 0700 and files 0600 (`check.sh`), and the App key is imported from the host. Nothing is passed in argv or guest startup data, and SSH keys and boot debug are refused.
- **Admission socket:** root-only with a peer-UID check, bounded reads and no chunked bodies. It is not reachable from the container except through the read-only mount.
- **Repository scope check:** fails closed on paging, on internal or foreign repos, and on API failure.
- **Runner profile check:** limited to the root and NIC devices, the `workspaces` pool, `vegbr-ci`, and the guest API off.
- **Memory arithmetic:** overflow-safe, and stopped VMs still count against the budget.
- **Upstream binaries:** fetched by SHA-256 at owner install time (decision 52) and never shipped in the image. The MPL and LGPL components are declared.
- **Activation:** no `[Install]` section, the service runs only on the hub, and it starts only after the owner creates `/etc/vegetableos/garm-ready`.

**Verdict:** H1 and H2 block a clean review. Both could be resolved together by moving to GARM scale sets or by a founder decision on webhook ingress. M1 needs either a recorded invariant-4/row-17 decision or a T2 requirement that blocks the merge. The plan's live evidence is still to be produced, either on this task or explicitly deferred to the phase gate.
````

### Round 2

[Raw Opus output](VOBP7T1.round2.opus.txt).

```bash
claude -p "Round 2 review of PR #VOBP7T1 (GARM with Incus provider and admission) in ItsVej/VegetableOS. Apply AGENTS.md and the code-review and security-review skills directly (no sub-agents). Round 1 (/home/lode/.t3/vob-review-archive/VOBP7T1.round1.opus.txt) blocked on H1 (webhook ingress) and H2 (org pool cannot separate public jobs); the parent decided on repository-level scale sets (outbound long-poll, no webhook). The amended commit is 0db3b86 (git diff 6c661e1 0db3b86; notes under 'Round 1 remediation' in /tmp/vob-p7t1-handoff.md). Verify: the scale-set evidence for the pinned GARM release; no inbound listener reachable from the internet or guests (decision 15, invariant 4); per-repo scale sets for allowlisted private repos only, with admission refusing anything else; M1 no GARM endpoint/instance token in guests (interface with #VOBP7T2's host-controlled JIT channel); M2 retry-later on low memory; M3 hardening; M4 token renewal; L1-L6. Review the new code/tests, keep to actionable defects. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline', python3 on deploy/garm tests, and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly (say 'apart from the live bench evidence' if that is the only open item)." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(python3 deploy/*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T1.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **Verdict:** H1 blocks. Once it's fixed (allow only `runner_install_template`, note it in the T2 contract, update the test), the review would be clean apart from the live bench evidence and the T2 adapter merge requirement. L-a through L-c are optional.

Findings, reviewer-verified fixes and checks (verbatim):

````text
I'm not giving this a clean review. One High finding blocks it, and the live bench evidence is still open.

**Tests run (db-xps-02, worktree `t3-52efb647`, commit `0db3b86`):**
- `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline` passed.
- `python3 deploy/garm/test_provider.py` passed (1 test).

I checked the claims against the pinned v0.2.1 source in `/tmp/vob-garm-source`.

## High

**H1 (new). Admission refuses every real scale-set create.** `crates/veg-node/src/garm.rs:106-110`
- **Cause:** `bootstrap_scope` rejects any non-empty `extra_specs`. But v0.2.1 always fills it:
  - `instance_manager.go:209` calls `garmUtil.MaybeAddWrapperToExtraSpecs` on every scale-set create.
  - That function (`util/util.go:134-162`) puts `runner_install_template` into `extra_specs`. Its value is the rendered wrapper, with `MetadataURL` and the **instance token** in it.
  - If no template is set, `instance_manager.go:171-178` requires `runner_install_template` in `extra_specs` instead.
- **Effect:** every real request returns 403, the instance goes to `error`, and no runner ever starts. It fails closed, so this is not a security hole, but the feature cannot work.
- **Why the tests missed it:** the unit test at `garm.rs:398-399` treats `{"runner_install_template": …}` as the input that must be refused, and that is exactly what GARM always sends. The bench fixture (`GARM_ITEST_BOOTSTRAP`), if captured from real GARM, would fail the same way.
- **Fix:**
  - Allow `extra_specs` only when its sole key is `runner_install_template`, and keep refusing every other key.
  - In the README's T2 contract (`README.md:116-142`), state that this field carries the instance token, so the T2 adapter must drop it and never forward `extra_specs` to the guest.
  - Update the unit test to match.

## Medium

None.

## Low

- **L-a. A GitHub outage or timeout gives a permanent refusal, not a retry.** `garm.rs:96-98` and `serve` at `:321`.
  - When the scope check can't reach GitHub, the error isn't prefixed with `QUEUE:`, so the reply is 403. The wrapper then exits 1 and GARM marks the instance `error`.
  - A brief GitHub API outage therefore errors every create in flight, instead of waiting the way M2's design intends.
  - **Fix:** return 429 for transport or 5xx failures, and keep 403 for an expired token, a wrong scope or a 404.
- **L-b. The 429 retry loop has no upper limit.** `provider.sh:16-26`
  - The instance token expires after `RunnerBootstrapTimeout` (`instance_manager.go:161-162`), and the loop can outlast it. The T2 adapter would then call loopback GARM with an expired token.
  - The README already lists "JIT expiry" as bench evidence. Either cap the loop at the bootstrap timeout or have the adapter treat an expired token as a clean failure.
- **L-c. The "explicit fallback" test doesn't test a fallback.** `test_provider.py:67-69`
  - `invoke()` just repeats the success case. Either drop the comment and the claim (also in `README.md:175-176` and `:198`) or test something real.

## Round 1 items: verified

| Item | Result |
| --- | --- |
| **Scale-set evidence** | Confirmed in v0.2.1. `scaleset_listener.go:189` acquires jobs and `:258-284` long-polls with a 50-second return, all outbound. `pool_id` is the pseudo-ID `<name>-<entity UUID>` (`instance_manager.go:150-153`), `RepoURL` is `entity.ForgeURL()`, and `JitConfigEnabled` is `true`. The bootstrap field names match the vendored `garm-provider-common` params. |
| **No inbound listener (decision 15, invariant 4)** | Holds. The API and metadata listen on `127.0.0.1:9997`, with webhook management, web UI and debug server off. No tunnel route, Access bypass or published port. Admission is a Unix socket that checks the peer is root. Guests can't reach host loopback. |
| **Per-repo private allowlist** | Holds. Organisation URLs are refused (they need the `ItsVej/x` form). Admission requires an allowlist key plus the exact `pool_id` and JIT. The live `/repos/` check covers ID, `full_name`, private, visibility and owner, and runs again on every retry. An empty allowlist denies everything. A repo that turns public is refused at its next create. |
| **M1 (no GARM token in guests)** | Addressed as a T2 merge blocker: `check.sh:16-20` blocks activation until the adapter and host socket exist with root-only permissions. The upstream cloud-init path is never used for create. `metadata.go:123` confirms JIT runners can't fetch registration tokens. The contract still needs the `extra_specs` warning from H1. |
| **M2 (retry on low memory)** | Addressed: low memory returns 429 and the wrapper releases the lock and retries. Arithmetic tests use real GiB values, and the bench drives reserve from real `MemAvailable`. Apart from L-a. |
| **M3 (hardening)** | Addressed: `:Z` removed, `ProtectSystem=strict` and the extra hardening added, and the image's tools are checked in the exact offline base. The SELinux and Quadlet checks are still bench evidence. |
| **M4 (token renewal)** | Addressed: it now uses a fine-grained PAT that expires within 30 days, with an expiry file loaded through `LoadCredential`. Refusals within 60 seconds of expiry are logged to the journal, and a fresh credential snapshot is taken per connection. |
| **L1** | Reasons are now logged to the journal (`garm.rs:320`). |
| **L2** | No longer applies (repository scale sets replace the organisation group). |
| **L3** | Documented (`README.md:163-167`). |
| **L4** | GB/MB added, percentages refused with a logged reason. |
| **L5** | The fake `curl` now checks the body; the base-image tools are checked in preflight. |
| **L6** | Documented as manual-only, with no automatic failover. |

**Verdict:** H1 blocks. Once it's fixed (allow only `runner_install_template`, note it in the T2 contract, update the test), the review would be clean apart from the live bench evidence and the T2 adapter merge requirement. L-a through L-c are optional.
````

### Round 3

[Raw Opus output](VOBP7T1.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP7T1 (GARM, repository-level scale sets) in ItsVej/VegetableOS. Apply the code-review and security-review skills directly. Round 2 (/home/lode/.t3/vob-review-archive/VOBP7T1.round2.opus.txt; GARM v0.2.1 source at /tmp/vob-garm-source) left H1 (admission rejected GARM's mandatory extra_specs.runner_install_template), L-a (GitHub outage gave permanent refusal), L-b (unbounded 429 loop vs bootstrap timeout), L-c (fallback test claim). The amended commit is 9d9e8b5 (git diff 0db3b86 9d9e8b5). Verify each fix without regressions, in particular that only runner_install_template is allowed in extra_specs and the README's T2 contract says the adapter must drop it (it carries the instance token). You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline', python3 on deploy/garm tests, and read-only git. State 'CLEAN REVIEW apart from the live bench evidence and the T2 adapter merge requirement' if that's all that remains, else list findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(python3 deploy/*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T1.round3.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **CLEAN REVIEW apart from the live bench evidence and the T2 adapter merge requirement.**

Findings, reviewer-verified fixes and checks (verbatim):

````text
**CLEAN REVIEW apart from the live bench evidence and the T2 adapter merge requirement.**

## What I ran (this host, worktree `t3-52efb647`, commit `9d9e8b5`)
- `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline` passed: 136 unit tests plus 16 and 2 in other test binaries. That includes the new `garm::tests::github_failures_retry_only_transport_and_server_errors`.
- `python3 deploy/garm/test_provider.py` passed (1 test).
- I checked the pinned GARM v0.2.1 source in `/tmp/vob-garm-source` to confirm that `--runner-bootstrap-timeout` exists on `scaleset add`, counts minutes and defaults to 20 (`cmd/garm-cli/cmd/scalesets.go:557`).

## Round 2 items
| Item | Result |
|---|---|
| **H1** | **Fixed.** `crates/veg-node/src/garm.rs:124-131` now accepts `extra_specs` only when it is null, `{}`, or an object whose only key is `runner_install_template`. A second key, any other key, an array or a string is refused, and the unit tests at `garm.rs:409-431` cover each case. The T2 contract in `deploy/garm/README.md:119-125` says the field carries the MetadataURL and **instance token**, and that T2 must drop it and never forward `extra_specs`, run the wrapper or put it in guest startup data. It also says T2 must treat an expired token, or a 401/403 from GARM, as a clean create failure with nothing logged. The admission service logs only the refusal reason (`garm.rs:341`), never the request body, so the token can't leak into the journal. `bench.py:22-23` now requires the live fixture to have the real `runner_install_template` key, so the bench fixture can't hide this bug the way it could before. |
| **L-a** | **Fixed.** `github_response` (`garm.rs:103-118`) returns `QUEUE:` (429) when the transport fails (status 000), on a 5xx, when the status is missing or unreadable, and when curl fails with a status below 400 (a timeout or the size cap partway through a 200). A 401, 403, 404 or any other non-200 stays a permanent 403. A spawn, stdin or wait failure is also `QUEUE:`. `--fail` together with `--write-out` still prints the status code. Splitting the output on the last newline handles an empty body. |
| **L-b** | **Fixed.** `provider.sh:18-36` puts a single 300-second limit on the whole retry loop. The lock wait (`flock -w`), the curl `--max-time` and the sleep are all clamped to the time remaining, and the deadline is checked again after each wait. The script runs under `set -euo pipefail` with a bash shebang, so `SECONDS` works and a lock or curl timeout fails closed. The README sets the bootstrap timeout to 20 minutes and makes T2 check token expiry before delivering the JIT config. |
| **L-c** | **Fixed.** The fake fallback assertion is gone. The new sustained-429 test (`test_provider.py:71-75`) can't pass by accident: if its `"SECONDS + 300"` replacement ever stopped matching, the 10-second subprocess timeout would fail the test. The README wording now matches (`:188-189`, `:212`). |

## Regressions
None found. Organisation URLs are still refused, and the allowlist, the exact pool ID and JIT check, the image fingerprint and SSH/debug checks, the profile drift check and the memory/storage queueing are unchanged.

## Optional, non-blocking
- A rate-limit reply from GitHub (403 or 429) is still a permanent refusal. That is what round 2 asked for (keep 403 permanent), but if a burst ever hits the rate limit, treating a GitHub 429 as `QUEUE:` would be nicer.
- `bench.py:22` raises a `TypeError` if a fixture has `"extra_specs": null`. It still fails closed, just with a stack trace instead of a clear message.

## Still required
- Live bench evidence: SELinux and Quadlet behaviour, a sustained wait, JIT expiry and cancellation, restart recovery, and the manual fallback, run with a fixture captured from real GARM.
- The T2 adapter has to meet the README contract, which `check.sh` already blocks on.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# VOBP7T1 implementation handoff

- Repository: ItsVej/VegetableOS.
- Host: `db-xps-02` (Linux); local checkout `/home/lode/.t3/worktrees/vegetableos/t3-52efb647`.
- Branch: `vob/p7/t1-garm`, created at requested base `957ddc2`.
- Commit: `6c661e13e8244ba1dbe082b9944562f76f06e715`.
- Subject: `#VOBP7T1: Add GARM with Incus provider and admission`.
- Trailer: `Co-Authored-By: GPT 6.1 Sol <noreply@openai.com>`.
- Working tree clean after commit. No push or PR. No remote jobs, deployments or credentials used.
- Read binding `/tmp/vob-p7-common.md`; all cargo/mise work ran with `CARGO_INCREMENTAL=0`. No extra worktrees or target copies.

## Changes

`deploy/garm/` contains the owner-opt-in Quadlet, root-only socket-activated admission service, upstream Incus provider config, wrapper, policy/config examples, owner install script, licence/artifact manifest, protocol test and live bench harness, plus setup docs.

GARM v0.2.1 and provider v0.1.5 release archives are pinned independently by SHA-256 in `artifacts.json`; both downloads were fetched and their hashes independently checked. Both release binaries are static x86-64 ELFs. Top-level licences are Apache-2.0. A transitive notice audit found GARM's MySQL driver MPL-2.0 and provider Juju libraries LGPL-3.0 with a linking exception. Thus **no upstream GARM/provider binary is shipped in the host image**: owner install-time fetch is used under the task's explicit decision-52 option, with licences declared. They are mounted into the already digest-pinned, locally bundled Fedora 44 container base. No deny/JS allow-list changes. Node-local fetched artifacts must never become release artifacts.

Host credentials are root-only: config via Quadlet LoadCredential, independent GitHub admission token via admission service LoadCredential, encrypted controller credential state under a 0700 host state directory. App import instructions use host-side LoadCredential/private-key-path; no secrets are committed or injected into VM bootstrap. GARM's per-instance callback token is distinct from its host signing/encryption secrets; T2 must constrain that metadata/callback channel.

Before every CreateInstance, the wrapper sends bootstrap JSON to host admission. Guard accepts only ItsVej org URL, configured runner group, fixed reviewed profile and local fingerprint; refuses SSH keys/debug/extra bootstrap specs. It verifies live group visibility=selected, allows_public_repositories=false, 1..99 fully enumerated repositories with owner ItsVej, private=true, visibility=private. The GitHub group restriction prevents delivery to already-registered runners if a repo becomes public. Scope API failure/expiry fails closed. A provider error leaves GitHub work queued for GARM retry; no fake provider instance is returned.

Admission reuses projected storage admission and adds conservative MemAvailable plus total configured Incus memory commitment/reserve checks. Missing/invalid limits queue. Wrapper serializes creates through upstream provider completion. Stopped/booting VMs count as committed. Preference is configured via `node`/`preferred_node`: `veg-node garm-priority` outputs 10 for preferred, else 1; owner applies to GARM pack-balancing pools. No hard-coded ProBook identity or remote Incus connection.

Generic image includes integration only, with image/checks/units.sh assertions. Services remain opt-in and hub-gated. Admission needs device-mapper visibility/capabilities for existing LVM admission; its baseline sandbox is explicit. Trusted GARM container drops all capabilities but disables its container SELinux label to reach host Incus socket; host/guest SELinux remain enabled and Incus socket is not relabelled.

## Validation (all local on db-xps-02)

PASS:
- `CARGO_INCREMENTAL=0 mise run check` — `/tmp/vob-p7t1-check-final.log`, exit 0, 133.98 seconds. Includes Rust/TS lint, fmt, tests, builds, dependency/license and staged-link gates.
- `CARGO_INCREMENTAL=0 mise run deny` — `/tmp/vob-p7t1-deny.log`, exit 0: advisories, bans, licenses, sources all ok.
- `CARGO_INCREMENTAL=0 cargo xtask itest garm --dry-run` — `/tmp/vob-p7t1-itest-final.log`, exit 0. One runner admission/preference test, three GARM memory/bootstrap/repo tests, Python wrapper protocol test.
- Shell syntax for provider/install/check/image unit-check scripts; Python compile check for bench and protocol tests; git diff checks.
- Requested single commit succeeded; commit log `/tmp/vob-p7t1-commit.log`.

Earlier full attempts encountered missing node_modules (fixed by pinned `mise run install`), local Clippy findings (fixed), and unrelated ISO determinism/JS 5-second timeout failures under concurrent fleet work. Final full gate passed without unrelated code changes.

## T2 / phase gate integration and outstanding live evidence

No image build, Quadlet generation/runtime check, VM boot, GitHub App setup, real runner registration or real workflow job ran here. No Podman runtime is installed on this implementation host; image/VM builds belong on the ProBook dev bench. Opus independent review is left to parent/phase gate; this implementation child spawned no agents.

T2 must provision:
- Incus project `vegetableos-ci`, profile `vegetableos-ci`, bridge `vegbr-ci`.
- Root disk in `workspaces`, policy-matching size (example 24GiB), limits.memory matching policy (example 4GiB), security.guestapi=false, exactly root/eth0 devices, no host mounts/default profile.
- Locally imported runner image fingerprint, broker/proxy-only egress, no LAN/node API/Incus/fleet MCP access, per-job destruction, and a metadata/callback relay that never exposes GARM management to guests. Example GARM management listens on loopback; bootstrap cannot complete without this T2 relay.
- ItsVej organization pool, restricted private-only group, min idle 0, bounded max runners, no extra specs; owner-applied priority from `veg-node garm-priority`. T1 provider is local-hub only; P8 adopted nodes need their own admitted provider endpoint.

`cargo xtask itest garm` invokes `deploy/garm/bench.py` on an explicitly marked disposable root hub VM. It requires `/run/vegetableos-garm-itest` plus GARM_ITEST_BOOTSTRAP (root-owned 0600 real private-pool bootstrap fixture), GARM_ITEST_CONTROLLER_ID and GARM_ITEST_POOL_ID. It checks public URL refusal, temporarily exhausts reserve to force queueing, restores policy, calls the real Incus provider, verifies the VM and deletes it in finally. It does not substitute for a real GitHub workflow_job queue/registration test. README gives the additional actual job/headroom/public-repo bench procedure.

The scope rule is binding from parent, pending founder confirmation as recorded in common brief: public VegetableOS must never use these fleet runners. Workflow token permission enforcement belongs to T3; T1 docs require contents:read plus PR comment/review only, no contents:write or OIDC, persist-credentials:false, no production secrets.

Local provenance artifacts (not tracked/release artifacts): `target/garm-provenance/` holds the two downloaded archives, extracted static binaries and 154 collected upstream transitive notices. No remote cleanup is outstanding.

## Round 1 remediation

Implementation in progress on db-xps-02, T1 worktree only. Pinned v0.2.1 source confirms repository scale sets and outbound HTTP long-poll; no artifact version change. The new deploy/garm/README.md supersedes the old org pool/metadata-relay interface above.

**T2 coordination / merge blocker:** T1 now fails activation until `/usr/libexec/veg-garm-runner-provider` exists. CreateInstance invokes that host adapter after admission, never the upstream Incus cloud-init create path. Contract: unmodified bootstrap JSON stdin + GARM environment, real provider JSON stdout, no secrets logged; use instance-token only on host loopback to fetch JIT, deliver JIT via T2 host-controlled Incus channel, supervise lifecycle through teardown and propagate cancellation. No GARM metadata relay/endpoint or instance-token in guest. Align names/tags/list/delete with upstream provider or replace all operations coherently. Do not directly return a blocking lifecycle's already-destroyed VM as successful create. T2 files not edited. Parent must integrate the adapter and prove containment before merge.

Admission uses per-repository GitHub numeric ID/private visibility + exact allowlist and scale-set pseudo-ID/name, rejects org registration. M4 uses the explicitly expiring fine-grained PAT option (<=30 days, host-only LoadCredential, actual expiry companion file, journal refusal before expiry), not an unimplemented App-renewal claim. GARM's own App remains host-only. Resource 429 is retried by wrapper without provider-error transition; release lock between retries. Creating->pending_delete/pending_create are invalid upstream transitions, so no fabricated state/VM is returned. Resource tests use 16GiB/4GiB/4GiB examples. No automatic scale-set pool priority/fallback; documented manual stop/drain/reroute to one adopted controller.

Final commit and gate evidence to follow in this section.

Final remediation commit: `0db3b8665eaa2a1ddfed2ac9b9f3b5032ce756cd` (amended `6c661e1`, original subject and Co-Authored-By trailer retained). Clean worktree, no push or PR. Host db-xps-02, `/home/lode/.t3/worktrees/vegetableos/t3-52efb647`, branch `vob/p7/t1-garm`.

Validation PASS, all local with CARGO_INCREMENTAL=0:
- `mise run check`: `/tmp/vob-p7t1-check-r1-final2.log`, exit 0, 96.32s. Includes Rust/JS tests/build/lint/fmt, deny, links/licences and the new real-wrapper script test. Earlier first check found/fixed Clippy manual empty String; final check is clean apart from existing non-fatal warnings.
- `mise run deny`: `/tmp/vob-p7t1-deny-r1.log`, exit 0; advisories/bans/licenses/sources OK. Also passed in final full gate.
- `cargo xtask itest garm --dry-run`: `/tmp/vob-p7t1-itest-r1.log`, exit 0; real GiB arithmetic, four GARM tests (including token expiry, scope/identity, memory units), exact wrapper body/429 retry/refusal/explicit fallback/cleanup tests.
- `bash -n deploy/garm/provider.sh`, `sh -n deploy/garm/check.sh`, staged diff whitespace check passed. Commit hooks passed (`/tmp/vob-p7t1-amend-r1.log`).

M1 refinement for T2: the mounted adapter executes INSIDE the controller container; it must be a standalone client of a root-only host controller socket `/run/vegetableos/garm-runner/socket`, mounted at `/run/runner-controller/socket`. That host controller performs loopback JIT fetch and Incus delivery/lifecycle. Do not assume host Python/paths/PID namespace inside the container. Activation preflight now requires root:root 0700 adapter and root:root 0600 socket. T2 still must supply/integrate this adapter; it is deliberately not fabricated here. Full contract and source evidence are in deploy/garm/README.md.

M3/L5: removed :Z while SELinux container labels are disabled; never relabel Incus socket. Added ProtectSystem and compatible baseline hardening; preflight checks bash/flock/curl in the actual offline base after import. Actual Fedora SELinux/Quadlet/tool inventory is unexecuted bench evidence, not claimed here.

Remaining integration evidence: no Incus invocation, VM, container startup, live GitHub registration/job or SELinux experiment was run. T2 host adapter/tag/list/delete integration, pending-JIT expiry and cancellation/restart recovery, actual private job queue/release, public/org negatives and manual fallback need the disposable phase-gate bench. Workspace admission race is documented, not eliminated; scale sets intentionally do not offer automatic priority fallback. No independent review was launched by this implementation child; parent must obtain round 2 review. No remote jobs/cleanup outstanding. Local upstream source inspection lives in `/tmp/vob-garm-source`, and source-tree JSON in `/tmp/vob-garm-tree.json`; neither is a release artifact.

## Round 2 remediation

Implemented H1 and L-a/L-b/L-c on `db-xps-02`, only in `/home/lode/.t3/worktrees/vegetableos/t3-52efb647` (`vob/p7/t1-garm`), starting at `0db3b8665eaa2a1ddfed2ac9b9f3b5032ce756cd`. Read the round-2 Opus archive and inspected the pinned v0.2.1 source in `/tmp/vob-garm-source`. No delegation, Incus, container or live GitHub operation.

- H1: bootstrap admission accepts the real `extra_specs.runner_install_template` shape (also preserving empty/absent specs), refuses every other key and non-object specs. Rust and wrapper fixtures include the rendered-template key; the live bench requires a captured real shape. T2 contract explicitly identifies the embedded MetadataURL and instance token: drop the field, never execute it or forward any extra_specs to a guest.
- L-a: curl HTTP status is separated from JSON. Transport errors (including failed transfers after HTTP 200) and HTTP 5xx produce `QUEUE:` / admission 429. HTTP 401/403/404 and repository/token scope failures retain permanent 403. Regression coverage checks these distinctions.
- L-b: wrapper bounds admission to 300 seconds, including lock waits and HTTP calls, exits nonzero without invoking the adapter after that deadline, releases its lock between 429 retries and removes its temporary bootstrap file. README pins scale-set provisioning to `--runner-bootstrap-timeout=20` (minutes; matches the v0.2.1 default). T2 MUST still validate instance-token freshness and treat expired-token/GARM 401/403 as a clean failure before guest creation/JIT delivery; the adapter is not implemented or validated in T1. A sustained-429 wrapper regression exercises deadline failure without an adapter invocation.
- L-c: removed the purported explicit-fallback test and corrected both README claims. Manual fallback remains disposable-bench evidence, not a locally tested feature.

Gate/commit evidence follows below. All cargo/mise/commit commands used `CARGO_INCREMENTAL=0`.

Final amended commit: `9d9e8b51e57fb7e94797361ea0f50304c66e7bda`. Original subject `#VOBP7T1: Add GARM with Incus provider and admission` and `Co-Authored-By: GPT 6.1 Sol <noreply@openai.com>` retained. Worktree clean after amend; no push or PR.

Validation passed locally on db-xps-02:
- `mise run check`, exit 0, 94.83 seconds: `/tmp/vob-p7t1-round2-check.log`.
- `mise run deny`, exit 0: `/tmp/vob-p7t1-round2-deny.log`.
- `cargo test -p veg-node --locked --offline`, passed: `/tmp/vob-p7t1-round2-node.log`.
- `python3 deploy/garm/test_provider.py`, passed (one protocol test including success/retry/refusal/deadline/cleanup).
- `cargo xtask itest garm --dry-run`, exit 0: `/tmp/vob-p7t1-round2-itest.log`.
- `bash -n deploy/garm/provider.sh`, `git diff --check`, and amend hooks passed: `/tmp/vob-p7t1-round2-amend.log`.

No Incus invocation, VM or live integration test; T2 adapter credential stripping/expiry enforcement and phase-gate bench evidence remain required. No new independent review launched by this implementation child. No remote jobs or cleanup outstanding.
````
