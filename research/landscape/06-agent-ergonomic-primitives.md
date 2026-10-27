# 06 — OS primitives that make a machine ergonomic for agents

**Checked: 2026-10-27.** Primary-source research; no execution benchmarks. **Fact** paragraphs describe documented behavior; **Assessment/proposal** paragraphs are interpretation. Maturity labels are assessments, not certifications. Release numbers are observed releases; **U** means the exact latest release was not verified. GitHub's unauthenticated API returned 403s after several successful requests, so remaining release checks use upstream pages or explicitly retain U. Vej/model descriptions are supplied context, not independently verified here.

## 1. TL;DR

- Most necessary mechanisms already exist. The opportunity is an integrated **task contract**, not another shell wrapper.
- systemd already supplies typed control, supervision, resource limits, and structured logs; Talos demonstrates an API-only host. [systemd API](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.systemd1.html), [Talos](https://github.com/siderolabs/talos).
- OS rollback, filesystem branching, and memory checkpointing are different capabilities. None reverses an external payment, deployment, or message.
- Firecracker requires the integrator to manage snapshot disks; connections may break after restoration. “Whole-machine undo” needs a precise contract. [Snapshot specification](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md).
- Prior art is substantial: Morph branches VMs; Sprites checkpoints filesystems; E2B persists memory; OpenSandbox spans Docker/Kubernetes. [Morph](https://cloud.morph.so/docs/developers), [Sprites](https://docs.sprites.dev/working-with-sprites/), [E2B](https://docs.e2b.dev/sandbox/persistence), [OpenSandbox](https://github.com/opensandbox-group/OpenSandbox).
- OpenShell already combines agent isolation, credential brokerage, and policy analysis. “Safe autonomous agents” alone is insufficient differentiation. [OpenShell](https://github.com/NVIDIA/OpenShell).
- Bare metal offers useful control over storage, GPUs, identity, and recovery; Kubernetes should be an alternative executor, not a prerequisite.
- VegetableOS's plausible wedge: **recoverable autonomous work on owned hardware**, with bounded resources, inspectable evidence, and calibrated escalation under deterministic policy.

## 2. Landscape table

Project links supply implementation/API evidence; release links supply version evidence. Licenses name the principal project, not every dependency. Commercial services do not become self-hostable merely because their SDKs are open source.

| Name | Category | What it is | Status / observed release | License | Deploy targets | API story | Agent relevance |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [systemd](https://github.com/systemd/systemd) | Host control | Linux service/resource manager | Mature; [262.1, Oct 16](https://github.com/systemd/systemd/releases/tag/v262.1) | LGPL-2.1+, mixed components | Linux metal/VM | D-Bus, Varlink, JSON-capable tools | Strong host foundation |
| [osquery](https://github.com/osquery/osquery) | State | SQL system inventory | Mature; [5.24.0, Oct 9](https://github.com/osquery/osquery/releases/tag/5.24.0) | Apache-2.0 OR GPL-2.0 | Linux/macOS/Windows | SQL, extensions, JSON CLI | Read/query, not general mutation |
| [Cockpit](https://github.com/cockpit-project/cockpit) | Administration | Web host console/bridge | Mature; [370, Oct 22](https://github.com/cockpit-project/cockpit/releases/tag/370) | LGPL/GPL/BSD/MIT, mixed | Linux | JS APIs; D-Bus/process channels | Useful human escalation UI |
| [Talos](https://github.com/siderolabs/talos) | API-only OS | Immutable Kubernetes host | Production; [1.14.5, Oct 26](https://github.com/siderolabs/talos/releases/tag/v1.14.5) | MPL-2.0, bundled licenses | Metal/VM/cloud | gRPC, mTLS; no shell | Closest host API precedent |
| [Redfish](https://redfish.dmtf.org/essentials) | Hardware | Out-of-band management standard | Mature; 2026.2 listed | DMTF terms; implementations vary | Supporting BMCs | REST/JSON schemas | Recovery outside failed OS |
| [openSUSE/systemd-mcp](https://github.com/openSUSE/systemd-mcp) | Admin MCP | Direct systemd integration | Emerging; U | MIT | Linux | stdio/polkit; HTTP/OAuth2 | Already exposes host operations |
| [Filesystem MCP](https://github.com/modelcontextprotocol/servers/tree/main/src/filesystem), [Desktop Commander](https://github.com/wonderwhy-er/DesktopCommanderMCP) | Files/shell | File tools, command sessions | Reference/community; U | MIT | Local hosts | MCP tools | Ergonomics; not isolation boundary |
| [Kubernetes MCP](https://github.com/containers/kubernetes-mcp-server), [Docker MCP server](https://github.com/ckreiling/mcp-server-docker) | Runtime MCP | Cluster/container administration | Active/community; U | Apache-2.0 / Docker-server license U | K8s/OpenShift; Docker | Native K8s API; Docker SDK | Existing adapters, broad authority |
| [Docker MCP Gateway](https://github.com/docker/mcp-gateway) | Tool gateway | MCP lifecycle/auth/routing | Active; U | Apache-2.0 | Docker hosts | MCP transports, tool selection | Central mediation precedent |
| [OSTree](https://ostreedev.github.io/ostree/introduction/), [bootc](https://bootc.dev/) | OS transactions | Content-addressed/OCI host deployment | Mature lineage; [bootc 1.17.1](https://github.com/bootc-dev/bootc/releases) | LGPL / MIT OR Apache-2.0; dependencies mixed | Linux metal/VM | CLI/library, structured status | Host upgrades, not task undo |
| [Btrfs/Snapper](https://documentation.suse.com/sles/15-SP7/html/SLES-all/cha-snapper.html) | Storage | CoW snapshots/change comparison | Mature; U | GPL-2.0 family | Linux | CLI; Snapper D-Bus | Cheap workspace branches |
| [OpenZFS](https://openzfs.github.io/openzfs-docs/Basic%20Concepts/Datasets/Snapshots%20and%20Clones.html) | Storage | Snapshots, clones, replication | Mature; [2.4.4](https://github.com/openzfs/zfs/releases/tag/zfs-2.4.4) | CDDL, exceptions | Linux/FreeBSD | CLI/libzfs | Strong branch/storage foundation |
| [Nix/NixOS](https://nixos.org/manual/nixos/stable/) | Declarative system | Store closures and generations | Mature; NixOS 26.05 | Nix LGPL-2.1; nixpkgs MIT, packages vary | Linux; Nix also macOS | Expressions, CLI/JSON | Reproduce toolchains/configurations |
| [sysext](https://www.freedesktop.org/software/systemd/man/latest/systemd-sysext.html), [sysupdate](https://www.freedesktop.org/software/systemd/man/latest/systemd-sysupdate.html), [RAUC](https://rauc.readthedocs.io/en/latest/using.html) | Image lifecycle | Extensions and A/B/N updates | systemd 262; RAUC U | LGPL-family | Linux images/appliances | CLI; RAUC D-Bus | Recoverable host maintenance |
| [CRIU](https://criu.org/Main_Page) | Process checkpoint | Dump/restore process trees | Established, compatibility-sensitive; U | GPL-2.0; library LGPL-2.1 | Linux | CLI/RPC | Preserve selected running workloads |
| [Firecracker](https://github.com/firecracker-microvm/firecracker) | MicroVM | Minimal KVM VMM | Production; [1.17.0, Sep 10](https://github.com/firecracker-microvm/firecracker/releases) | Apache-2.0 | Linux/KVM | HTTP over Unix socket | Strong isolation, snapshot substrate |
| [Cloud Hypervisor](https://github.com/cloud-hypervisor/cloud-hypervisor) | VM | Rust VMM, richer devices | Established; [54.0, Oct 14](https://github.com/cloud-hypervisor/cloud-hypervisor/releases) | Apache-2.0/BSD components | Linux/KVM; supported alternatives | HTTP API, snapshot/migration | Device-rich workspace alternative |
| [OverlayFS](https://kernel.org/doc/html/latest/filesystems/overlayfs.html) | Storage | Shared lower/private upper trees | Mature kernel feature | GPL-2.0 | Linux | Mount API | Cheap writable roots; no RAM undo |
| [QEMU/qcow2](https://www.qemu.org/docs/master/system/images), [libvirt](https://libvirt.org/formatsnapshot.html), [LVM thin](https://man7.org/linux/man-pages/man7/lvmthin.7.html) | VM/block branching | Backing chains, snapshots, machine management | Mature; U | QEMU GPL-2.0; libvirt LGPL; LVM GPL/LGPL | Linux/KVM; QEMU cross-platform | QMP/libvirt API; LVM CLI | Existing whole-VM/disk capture options |
| [Incus](https://linuxcontainers.org/incus/docs/main/rest-api/) | Machine management | System containers and VMs | Established; U | Apache-2.0, components vary | Linux metal/VM | REST, async operations/events | Benchmark before building orchestration |
| [Docker](https://docs.docker.com/engine/api/), [containerd](https://containerd.io/), [Podman](https://docs.podman.io/en/latest/_static/api.html) | Containers | OCI execution/storage | Mature; U | Apache-2.0 principals | Linux; desktop VM wrappers | REST/gRPC/CLI | Density and standard images |
| [nspawn](https://www.freedesktop.org/software/systemd/man/latest/systemd-nspawn.html), [Git worktrees](https://git-scm.com/docs/git-worktree) | Local parallelism | Namespace machines / separate checkouts | Mature; U | LGPL / GPL-2.0 | Linux / Git platforms | machinectl, D-Bus / Git CLI | Worktrees alone do not isolate execution |
| [Bubblewrap](https://github.com/containers/bubblewrap), [NsJail](https://github.com/google/nsjail) | Process isolation | Namespaces, constrained mounts/syscalls/resources | Established; U | LGPL-2.1+ / Apache-2.0 | Linux | CLI; NsJail protobuf configuration | Lightweight sandbox building blocks |
| [Kata](https://github.com/kata-containers/kata-containers), [gVisor](https://gvisor.dev/docs/), [KubeVirt](https://kubevirt.io/user-guide/storage/snapshot_restore_api/) | Isolation/K8s | VM-backed OCI, userspace kernel, VMs | Established; U | Apache-2.0 | Linux; Kubernetes | OCI runtimes, CRDs | Cluster execution choices |
| [OpenSandbox](https://github.com/opensandbox-group/OpenSandbox) | Agent runtime | Unified sandbox lifecycle | [1.1.1, Oct 9](https://github.com/opensandbox-group/OpenSandbox/releases); newer previews exist | Apache-2.0 | Docker/Kubernetes | SDK/API, exec/file interfaces | Direct integration competitor |
| [OpenShell](https://github.com/NVIDIA/OpenShell) | Agent governance | Isolation, policy, secret brokerage | [0.1.5, Oct 20](https://github.com/NVIDIA/OpenShell/releases/tag/v0.1.5); newly stable series | Apache-2.0 | Docker/Podman/microVM/K8s | Gateway, SDKs, policies | Closest safety/control competitor |
| [AgentFS](https://github.com/tursodatabase/agentfs) | Agent state | SQLite files/state/tool history | Explicitly beta; U | MIT per README; linked license file unavailable | SDK; Linux sandbox | SDK/SQL/filesystem layer | Queryable state; not whole OS |
| [Morph](https://cloud.morph.so/docs/developers) | VM branching | Snapshot/fork/restore environments | Hosted; latency claims unbenchmarked | Proprietary service | Vendor cloud | SDK/API/SSH | “Git for machine” prior art |
| [Sprites](https://docs.sprites.dev/working-with-sprites/) | Durable environments | Persistent Linux filesystem | Hosted; U | Proprietary service | Fly-hosted | CLI/API/exec/checkpoints | Checkpoints disk; RAM not persistent |
| [E2B](https://docs.e2b.dev/sandbox/persistence), [Modal](https://modal.com/docs/guide/sandbox-snapshots) | Sandboxes | Managed execution/checkpointing | E2B active; Modal memory snapshots alpha | E2B SDK Apache-2.0; services commercial | Cloud; E2B self-host scope separate | SDK/API | Memory persistence already available |
| [Daytona](https://github.com/daytonaio/daytona) | Sandboxes | Container/VM environments | Core became private June 2026 | Frozen AGPL-3.0 code; current service proprietary | Hosted; current self-host parity U | SDK/API | Don't assume maintained open runtime |
| [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/security/) | Agent environments | MicroVMs with private Docker | Current local/cloud product; version U | Product terms | Supported local hosts/cloud; Linux parity U | sbx CLI | Coding-agent-specific isolation |
| [cgroups v2](https://www.kernel.org/doc/html/latest/admin-guide/cgroup-v2.html) | Resource governance | Hierarchical accounting/limits | Mature kernel API | GPL-2.0 | Linux | cgroupfs, systemd | CPU/RAM/I/O/PID containment |
| [NVIDIA sharing](https://docs.nvidia.com/datacenter/cloud-native/gpu-operator/latest/gpu-sharing.html) | GPU governance | MIG, MPS, time slicing | Production mechanisms; hardware-specific | Components/driver terms vary | Supported NVIDIA hosts/K8s | Operator/device plugin/DRA | Sharing is not universal isolation |
| [AMD partitioning](https://rocm.docs.amd.com/projects/install-on-linux/en/latest/reference/system-requirements.html) | GPU governance | Compute/memory partitions, SR-IOV | Hardware/driver-specific; U | Component/driver terms vary | Supported Instinct Linux hosts | ROCm/virtualization tooling | Do not generalize to consumer GPUs |
| [journald](https://www.freedesktop.org/software/systemd/man/latest/journalctl.html), [auditd](https://github.com/linux-audit/audit-userspace) | Evidence | Structured events/kernel audit | Mature; U | LGPL / GPL/LGPL | Linux | Journal JSON/cursors, audit records | Attribute actions below shell |
| [Tetragon](https://tetragon.io/docs/), [bpftrace](https://github.com/bpftrace/bpftrace), [Falco](https://falco.org/docs/) | Runtime observation | eBPF tracing/security events | Established; U | Apache-2.0 principals; BPF portions vary | Linux/K8s | Events, tracing policies | Explain failures/observe bypass paths |
| [OpenTelemetry](https://opentelemetry.io/docs/collector/components/receiver/) | Telemetry | Common traces/logs/metrics | Established; receivers vary in stability | Apache-2.0 | Host/container/K8s | OTLP, collectors | Correlation, not an audit guarantee |
| [Teleport](https://goteleport.com/docs/reference/architecture/session-recording/), [tlog](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/8/html-single/recording_sessions/index) | Replay/access | Session recording/controlled access | Mature; U | Teleport commercial/source terms; tlog GPL-2.0 | Hosts/K8s | SSH/API/audit, PTY replay | Human inspection; PTY has blind spots |
| [Devbox](https://github.com/jetify-com/devbox), [Flox](https://github.com/flox/flox), [mise](https://mise.jdx.dev/dev-tools/mise-lock.html) | Provisioning | Nix environments / runtime manager | Active; U | Apache-2.0 / GPL-2.0 / MIT | Linux/macOS; backend-specific | Manifests, lockfiles, exec | Avoid repeated install guessing |
| [Dev Containers](https://containers.dev/), [DevPod](https://devpod.sh/docs/how-it-works/overview), [Coder](https://github.com/coder/coder) | Workspace provisioning | Repo environments/remote workspaces | Established; U | Spec CC-BY; CLI MIT; DevPod MPL; Coder AGPL/commercial | Local/VM/K8s/cloud | JSON config, CLI/provider/API | Substantial workspace prior art |
| [Temporal](https://docs.temporal.io/workflow-execution), [OPA](https://www.openpolicyagent.org/docs/management-decision-logs) | Durable work/policy | Workflow history / authorization decisions | Production; U | MIT / Apache-2.0 | Servers/containers/K8s | SDK/gRPC / HTTP/Rego | Durable waits, retries, policy evidence |
| [OpenSSH](https://man.openbsd.org/ssh-keygen), [step-ca](https://smallstep.com/docs/ssh/how-it-works/), [SPIRE](https://spiffe.io/docs/latest/spiffe/concepts/) | Identity | Certificates/workload identities | Mature; U | BSD-family / Apache-2.0 / Apache-2.0 | Hosts/VMs/K8s | SSH CA, OIDC enrollment, Workload API | Short-lived, attributable access |
| [MCP](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization), [A2A](https://a2a-protocol.org/latest/specification/) | Front door | Tools/context; agent task exchange | MCP 2026-07-28; A2A 1.0 documented | Specifications/SDK terms differ | Transport-independent services | JSON-RPC/HTTP; A2A also gRPC | Adapters, not host authorization policy |

## 3. Deep dives

### (a) Machine-readable state and control

**Fact.** systemd's D-Bus manager exposes units, jobs, runtime properties, and `StartTransientUnit`; privileged operations integrate with polkit. `busctl --json`, `journalctl -o json`, Varlink introspection, and tools such as `networkctl --json` provide structured access. This does **not** mean every systemctl command supports JSON. Varlink's public socket registry arrived in systemd 260; detect actual interfaces rather than assuming D-Bus parity. [D-Bus](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.systemd1.html), [busctl](https://www.freedesktop.org/software/systemd/man/latest/busctl.html), [Varlink](https://www.freedesktop.org/software/systemd/man/latest/varlinkctl.html).

**Fact.** osquery provides SQL inventory, not a general control plane. Cockpit bridges D-Bus/process/HTTP operations; its documented internal transport remains unstable, so it is not a generic stable host REST API. Talos provides API-only Kubernetes host management; Redfish manages supporting hardware outside the OS. [osquery](https://github.com/osquery/osquery), [Cockpit protocol](https://github.com/cockpit-project/cockpit/blob/main/doc/protocol.md), [Talos architecture source](https://github.com/siderolabs/talos/tree/main/api), [Redfish](https://redfish.dmtf.org/schemas/DSP0268_2026.1.html).

**Fact.** Admin MCP already exists: openSUSE's systemd server includes polkit/OAuth2 authorization; mvo5's server discovers Varlink interfaces; Desktop Commander manages shell sessions; the Kubernetes server calls native APIs. Reference MCP servers explicitly disclaim production readiness. [openSUSE](https://github.com/openSUSE/systemd-mcp), [Varlink adapter](https://github.com/mvo5/systemd-mcp), [reference security policy](https://github.com/modelcontextprotocol/servers/security).

**Assessment/proposal.** Normalize task-relevant state with stable IDs, timestamps, generation numbers, provenance, pagination, subscriptions, and actionable error codes. Avoid dumping dozens of unfiltered host tools into model context. Keep host administration distinct from root inside a workspace.

### (b) Transactional change and fast branching

**Fact.** OSTree/bootc address bootable deployments; bootc's `/var` is shared across deployments. NixOS generations restore declared system configurations, not arbitrary database contents or process memory. Snapper/Btrfs and ZFS operate on filesystem state; ZFS clones are writable descendants of snapshots with explicit origin dependencies. sysext temporarily overlays `/usr` and `/opt`; it is not general package transaction rollback. RAUC coordinates boot slots with explicit success/failure confirmation. [bootc state](https://bootc.dev/bootc/filesystem.html), [NixOS](https://nixos.org/manual/nixos/stable/), [ZFS clones](https://openzfs.github.io/openzfs-docs/Basic%20Concepts/Datasets/Snapshots%20and%20Clones.html), [sysext](https://www.freedesktop.org/software/systemd/man/latest/systemd-sysext.html), [RAUC](https://rauc.readthedocs.io/en/latest/using.html).

**Fact.** OverlayFS supplies cheap writable roots. CRIU saves process resources; GPU capture requires vendor-specific handling, with CUDA and AMDGPU integrations documented. Firecracker captures RAM/device state while disk-file management belongs to the integrator; network continuity is not guaranteed. Cloud Hypervisor also supplies snapshot/restore and migration facilities. [OverlayFS](https://kernel.org/doc/html/latest/filesystems/overlayfs.html), [CRIU GPU](https://criu.org/GPU_Checkpointing), [Firecracker](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md), [Cloud Hypervisor](https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md).

**Fact.** QEMU/libvirt already distinguish disk, memory and full-system snapshots; qcow2 backing chains and LVM thin snapshots provide additional CoW substrates. libvirt explicitly distinguishes crash consistency from application consistency. [QEMU](https://www.qemu.org/docs/master/system/images), [libvirt](https://libvirt.org/formatsnapshot.html), [LVM](https://man7.org/linux/man-pages/man7/lvmthin.7.html).

**Fact.** Morph claims sub-250-ms environment snapshot/branch/restore; not benchmarked here. Sprites checkpoints filesystems and explicitly does not preserve RAM across sleep. E2B supports memory persistence; Daytona distinguishes container cold snapshots from VM hot snapshots; Modal labels sandbox memory snapshots alpha. AgentFS stores files/state/tool history in SQLite and is beta. [Morph](https://cloud.morph.so/docs/developers), [Sprites](https://docs.sprites.dev/working-with-sprites/), [E2B](https://docs.e2b.dev/sandbox/persistence), [Daytona](https://www.daytona.io/docs/snapshots/), [Modal](https://modal.com/docs/guide/sandbox-snapshots), [AgentFS](https://github.com/tursodatabase/agentfs).

**Assessment/proposal.** Offer named checkpoint classes: filesystem, application-consistent, and full-memory. Report unsupported devices, excluded mounts, consistency level, restore compatibility, and external effects. Quiesce applications; freezing processes alone does not flush database buffers. Fork before experiments, promote reviewed artifacts afterward. Clones need fresh identities, credential leases, and network connections. Do not promise automatic merging of arbitrary binary state or rollback of remote side effects.

### (c) Parallel workspaces and resource governance

**Fact.** Worktrees separate checkouts, not ports, services, caches, or credentials. Containers/nspawn share a kernel; Kata adds hardware virtualization, while gVisor implements a userspace application kernel. Incus already manages containers/VMs through an asynchronous REST API. KubeVirt snapshots depend on CSI support and must not be equated with capturing guest RAM. [Git](https://git-scm.com/docs/git-worktree), [Kata](https://github.com/kata-containers/kata-containers/blob/main/docs/design/architecture/README.md), [gVisor](https://gvisor.dev/docs/), [Incus](https://linuxcontainers.org/incus/docs/main/rest-api/), [KubeVirt](https://kubevirt.io/user-guide/storage/snapshot_restore_api/).

**Fact.** cgroups v2 supplies CPU, memory, I/O and PID controls/accounting plus pressure signals. NVIDIA time slicing lacks memory/fault isolation; MIG provides hardware partitions on supported GPUs. DRA time slicing also offers no throughput guarantee. AMD documents compute/memory partitioning and SR-IOV for supported Instinct configurations, not arbitrary Radeon hardware. [cgroups](https://www.kernel.org/doc/html/latest/admin-guide/cgroup-v2.html), [NVIDIA](https://docs.nvidia.com/datacenter/cloud-native/gpu-operator/22.9.2/gpu-sharing.html), [DRA](https://dra-driver-nvidia-gpu.sigs.k8s.io/docs/guides/gpu-allocation/time-slicing/), [AMD matrix](https://rocm.docs.amd.com/projects/install-on-linux/en/latest/reference/system-requirements.html).

**Assessment/proposal.** Give each task its own identity, cgroup, writable root, network, port namespace and service dependencies. Share immutable caches with controlled writers. Use microVMs for hostile dependencies; offer a lighter trusted-workspace tier. Treat GPU access as an explicit lease; ordinary CPU/RAM cgroups do not provide universal VRAM quotas. Kubernetes execution requires node support, suitable storage, and sometimes `/dev/kvm`; an ordinary pod is not a booted VegetableOS machine.

### (d) Observability an agent can consume

**Fact.** journald exposes structured metadata and resumable cursors. auditd records configured kernel/application audit events; Tetragon observes/enforces selected kernel operations. OTel correlates telemetry, but receiver maturity varies: the current receiver matrix labels journald alpha. Teleport records PTY output and documents ways commands evade PTY visibility; enhanced BPF recording adds evidence. [journalctl](https://www.freedesktop.org/software/systemd/man/latest/journalctl.html), [auditd](https://github.com/linux-audit/audit-userspace), [Tetragon](https://tetragon.io/docs/concepts/enforcement/), [OTel matrix](https://opentelemetry.io/docs/collector/components/receiver/), [Teleport](https://goteleport.com/docs/reference/architecture/session-recording/).

**Assessment/proposal.** Join task, agent, approval, process, cgroup, command, filesystem diff, network destination, and trace IDs. Record argv, cwd, environment **references**, exit/signal/OOM reason, bounded stdout/stderr, and artifact hashes. Provide concise failure evidence before raw logs. Shell history is insufficient: subprocesses and direct SDK calls bypass it. An action ledger needs protected export, redaction, loss counters, and retention limits; neither tracing nor session replay automatically guarantees completeness or deterministic reproduction.

### (e) Provisioning and toolchains

**Fact.** Nix, Devbox and Flox declare environments; mise locks runtime versions and checksums but explicitly does not replace application lockfiles. Dev Containers standardizes environment configuration and lifecycle scripts; `initializeCommand` can run on the host. DevPod provisions across backends; Coder already supports agents alongside development workspaces. [Devbox](https://github.com/jetify-com/devbox), [Flox activation](https://github.com/flox/flox/blob/main/cli/flox/doc/flox-activate.md), [mise](https://mise.jdx.dev/dev-tools/mise-lock.html), [lifecycle hooks](https://github.com/devcontainers/spec/blob/main/docs/specs/devcontainerjson-reference.md), [DevPod](https://devpod.sh/docs/how-it-works/overview), [Coder](https://github.com/coder/coder).

**Assessment/proposal.** Detect repository manifests and obey existing package-manager pins. Run explicit noninteractive environment activation rather than relying on login-shell PATH. Report architecture, libc, compiler, GPU driver, network and credential requirements before setup. Prebuild by image/environment/application-lock hashes; use trusted binary caches, BuildKit and compiler caches. Preserve apt/dnf compatibility inside workspaces: requiring every project to become Nix-native adds friction. Treat setup scripts as executable untrusted input, including host-side hooks.

### (f) Long-running supervision

**Fact.** systemd supplies restart policies, watchdogs, runtime limits, unit failure handling, and crash tooling. Temporal reconstructs workflow state from durable history; Activities carry retries, timeouts, and heartbeats. OPA records policy decisions with decision IDs. OpenShell already supplies declarative agent restrictions, credential mediation, and policy analysis. [systemd.service](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html), [Temporal execution](https://docs.temporal.io/tasks), [Activities](https://github.com/temporalio/documentation/blob/main/docs/evaluate/understanding-temporal.mdx), [OPA](https://www.openpolicyagent.org/docs/management-decision-logs), [OpenShell](https://github.com/NVIDIA/OpenShell).

**Fact.** Notifications need not be invented: ntfy accepts HTTP publications and supports actionable notifications. Delivery is a separate concern from the authorization decision. [ntfy API](https://docs.ntfy.sh/publish/).

**Assessment/proposal.** Separate process liveness from task progress. Persist leases, checkpoints, pending approvals, deadlines, retry counts, notification delivery, and artifact references. Bound wall time, CPU/RAM/disk, network egress, and model spend separately; model budgets need an inference gateway, not cgroups. Retrying a workflow does not make an external action idempotent. Human approval must bind the exact action digest, principal, resource versions, scope and expiry. Recovery must distinguish “failed” from “external outcome unknown.” Reuse systemd first; add a durable workflow engine only when cross-host, long-lived coordination warrants it.

### (g) Front door and identity

**Fact.** SSH certificates support principals, validity intervals and forced commands. SPIFFE/SPIRE supplies workload identities and short-lived X.509/JWT SVIDs. MCP's current HTTP authorization specification uses OAuth; authorization remains optional at the protocol level. The July 2026 MCP revision removed its initialization handshake/protocol sessions. A2A defines agent discovery, tasks, cancellation and streaming with multiple bindings. [OpenSSH](https://man.openbsd.org/ssh-keygen), [SPIFFE](https://spiffe.io/docs/latest/spiffe/concepts/), [MCP authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization), [MCP revision](https://blog.modelcontextprotocol.io/posts/2026-07-28/), [A2A](https://a2a-protocol.org/latest/specification/).

**Assessment/proposal.** Provide one versioned control API over a local socket and authenticated HTTPS, with CLI/JSON and MCP adapters. Keep SSH for existing coding agents and human recovery; map sessions to task identities. A2A belongs at delegation boundaries, not privileged disk administration. Record both agent identity and the human/organization authorizing it. Use audience-bound short-lived credentials, attenuated delegated capabilities, and revocation; never hand every workspace a host-admin token. Protect credential brokers from confused-deputy requests. Support protocol-version negotiation because existing clients retain older MCP behavior.

## 4. Gaps and pain points nobody solves uniformly

**Assessment; not a claim that no proprietary implementation exists.**

- **Honest recovery:** atomic capture across files, RAM, databases, devices, secrets and external effects remains conditional.
- **A shared task identity:** host supervision, tool authorization, inference spend and filesystem lineage usually have separate identifiers.
- **Parallel services:** isolated ports/databases plus efficient caches and reviewable promotion remain integration work.
- **Queryable causality:** logs rarely explain which approved intention produced a process, credential use, or external mutation.
- **Portable guarantees:** bare metal, containers and Kubernetes expose different checkpoint, device and enforcement capabilities.
- **Useful escalation:** “allow/deny” lacks enough evidence, uncertainty handling and recovery context for economical human review.
- **Headless recovery:** successful installation is easier than safe unattended upgrades, lost-credential recovery, and restoring network access.

## 5. Implications for VegetableOS

**Build on — proposal.** Use a maintained Linux distribution and systemd; evaluate bootc for host lifecycle, Btrfs or ZFS for workspace storage, and OCI-compatible execution. Compare Incus and OpenSandbox before writing a machine manager. Evaluate OpenShell as a reusable governance layer and competitor. Support repository-native provisioning through devcontainers/mise and optional Nix environments. Headless bootstrap is existing technology: CoreOS Installer supports disk installation and embedded Ignition/ISO/PXE configuration. [Installer](https://coreos.github.io/coreos-installer/).

**Avoid — proposal.** A new kernel, another universal package manager, unrestricted MCP-to-root bridging, mandatory Kubernetes, and an undifferentiated sandbox API. Avoid a fork of Daytona's frozen runtime under the assumption it tracks today's service. Do not label an OS image rollback a task rollback.

**Candidate unique angles — hypotheses to validate:**

1. **One recoverable task object:** identity, environment closure, storage branch, live processes, grants, budgets, approvals and evidence survive agent/client disconnects.
2. **Confidence-aware execution:** Vej probabilities estimate clearly defined action risks or route difficulty; deterministic policy owns the final grant. Use abstention, distribution-shift checks and observed outcomes to test calibration. Evaluate expected loss, intervention rate and recovery success—not just classifier accuracy. This research does not establish that Pea/Pepper/Pumpkin are calibrated for these OS decisions.
3. **Commit boundaries for external effects:** broad autonomy inside disposable branches; explicit, scoped release of artifacts and remote mutations. Surface unsupported compensation rather than pretending every action is reversible.
4. **Owned-hardware completeness:** installation, GPU leases, offline/local models, unattended operation, upgrade fallback and human recovery under the same API. A control-plane executor can run on Kubernetes without promising identical hardware guarantees.

### Ideal agent-facing interface sketch — proposed, not implemented

Expose a small set of task-scoped operations, with capability discovery instead of a giant tool catalog:

| Operation | Essential contract |
| --- | --- |
| `capabilities.get` | Executor, supported checkpoint classes, hardware, schema/protocol versions |
| `task.create` | Principal, immutable environment reference, isolation tier, mounts, resource/spend limits, lease |
| `task.inspect` | Current state and generation; observed time; actionable health evidence |
| `exec.start` | argv/cwd/environment references; timeout; idempotency key; asynchronous operation ID |
| `checkpoint.create`, `workspace.fork` | Consistency class, exclusions, lineage, restore compatibility |
| `change.plan`, `change.apply` | Actual diff/declared effects; action digest; resource preconditions; scoped approval |
| `task.events`, `task.artifacts` | Cursor-based evidence stream and bounded outputs/content hashes |
| `task.cancel`, `lease.renew` | Defined descendant cleanup, durable status, credential revocation |

For example, an execution request should express constraints directly:

```json
{
  "task_id": "task_42",
  "argv": ["uv", "run", "pytest"],
  "cwd": "/workspace",
  "environment_ref": "sha256:environment-digest",
  "expected_generation": 17,
  "idempotency_key": "task_42:test:1",
  "limits": {"wall_seconds": 120, "output_bytes": 262144},
  "credential_grants": [],
  "network_policy": "deny-egress"
}
```

The same backend must enforce constraints for shell, HTTP and MCP callers. Return operation IDs immediately and persist completion records; transport loss must not silently repeat commands. A checkpoint response must state exactly what it captured. Human approval authorizes that specific plan, never subsequent drift.

## 6. Sources

All links above are primary sources. Particularly useful entry points, with documentation/release evidence distinguished:

- **Host interfaces:** [systemd D-Bus](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.systemd1.html), [Varlink](https://www.freedesktop.org/software/systemd/man/latest/varlinkctl.html), [Cockpit protocol](https://github.com/cockpit-project/cockpit/blob/main/doc/protocol.md), [Talos source/API](https://github.com/siderolabs/talos), [Redfish specifications](https://redfish.dmtf.org/essentials).
- **Recovery:** [OSTree design](https://ostreedev.github.io/ostree/introduction/), [bootc filesystem](https://bootc.dev/bootc/filesystem.html), [Snapper](https://documentation.suse.com/sles/15-SP7/html/SLES-all/cha-snapper.html), [ZFS clones](https://openzfs.github.io/openzfs-docs/Basic%20Concepts/Datasets/Snapshots%20and%20Clones.html), [CRIU GPU](https://criu.org/GPU_Checkpointing), [Firecracker contract](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md).
- **Nearest agent prior art:** [OpenShell source](https://github.com/NVIDIA/OpenShell), [0.1.5 release](https://github.com/NVIDIA/OpenShell/releases/tag/v0.1.5), [OpenSandbox source](https://github.com/opensandbox-group/OpenSandbox), [releases](https://github.com/opensandbox-group/OpenSandbox/releases), [AgentFS beta/claims](https://github.com/tursodatabase/agentfs), [Daytona maintenance notice](https://github.com/daytonaio/daytona).
- **Execution/evidence:** [cgroups v2](https://www.kernel.org/doc/html/latest/admin-guide/cgroup-v2.html), [Incus REST](https://linuxcontainers.org/incus/docs/main/rest-api/), [Tetragon enforcement](https://tetragon.io/docs/concepts/enforcement/), [OTel receiver stability](https://opentelemetry.io/docs/collector/components/receiver/), [Temporal history](https://docs.temporal.io/tasks).
- **Provisioning/identity:** [devcontainer lifecycle](https://github.com/devcontainers/spec/blob/main/docs/specs/devcontainerjson-reference.md), [mise locking](https://mise.jdx.dev/dev-tools/mise-lock.html), [SPIFFE](https://spiffe.io/docs/latest/spiffe/concepts/), [MCP July revision](https://blog.modelcontextprotocol.io/posts/2026-07-28/), [MCP authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization), [A2A specification](https://a2a-protocol.org/latest/specification/).

**Unverified:** universal restoration latency, hardware/driver compatibility, cross-backend API parity, current Docker Sandboxes Linux feature parity, exact latest versions marked U, and AgentFS's README-linked license file. Public documentation establishes advertised capabilities, not their reliability under fault injection. No target-hardware validation was performed.
