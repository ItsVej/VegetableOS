# Review record: #VOBP2T4 (containers, infrastructure and security tools in the workspace template)

- **Branch:** `vob/p2/t4-containers-infra`, stacked on #VOBP2T3 (PR #19). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T4; …)` line);
  skills: `code-review`, `security-review`; focus: licences, isolation assumptions.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench.
- **Founder-side decision for this task:** the template is built on the owner's own machines from checksum-pinned
  upstream downloads and is never distributed as a built image. Publishing one would first require collecting the
  bundled third-party licence lists of kubectl, Helm, OpenTofu, Terraform, Trivy, Gitleaks, SOPS and kubeconform.

## What it does

Adds the T4 tier of `plans/agent-toolkit.md` to the Ubuntu 26.04 template (version 2.2.x): Docker Engine with Compose
and Buildx inside the guest only, Ansible, OpenTofu, Terraform (binary only, BUSL-1.1 under decision 33), kubectl, Helm,
kubeconform, Gitleaks, Trivy and SOPS/age. The inventory grows to 76 offline-checked tools and
`THIRD_PARTY_NOTICES.md` is generated from the definition.

Docker listens only on the guest's own Unix socket and starts on demand: only `docker.socket` is enabled at boot. The
default bridge, IP forwarding, NAT and iptables changes are off, so containers cannot publish ports. Recipes that need
published ports (for example Rakazo's Compose stack) must override `daemon.json` deliberately. The `ubuntu` account is
in the guest's `docker` group, which is root-equivalent inside the VM; the VM is the boundary. Trivy never downloads its
database, checks or VEX data and fails closed without an offline database. No credentials, kubeconfig, Docker logins,
SOPS/age keys or provider caches are provisioned.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T4.round1.opus.txt) | NOT CLEAN (5 low, 2 nits) | no licence text next to the committed `hello-world` image; bundled licences in static binaries not collected; Terraform licensor not verified; Docker started at boot in every VM; the host-socket guard did not tie `/run/docker.sock` to the guest's daemon |
| Opus 2 | [`round2`](VOBP2T4.round2.opus.txt) | **CLEAN REVIEW** | two optional nits |

Round 1 could not read the evidence files outside the worktree; round 2 was given read access to them.

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker for all privileged and QEMU work, at `f8f4741`.
`cargo-deny` ran `--offline` against the cached advisory database there. `mise run check` and `mise run deny` also pass on
the workstation with a fresh advisory database.

- `cargo xtask template` twice with identical `tools.json`, notices and package lists.
- `cargo xtask itest template` passes: 76 tools offline; `dockerd` and `containerd` inactive and disabled at boot and
  started by the first `docker info`; the listening socket at `/run/docker.sock` is the one inode held by systemd and
  `dockerd`; no Docker TCP listener; `hello-world` runs offline from the pinned tarball; exact Terraform licensor line;
  no credentials; updaters masked.
- **Red check:** in a scratch VM, a different listening socket bound at `/run/docker.sock` makes the unchanged inode
  assertion fail (`Docker socket inode ownership mismatch`); restoring the real endpoint passes again.
- **Size:** 2.685 GiB (+0.422 GiB over #VOBP2T3) on the same 12 GiB virtual disk.

## Final verdict

**CLEAN REVIEW** (Opus round 2).

## Follow-ups

- Optional nits from round 2: require the `notice_for: hello-world` lock entry in `test_cache.py`, so removing it cannot
  skip the licence check; the relative licence link in the notices does not resolve in the guest copy (the text is
  installed under `/usr/share/doc/vegetableos/hello-world/`).
- The Rakazo recipe (#VOBP5T3) must override `daemon.json` deliberately to publish its web origin.
- Trivy needs an admitted, checksum-pinned offline database before vulnerability scans work in a workspace.
