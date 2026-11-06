# Ephemeral CI runners

This overlay derives from Ubuntu 26.04 template **3.5.0**, never from a mutable
upstream alias. GitHub Actions runner **2.333.0** is SHA-256 locked in
`runner.json`; checksum provenance is the actions/runner v2.333.0 release asset.
The image contains no registration, model, GitHub, cloud or SSH credentials.
The runner distribution includes its MIT licence. OpenCode **1.14.19** is baked
into /usr/local/bin from the SHA-256-verified release artifact in runner.json.
Its MIT licence and NOTICE ship in /usr/share/licenses/opencode. No CLI installer,
Action, auto-update or package resolver runs during a review job. The root-owned
/etc/vegetableos/review-config/opencode directory is not writable by the runner,
which makes OpenCode 1.14.19 skip its optional config-dependency installation.
Default plugins and model catalog fetching are disabled.

Build on the ProBook dev bench after building the base template:

```sh
python3 templates/runner/build.py --dry-run
python3 templates/runner/build.py
```

The builder verifies `target/template/artifacts.json`, overlays the verified
root disk in the existing offline Docker builder, and writes an Incus metadata
and qcow2 pair under `target/runner`. Import this pair on the disposable node;
pin the resulting 64-character Incus fingerprint in GARM's repository pool.
The root disk is writable and disposable, with no workspace volume attached.
No image or VM was built by the dry run.

## Host contract with the GARM provider

The signed host image ships the controller, sweeper and fixed CI listeners
under `/usr/libexec` and their disabled units under `/usr/lib/systemd/system`.
Run `/usr/share/vegetableos/runner/install-host.sh` to seed owner policy and
opt in to these units; it never writes `/usr`. Install the existing smokescreen backend
and egress guard first. This hook is separate from guest image assembly.
The GARM wrapper routes every instance operation to this adapter; Start is refused.

The provider must configure **repository-scoped pools**, restricted to each
private ItsVej repository, never an org/public pool. Record each allowed
`ItsVej/name: numeric_repository_id` mapping in the root-owned mode-0600
`/etc/vegetableos/runner-repositories.json` (default `{}` refuses everything).
Before each creation, **on the hub**, `hub-check.py` fetches authoritative
metadata using the hub's expiring metadata-read credential delivered via systemd
`LoadCredential=github-token:...` and `github-token-expires:...`, matching
[the GARM host credential policy](../../deploy/garm/README.md). It accepts the
bounded fine-grained PAT option or a renewed App installation token. No GitHub credential or `gh` is needed on the
node. The helper rejects mismatched IDs, transfers, public/internal visibility,
redirects and unavailable metadata. GARM may instead call its `admission` helper
with metadata just fetched using its own App client (never webhook/cached data).
Install this helper only on the hub. The provider must securely deliver the resulting JSON through its authenticated
host control channel and install it atomically as root mode 0600 at
`/run/vegetableos/runner-admissions/<jit_sha256>.json`. Create that volatile
directory root-owned mode 0700 on each boot before delivery (the host packaging
hook installs a tmpfiles rule). No guest or
unprivileged provider may write it. The node rejects symlinks, writable ancestors,
non-root/private files, mismatched JIT/repository IDs, timestamps more than 5 seconds in the future and
results older than 60 seconds, and consumes the file once under its lock.
The policy file is also root-only. This result narrows an existing owner-defined
pool; it cannot approve a policy change. A visibility change after the metadata
check remains a bounded race: disable/drain the private pool before making a
repository public, and GARM must recheck on every dispatch.
This temporary private-only product scope is pending founder confirmation.

GARM calls `/usr/libexec/veg-garm-runner-provider`, a standalone Bash/curl
client mounted into its container. It sends the external-provider command,
controller/pool/instance IDs and bootstrap JSON to the root-only Unix socket
`/run/vegetableos/garm-runner/socket` (container `/run/runner-controller/socket`).
The host verifies `SO_PEERCRED` uid 0 before processing requests. The controller
drops all `extra_specs`, including `runner_install_template`; it never executes
that wrapper. It fetches JIT files directly from loopback GARM with the instance
token, checks runner name and repository, obtains a fresh hub admission bound to
the JIT, and starts a supervised host worker. No GARM token, metadata/callback
URL or wrapper enters guest files, startup data, argv or logs. GARM 401/403
fails creation before any VM exists, with a generic reason and no token retry.

The worker invokes `lifecycle.run(repository, fingerprint, encoded_jit_config,
ready=callback)`. The blocking CLI remains available for the disposable bench:

```sh
python3 /usr/libexec/veg-runner-host/lifecycle.py run ItsVej/private-repo IMMUTABLE_IMAGE_FINGERPRINT
```

The CLI accepts only JIT on stdin and returns after teardown. The GARM adapter
uses the readiness callback for its create response. The callback
reports a real live `ci-*` provider ID after boot and JIT delivery; the worker
waits for the create response before supervising through job completion and
verified deletion. The registry scopes all list/get/delete operations by GARM
controller and pool; it never delegates them to upstream Incus provider tags.
Delete/Stop cancels the worker, waits for teardown and verifies absence. Client
disconnect during creation cancels too. Status callbacks stay on the host.
The controller service's cgroup contains its workers; stop signals all of them.
After a daemon crash, activation refuses outstanding `ci-*` instances until the
sweeper clears them. SIGKILL/host failure still relies on that sweeper.

Only the per-runner JIT enters the guest file channel. The lifecycle allocates
an unused `10.233.0.2`–`10.233.0.254` address under its cross-process flock,
checks live NICs and reserves the NIC before unlocking. Callers never supply an
address. Hub admission is still required, consumed once under this same lock.
The lifecycle validates registration filenames, ephemeral/disable-update flags
and exact `https://github.com/{repository}` before creating a VM. Python
embedding requires a main-thread worker for cancellation signal handling.

The host starts a VM with no inherited profiles, guest API off, autostart off,
resource limits, port isolation, `ipv6.address=none` and MAC/IPv4/IPv6 spoof filtering. Before boot, `veg-node
runner-network` atomically replaces only the three `veg_ci` nftables tables and
validates the isolated managed bridge. The JIT capability enters `/run` through
Incus's root-controlled stdin file channel, following `task_token.rs`. The guest
unlinks the delivery file before running as uid 1000. This does **not** erase
the registration credential: the current `run.sh --jitconfig` invocation leaves
it in listener argv, and the runner writes `.runner`, `.credentials` and
`.credentials_rsaparams` as uid 1000. The job can read this single-job capability
until VM destruction. It must never be mistaken for a host GitHub App credential.
Revisit argv delivery if a pinned runner adds a file/stdin JIT interface. A job cannot authorize host
operations. CI job GitHub tokens remain subject to the beta's read-only contents,
PR comment/review-only, no OIDC and no persisted Git credentials restriction.

## Network and teardown

`vegbr-ci` is `10.233.0.1/24`, with DHCP, DNS, IPv6, NAT and routing disabled.
Bridge, inet and ARP fences cover bridge and pinned `ci-*` tap names, including
reserved-MAC delivery. Forwarding and all host ports except TCP 4750/8444 are
denied; replies require established state. Incus pins each NIC identity and the
fence constrains admitted source/destination IPs to the CI subnet. There is no
SSH exception and no fleet MCP endpoint. Workspace and operator tables stay
independent.

The CI CONNECT listener permits only exact hostnames in the root-owned
`/etc/vegetableos/runner-endpoints.json`, starting with `github-endpoints.json`.
Every resolved answer must be public IPv4 and smokescreen connects to that
checked numeric address: DNS rebinding cannot select LAN or host services.
Broker relay destinations are fixed to the existing broker, without credential
injection. The listeners never expose the fleet MCP, tunnel or hub node API.
GARM's regional `*.actions.githubusercontent.com` and artifact storage endpoints
vary by pool; pin the exact observed regional endpoints in the owner's policy
before the bench job. No wildcard suffix or guest-provided grant is accepted.
This may refuse jobs until the owner completes that endpoint inventory.

Only a successful init grants teardown ownership; a name collision cannot delete
an existing runner. SIGTERM/SIGHUP are ignored during deletion. Every ordinary exit executes forced deletion and then verifies absence. The
host timer sweeps every 30 seconds, including after boot, using Incus creation
time rather than guest status or editable expiry metadata. Selection requires a virtual machine, the exact `ci-[0-9a-f]{12}`
name pattern and an eth0 NIC on `vegbr-ci`. A backward clock step gets at most
one lifetime of future-timestamp grace; a larger offset is corrupt state.
At six hours the VM is stale; the maximum orphan delay adds one timer interval, scheduling latency
and deletion time. Failed deletion is reported and retried by later timer runs.
The sweeper processes other stale VMs even if one fails. Host/daemon outages
cannot provide an absolute wall-clock deletion guarantee.

## Validation

```sh
python3 templates/runner/test_runner.py
CARGO_INCREMENTAL=0 cargo test -p veg-node runner_tests --locked
CARGO_INCREMENTAL=0 cargo xtask itest runner-escape --dry-run
```

For a live test run `cargo xtask itest runner-escape` inside a disposable dev
node with `/run/vegetableos-disposable-bench`, passing `--image`, `--repository`,
`--workspace IPv4:22`, `--lan IPv4:port`, `--fleet-mcp IPv4:port`,
`--hub-api IPv4:port`, `--peer-ci IPv4:port` (another running CI VM),
`--host-port 10.233.0.1:port` (repeat for at least two forbidden host services), `--ipv6 [IPv6]:port`
and JIT on stdin. The workspace must have SSH listening on port 22 and its
address must already be admitted by the workspace fence's owner-controlled SSH
set. Every denial target must listen and be host-reachable except `--peer-ci`:
the harness resolves that address to exactly one running `ci-*` virtual machine
with an eth0 NIC on `vegbr-ci`, then uses root `incus exec` inside the peer to
connect to its own address and port. Host-to-CI connections remain denied.

Immediately before the live invocation, run **hub-only** `hub-check.py
ItsVej/private-repo` with the same JIT on stdin and GARM's metadata-read App
installation token supplied as `github-token` and its actual Unix expiry as
`github-token-expires` via systemd `LoadCredential` / `CREDENTIALS_DIRECTORY`. The hub policy must contain the private repository's
numeric ID. Transfer only the emitted admission JSON through the authenticated
host control channel to the disposable node. Atomically install it as root,
mode 0600, at `/run/vegetableos/runner-admissions/<jit_sha256>.json` in the
root-owned mode-0700 directory; the node policy must have the same mapping.
Start the bench invocation with that same JIT within 60 seconds of the hub
check (otherwise repeat the check with a fresh admission). Admission is single-use;
never copy the App token to the node or a guest.
The harness adds root IPv4/IPv6 default routes and pins IPv6 neighbor delivery.
For each denial it inserts a uniquely tagged, non-verdict counter immediately
before the existing `veg_ci` bridge/prerouting ingress catch-all, using that
catch-all's handle position. The counter matches the exact probe source,
destination, TCP protocol and port. Its packet count must increase; the
production catch-all still drops the flow. The temporary rule is deleted by
its known handle in finally, including failed probes. This covers direct
10.231.0.1 broker/proxy access and spoofed sources with a host return route.
Guest failures count only as timeouts, never connection refusal or missing routes.
The disposable probe temporarily disables Incus source filtering to prove the
fence itself, restores the filter and deletes its return route in finally.
It also requires allowed github.com CONNECT success and explicit 403 responses
for a non-allowlisted hostname and an IP literal.
The pre-checks prove denial targets are live first. Guest probes prove the two
positive endpoint controls and deny each protected target, then execute one
real GARM job and verify the VM is absent. Do not run this on an appliance.

The fixed nftables fixture is derived from the existing kernel-listing contract,
with reviewed CI names, gateway and subnet identity guards. Tests compare the
generator to that committed contract and reject every missing rule. Lifecycle
fault injection covers partial create, boot, JIT transfer, failed job, timeout,
sweeper selection, failed deletion, daemon outage and repository refusal.

## Runner update cadence

Check upstream releases weekly and rebuild/test/re-pin the tarball SHA-256 and
Incus fingerprint at least monthly, before GitHub's 30-day update window closes.
Security updates are immediate. Updates remain disabled inside a job VM; replace
the immutable pool image and drain old runners. A stale pin may stop assignment.


## Review broker capabilities

After consuming admission, before Incus init, the lifecycle requests issue_runner
on the existing root-only broker control socket. Issuance failure creates no VM.
The broker scope fixes the model to gpt-6.1-sol, TTL to at most 1,200 seconds,
and cumulative limits to 1,000,000 dollar micros ($1), 1,000,000 tokens and 100
requests, further narrowed by the configured task/day limits. Subscription
unavailability still pauses requests. Jobs longer than 20 minutes lose model access.

Delivery precedes JIT registration: incus file push reads stdin into
/run/veg-task-token, uid/gid 1000, mode 0600. The token never enters host argv,
environment, Incus config or diagnostics. The public ci-* name is the task and
workspace scope. Normal exit, partial creation, failure, timeout and cancellation
all revoke in destroy; controller fallback and sweeper use the same destroy path,
even for an already absent VM. Deletion still runs when revocation fails, and the
root-owned mode-0700 `/var/lib/vegetableos/runner-pending-revoke` directory
retains a mode-0600 public workspace-name marker. The sweeper retries these
revocations even after VM deletion, removing a marker only after broker success. Absolute expiry bounds host crash/SIGKILL and
an indeterminate issuance before any VM exists. No provider credential is issued.
Live bench evidence must still demonstrate actual socket access, guest ownership,
broker routing/quota, revocation and destruction.

OpenCode 1.14.19 source audit: `ConfigPaths.directories` omits project `.opencode/`
when `OPENCODE_DISABLE_PROJECT_CONFIG` is set; the global/home directories remain.
Project config files are `opencode.json` and `opencode.jsonc`; `.opencode/` includes
plugins, agents, commands and tools. Instruction discovery also reads `AGENTS.md`,
`CLAUDE.md` and legacy `CONTEXT.md`. The publisher guards these names at every depth,
plus `.agents/` and `.claude/` skill paths. The read-only review permissions allow
read/glob/grep only; edit, bash, webfetch and all other tools are denied. GitHub's
runner builds PR context via its own API calls, outside model tools; these tool
denials do not restrict the CLI's own checkout/comment code.

Source references: [config discovery](https://github.com/anomalyco/opencode/blob/v1.14.19/packages/opencode/src/config/paths.ts),
[instructions](https://github.com/anomalyco/opencode/blob/v1.14.19/packages/opencode/src/session/instruction.ts),
[external skills](https://github.com/anomalyco/opencode/blob/v1.14.19/packages/opencode/src/skill/index.ts),
and [GitHub runner](https://github.com/anomalyco/opencode/blob/v1.14.19/packages/opencode/src/cli/cmd/github.ts).
External skill discovery has its own flag; the review also sets
`OPENCODE_DISABLE_EXTERNAL_SKILLS=true`.
