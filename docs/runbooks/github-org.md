# GitHub workflow policy (#VOBP7T3)

First-stable decision 79 retires automatic fleet CI and the host publisher. The old
review workflow is retained only as a fixture at `deploy/garm/review.yml`; it is not
an active GitHub workflow. The publisher-specific setup below is historical and
is not required for ordinary authorized workspace Git/gh operations.

Owner-run instructions for `ItsVej/VegetableOS`; none of these remote mutations
are performed by the implementation or the offline test. Repeat repository settings
for every admitted private repository. An unavailable API/plan feature is a failed
prerequisite, not permission to weaken the rule. Private repository rulesets may
require a paid GitHub plan.

The workflow inventory is:

| Workflow | Trigger | Token | Execution |
| --- | --- | --- | --- |
| `ci.yml` | Existing non-draft `ci` label opt-in, or dispatch | contents read | GitHub hosted |
| `image.yml` | `v*` tags or dispatch on master/v* only | contents read, packages write | GitHub hosted ubuntu-26.04, image build and GHCR publication |
| `release.yml` | `v*` tag push only | contents read, packages read | GitHub hosted ubuntu-26.04; unsigned ISO workflow artifact only |
| Fleet review | Deferred; archived fixture only | None issued | Not scheduled |

There are no schedules or new branch-push jobs. Release publishing is owner-side only; see [signed releases](../releases.md). Write grants use an explicit per-job
allowlist: review gets pull-requests write; image gets packages write only for
v* tag pushes or guarded manual dispatch. Every other write grant fails policy.
CI's opt-in semantics are unchanged. The image ref guard is defence in depth;
the policy's job.if check guards only the committed copy. Git tag rulesets
protect Git refs, not GHCR tags: any branch workflow with packages write can
replace a container tag. Image trust comes from the digest in the offline-signed
release manifest (#VOBP7T5). Nodes must update only by a signed digest.

In the GHCR package settings, inspect **Manage Actions access** and record the
repository grant. The image workflow needs the VegetableOS repository's write
grant for its existing GITHUB_TOKEN publication; remove unrelated repository
grants and keep other consumers read-only. This grant is repository-wide, not
restricted to image.yml, a branch, or a Git tag. It does not establish image
trust, and restricting Git refs does not restrict container tags.

**Follow-up:** the bootc update path must verify the offline-signed release
manifest and pin the image by its signed `sha256` digest before switching or
upgrading. Never resolve a mutable GHCR tag as node update authority.

No job uses OIDC or persists checkout credentials. GitHub's PR comment endpoint
accepts `pull-requests: write`; `issues: write` is unnecessary for comments on PRs.

## Apply (mutating commands; owner only)

Run on the owner's computer with the owner's existing administrative session.
Do not put credentials in a runner or copy them to a node. Read existing rulesets
first; update the recorded ID with `--method PUT .../rulesets/ID` on subsequent
runs instead of creating duplicates. Preserve unrelated rulesets.

Default job tokens are read-only, and Actions cannot approve PRs:

```sh
gh api --method PUT orgs/ItsVej/actions/permissions/workflow \
  -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
gh api --method PUT repos/ItsVej/VegetableOS/actions/permissions/workflow \
  -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
```

Require approval for all outside contributors (public forks), and for private
fork workflows. Never send secrets or write tokens. Approval does **not** permit a
fork onto the fleet: the review job skips it even after approval. Any separately
approved fork CI uses hosted hardware only.

```sh
for scope in orgs/ItsVej repos/ItsVej/VegetableOS; do
  gh api --method PUT "$scope/actions/permissions/fork-pr-contributor-approval" \
    -f approval_policy=all_external_contributors
  gh api --method PUT "$scope/actions/permissions/fork-pr-workflows-private-repos" \
    -F run_workflows_from_fork_pull_requests=true \
    -F send_write_tokens_to_workflows=false -F send_secrets_and_variables=false \
    -F require_approval_for_fork_pr_workflows=true
done
```

Require a PR for `master`, block deletion/force updates, and allow **no bypass
actors**, including Actions, the publisher App and administrators. One approval
must be from another human with write access; a single-owner repository needs a
human reviewer before merging. Do not add an Actions bypass to solve that.

```sh
gh api --method POST repos/ItsVej/VegetableOS/rulesets --input - <<'JSON'
{
  "name": "master requires human PR", "target": "branch", "enforcement": "active",
  "bypass_actors": [],
  "conditions": {"ref_name": {"include": ["refs/heads/master"], "exclude": []}},
  "rules": [
    {"type": "pull_request", "parameters": {
      "required_approving_review_count": 1, "dismiss_stale_reviews_on_push": true,
      "require_code_owner_review": false, "require_last_push_approval": true,
      "required_review_thread_resolution": true
    }},
    {"type": "deletion"}, {"type": "non_fast_forward"}
  ]
}
JSON
```

For `v*`, creation, updates **and deletion** are restricted. Use a dedicated
non-nested owner-only team, never the general admin role or an App. The team must
contain only the verified organization owner. Set `RELEASE_OWNER` to that
account’s GitHub login before applying. Do not add other members or parent teams. Only that team can
bypass; there is no Integration/Actions bypass.

```sh
gh api --method POST orgs/ItsVej/teams -f name=release-owner -f privacy=secret
gh api --method PUT "orgs/ItsVej/teams/release-owner/memberships/${RELEASE_OWNER:?verified organization owner}" -f role=maintainer
owner_team_id=$(gh api orgs/ItsVej/teams/release-owner --jq .id)
jq -n --argjson team "$owner_team_id" '{
  name: "v tags owner only", target: "tag", enforcement: "active",
  bypass_actors: [{actor_id: $team, actor_type: "Team", bypass_mode: "always"}],
  conditions: {ref_name: {include: ["refs/tags/v*"], exclude: []}},
  rules: [{type: "creation"}, {type: "update"}, {type: "deletion"}]
}' | gh api --method POST repos/ItsVej/VegetableOS/rulesets --input -
```

## Verify (read-only commands)

Use GET only; inspect effective inherited rules too. Expected token setting:
`read`, `can_approve_pull_request_reviews: false`. Expected fork settings:
`all_external_contributors`, approval required, no write tokens or secrets.

```sh
for scope in orgs/ItsVej repos/ItsVej/VegetableOS; do
  gh api --method GET "$scope/actions/permissions/workflow"
  gh api --method GET "$scope/actions/permissions/fork-pr-contributor-approval"
  gh api --method GET "$scope/actions/permissions/fork-pr-workflows-private-repos"
done
gh api --method GET 'repos/ItsVej/VegetableOS/rulesets?includes_parents=true' --paginate
gh api --method GET repos/ItsVej/VegetableOS/rules/branches/master --paginate
gh api --method GET orgs/ItsVej/teams/release-owner
gh api --method GET orgs/ItsVej/teams/release-owner/members --paginate
gh api --method GET orgs/ItsVej/teams/release-owner/teams --paginate
gh api --method GET orgs/ItsVej/memberships/LodeKennes
```

From the ruleset list, record the two IDs, then fetch full definitions (substitute
those numeric IDs):

```sh
gh api --method GET repos/ItsVej/VegetableOS/rulesets/MASTER_RULESET_ID
gh api --method GET repos/ItsVej/VegetableOS/rulesets/TAG_RULESET_ID
```

Require `active`, exact ref patterns, no master bypass, and exactly the verified
owner-only team as tag bypass. Require all three tag restriction rules. Check
team `parent` is null, child team list empty, membership list is owner only.
List/get inherited rulesets too; never infer enforcement from a workflow guard.

## Fleet admission (real control)

Follow [GARM provisioning](../../deploy/garm/README.md) and
[runner admission](../../templates/runner/README.md). GARM uses **repository-scoped
pools only**, installed only on the explicit private ItsVej allowlist. There is no
org-wide pool or public/internal repo pool. T1 refuses foreign/public/org requests;
T2 requires fresh authoritative repository visibility/ID admission, bound to the
single-use JIT. The workflow `if` is defence in depth, not the security boundary.
Private-only and no-fork scope is a parent decision pending founder confirmation.
Disable and drain a pool before changing repository visibility.

Read-only GitHub inventory (compare exact IDs to the host's root-owned allowlist
and the GARM repository/pool inventory described in T1):

```sh
gh api --method GET repos/ItsVej/VegetableOS --jq '{id,full_name,private,visibility}'
gh api --method GET repos/ItsVej/VegetableOS/actions/runners --paginate
gh api --method GET orgs/ItsVej/actions/runners --paginate
gh api --method GET orgs/ItsVej/actions/runner-groups --paginate
```

GitHub runner listings alone do not prove GARM scope. Apply/verify the T1 `garm-cli`
repository/pool commands on the hub and the T2 admission policy on the host;
there is no `gh api` endpoint to configure GARM. Reject unexpected org pools or
repositories. Preserve the enforced public/foreign/org refusal tests.

## OpenCode prerequisites and evidence

The runner image bakes OpenCode 1.14.19 from a SHA-256-verified release artifact,
recorded in templates/runner/runner.json and its MIT NOTICE/licence inventory.
The workflow runs opencode github run directly, with MODEL, PROMPT, SHARE and
USE_GITHUB_TOKEN matching the [historical Action contract](https://github.com/anomalyco/opencode/blob/17b79f4e0c16dcff200b0417567ed22aeb2d7166/github/action.yml).
GitHub supplies GITHUB_EVENT_PATH and other event metadata; the job token is
passed explicitly. Its private-PR branch fetch uses a transient askpass helper.
Default plugins, model-catalog fetching and auto-update are disabled; the
OpenAI-compatible SDK is bundled. A root-owned, read-only config directory skips OpenCode config-dependency installation;
data is job-private and broker config uses OPENCODE_CONFIG.
There is no runtime CLI installer or additional egress endpoint.

Models use only http://10.233.0.1:8444/v1 through T2's fixed relay.
The host lifecycle now issues a per-job broker capability before VM creation,
delivers it on Incus stdin to /run/veg-task-token (uid/gid 1000, mode 0600), and
revokes by job scope on every teardown path, including controller fallback and
sweeper. Issuance failure creates no VM. The broker enforces gpt-6.1-sol only,
at most 1,200 seconds, $1, one million tokens and 100 requests, plus existing
task/day limits. Expiry bounds host-crash/indeterminate issuance cases.
Verify actual CLI version, capability ownership, quota and revocation live.
Project config is disabled; network policy remains the actual model-route control.

`node --test scripts/workflow-escalation.test.mjs` is **IT workflow-escalation**,
a static YAML policy/negative-fixture check included by `mise run check`'s existing
`test:scripts` glob. It checks declared authority, not arbitrary shell semantics.
The publisher's passkey gate for workflow/action changes and GitHub rulesets are
still necessary when an attacker changes scripts or attempts to remove this test.

Live-only evidence still required: owner applies/verifies these settings; non-owner
creation, moving **and deletion** of a disposable `v*` tag are refused; direct master
push is refused; a real private same-repo PR gets an OpenCode comment from a fresh
fleet VM with no push ability; fork/public submissions never start a fleet VM;
prove broker routing/quota and VM teardown. Record job/PR IDs and sanitized
refusal results. Offline tests do not satisfy those plan acceptance items.

API references: [Actions permissions](https://docs.github.com/en/rest/actions/permissions),
[repository rulesets](https://docs.github.com/en/rest/repos/rules),
[PR comments and accepted permissions](https://docs.github.com/en/rest/issues/comments#create-an-issue-comment).

## Workspace receiver storage and recovery

Binding a hub workspace now provisions its tagged 4 GiB receiver LV automatically;
the owner only prepares the operation and approves with a passkey. No guest receives
a key or device. A hub without a workspace pool retains the manual bounded-volume
fallback. Unbind requires its own passkey and precedes workspace deletion; receiver
volumes and ledgers remain retained. Missing workspace bindings remain visible.

For exact interruption recovery, manual removal, same-name workspace refusal and
migration of hand-provisioned receivers, follow
[the publisher recovery and upgrade procedure](../../crates/veg-publisher/README.md#interrupted-binding-recovery-root-on-the-hub).
Do not retry formatting an existing LV, remove a pool containing receiver storage,
or use local restore to claim reversal of GitHub pushes.

The single-job JIT registration config enters the runner guest, including
`.credentials_rsaparams`; a job can read it until the VM is destroyed. VM
destruction destroys this registration state. Host App/PAT credentials never
enter the guest. Extending row 17’s job-token exception to name this capability
is pending founder confirmation.
