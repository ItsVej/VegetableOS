# Review record: #VOBP7T3

- Branch: `vob/p7/t3-workflow-policy`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `dc141a0812a65b5aff50d2f17c073ab7306db5af`.
- Restacked reviewed SHA before review-record insertion: `401c6f1aa56f8806a05e7c0dac82cd874c8dbfac` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

Live fleet OpenCode review (including OpenCode 1.14.19 accepting the permission block with "*"), real broker model/token/expiry/revoke path, and GitHub workflow/branch-protection enforcement on fleet runners.

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP7T3.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP7T3 (fleet OpenCode reviews and workflow policy) in ItsVej/VegetableOS. Load and apply the repository guidance (CLAUDE.md, AGENTS.md; invariants 1-6 and beta-conclusion row 17) and the code-review and security-review skills directly (no subagents). Inspect only git diff 1dd3c50 ca3a69a (parent stack: T1 GARM 9d9e8b5, T2 runner VMs 1dd3c50), the plan entry #VOBP7T3 in plans/beta-phased-plan.md, and the handoff /tmp/vob-p7t3-handoff.md. Focus: workflow permissions and triggers (pull_request only, private + same-repo guard, no OIDC, persist-credentials false, per-job write allowlist: review pull-requests write; image packages write only on v* tags/guarded dispatch); escalation paths (can a PR author change review.yml, the policy test, or scripts to gain write, reach master, exfiltrate the job token, or abuse the broker capability?); the runner broker capability (issue_runner scope: model, expiry, budget; stdin-only delivery; revocation on every teardown path; fail-closed); the baked OpenCode CLI (pinning, checksum, no runtime downloads, no project config/plugins); the runbook's gh api commands (correct endpoints, separate verify vs mutate, no Actions bypass on master and v* rulesets); test adequacy of scripts/workflow-escalation.test.mjs and runner/broker tests. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-broker --locked --offline', 'node --test scripts/workflow-escalation.test.mjs', 'python3 templates/runner/test_runner.py', 'python3 templates/runner/test_controller.py'. Report findings by severity with file:line. If none actionable remain apart from live runs, state 'CLEAN REVIEW apart from the live runs'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(node --test:*)" "Bash(python3 templates/runner/test_runner.py)" "Bash(python3 templates/runner/test_controller.py)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T3.round1.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Verdict line (quoted):

> **Verdict: not clean.** One high and two medium findings need action before the live runs.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# PR #VOBP7T3 review: fleet OpenCode reviews and workflow policy

I reviewed `git diff 1dd3c50 ca3a69a` against the plan entry at `plans/beta-phased-plan.md:2015`, the handoff file, and invariants 1–6 plus row 17. I did the work myself, with no subagents. It ran locally on db-xps-02.

**Tests run:** all four allowed commands pass.
- `node --test scripts/workflow-escalation.test.mjs`: 27/27
- `test_runner.py`: 19/19
- `test_controller.py`: 10/10
- `cargo test -p veg-broker --locked --offline`: all pass

**Verdict: not clean.** One high and two medium findings need action before the live runs.

## High

### H1. `review.yml` is probably an invalid workflow, so no PR will get a review — `.github/workflows/review.yml:30`
- **Problem:** `XDG_DATA_HOME: ${{ runner.temp }}/review-data` sits in the job-level `env`. GitHub's context-availability table says job-level `env` can only use `github`, `needs`, `strategy`, `matrix`, `vars`, `secrets` and `inputs`. The `runner` context is not allowed there. GitHub should reject the file ("Unrecognized named-value: 'runner'"), and every PR would show a failed `review` run. That blocks the plan's evidence line "A VegetableOS PR gets an OpenCode review".
- **Why tests missed it:** the static policy test only parses YAML, so it can't catch this. I'm confident from the documented rules but haven't run it live.
- **Note:** the step-level `GIT_ASKPASS: ${{ runner.temp }}` is fine, because the `runner` context is allowed in step `env`.
- **Fix:** in the "Configure broker only" step, add `echo "XDG_DATA_HOME=$RUNNER_TEMP/review-data" >> "$GITHUB_ENV"` and drop the job-level key. Alternatively, set it in the review step's `env`.

## Medium

### M1. The `v*` tag ruleset does not protect the published GHCR image — `docs/runbooks/github-org.md:19-20`, `.github/workflows/image.yml:13-15`, `scripts/workflow-policy.mjs:63-69`
- **Problem:** the runbook and `image.yml` call the `v*` ruleset "the real release control". A same-repo `pull_request` and a `workflow_dispatch` both run the workflow file from the branch itself. Any workflow on any branch can therefore declare `packages: write`, drop the `if` ref guard, and push any `ghcr.io/itsvej/vegetableos:<tag>`, including `v1.2.3`. Container tags are not git refs, so the ruleset never applies.
- **Who can do it:** anyone with write access, or any workflow change approved by passkey through the publisher. Guests still need the publisher's passkey gate.
- **Impact:** latent today, because no node pulls from GHCR yet. It becomes real once the bootc update path consumes the image.
- **Fix:**
  - Make the package's repository Actions access read-only.
  - Publish with a credential stored in an environment that allows only `v*` tags and needs a required reviewer, or sign the image and have nodes verify it.
  - Correct the runbook wording.
  - The policy's `job.if` check on `image.yml` only guards the committed copy. Say so explicitly.

### M2. `IT workflow-escalation` does not test the real boundary for guest-authored changes — `scripts/workflow-escalation.test.mjs`
- **Problem:** the test checks the committed workflows and in-memory mutations of them. A PR author controls both the workflow and this test. The plan's evidence line ("a guest-authored workflow or script change cannot run with write permissions or reach `master`") is actually enforced by two things:
  - the publisher's guarded-path passkey gate and its Rust `workflow_policy` (`crates/veg-publisher/src/lib.rs:927-964, 1010-1035`);
  - GitHub rulesets.

  The IT exercises neither.
- **Fix:** add a publisher-level case. A guest binding that changes `review.yml` to `contents: write` / `packages: write`, or that adds a workflow, must return `pending passkey approval` without a passkey, and the change must fail `workflow_policy` even with one.
- **Related, pre-existing but now relevant:** the JS policy and the publisher's Rust policy disagree.
  - The Rust `permissions(…, review=true)` treats `workflow_dispatch` as unprivileged and refuses `packages: write`, so it rejects `master`'s `image.yml`.
  - `inspect_tree(c, &default_sha)` runs on every publish (`lib.rs:906`), so every guest publish to this repo should fail with `default branch policy denied`.
  - This fails closed, but there are now two divergent sources of truth. Please confirm the intended behaviour and add a test that runs the publisher policy over `review.yml` and `image.yml`. Only `ci.yml` is tested today (`tests/publish.rs:1133`).

## Low

### L1. The model's tools are limited only by the prompt — `.github/workflows/review.yml:47-69`
- OpenCode runs with its default bash, edit and webfetch tools and `GITHUB_TOKEN` in its environment. The token scope is the deterministic boundary (invariant 1), but `pull-requests: write` covers every PR in the repo.
- A prompt injection in a PR diff could edit or close other PRs, post a fake clean review, or add the `ci` label to spend Actions minutes. The setting `can_approve_pull_request_reviews=false` correctly blocks approvals.
- **Fix:** add `permission: {edit: "deny", bash: "deny", webfetch: "deny"}` (or a narrow bash allowlist) to the generated `OPENCODE_CONFIG`.
- The askpass pattern `*Password*github.com*` also matches hosts like `github.com.evil.net`. Match `'https://github.com'` exactly.

### L2. A revocation that fails during deletion is never retried — `templates/runner/lifecycle.py:124-131`
- If `invalidate_workspace` fails but deletion succeeds, the VM is gone. The sweeper only walks live VMs, so it never retries.
- The token then stays valid until it expires (≤1200 s). The README says the failure "remains visible for retry", which overstates what happens.
- The expiry bounds the risk. Either correct the README or keep a small root-owned pending-revoke list that the sweeper drains.

### L3. Gaps in the broker and runner tests
- `policy.rs:673` calls `issue_runner` and `model_allowed` directly. There's no test that:
  - a runner token is refused for `gpt-other` through the proxy (`proxy.rs:301`);
  - `/v1/models` is filtered for runner tokens (`proxy.rs:372`);
  - the 100-request cap is enforced;
  - `reissue_workspace` skips runner bindings (`lib.rs:762`);
  - the control-socket `issue_runner` command is handled (`main.rs:60`).
- The Python tests mock `broker()`, so the real reply validation (hex token, `"ok"`) is only checked on the error-redaction path.

## Checked and OK
- **Triggers and guards:** `pull_request` only, the private + same-repo guard, top-level `permissions: {}`, and the job grants exactly `contents: read` + `pull-requests: write`. No OIDC, `persist-credentials: false`, and checkout is pinned by SHA.
- **Policy rules:** they fail closed on string or missing permissions, dynamic or object `runs-on`, reusable jobs, `docker://` and local actions, duplicate keys, schedules and `pull_request_target`.
- **Broker capability:** `gpt-6.1-sol` only, TTL ≤1200 s, and the $1 / 1M tokens / 100 requests caps stack with the task and day limits. Runner bindings persist across restart and are never upgraded on reissue.
- **Issuance and delivery:** the capability is issued after admission and before `incus init`, with `admitted` set first so an uncertain issuance is revoked. It reaches the guest via stdin as uid/gid 1000, mode 0600, before the runner starts. It never appears in argv, environment, logs or diagnostics.
- **Revocation:** it runs on every teardown path (normal exit, failure, timeout, cancel, controller fallback and sweeper), and deletion still runs if revocation fails.
- **OpenCode CLI:** the 1.14.19 binary is SHA-256 checked at build time and again at install. It's baked offline into the image, with no runtime installer. `rg` is in the base template, so OpenCode has no reason to download it. The read-only global config directory suppresses plugin installation.
- **Runbook commands:** the endpoints and verbs are correct, verify (GET) is kept separate from mutate, `master` has no bypass actors, and `v*` covers creation, update and deletion with only the owner-only team as bypass.

**Still to confirm live:** that `OPENCODE_DISABLE_PROJECT_CONFIG` also ignores a repo `.opencode/` directory (plugins, agents) in 1.14.19. I couldn't verify that offline. It matters because a guest can add that directory without a passkey: it isn't on a guarded path.

The live-run items in the handoff stay outstanding, as stated there.
````

### Round 2

[Raw Opus output](VOBP7T3.round2.opus.txt).

```bash
claude -p "Round 2 confirmation of PR #VOBP7T3 (fleet OpenCode reviews and workflow policy) in ItsVej/VegetableOS. Apply code-review and security-review directly (no subagents). Round 1 findings: /home/lode/.t3/vob-review-archive/VOBP7T3.round1.opus.txt (H1 runner context in job env; M1 GHCR not protected by v* ruleset — parent decision: trust via signed manifest digest + follow-up for the bootc update path, wording fixes; M2 single source of truth for the JS and Rust publisher workflow policies, publisher-level escalation tests, .opencode guarded; L1 OpenCode tool denial + exact askpass; L2 pending-revoke list; L3 broker/runner tests). Amended commit a9185c7: review git diff ca3a69a a9185c7 and the full diff 1dd3c50 a9185c7 where needed; notes under 'Round 1 remediation' in /tmp/vob-p7t3-handoff.md. Verify each fix and look for regressions, especially that guest publishes to this repo no longer fail 'default branch policy denied', that a guest workflow change still needs a passkey and fails policy with one, and that the shared allowlist cannot be widened by a guest without a passkey. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-broker -p veg-publisher --locked --offline', 'node --test scripts/workflow-escalation.test.mjs', 'python3 templates/runner/test_runner.py', 'python3 templates/runner/test_controller.py'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(node --test:*)" "Bash(python3 templates/runner/test_runner.py)" "Bash(python3 templates/runner/test_controller.py)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T3.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not clean.** Every round-1 fix holds up, but the M2 fix introduces one medium regression and one low issue.

## Medium

**M1. The publisher now rejects every workflow outside VegetableOS's own three, in every bound repository** — `crates/veg-publisher/src/lib.rs:806`, called from `inspect_tree` at `lib.rs:1201`
- **Problem:** `workflow_policy_file` looks up a contract by filename only, in the embedded `policy/workflows.json`. Any file other than `ci.yml`, `review.yml` or `image.yml` gets `workflow grants unsafe or unknown permissions`. So does a `ci.yml` whose job isn't named `check`.
- **Why every publish fails:** `inspect_tree(c, &default_sha)` runs on every publish (`lib.rs:1062`). One harmless workflow such as `.github/workflows/test.yml` on another repo's default branch therefore makes *every* guest publish to that repo fail with `default branch policy denied`. A passkey doesn't help.
- **Impact:** the publisher isn't VegetableOS-only. #VOBP5T11's evidence line is "one task opens a PR on the test repository through the bound publisher", and real-repo tasks use it too. It fails closed, so this is an availability regression, not an escalation.
- **Evidence:** this commit changed the existing approved-workflow test (`tests/publish.rs:1262`) from a safe `safe.yml` to a copy of VegetableOS's `ci.yml`, because the generic case no longer passes.
- **Fix:**
  - Key the contract by repository as well as filename, e.g. `{"repositories": {"ItsVej/VegetableOS": {...}}}`, and select it by `c.repo`.
  - Other repos keep the conservative `workflow_syntax_policy`, which never allows `packages: write` or the `vegetableos-ci` runner.
  - Add a publisher test: a non-VegetableOS repo with a safe `test.yml` on its default branch publishes normally, and the same workflow with `packages: write` still fails.

## Low

**L1. The public `workflow_policy` guesses the contract from the YAML `name:` field** — `crates/veg-publisher/src/lib.rs:735-743`
- Production only calls `workflow_policy_file`. This wrapper maps `name: image` to the `image.yml` contract, and sends unnamed snippets to the syntax-only validator, which production never uses on its own.
- The old tests that call it without a `name` (`tests/publish.rs:5, 321, 442, 1113`) therefore check a path production never takes, which gives false assurance.
- **Fix:** make it test-only or remove it, and point those tests at `workflow_policy_file` with an explicit filename. This also folds in naturally if M1 adds the repository key.

## Round-1 fixes checked
- **H1:** `XDG_DATA_HOME` is now set through `$GITHUB_ENV` and the job-level `runner` reference is gone. The JS and Rust checks both reject `runner`, `env`, `steps`, `job` and unknown contexts at job scope, including a bare `if` and `toJSON(runner)`.
- **M1 (GHCR wording):** the `image.yml` comment and the runbook now say Git tag rulesets don't protect GHCR tags, that the `job.if` check only guards the committed copy, and that trust comes from the signed manifest digest. The bootc follow-up is recorded.
- **M2 (your three regression checks):**
  - **Publishes to this repo:** a test with all three committed workflows on the default branch confirms an ordinary publish succeeds, so the old `default branch policy denied` failure is fixed.
  - **Guest workflow changes:** escalating `review.yml` to `contents: write` or `packages: write`, or adding `new.yml`, returns `pending passkey approval` without a passkey. With one it fails `workflow grants unsafe or unknown permissions`, and no token is minted.
  - **Shared allowlist:** a guest can't widen it without a passkey. `policy/workflows.json` is a guarded path (`git diff --no-renames`, so a rename can't slip past). The host enforces its own build-time embedded copy (`include_str!`), so even a passkey-approved guest edit changes nothing until it is merged to `master` and the host image is rebuilt.
  - The Rust grants come only from that shared contract: the code replaces each job's permissions before the old syntax validator runs.
- **L1:** the OpenCode tools are deny-by-default, allowing only `read`, `glob` and `grep`. The askpass matches git's exact `https://github.com` prompts. `OPENCODE_DISABLE_EXTERNAL_SKILLS` is added. The `.opencode`, `opencode.json(c)`, `AGENTS.md`, `CLAUDE.md`, `CONTEXT.md`, `.agents` and `.claude` paths are guarded at any depth.
  - Side effect: guest edits to `AGENTS.md` or `CLAUDE.md` in any repo now need a passkey. That looks intended.
- **L2:** a pending-revoke marker is written and fsynced (file and directory) before the broker call. VM deletion still runs in `finally` if revocation fails. The sweeper drains the markers even when no VMs are live, and removes a marker only after the broker succeeds.
- **L3:** there are now real proxy tests that a runner token is refused other models and that `/v1/models` is filtered. The 100-request cap and restore/reissue exclusion are tested. A control-socket test checks `issue_runner`, including refusing a TTL of 1201. The Python reply checks match the broker's real output: `random()` gives 64 lowercase hex characters, and control replies are `"ok"`.

## Tests run (locally on this machine, in this worktree)
- `CARGO_INCREMENTAL=0 cargo test -p veg-broker -p veg-publisher --locked --offline`: pass (publisher integration tests 38 passed, 1 ignored)
- `node --test scripts/workflow-escalation.test.mjs`: 36/36 pass
- `python3 templates/runner/test_runner.py`: 21/21 pass
- `python3 templates/runner/test_controller.py`: 10/10 pass

The live runs are still outstanding. They also need to confirm that OpenCode 1.14.19 accepts the `permission` block with `"*"` and still writes its review with only `read`, `glob` and `grep` allowed.
````

### Round 3

[Raw Opus output](VOBP7T3.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP7T3 (fleet OpenCode reviews and workflow policy) in ItsVej/VegetableOS. Apply code-review and security-review directly (no subagents). Round 2 findings: /home/lode/.t3/vob-review-archive/VOBP7T3.round2.opus.txt (M1 publisher rejected every non-VegetableOS workflow in every repo; L1 name-guessing workflow_policy wrapper). Amended commit c6ef435: review git diff a9185c7 c6ef435; notes under 'Round 2 remediation' in /tmp/vob-p7t3-handoff.md. Verify the repository-keyed contract (selection by bound repo, case handling, no grants leaking to other repos, other repos use the conservative syntax policy), restored generic tests, and no regressions in round-1 properties. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-publisher -p veg-broker --locked --offline' and 'node --test scripts/workflow-escalation.test.mjs'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(node --test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T3.round3.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not clean.** Every round-2 fix holds up, but the M1 fix brings back the same kind of problem it was fixing, this time through the runner check.

## Medium

**M1. Other bound repositories may now use only the `ubuntu-latest` runner, so common workflows block every publish to them.** This is at `crates/veg-publisher/src/lib.rs:711-713`, inside `workflow_syntax_policy`, which is the path for every repository that isn't VegetableOS.

- **Problem:** the new rule `job["runs-on"] != "ubuntu-latest" → "unknown runner"` rejects many ordinary GitHub-hosted runners that `master` accepted:
  - `macos-latest`, `windows-latest` and pinned versions such as `ubuntu-24.04`.
  - Expressions such as `runs-on: ${{ matrix.os }}`, and label arrays.
- **Why every publish fails:** `inspect_tree(c, &default_sha)` runs on every publish. One cross-platform matrix workflow on another repository's default branch therefore makes every guest publish to that repository fail with `default branch policy denied`, and a passkey doesn't help. That is exactly what round-2 M1 was about.
- **What round 2 asked for:** the fix only needed to stop other repositories using the `vegetableos-ci` runner. Limiting them to one hosted label goes further than that and is a functional change from `master`.
- **Tests:** they only cover `ubuntu-latest` or no `runs-on` at all. Nothing pins down the generic runner behaviour.
- **Fix:** replace the single-label rule with a deny rule, applied to string or array `runs-on` values:
  - Reject `vegetableos-ci`, `self-hosted`, and any label the fleet's GARM pools register.
  - Either allow the GitHub-hosted families (`ubuntu-*`, `windows-*`, `macos-*`), or allow everything except the fleet labels.
  - If expressions stay rejected, record that as an accepted, documented limit for other repositories.
  - Add a publisher test: another repository with a `macos-latest` or `ubuntu-24.04` workflow on its default branch publishes normally, while `vegetableos-ci` and `[self-hosted, vegetableos-ci]` still fail.

  The contract path is unaffected: contract jobs are checked against their real runner first and then set to `ubuntu-latest`.

## Round-2 fixes checked
- **Contract selected by repository:** `workflow_policy_file` selects the contract from `policy["repositories"]` using the bound `c.repo`, passed in from `inspect_tree` (`lib.rs:1215`).
  - Case is handled with `eq_ignore_ascii_case`. That is safe because GitHub names are case-insensitive and owner-configured.
  - A Unicode lookalike or different name doesn't match, so it falls through to the conservative policy.
  - The lowercase `itsvej/vegetableos` binding is exercised by a real publisher test.
- **No grants leak to other repositories:** they never touch the contract. The conservative policy refuses `packages: write` at workflow and job scope, and `write-all` as a string is still refused because permissions must be an explicit mapping. A YAML `name: image` or a filename called `image.yml`/`review.yml` gets no VegetableOS grants or fleet runner (covered by `other_repository_default_workflows_use_conservative_syntax_policy`).
- **VegetableOS still fails closed:** unknown files and unknown job IDs in VegetableOS are refused (`lib.rs:815-817` and the per-job `allowed.is_null()` check).
- **L1 (name-guessing wrapper):** removed. Every old test now calls `workflow_policy_file(source, filename, repo, default)` explicitly. The generic `safe.yml` owner-approved publish test is back.
- **JS checker:** it reads `repositories["ItsVej/VegetableOS"]` from the same file, and its 36 checks still pass.
- **Round-1 properties:** this amendment doesn't change them. The policy is still embedded at build time with `include_str!`, `policy/workflows.json` is still a guarded path, the job-context and `runner` restrictions are unchanged, and no token is minted when policy is denied.

## Tests run
Both ran locally in this worktree:
- `CARGO_INCREMENTAL=0 cargo test -p veg-publisher -p veg-broker --locked --offline`: all pass (publisher integration tests 39 passed, 1 ignored).
- `node --test scripts/workflow-escalation.test.mjs`: 36/36 pass.

The live runs are still outstanding. They include checking that OpenCode 1.14.19 accepts the `permission` block with `"*"`.
````

### Round 4

[Raw Opus output](VOBP7T3.round4.opus.txt).

```bash
claude -p "Round 4 confirmation of PR #VOBP7T3 in ItsVej/VegetableOS. Apply code-review and security-review directly (no subagents). Round 3 (/home/lode/.t3/vob-review-archive/VOBP7T3.round3.opus.txt) found M1: non-contract repositories were limited to ubuntu-latest. Review git diff c6ef435 dc141a0 (crates/veg-publisher/src/lib.rs fleet_or_unresolved_runner / comment_plus_writes, tests/publish.rs). New rule: hosted runners allowed as on master; fleet labels (self-hosted, vegetableos*) or unresolved labels (expressions, objects) may only carry reads plus issues/pull-requests writes (beta-conclusion row 17). Check correctness (string and array runs-on, case, workflow- vs job-level permissions, write-all strings), that VegetableOS contract repos are unaffected, and that no escalation is opened. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-publisher --locked --offline'. State 'CLEAN REVIEW apart from the live runs' if that is all, else findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T3.round4.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> CLEAN REVIEW apart from the live runs.

Findings, reviewer-verified fixes and checks (verbatim):

````text
CLEAN REVIEW apart from the live runs.

The round‑3 M1 fix holds: hosted runners work again for repositories other than VegetableOS, and I found no way to escalate permissions through the new rule. I did the code and security review myself, with no subagents, on `git diff c6ef435 dc141a0`.

**Correctness** (`crates/veg-publisher/src/lib.rs:606-629`, `:735-743`)
- **String `runs-on`:** a label is treated as fleet or unresolved if it contains `${{`, is `self-hosted`, or starts with `vegetableos`. The check is case-insensitive, so `Self-Hosted` and `VegetableOS-ci` are caught. Hosted labels such as `macos-latest`, `ubuntu-24.04` and `windows-latest` pass, as they did on master.
- **Array `runs-on`:** one fleet label anywhere in the array is enough to apply the rule, so `[self-hosted, vegetableos-ci]` is caught. A non-string element also counts as unresolved.
- **Other forms:** objects like `{group:…, labels:…}`, numbers and other shapes count as unresolved.
- **Workflow- vs job-level permissions:** both levels are checked. That is stricter than GitHub, which uses the job level when both are set: a workflow-level `contents: write` with a job-level `contents: read` is still refused on a fleet runner. This errs on the safe side.
- **Missing permissions:** a missing workflow-level block counts as no writes. That is safe because `permissions(&job["permissions"], …)` at `:747` requires every job to declare an explicit mapping, so a job cannot silently fall back to the repository's default token.
- **`write-all` and `read-all`:** as plain strings, `comment_plus_writes` refuses them on a fleet runner, and `permissions()` refuses them everywhere anyway.
- **What a fleet runner may still have:** reads, plus writes only on `issues` and `pull-requests`. `id-token` must be `none` (`:658`), and unknown keys or values are refused. That matches beta-conclusion row 17.

**Security**
- **Reusable workflows:** `uses:` jobs have no `runs-on`, so the new check skips them, but they are still refused at `:748`. They cannot reach a fleet runner through a called workflow.
- **Ordering:** the new check runs before the existing `permissions()` and `packages: write` checks, so it only adds a refusal. It removes none of them.
- **VegetableOS contract repositories are unaffected:** `workflow_policy_file` checks their real runner itself (`ubuntu-latest`, or `vegetableos-ci` only for `review.yml`, `:906-909`). It then rewrites each job to `runs-on: ubuntu-latest` and `contents: read` before calling `workflow_syntax_policy` (`:924-927`), so the new check never fires on that path.

**Tests:** the new cases in `tests/publish.rs` cover what round 3 asked for: hosted, pinned, array and matrix runners publish, while `vegetableos-ci`, `[self-hosted, vegetableos-ci]` and `${{ matrix.os }}` with `contents: write` are refused. I ran `CARGO_INCREMENTAL=0 cargo test -p veg-publisher --locked --offline` in this worktree and everything passed (integration tests: 39 passed, 1 ignored).

**Not blocking:** labels are not trimmed before matching. A quoted label with spaces, such as `" self-hosted"`, would count as hosted. That only matters if GitHub trims labels itself, and fleet runners are already limited by GARM's private runner group, so I'm not raising it as a finding.

Still outstanding are the live runs, including checking that OpenCode 1.14.19 accepts the `permission` block with `"*"`.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# #VOBP7T3 implementation handoff

- Host observed: `db-xps-02`, Linux x86_64 (uname: 7.3.1-1-cachyos-server).
- Worktree: `/home/lode/.t3/worktrees/vegetableos/t3-2e2de260`.
- Branch: `vob/p7/t3-workflow-policy`, created at `1dd3c50` (T2; parent T1 `9d9e8b5`).
- Commit: `d743ed9b437df20765c41df39850623db86ab92c`.
- Subject: `#VOBP7T3: Add fleet OpenCode reviews and workflow policy`.
- Worktree-local author email: `lode@lodekennes.com`. Working tree clean after commit.

## Changes

1. Added review.yml: pull_request only, private + same-head/base-repo guard,
   `vegetableos-ci` T1 label, top-level empty permissions, job exactly contents
   read + pull-requests write, no issues/OIDC/provider secrets. Checkout cannot
   persist credentials. An ephemeral askpass helper supports the Action's later
   private-branch fetch from its short-lived job token environment.
2. Pinned OpenCode Action to `17b79f4e0c16dcff200b0417567ed22aeb2d7166`, including
   its SHA-pinned nested cache Action. Broker-only OpenAI-compatible configuration
   targets T2 relay `10.233.0.1:8444`, requires host-issued task capability, and
   disables project configuration. No provider API credential enters the VM.
3. Audited both existing workflows. ci.yml remains unchanged (opt-in ci label and
   manual dispatch). image.yml retains tag/manual protected-ref guards, removes
   packages write and token-authenticated registry publishing to comply with the
   requested no-write-except-review allowlist. Building/ISO artifact upload remain;
   publishing becomes an owner operation outside Actions. This is a material
   behavior change, documented in the new workflow inventory/runbook.
4. Added github-org.md: separate mutating owner commands and GET verification for
   org/repo token defaults, Actions approval prohibition, public/private fork
   approval, master PR ruleset with no bypass, and v* create/update/delete ruleset
   with only an explicitly verified owner-only team bypass. GARM is configured via
   T1 host CLI, not a fictitious GitHub endpoint; GitHub inventory checks included.
5. Added parsed-YAML IT workflow-escalation with negative fixtures and two positive
   contracts. Existing `mise run check` -> `test:scripts` -> `scripts/*.test.mjs`
   automatically includes it. Direct js-yaml dependency reuses existing locked
   version 4.3.2; package/lock changes are only dependency wiring. Fail-closed narrow
   dialect checks triggers, job/top permissions, pins, checkout credentials, runner
   guards, unknown runner expressions, reused jobs, and image dispatch guard.

## Exact validation

All run locally in the above worktree, with `export CARGO_INCREMENTAL=0` for Rust gates.

- `mise run install`: PASS (exit 0), `/tmp/vob-p7t3-install.log`.
- Initial `mise run check`: FAILED on pnpm-generated lockfile formatting; other
  tasks were cancelled by mise (including a pending CLIProxyAPI script test).
  Fixed only the lockfile formatting with Biome.
- Second `mise run check`: PASS (exit 0, 191.95s), `/tmp/vob-p7t3-check.log`.
- Final `mise run check` after final policy fixtures/askpass changes: PASS (exit 0,
  62.68s), `/tmp/vob-p7t3-check-final.log`. All 45 script tests pass; this includes
  26 workflow-policy tests. Rust workspace tests, JS tests, build, Clippy, formatting,
  TS typecheck, licences/advisories and Markdown links pass. Existing ignored/live
  tests remain ignored; this is not a claim of live fleet validation.
- `mise run deny`: PASS (exit 0), `/tmp/vob-p7t3-deny.log`,
  `advisories ok, bans ok, licenses ok, sources ok`.
- `node --test scripts/workflow-escalation.test.mjs`: PASS, 26/26,
  `/tmp/vob-p7t3-policy.log`.
- `mise run fmt:check`: PASS, `/tmp/vob-p7t3-fmt.log`.
- `git diff --cached --check`: PASS before commit.
- Commit hook formatting/lint gate: PASS. Existing Biome warnings/info (including
  image's intentionally guest-resolved issue symlink) remain nonfatal and untouched.

No SSH, pushes, credential use, mutating GitHub APIs, extra worktrees or target copies.
No remote jobs or cleanup outstanding. No PR created; independent Opus review is
left to the parent before filing its PR, not claimed here.

## Open questions / prerequisites

- Private-only and same-repository/no-fork fleet scope remains a parent decision
  pending founder confirmation. T1/T2 enforced repository admission remains the
  actual boundary, with workflow guard only defence in depth.
- **T2 delivers JIT only, not broker task capabilities.** Host provisioning must
  issue/deliver/revoke a bounded per-job capability readable at `/run/veg-task-token`.
  Review currently fails closed until this exists. Not implemented here because
  changes are limited to workflow policy/test wiring/runbook.
- Confirm the host broker's allowed model alias `gpt-5.4` and subscription availability.
- Upstream removed the GitHub Action in commit
  `1743d1a24e2356b3f631d3d384f44cb9d8359add`. The historical pinned Action remains
  available and supports use_github_token. CLI requested via VERSION is 1.14.19,
  which has github run. Its installer is still fetched from upstream and cache
  keys use latest release; actual runtime/cache-hit version must be checked live.
  Consider a separately reviewed immutable runner/tool installation before enabling.
- T2's default endpoint allowlist omits opencode.ai and possibly runtime package
  hosts. Owner must inventory/approve exact installer/package/action endpoints;
  workflow does not widen egress. This can currently prevent installation.
- Verify GitHub plan supports active rulesets on private repos. No fallback bypass.
- Verify actual owner login/team membership before applying example owner-only
  release team. One human approval on master needs another human reviewer.
- Parent should confirm that removing Actions registry publication is the desired
  interpretation of its strict write-permission allowlist; restoring packages
  write would contradict that requested static rule.

## Live-only plan evidence still required

- Owner applies and verifies all org/repo rules and fork settings.
- Non-owner v* tag creation, moving an existing tag, and deletion are refused;
  direct master push is refused. Record sanitized refusal output with disposable
  refs. Do not infer this from YAML or the image job's editable ref guard.
- A real VegetableOS private same-repo PR gets an OpenCode comment from a fresh
  GARM VM; record PR/job/runner IDs, actual CLI version, token authority and teardown.
- Fork/public/foreign/org pool refusals, broker-only model routing/quota and
  no push ability. No live job/VM, GARM provisioning, hardware isolation or actual
  GitHub ruleset enforcement was tested by this task.
- Static IT checks declared workflow authority only. Arbitrary script semantics,
  workflow-test tampering and passkey enforcement still depend on the publisher's
  deterministic workflow/action diff gate and GitHub server-side rulesets.

## Parent-review remediation

Applied parent decisions A–D on db-xps-02 in the original T3 worktree, with no
SSH, pushes, credentials, mutating GitHub calls, extra worktrees or delegation.

- Restored image.yml byte-for-byte to its T2 version (including GHCR Publish and
  packages write). Policy now allows only review's pull-requests write and image's
  packages write, the latter only with v* tag-only push filters / guarded manual
  dispatch. Added positive image and negative foreign-job/PR/branch-push fixtures.
  The runbook inventory again describes GHCR publication; v* server-side rulesets
  remain the real release control.
- Added root-only broker issue_runner command, reusing existing token issuance,
  durable binding storage, authentication and reservation accounting. Scope
  persists across restart: gpt-6.1-sol only, <=1200 seconds, <=$1 (1,000,000
  dollar micros), <=1,000,000 tokens and <=100 requests, additionally narrowed by
  host task/day limits. Restore cannot upgrade runner bindings to ordinary scopes.
- Lifecycle issues after fresh admission but before Incus init; inability to issue
  creates no VM. Pushes token only over stdin to /run/veg-task-token as uid/gid
  1000, mode 0600, before JIT delivery. No token in host argv/env/config/logs.
  Every destroy path (normal/failure/timeout/cancel/partial creation, controller
  fallback, sweeper, already absent VM) invalidates the public ci-* workspace
  scope without needing a secret host token record. VM deletion still executes
  when revocation fails; that failure is reported, not treated as success.
  Absolute expiry bounds broker outage, SIGKILL/crash or indeterminate issuance
  before a VM exists.
- Baked OpenCode 1.14.19 from its release artifact into the runner overlay build,
  with SHA-256 8cb11723ce0ec82e2b6ff9a2356b12c2f4c4a95a087ba0a3004b19f167951440.
  Downloaded the public artifact locally and verified that exact digest/archive
  member. runner.json records version/URL/hash/MIT; LICENSE/NOTICE ship in image.
  Read pinned github/action.yml (17b79f4e0c16dcff200b0417567ed22aeb2d7166)
  and v1.14.19 CLI source: review invokes opencode github run directly with
  MODEL/PROMPT/SHARE/USE_GITHUB_TOKEN; standard GitHub event metadata is supplied
  by Runner.Listener. Only checkout remains a uses step. No runtime CLI install.
  Auto-update, default plugins, model-catalog fetch, project config and LSP are
  disabled. The OpenAI-compatible SDK is bundled in that release.
- Audited v1.14.19 Config/Npm.install: a writable global config directory otherwise
  triggers optional @opencode-ai/plugin installation. The image now supplies a
  root-owned non-writable /etc/vegetableos/review-config/opencode, which makes
  Npm.install return without resolving packages. Dynamic broker config stays in
  OPENCODE_CONFIG; writable data is job-private. No new egress endpoint.
- REVIEW_MODEL=gpt-6.1-sol is the single model value in review.yml, reused in
  provider configuration and MODEL env.

Validation (all local in this worktree, CARGO_INCREMENTAL=0):
- mise run check: PASS, including final run after the sweeper regression test;
  /tmp/vob-p7t3-remediation-check-final.log (45.02s). Prior remediation run also
  passed (47.51s). Rust/JS tests, formatting, Clippy, typecheck, builds, script
  tests, licences/advisories and Markdown links are included.
- mise run deny: PASS; /tmp/vob-p7t3-remediation-deny.log,
  advisories ok, bans ok, licenses ok, sources ok.
- Runner lifecycle tests: PASS 19/19, adapter tests PASS 10/10; workflow policy
  tests PASS 27/27. New tests cover stdin-only token delivery, output/error
  redaction, issuance refusal before init, all existing teardown failure/cancel
  cases, sweeper revocation and deletion even on broker failure; broker tests
  cover model narrowing, expiry bound, budget refusal, restart and revocation.
- Initial new broker fixture incorrectly used a non-OpenAI model name; corrected
  it to gpt-other before the successful full gates.
- git diff --check: PASS.

Still live-only (supersedes the earlier prerequisite list):
- Build/import the actual runner image on the ProBook bench and pin the resulting
  Incus fingerprint. No Docker image/VM build or GARM job was run here.
- Verify guest ownership, actual CLI version, no optional package resolution,
  broker socket/relay reachability, subscription availability, model/output limits,
  per-job quota and revocation, plus success/failure/cancel/sweeper VM destruction.
- Real private same-repository PR comment with the read/comment-only job token;
  fork/public/foreign pool refusal and no push ability.
- Owner applies/verifies GitHub org/repository settings, master and v* rulesets,
  owner-only release team and actual create/move/delete/direct-push refusals.
- Parent Opus review remains pending as requested; no PR was filed.

Amended commit: `ca3a69a60261d3d94f3eca2b6d2bcfbeb8c28d20`; subject preserved, author email `lode@lodekennes.com`. Commit hook passed; working tree clean.

## Round 1 remediation

Implemented all round-1 findings locally on db-xps-02 (Linux), exclusively in
`/home/lode/.t3/worktrees/vegetableos/t3-2e2de260`, branch
`vob/p7/t3-workflow-policy`, starting at ca3a69a. No delegation, SSH, pushes,
credentials, GitHub mutations or extra worktrees.

- H1: moved XDG_DATA_HOME into GITHUB_ENV in the configure step. Added shared
  job-context availability rules and fixtures for forbidden runner/env/steps/
  job/unknown contexts, bare job.if, and context objects passed to toJSON.
- M1: corrected image workflow/runbook: Git refs do not protect GHCR tags;
  the committed-copy job.if check is only defence in depth. Kept packages write.
  Documented repository-wide package Actions access and its limits. Image trust
  comes from the offline-signed release manifest digest (T5). Follow-up explicitly
  requires the bootc update path to verify and pin that signed digest.
- M2: added policy/workflows.json for per-file/job permissions, triggers, ref
  guards and context availability. JS loads it; the host publisher embeds it at
  build time. inspect_tree always supplies the actual workflow filename; guest
  policy edits cannot replace the host's embedded authority and are guarded.
  Retained the generic Rust YAML/checkout syntax validator beneath the named
  contract; production grants come exclusively from the embedded contract.
  Real publisher tests cover all three committed workflows in the default tree,
  successful ordinary publishing, contents/packages write escalation and a new
  workflow: pending without passkey, policy-denied even after authorization.
  Added guarded OpenCode paths at every depth: .opencode, opencode.json/jsonc,
  AGENTS.md, CLAUDE.md, CONTEXT.md, .agents and .claude, plus policy/workflows.json.
- L1: default-deny model tools, allowing only read/glob/grep, explicitly denying
  edit/bash/webfetch. Exact GitHub HTTPS askpass prompts replace wildcard hosts.
  Audited public v1.14.19 config paths, instructions, skill discovery and github
  runner source; references are in templates/runner/README.md. Project-config
  disabling skips repository .opencode and instruction files, but external skill
  discovery has its own flag, now also disabled. CLI GitHub operations are outside
  model-tool permissions; no claim that these flags constrain CLI code itself.
- L2: durable root-owned pending-revoke markers (0700 directory, 0600 files),
  fsynced before broker invalidation. The sweeper drains them even after VM loss;
  VM deletion still runs on revocation/persistence errors. Added absent-VM retry
  test and corrected the README. Absolute token expiry still bounds outages.
- L3: added real proxy tests for other-model refusal and filtered /v1/models,
  100-request cap and restore/reissue exclusion tests, control-socket issue_runner
  handling, and real Python broker response validation for hex tokens versus ok.

Validation, all local with CARGO_INCREMENTAL=0:
- mise run check: PASS (exit 0, 52.51s),
  /tmp/vob-p7t3-round1-check.log. Includes workspace Rust tests, Clippy,
  formatting, JS tests/builds/types, script tests, deny, licences and links.
- mise run deny: PASS (exit 0), /tmp/vob-p7t3-round1-deny.log;
  advisories ok, bans ok, licenses ok, sources ok.
- node --test scripts/workflow-escalation.test.mjs: PASS 36/36,
  /tmp/vob-p7t3-round1-policy.log.
- python3 -m unittest discover -s templates/runner -p 'test_*.py': PASS 31/31,
  /tmp/vob-p7t3-round1-python.log.
- git diff --check: PASS.
- Early gate attempts caught fixture setup errors and Clippy style requirements;
  corrected before the final successful gate. Existing ignored/live tests remain
  ignored. Earlier live-only requirements are unchanged; no live fleet or GitHub
  enforcement evidence is claimed. No remote jobs or cleanup outstanding.
a9185c7350134ccbc8304e0dd5033416c9687357


## Round 2 remediation

- Work performed locally on db-xps-02, exclusively in
  /home/lode/.t3/worktrees/vegetableos/t3-2e2de260,
  branch vob/p7/t3-workflow-policy. Amended a9185c7 in place; final commit: c6ef4357e4fad778e99f50adb3da698ede3f4e24.
  Subject remains exactly `#VOBP7T3: Add fleet OpenCode reviews and workflow policy`;
  author email is lode@lodekennes.com.
- M1: contracts are now keyed by canonical repository owner/name, then exact
  workflow filename. inspect_tree supplies the bound c.repo, selected with
  eq_ignore_ascii_case against the embedded repository key. The lowercase
  itsvej/vegetableos binding is exercised through a real publisher test.
  An entry for a repository remains an exact filename/job allowlist; unknown
  files in VegetableOS still fail closed. Repositories without an entry use
  workflow_syntax_policy, with no packages: write at workflow or job scope and
  no vegetableos-ci runner. Explicit generic runner values are restricted to
  ubuntu-latest; expressions/arrays/other runner names fail closed.
  Contract-approved jobs have their permissions and runner normalized before
  the underlying syntax/checkout checks, after validating their real values.
- Restored the generic safe.yml owner-authorized publisher case. Added real
  publisher regressions with safe test.yml and another_job in ci.yml on another
  repository's default branch: ordinary publishes pass; packages: write fails
  before token minting. Other-repository image.yml package writes and review.yml
  fleet runner use fail. A YAML `name: image` cannot select VegetableOS grants.
- L1: removed public workflow_policy name-guessing wrapper. Every old test now
  calls workflow_policy_file(source, filename, repo, default) explicitly.
- T5 schema migration: there is NO top-level workflows key anymore. Move/add
  workflow contracts under repositories["ItsVej/VegetableOS"][filename], e.g.
  repositories["ItsVej/VegetableOS"]["release.yml"]. There is no nested workflows
  key inside the repository entry. All existing workflow contract values are
  unchanged. job_contexts, permissions and push_filters remain top-level shared
  fields, unchanged. The JS checker selects repositories["ItsVej/VegetableOS"];
  the Rust publisher embeds the entire file at build time. Guest edits cannot
  replace the host's policy. Below is the complete final policy/workflows.json:

```json
{
  "job_contexts": {
    "env": ["github", "needs", "strategy", "matrix", "vars", "secrets", "inputs"],
    "if": ["github", "needs", "vars", "inputs"],
    "runs-on": ["github", "needs", "strategy", "matrix", "vars", "inputs"],
    "name": ["github", "needs", "strategy", "matrix", "vars", "inputs"],
    "concurrency": ["github", "needs", "strategy", "matrix", "vars", "inputs"],
    "timeout-minutes": ["github", "needs", "strategy", "matrix", "vars", "inputs"],
    "strategy": ["github", "needs", "vars", "inputs"],
    "continue-on-error": ["github", "needs", "strategy", "matrix", "vars", "inputs"]
  },
  "repositories": {
    "ItsVej/VegetableOS": {
      "ci.yml": {
        "triggers": ["pull_request", "workflow_dispatch", "push", "workflow_run"],
        "jobs": {
          "check": {
            "permissions": {
              "contents": "read"
            }
          }
        }
      },
      "review.yml": {
        "triggers": ["pull_request"],
        "jobs": {
          "review": {
            "permissions": {
              "contents": "read",
              "pull-requests": "write"
            },
            "if": "github.event.repository.private == true && github.event.pull_request.head.repo.full_name == github.event.pull_request.base.repo.full_name",
            "exact_permissions": true
          }
        }
      },
      "image.yml": {
        "triggers": ["push", "workflow_dispatch"],
        "push": {
          "tags": ["v*"]
        },
        "jobs": {
          "image": {
            "permissions": {
              "contents": "read",
              "packages": "write"
            },
            "if": "github.ref == 'refs/heads/master' || startsWith(github.ref, 'refs/tags/v')"
          }
        }
      }
    }
  },
  "permissions": {
    "contents": "read"
  },
  "push_filters": {
    "branches": ["master"],
    "tags": ["v*"]
  }
}
```

Validation (all local, CARGO_INCREMENTAL=0):
- cargo test -p veg-publisher --locked: PASS; 39 integration tests passed,
  1 existing ignored test. /tmp/vob-p7t3-round2-publisher.log.
- mise run check: PASS, exit 0, 53.97s.
  /tmp/vob-p7t3-round2-check.log. Full workspace format/lint/typecheck/tests/build,
  Rust dependency deny, JS licences, Markdown links and script tests passed.
- mise run deny: PASS, exit 0; advisories/bans/licenses/sources all ok.
  /tmp/vob-p7t3-round2-deny.log. Existing duplicate-dependency warnings remain.
- git diff --check: PASS.
- Initial targeted compilation caught an overbroad fixture replacement and
  redundant import qualifications; corrected before final successful checks.
- No SSH, pushes, real credentials, mutating GitHub calls or extra worktrees.
  Tests use only local synthetic API credentials. No remote jobs or cleanup.
  Live fleet checks remain outstanding as documented above.

## Round 3 remediation (parent)
M1: non-contract repositories keep any hosted runner (as on master). Fleet labels (self-hosted, vegetableos*) and unresolved labels (expressions, objects) may carry only reads plus issues/pull-requests writes (row 17); otherwise "fleet or unresolved runner with write permissions". Tests cover macos-latest, ubuntu-24.04, [windows-latest], matrix expressions, vegetableos-ci read/comment, and refusals for contents: write on fleet, [self-hosted, vegetableos-ci] and expression labels. mise run check passed locally.
````

Integration changes and their independent review: [restack review](../p8/restack-p6-p8.md) (added by P8T3).

Later gate correction: the review model was aligned to `veg_common::DEFAULT_MODEL`
(`gpt-6.1-sol`), with a regression test tying the workflow to that constant.
