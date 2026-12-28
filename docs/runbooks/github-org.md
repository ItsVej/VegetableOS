# GitHub workflow policy (#VOBP7T3)

First-stable decision 79 retires automatic fleet CI and the host publisher. The old
review workflow is retained only as a test fixture at `fixtures/workflows/review.yml`;
it is not an active GitHub workflow. Workspaces use ordinary authorized Git and gh.

Owner-run instructions for `ItsVej/VegetableOS`; none of these remote mutations
are performed by the implementation or the offline test. Repeat repository settings
for every admitted private repository. An unavailable API/plan feature is a failed
prerequisite, not permission to weaken the rule. Private repository rulesets may
require a paid GitHub plan.

The workflow inventory is:

| Workflow | Trigger | Token | Execution |
| --- | --- | --- | --- |
| `ci.yml` | Existing non-draft `ci` label opt-in, or dispatch | contents read | GitHub hosted |
| `image.yml` | Manual dispatch on master or `v*` only | contents read, packages write | GitHub hosted ubuntu-26.04, template reuse or rebuild, image build and GHCR publication |
| `release.yml` | `v*` tag push only | `image` job: contents read, packages write (no environment); `release` job (`needs: image`, `environment: release`): contents write, packages read | GitHub hosted ubuntu-26.04; builds and pushes the tag image, passes its immutable digest directly to the `release` job for gate, CLI cross-build, ISO, signing with `VEG_RELEASE_SIGNING_KEY`, verify and GitHub Release publish |

There are no schedules or new branch-push jobs. Release publishing runs only on owner-pushed `v*` tags in the tag-locked `release` environment (or manually on the owner's computer); see [signed releases](../releases.md). Write grants use an explicit per-job allowlist: review gets pull-requests write; `image.yml` and `release.yml`'s `image` job get packages write without access to `environment: release`; `release.yml`'s `release` job gets contents write and `environment: release` only for `v*` tag pushes and depends directly on the `image` job's pushed digest. Every other write grant or environment attachment fails policy.
CI's opt-in semantics are unchanged. The image ref guard is defence in depth;
the policy's job.if check guards only the committed copy. Git tag rulesets
protect Git refs, not GHCR tags: any branch workflow with packages write can
replace a container tag. Image trust comes from the digest in the signed
release manifest (#VOBP7T5), signed with the pinned Ed25519 key in the
`v*`-tag-locked `release` environment or offline on the owner's computer. Nodes
must update only by a signed digest.

In the GHCR package settings, inspect **Manage Actions access** and record the
repository grant. The image builds need the VegetableOS repository's write
grant for `GITHUB_TOKEN` publication; remove unrelated repository
grants and keep other consumers read-only. This grant is repository-wide, not
restricted to image.yml, a branch, or a Git tag. It does not establish image
trust, and restricting Git refs does not restrict container tags.

**Follow-up:** the bootc update path must verify the signed release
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
fork workflows. Never send secrets or write tokens. Any approved fork CI uses
hosted hardware only.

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
actors**, including Actions and administrators. One approval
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
gh api --method POST orgs/ItsVej/teams -f name=release-owner -f privacy=closed
gh api --method PUT "orgs/ItsVej/teams/release-owner/repos/ItsVej/VegetableOS" -f permission=admin
gh api --method PUT "orgs/ItsVej/teams/release-owner/memberships/${RELEASE_OWNER:?verified organization owner}" -f role=maintainer
owner_team_id=$(gh api orgs/ItsVej/teams/release-owner --jq .id)
jq -n --argjson team "$owner_team_id" '{
  name: "v tags owner only", target: "tag", enforcement: "active",
  bypass_actors: [{actor_id: $team, actor_type: "Team", bypass_mode: "always"}],
  conditions: {ref_name: {include: ["refs/tags/v*"], exclude: []}},
  rules: [{type: "creation"}, {type: "update"}, {type: "deletion"}]
}' | gh api --method POST repos/ItsVej/VegetableOS/rulesets --input -
```

Create the `release` environment restricted exclusively to `v*` tags, verify
that `v*` (`type: tag`) is the **only** deployment branch/tag policy on that
environment, and only then store the base64-encoded PKCS#8 signing key as the
environment secret `VEG_RELEASE_SIGNING_KEY`:

```sh
gh api --method PUT repos/ItsVej/VegetableOS/environments/release \
  --input - <<'JSON'
{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}
JSON
gh api --method POST repos/ItsVej/VegetableOS/environments/release/deployment-branch-policies \
  -f name='v*' -f type='tag'
# Inspect the complete policy list before uploading the signing secret.
gh api --method GET repos/ItsVej/VegetableOS/environments/release
gh api --method GET repos/ItsVej/VegetableOS/environments/release/deployment-branch-policies
base64 -w0 /secure/offline/vegetableos-release.pk8 | \
  gh secret set VEG_RELEASE_SIGNING_KEY --env release --repo ItsVej/VegetableOS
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
gh api --method GET repos/ItsVej/VegetableOS/environments/release
gh api --method GET repos/ItsVej/VegetableOS/environments/release/deployment-branch-policies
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
Require the `release` environment to have `custom_branch_policies: true`,
`protected_branches: false`, and `deployment_branch_policies` containing
**only** `{"name": "v*", "type": "tag"}`.
List/get inherited rulesets too; never infer enforcement from a workflow guard.

## Offline check and live evidence

`node --test scripts/workflow-escalation.test.mjs` is **IT workflow-escalation**,
a static YAML policy/negative-fixture check included by `mise run check`'s existing
`test:scripts` glob. It checks declared authority, not arbitrary shell semantics.
GitHub rulesets are still necessary when an attacker changes scripts or attempts
to remove this test.

Live-only evidence still required: owner applies/verifies these settings; non-owner
creation, moving **and deletion** of a disposable `v*` tag are refused; direct master
push is refused. Record sanitized refusal results. Offline tests do not satisfy
those plan acceptance items.

API references: [Actions permissions](https://docs.github.com/en/rest/actions/permissions),
[repository rulesets](https://docs.github.com/en/rest/repos/rules),
[PR comments and accepted permissions](https://docs.github.com/en/rest/issues/comments#create-an-issue-comment).
