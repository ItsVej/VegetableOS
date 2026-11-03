# Start work from Canopy

Today lists setup steps using node-reported state, with persistent New workspace
and Start a task actions on Machines. Unknown/unreachable state never becomes
success. There is no browser storage flag that grants authority.

## Implemented paths

All owner endpoints inherit verified Access identity and the five-minute live
passkey session. Sessions do not approve operations.

- `GET /owner/nodes/{node}/start-work`: closed `start-work-status` control,
  host capacity, bounded workspace metadata and existing owner templates.
- `POST /owner/nodes/{node}/workspaces`: closed `prepare-workspace` control,
  unknown-field-rejecting request (name, installed template version, disk GiB,
  vCPU and memory GiB). The node validates capacity/pool admission and issues a
  canonical `workspace-create` operation. Approvals uses the existing exact
  operation relay. The node checks target, destination, canonical parameters,
  panic, resource capacity and admission again before consuming the passkey.
  Creation leaves the VM stopped. No template or egress policy is created.
- `POST /owner/nodes/{node}/templates/{name}/start`: existing closed
  `fleet start_task NAME` control. Only a stored owner template can resolve the
  existing workspace. Its normal panic, snapshot recovery, quota, network and
  token checks apply. No additional approval is needed to start within this
  envelope. Template creation/edit remains a separate passkey operation.

Workspace defaults are 64 GiB thin-provisioned `/workspace`, 4 vCPU and 8 GiB
memory. The form caps defaults by node capacity and pool free bytes; root
rechecks admission. The separate system disk remains 12 GiB. CLI creation uses
these same CPU/memory defaults capped by hardware; `--size` keeps its existing
1–1024 GiB validation. Existing VM limits are unchanged. The persisted runtime
profile is outside guest snapshots. Failed creation removes a newly written profile if no VM exists, but may retain
partial disk allocation for deliberate operator inspection, never blind retry.

## Guided steps and remaining work

ChatGPT uses `POST /owner/nodes/{node}/model-login`, `GET` on the same path,
and `POST /owner/nodes/{node}/model-login/cancel`. Closed node control talks to a
root-only host service. One login runs at a time (also excluding console login),
with a four-minute hard process timeout. URL and code are parsed from the pinned
v8.0.48 output, held only in memory and returned only to the initiating owner
session. They are cleared on expiry, cancellation or completion. Responses are
`no-store`; UI code stays outside query caches. Upstream diagnostics are discarded,
core dumps disabled, and interactive output never reaches the journal.

The shared console helper prepares the clean environment/config and validates the
Codex-only store before creating the ready marker. Browser login additionally
requires upstream's explicit success line; stale valid credentials cannot turn a
failed login into success. Sign-in leaves the adapter stopped.

`POST /owner/nodes/{node}/model-route` prepares a separate `model-route` operation.
On a fresh install it creates the broker configuration; no manual config is
needed. Approval says “Turn on ChatGPT for agents: creates the model broker with
these limits”, shows the limits plainly and the exact config under Technical details.
Defaults are 1,000,000 tokens / 100 requests per task and 10,000,000 tokens /
1,000 requests per UTC day across all tasks, with 131,072 maximum input and output
tokens and 8,192 default output tokens. State uses `/var/lib/vegetableos/broker`,
workspace markers `/var/lib/vegetableos/snapshots`, and the guest listener
`10.231.0.1:8444` matches the bridge fence. The first accounting epoch is today
(UTC Unix seconds / 86400). See [broker defaults and later limit changes](operations/broker.md).
Existing configurations retain all limits and non-route settings. If the installed model list differs
from the current default, Canopy shows **Update ChatGPT** instead of connected. Review and approve
the existing model-route operation with your passkey; it installs the new model while keeping quotas.
Update the route before setting up Assistant. If Assistant was already installed, its bound broker
config digest changes: renewal fails closed and you must prepare Assistant setup again.
It binds the exact replacement broker config and a digest of the previous bytes
(or a distinct canonical absent-state digest on new installs): subscription, loopback port 8317, broker key reference, `gpt-6.1-sol` allowlist,
zero subscription dollar price, and all existing quotas/settings. The node rejects
drift and wrong destinations, checks panic/containment and the store, validates
the staged config, and consumes the pinned owner's passkey before atomic replace,
daemon-reload, adapter start, broker start and broker restart. A config appearing
before apply or changing after preparation refuses approval; crossing UTC midnight
on first setup requires preparing again. Review shows the complete config.
No bearer token, sign-in or fleet MCP call can approve this change.
Done means configured route plus active adapter; it is **not subscription health**.
See [adapter instructions](../deploy/cliproxyapi/README.md).
Workspace storage/listing failure is reported independently of connection status.

GitHub creates a private App using the browser's manifest POST flow. The callback
returns to the pinned Canopy origin. The hub requires its verified Access identity
and owner session; the root control endpoint consumes a random, single-use,
ten-minute state bound to that session before converting the code server-side.
The root host stages credentials under `/etc/vegetableos/github` (0700); each file
is root:root 0600 with non-writable root-owned ancestors. The passkey operation
binds the staged bytes, expiry, App ID and slug. Approval installs
`publisher-app.pem` and `publisher-app.json` there; neither credentials nor
installation tokens reach Canopy or a guest. An installation interrupted between the two
renames shows needs approval; a fresh passkey approval completes it while the pending bundle
is still valid. If that bundle has expired, owner recovery is required. Existing App files are
never silently replaced.

After approval, install the App on selected repositories and refresh. Host-signed
App JWTs discover installations and repository default branches. Missing keys,
permissions and API failures fail closed. Discovery pages through up to 100 pages of 100
entries; inventories above 10,000 installations or 10,000 repositories per installation fail
closed. Suspended installations and installations with different permissions are listed with a note. Canopy intentionally
reports App installation separately from workspace repository readiness. It shows
not connected, needs approval, app created (needs install), or installed (needs
repository), with an unavailable state for failures.

Connect a repository from its hub workspace row, then review the repository, installation,
branch, configuration and storage parameters in Approvals. The owner approves with a
passkey. A hub with a workspace pool provisions its own bounded receiver volume;
manual storage remains supported on hubs without a pool. See
[publisher provisioning](../crates/veg-publisher/README.md). Unbind also needs an exact
passkey approval and must precede workspace deletion. Binding does not grant blanket
publication authority.
App connection alone never enables a receiver. Webhooks are inactive: this flow discovers through the API and
needs no webhook delivery or extra webhook permissions.

Protocol reference: [GitHub App manifest flow](https://docs.github.com/en/apps/sharing-github-apps/registering-a-github-app-from-a-manifest).
Live protocol behavior remains unverified; implementation and validation used
local mocks only, with network access prohibited for this task.

T3 guidance uses `veg workspace ssh-config NAME` on the owner's computer and
T3 SSH mode targeting `veg-workspace-NAME`. That command resolves the allocated
address and emits `ProxyJump veg-jump@veg-hub-<fleet-id>`, user ubuntu, port 22,
with agent forwarding disabled. Decision 58 also permits per-workspace T3 Connect after
node-verified passkey approval; all other guest credentials remain forbidden. A workspace existing means connection is available to try;
Canopy does not claim a T3 session is open. Exact address display and connection
health detection remain follow-ups. See [workspaces](workspaces.md).

Live validation still needs a real installed hub: capacity/pool admission,
node passkey/replay/refusal, workspace creation/start and jump reachability,
ChatGPT browser sign-in/approved opt-in and model quotas, publisher installation/repo binding,
and T3 SSH pairing. No live credentials or SSH were used during implementation.

## Review round 1 behaviour

The critical path is ChatGPT, workspace, then task. T3 and GitHub are optional.
A running template workspace is labelled Running, never proof that work finished.
When ChatGPT is connected and a task is running, the checklist collapses to a
connected-status line with New workspace and Start a task actions. Stopping that
task brings the checklist back; no durable task-completion claim is made.
Panels expand within their row and return focus to their action when closed.

Login start acknowledges immediately while preparation runs asynchronously.
Polls never wait for prepare or finish. The four-minute deadline still bounds the
child, and successful output must be followed by a successful, bounded process
wait and store validation. The code remains bound to the initiating passkey
session discriminator. If that five-minute session expires during a code, signing
in again creates a new discriminator: the old attempt is invisible and cannot be
cancelled from that session. Wait at most four minutes for the attempt to expire
before starting again. An Access session alone never gains the code.

Broker config now lives at `/etc/vegetableos/broker/config.json`, in a dedicated
root-private directory. Existing installs must move their old `broker.json` there
before activating these units; the generic image does not provision credentials.
Atomic replacement fsyncs both file and directory. The control service can write
only that config directory and its existing egress/state/runtime paths, and the
login service has a strict read-only filesystem with exact state/runtime writes.
CLI create without a size preserves an existing workspace's disk size; explicit
sizes must still match. New runtime profiles are removed when creation fails.

A valid host sign-in without an enabled route is reported as “Signed in. Turn it
on with your passkey.” Status uses the ready marker from the last validated login as a presentation
hint. The store checker writes a shared temporary `expected.json`; running it
on every status poll could race login or service activation. A stale marker can
therefore still show signed in. Preparation and approval revalidate the store,
and status never claims subscription health. Canopy checks the existing approval queue
for a model-route operation on the selected node and links to Approvals. Turning
on ChatGPT prepares that operation without starting another device login;
“Sign in again” remains available.

## Assistant setup

After turning on ChatGPT, Today offers **Also: Set up the Assistant**. The same
setup action is available on Assistant. Prepare it, review the canonical node
change set in Approvals and approve once with your passkey. Setup reports
installing, starting, checking API/isolation and loading the hub credential.
Check again polls node state; ready opens chat. Failed or interrupted installs
can be prepared and approved again to repair them.

The node host-fetches the repository-pinned operator recipe, retains its existing
broker task-token path and uses `gpt-6.1-sol`, matching Canopy's enabled route.
It generates the chat password privately on the host with mode 0600, installs
and enables host services, and schedules the hub restart as the final apply step with a ten-second delay to allow
the approval relay to finish. systemd LoadCredential is a start-time snapshot;
`daemon-reload` alone cannot refresh it. A five-minute/boot timer renews the scoped
capability only while the exact approved broker config remains unchanged.
A route change requires preparing Assistant setup again. Subscription failure
still pauses models; there is no alternate model/provider fallback.

The existing operator fleet MCP and Cloudflare Access service identity remains
a prerequisite: provision root-0600 `/etc/vegetableos/operator-fleet.json` as
specified in the [operator guide](../recipes/opencode-operator/README.md).
The node cannot mint a Cloudflare service token. No password handling or service
enablement is left to the owner. Live ProBook containment acceptance remains
required before production use; automated fence/API checks do not replace it.

Setup acceptance also probes the actual fleet MCP initialization and a bounded
16-output-token Codex request through the guest capability and host proxies. A
refusal keeps chat ingress disabled. This request uses the approved task/day
budgets; it does not certify future subscription availability.

## Connect a workspace to T3 mobile

In the machine workspace list select **Enable T3 Connect**, then review and sign in Approvals.
Approval stops that workspace; start it again using its approved task template. SSH or T3 Code
into the workspace as ubuntu, install T3 if needed (`curl -fsSL https://t3.codes/install.sh | sh`),
run `t3 connect login --headless`, approve the browser device code, then run `t3 up --connect`.
Download access expires after one hour. To renew it in Canopy, disable then enable
T3 Connect, approving each operation; both approvals stop the workspace. VegetableOS configures proxy
and background-service environment without writing credentials.

Use a dedicated T3 account for the fleet: the OAuth/refresh token lives in this guest. A compromised
guest can list account environments/devices, unlink or untunnel them and link attacker environments
visible in your apps. The reading of the upstream T3 source on 2026-11-03 is that it cannot
drive other environments; this was not independently verified. Enablement opens exact T3 proxy
hosts, restricted argotunnel discovery DNS and source-bound TCP 7844 to Cloudflare edge prefixes.

Any process in this workspace can run cloudflared with an attacker's tunnel token over TCP 7844,
opening a bidirectional internet channel and effectively ending egress-allowlist protection for
this workspace. The T3 hosts work with any account, not only the owner's. The one-hour install
window opens write-capable services (`github.com`, `api.github.com`, `registry.npmjs.org`) usable
with guest-supplied credentials. VegetableOS still supplies no such credentials.
Select **Disable T3 Connect** and approve to stop the workspace and remove these exceptions.
Revoke the T3 login separately in your account. See [the runbook](runbooks/t3-code.md) for exact
hosts, network rules, DNS design, source references and live verification requirements.
