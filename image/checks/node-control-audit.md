# Node control sandbox effects audit

`node-control-effects.json` maps every closed control verb and every `apply` kind to
its host write paths and host service actions. Paths naming directories include
all children: SQLite journals/WAL/SHM, temporary files, atomic replacements,
reservations, locks, ledger records and snapshot manifests. `/run/vegetableos`
also contains transient approval and binding files. Every dispatch through
`panic.rs` acquires the operation lock except panic/fleet/paused-task special cases.

Audited implementations: control, panic, start_work, workspace, t3_access,
snapshot, changes_runtime, changes_vm, fleet_mcp, updates, model_login,
approve, approval_actions and github. The script test pins the closed grammar, requires
all its verbs to be represented, and checks path-component containment against
ReadWritePaths. Changing the grammar requires re-auditing the manifest. This is a
static effects contract, not syscall tracing; implementation changes still need
review against it.

## Boundaries and delegated effects

- Workspace create reserves addresses in `/var/lib/vegetableos-egress`, not
  `/var/lib/vegetableos/egress`. This sibling was missing from the unit. The
  directory is now declared in tmpfiles so the writable mount exists on first boot.
- T3 sync stages SSH configuration under `/etc/ssh` and replaces only the jump include,
  validates them, reloads sshd, and may roll back and reload on failure. Nested ReadOnlyPaths protect sshd_config, sshd_config.d, owner/jump keys and
  the standard RSA/ECDSA/Ed25519 host private keys inside the writable directory.
  Optional files carry `-`; sshd_config is required. More-specific read-only
  mounts win. Rename/unlink over those mount points fails. These mounts block
  direct tampering with the listed keys/configuration and accidental writes; they
  do not contain a fully compromised control process. The writable jump include
  can still inject `Match all` and `AuthorizedKeysFile /etc/ssh/<new>` to persist
  SSH access. `moduli` and `ssh_config*` also remain writable. Containing such a
  compromise requires a narrow privileged helper for jump-policy writes.
  Jump conf, previous, staged files and `.veg-node-<pid>` are not mount points: they remain on the same
  writable /etc/ssh mount, so same-directory rename and hard-link rollback work. Provisioning into a guest uses Incus
  exec with stdin; guest writes do not require host writable mounts.
- Current owner keys are read from `/etc/ssh/vegetableos-owner.keys`. The owner
  marker is read from `/etc/vegetableos`; the T3 runtime never reads
  `/var/home/<owner>/.ssh`. Missing staged keys on a migrated node fail closed.
  On bootc, `/root` resolves to `/var/roothome`; ProtectHome follows that symlink
  and hides the target. Legacy root-only keys are therefore unsupported by
  sandboxed provision, which returns a migration error before attempting the read.
  Unsandboxed root bootstrap/configure and key refresh retain the legacy read.
  ProtectHome stays enabled; no home mount is opened.
- Incus mutations (VM, volume, snapshot and network state under `/var/lib/incus`,
  LVM devices and metadata) execute in the Incus daemon through its Unix socket,
  outside this unit's mount namespace. Local LVM usage queries need the existing
  runtime LVM lock paths and netlink; they do not mutate pool metadata.
- Publisher writes are config-specific staging/publication paths under `/var/lib`.
  The root generator validates and emits exact supplemental ReadWritePaths;
  control.rs tests cover aliases, symlink refusal and generated unit syntax.
- Bootstrap relays to a separately sandboxed root bootstrap service. It does not
  write owner enrollment/public metadata in this unit. Model login similarly
  starts its own service (state under `/var/lib/vegetableos/cliproxyapi`).
- Update stage/undo/apply start independent worker services. Bootc writes to the
  system deployment/boot directories in those workers, never in this sandbox.
  Package refresh mutates guests through Incus and snapshot/profile state locally.
- Egress uses atomic policy-file replacement; the proxy reads those files without
  a service reload. Broker clear-pause/thaw uses its Unix control socket. Panic
  may stop the broker as a fallback. nftables changes use netlink, not filesystem
  writes. Change sets run recipe/skill/package commands inside the guest.

## PrivateTmp and systemd access

PrivateTmp stays enabled. Host-to-daemon file transfers use `/run/vegetableos`
(not a private `/tmp` filename); guest staging `/run/veg-recipe` is inside the VM.
Same-directory atomic tempfiles stay beside their destination. No operation
requires sharing the unit's `/tmp` with another service.

The unit is root, permits AF_UNIX and leaves `/run/systemd/private` and
`/run/dbus/system_bus_socket` visible. ProtectSystem makes paths read-only but
does not prevent connecting to Unix sockets. No capability bounding set, syscall
filter, private network or D-Bus denial blocks systemctl. NoNewPrivileges does
not prevent root from asking PID 1 to reload/start a separate service. The script
pins these structural requirements. Real PID 1/SELinux sandbox execution is an
installed-image check; it was not run on the development host.

## Assistant setup (#VOBP9T48)

`assistant-status` reads root-owned progress and checks fixed service state without
acquiring the workspace operation lock, so an installation does not block polls.
`prepare-assistant` downloads only the built-in repository-digest-pinned recipe
into `/var/lib/vegetableos/assistant/recipe`, then issues the existing change-set
operation. It does not start a VM, bind credentials or enable a service.
`apply/change-set` generates the password and model JSON only in the root-0700
`/etc/vegetableos/assistant` directory (0600 files). Scripts and the four disabled
units ship under immutable `/usr`. Only the multi-user.target.wants and
timers.target.wants directories are writable for service enablement; unrelated
configuration and unit files remain read-only. Scripts/status/cache are separate.
PID 1 installs the delayed hub restart timer outside the request unit; this is
necessary because LoadCredential snapshots cannot be refreshed with daemon-reload.
The root-only renewal entry point takes the same workspace lock, verifies the
approved broker config digest and operator fence/expanded contract, then replaces
the existing scoped capability over Incus stdin. It cannot change model quotas,
providers or the approved route. Only proven model digest or operator contract drift revokes and disables chat, while holding the operation lock. Busy locks and transient failures retry; tokens rotate only within two hours of expiry, and the previous hash is revoked after delivery.

## GitHub connection

`github-connect` and `prepare-github-connect` are local-hub-only verbs. The new
bounded writable mount `/etc/vegetableos/github` holds session state, pending
conversion credentials and installed App files; it does not expose `/etc` or the
rest of VegetableOS configuration. Conversion consumes state before network I/O.
`apply/github-connect` consumes the node-verified assertion before installation.
Explicit owner refresh performs read-only GitHub queries plus short-lived installation token
creation/revocation under a dedicated GitHub file lock. Workspace polling reads only local
state and the root-only redacted timestamped inventory cache, without either operation lock.
Pending keys live in a 0700 subdirectory. Prepare and refresh remove expired bundles, and
starting a new flow removes the old bundle. Its 10m tmpfiles age only applies when
`systemd-tmpfiles-clean.timer` runs (15 minutes after boot, then daily), so an abandoned,
never-approved key can remain root-only for up to about a day; it is unusable until installed.
An install interrupted between its two renames (lone key identical to the pending bundle)
shows "needs approval" and keeps its bundle past the approval window, so a fresh passkey
approval finishes it. The pending directory's 10m tmpfiles age still applies: the first clean
runs about 15 minutes after boot (then daily), so after a crash and reboot the owner has about
15 minutes to approve; once the bundle is removed, status fails closed as "broken" and needs
owner recovery on the hub.
Both installed files are staged before assertion consumption and renames.
No discovery runs during polling; nothing reaches guest storage or network listeners.

## Workspace command access (decisions 60 and 67)

Same-node workspace execution is allowed by default, without pair policy or passkey.
The retired owner routes, prepare/apply operation and Canopy pair editor are removed.
Schema version 3 drops the legacy policy table once, logging and auditing removal
while retaining the append-only command audit in `workspace-access.sqlite3`.
The root-only local command `veg-node workspace-access-audit` prints its latest
40 events; it is not a control socket or tenant/fleet MCP verb.

Execution uses the existing `node-tenant.sock` (root peer only, mode 0600), not the hub
control socket. Only the host broker may assert the capability-derived source.
The node rechecks live local instances, isolation config, Running state,
restore barriers, rate and global execution slot before spawning Incus. Self,
operator assistant and cross-node targets are refused. No guest field selects the
source. A compromised workspace can reach all other workspaces on its node and
obtain their files, capabilities and guest credentials. A compromised root broker
can impersonate a source, as root already controls the node; the model and
untrusted guest cannot. No new fleet MCP verb, network listener, firewall exception
or writable service mount is introduced.

## Hub model accounts (T62)

The owner-session `model-login list/remove` commands reuse the root-only login
server and its console/device-login lock. Listing reads the hub auth store and
loopback model catalogue, returning only generic account labels and model IDs.
Removal first deletes the readiness marker, stops `cliproxyapi.service`, then
unlinks the validated root-only auth files. It never starts a model route or
widens policy. No credential or management API is exposed to the guest or owner UI.
