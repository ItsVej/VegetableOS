# GARM on the hub

GARM is an opt-in, trusted host controller, never a guest service. Install-time
artifacts remain pinned to GARM **v0.2.1** and Incus provider **v0.1.5**, with
SHA-256 in `artifacts.json`. `install.sh` verifies those archives before extracting
named binaries. No upstream binaries are redistributed in the image (decision 52).
The base is the existing pinned offline Fedora 44 OCI archive (`Pull=never`).
GARM is Apache-2.0, but bundles go-sql-driver/mysql (MPL-2.0); the Apache-2.0
Incus provider bundles juju collections/errors/retry (LGPL-3.0 with upstream's
linking exception). This does not relax repository licence gates.

## Verified upstream protocol and exact configuration

Scale sets **exist in the pinned v0.2.1 release**; no upgrade is necessary.
Verified against the tag's source and documentation:

- [Scale-set documentation](https://github.com/cloudbase/garm/blob/v0.2.1/doc/scale-sets.md)
  specifies HTTP long-poll, no webhook, repository scope and `runs-on: <name>`.
- [CLI flags](https://github.com/cloudbase/garm/blob/v0.2.1/cmd/garm-cli/cmd/scalesets.go)
  include `--repo`, `--name`, `--provider-name`, `--image`, `--flavor`,
  `--enabled`, `--min-idle-runners` and `--max-runners`.
- [Listener](https://github.com/cloudbase/garm/blob/v0.2.1/workers/scaleset/scaleset_listener.go)
  opens an outbound session, acquires routed jobs, tracks desired count and
  long-polls (50 seconds). GitHub routes jobs to this repository's set.
- [Instance manager](https://github.com/cloudbase/garm/blob/v0.2.1/workers/provider/instance_manager.go)
  supplies `repo_url`, `jit_config_enabled=true`, and `pool_id` equal to
  `<scale-set-name>-<GARM repository UUID>`. It does **not** supply the numeric
  GitHub scale-set ID. [Scale-set worker](https://github.com/cloudbase/garm/blob/v0.2.1/workers/scaleset/scaleset.go)
  creates JIT state before calling the provider and reconciles desired count.
- [Transition table](https://github.com/cloudbase/garm/blob/v0.2.1/params/params.go)
  does not allow `creating -> pending_create`. A provider error enters `error`;
  do not pretend it is a retry-later protocol or return a fake VM.
- [Metadata implementation](https://github.com/cloudbase/garm/blob/v0.2.1/runner/metadata.go)
  refuses registration-token fetches for JIT runners; its instance token still
  grants metadata/callback authority and must stay on the host.

Use `config.example.toml` exactly as the base: API, metadata and callbacks all
point to **127.0.0.1:9997**, webhook management and web UI disabled. No port
publication, webhook, Cloudflare route or Access bypass. Only the owner accesses
the management API locally. Do not create organization/enterprise registrations
or webhook pools. No group-selection or label-based routing substitutes for
repository scope.

For **each** entry of the owner's private-repository allowlist, add the repository
and exactly one scale set (replace placeholders; CLI is host-only):

```sh
garm-cli repository add --owner ItsVej --name PRIVATE_REPO --credentials HOST_APP --random-webhook-secret
garm-cli scaleset add --repo GARM_REPOSITORY_UUID --provider-name incus-admitted \
  --name vegetableos-ci --image LOCAL_64_HEX_FINGERPRINT --flavor vegetableos-ci \
  --enabled --min-idle-runners=0 --max-runners=2 --runner-bootstrap-timeout=20
garm-cli scaleset list --repo GARM_REPOSITORY_UUID
garm-cli scaleset show LOCAL_SCALE_SET_ID
```

The random webhook secret only satisfies repository registration; do **not**
install a webhook. Repository scale sets use the repository's default runner
group, so omit `--runner-group` and set policy `runner_group` to the exact emitted
value (normally empty). Never use an organization runner group to widen scope.
Cross-check `show`'s repository UUID, name, local ID and GitHub `scale_set_id`
against the GitHub scale-set registration before enabling. Record these IDs in
the owner's provisioning notes. Pin the **exact** emitted provider `pool_id`
in policy; admission checks name/pseudo-ID as well as group. The numeric
GitHub repository ID is independently checked via `/repos/ItsVej/PRIVATE_REPO`.
Workflows in that private repository target `runs-on: vegetableos-ci`.

## Owner provisioning and host credentials

1. Run `/usr/share/vegetableos/garm/install.sh` as root on the hub only. No
   service auto-enables. Create `/etc/vegetableos/garm`,
   `/var/lib/vegetableos/garm` and its `state` subdirectory root:root 0700.
2. Copy the example config and policy to `/etc/vegetableos/garm/config.toml`
   and `/etc/vegetableos/garm-policy.json`, root:root 0600. Replace JWT secret
   and exactly-32-character database passphrase with independent random values.
   Populate `repositories` with only allowed private ItsVej names, numeric
   GitHub IDs, scale-set names and exact provider pool IDs. Empty allowlist
   denies everything. Removed, renamed, public, internal and foreign repositories
   fail closed before a create; organization registrations have no repository
   identity and are refused. The live host GitHub check runs on **every retry**.
3. GARM uses a GitHub App installed only on the allowed private repositories:
   repository Administration: read/write (repository runners), Metadata: read.
   No Contents write, OIDC, production or model permissions. Import it via a
   root provisioning unit with `LoadCredential=app-key:/etc/vegetableos/garm/app-key.pem`
   and `garm-cli github credentials add --auth-type app --app-id ID
   --app-installation-id ID --private-key-path %d/app-key` (plus name/endpoint).
   Never put its key in argv, userdata or the guest. GARM encrypts App state in
   its host-only database and handles its own installation-token renewal.
4. **Admission credential option shipped here: expiring fine-grained PAT.**
   Limit it to the same selected repositories, Metadata: read, and an explicit
   expiry of **at most 30 days**. Do not use a classic/non-expiring PAT. Store it
   at `/etc/vegetableos/garm/github-token`, root:root 0600, and store its actual
   GitHub expiry as Unix UTC seconds in `github-token-expires`, same permissions.
   Schedule owner rotation before that date; replace both files atomically.
   The per-connection systemd service uses fresh `LoadCredential` snapshots, so
   rotation needs no GARM restart. Admission refuses a missing/invalid expiry
   or a token expiring within 60 seconds, with a journal reason. Revocation or
   API failure also fails closed. This explicitly bounded PAT option avoids
   claiming an unshipped App renewal timer; an installation token can instead
   be supplied with its real one-hour expiry, but requires host renewal before
   expiry. The admission credential never enters the controller container.
5. Complete the T2 interface below. Policy's profile and memory/disk values
   must match the reviewed runner profile: only root disk (`workspaces`, `/`)
   and eth0 (`vegbr-ci`), guest API off, no default profile or host mounts.
6. Start `vegetableos-garm-admission.socket`; create root-owned
   `/etc/vegetableos/garm-ready`, reload systemd and start `garm.service`.
   Preflight verifies permissions, adapter presence and **bash/flock/curl in
   the exact offline base**. It imports that base before checking it.

## T2 interface: activation and merge requirement

Activation requires T2's host adapter at
`/usr/libexec/veg-garm-runner-provider`. The Quadlet mounts this executable at
`/opt/veg-garm-runner-provider`; CreateInstance calls it only after admission.
Do not replace it with `garm-provider-incus`'s cloud-init create path.

Adapter contract: GARM external-provider environment (`GARM_COMMAND`,
`GARM_CONTROLLER_ID`, `GARM_POOL_ID`) plus the unmodified bootstrap JSON on
stdin; stdout is the real provider instance JSON, stderr contains no secrets.
GARM v0.2.1 always supplies `extra_specs.runner_install_template`: this rendered
wrapper carries the MetadataURL and **instance token**. Admission allows only
that key (or empty/absent specs), refusing every other extra spec. T2 must drop
this field and **never forward `extra_specs` to the guest**, execute the wrapper,
or include it in guest startup data. The host controller must treat an expired
instance token / GARM 401 or 403 as a clean create failure: no guest creation,
no retry using that token and no token/response body in logs.
The executable runs in the controller container: it must be a standalone client
of T2's root-only **host** controller at
`/run/vegetableos/garm-runner/socket` (mounted as
`/run/runner-controller/socket`, root:root 0600), not a script assuming host
Python, host paths or a host PID namespace. The host controller must fetch the already-issued JIT files from **loopback GARM**
using the instance token on the host, validate the runner identity and
repository, deliver only the per-runner JIT to T2's `lifecycle.run(repository,
fingerprint, encoded_jit_config, ready=callback)` and host-controlled Incus
file push, and supervise it through teardown. Address allocation stays inside
the lifecycle's cross-process lock; callers never supply an address.
The controller obtains a fresh hub admission bound to this JIT via `hub-check.py`
using the same expiring host-only admission credential described above.
It must return a real instance only after creation, keep lifecycle supervision
alive, propagate cancellation and report status to GARM on the host. All create/list/get/delete/stop/remove-all operations route to the T2 adapter;
none uses upstream Incus provider state or tags. The root controller registry
keys instances by controller ID, pool ID and actual `ci-*` VM name (provider ID);
the reported runner name remains GARM's bootstrap name. Start stays refused.
The worker reports readiness after live VM boot and JIT delivery, then waits for
the HTTP create response before continuing to supervise the job and teardown.
Create responds while the VM is live; job completion is not a create response.
Cancellation terminates the owned worker, waits for its finally-block teardown,
and independently confirms absence; disconnect during create also cancels.
Status callbacks (`installing`, `terminated` or `failed`) run only on the host.
A 401/403 stops immediately without another request using that token.

No instance-token, callback/metadata URL, App/PAT, SSH, cloud or model secret
may enter guest startup data/config. No guest reaches **any** GARM endpoint;
there is no metadata relay listener on the CI bridge. T2 must prove these
negative controls before merge. JIT is only that runner's short-lived bootstrap
capability, delivered through the host Incus channel. Its delivery file is
unlinked before the job; listener argv and runner files remain job-readable
until VM destruction (see the runner template README).
Guest network remains broker/proxy-only. Workflow job tokens are limited to
contents:read plus PR comment/review permissions, no OIDC or contents:write,
checkout `persist-credentials: false`; P7T3 enforces workflow policy.

## Resource retry and fallback

Admission uses MemAvailable, total RAM, **all** configured Incus VM commitments
(including stopped/booting VMs), and projected thin-pool usage. For a 16GiB hub,
4GiB existing commitments, 4GiB reserve and a 4GiB runner, MemAvailable=8GiB
admits; 7GiB queues; raising commitments above 8GiB also queues. Unit tests use
these byte values and verify release admits the next retry. MB/GB, MiB/GiB and
bytes are accepted. Percentage/unknown memory limits refuse with a logged reason
(use explicit limits to avoid ambiguity), never silently count as zero.

Resource shortage returns HTTP **429**. The wrapper releases the create lock,
waits five seconds, and rechecks all policy, visibility and metrics. It does not
return an error or invented instance to GARM while waiting. GitHub transport
and 5xx failures also return 429; expired admission credentials, wrong scope and
404 remain permanent 403 refusals. The wrapper has a fixed **300-second** total
admission budget, including lock and HTTP waits, then exits with a clean create
failure without invoking T2. Configure each scale set's `RunnerBootstrapTimeout`
with `--runner-bootstrap-timeout=20` (minutes), as above; do not shorten it below
the admission budget plus creation time. T2 must still check instance-token
expiry before any JIT delivery, since the token is issued before provider entry.
Socket replies stay generic;
the root admission service logs reasons to the journal. GARM shutdown cancels
its provider subprocess. Validate sustained wait, JIT expiry/cancellation and
restart recovery on the bench; pending JIT state is not proof of a running VM.

The wrapper serializes runner creates through actual create completion.
**Workspace admission does not share this lock:** concurrent workspace creation
can race this measurement. Beta mitigation is reserve plus bounded runners;
strict aggregate reservation requires a shared host allocation lock in a later
change. Never claim this is an atomic fleet memory reservation.

Scale sets have **no pool priority/fallback semantics**: GitHub chooses the set,
so `garm-priority` is advisory for legacy pool configuration only. If the
preferred node refuses, work waits there; it must not silently boot on another
node. Owner fallback means stop/drain the old controller, move this repository's
single set/provider binding to an adopted, admitted node, then retry. No duplicate
active sets or remote Incus authority. Manual fallback is untested locally;
the wrapper test checks admission/refusal on one node only. The bench must
record this manual fallback and job identity; ProBook preference starts only
once adopted in P8, never by offloading to an appliance/dev bench.

## Hardening and validation

The trusted rootful controller holds root-equivalent Incus authority. Its only
listener is owner loopback. Capabilities are dropped; read-only root, private
/run tmpfs, no-new-privileges and systemd ProtectSystem=strict plus kernel,
clock, hostname, home and SUID hardening apply. Podman's storage/runtime and
GARM state remain writable; namespace creation cannot be disabled for Podman.
`SecurityLabelDisable=true` is deliberate for the host Incus socket. **No `:Z`
is used:** with container labels disabled, private relabeling adds no isolation
and can damage host service access. Never relabel `/run/incus`. Existing host
SELinux policy and guest SELinux stay enabled. On the disposable Fedora bench,
check `ls -Zd` state/socket labels, `ausearch -m AVC` and Quadlet startup; do not
claim this was validated on the implementation host.

```sh
CARGO_INCREMENTAL=0 cargo xtask itest garm --dry-run
```

Dry-run tests scope, real memory arithmetic, wrapper body integrity,
429-then-success retry, bounded sustained-429 failure, Start refusal and cleanup.
No VM or registration is claimed. `mise run check` includes the wrapper test.
Live `cargo xtask itest garm` requires a disposable marked root hub VM, T2 adapter,
root-owned 0600 bootstrap fixture `GARM_ITEST_BOOTSTRAP`, and
`GARM_ITEST_CONTROLLER_ID` / `GARM_ITEST_POOL_ID`. It changes reserve using real
MemAvailable (not overflow), verifies 429, restores policy, creates/verifies and
cleans up a VM. Policy is restored in finally. Run with no production jobs.
At the phase gate additionally record a real private workflow dispatch's job ID,
long-poll assignment, sustained shortage then release of the **same** queued job,
public/foreign/org refusal, repository becoming public, adapter credential and
network negatives, manual fallback, cancellation, JIT expiry and restart recovery.
No Incus, container, live GitHub registration or SELinux test ran here.
