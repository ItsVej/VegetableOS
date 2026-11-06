# #VOBP9T94 — Workspace guest hostname review record

Branch: `vob/p9/t94-workspace-hostname`; base: `master` at `9cd0a8fe` (merge of #94).

## Problem

After T3 Connect setup succeeded on workspace `snoepje` (2026-11-06), the founder saw it in the
T3 app as "ubuntu". T3 0.1.6 (`resolveServerEnvironmentLabel` in the runtime bundle) labels an
environment with `PRETTY_HOSTNAME` from `/etc/machine-info`, else `hostnamectl --pretty`, else
`os.hostname()`, read when the T3 service starts. Workspace VMs kept the image hostname `ubuntu`
(cloud-init `datasource_list: [None]`, no pretty hostname).

## Change

- `crates/veg-node/src/workspace.rs`: `hostname_script` (validated name) runs before the netplan
  script in the same root Incus exec on every workspace start. It writes `/etc/hostname`, sets the
  kernel hostname, replaces any `127.0.1.1` line in `/etc/hosts` (the guest's nsswitch is
  `files dns`, so `sudo` needs it) and writes cloud-init `preserve_hostname: true`. The
  provisioning failure message now names both steps. Test: idempotent double run in a temp root.
- `docs/runbooks/t3-code.md`: how T3 picks the label and that a running T3 keeps the old label
  until its service restarts.

## Verification

- `cargo test -p veg-node --all-features --bin veg-node -- workspace::tests::hostname_provisioning workspace::tests::network_provisioning`: 2 passed.
- `CARGO_INCREMENTAL=0 mise run check` in `/home/lode/.t3/w94` at `7f73774f` (log archived as
  `VOBP9T94.gate.log`): `GATE_EXIT=0`.
- Live, by hand on `snoepje` with the same commands: `hostname` and `hostnamectl` report
  `snoepje`, `sudo` resolves, and after `t3code.service` restart T3 Connect re-registered its
  tunnel (4 connections to 198.41.192/200.x:7844).

## Opus review

Command: `claude -p "<independent reviewer prompt for 0adb91c7, code-review + security-review checklists>" --model opus`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T94.round1.opus.txt`.

Verdict: **CLEAN REVIEW**. Notes:

1. Low: a failing hostname step was reported as "guest static network provisioning failed".
   Fixed: the message now reads "guest hostname or static network provisioning failed".
2. Low: writing `/proc/sys/kernel/hostname` would avoid depending on the `hostname` binary.
   Not taken: `hostname` is a required-priority Ubuntu package and works on the live guest.
3. Info: on a brand-new VM's first boot, cloud-init may run before the preserve file exists;
   harmless with `datasource_list: [None]`, and every start reapplies the name. A bench check
   of a new workspace confirms it.
4. Info: the workspace name now reaches the T3 account as the environment label, as requested.
