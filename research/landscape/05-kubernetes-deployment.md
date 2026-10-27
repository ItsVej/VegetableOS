# 05 — VegetableOS inside Kubernetes: landscape and architecture

Status: landscape analysis, 2026-10-27. Stream: what it means for VegetableOS to "also run inside Kubernetes".

Legend: **[F]** fact cited to a source in section 6. **[I]** our inference or opinion. **[U]** unverified: a single secondary source, recalled from background knowledge, or sources disagree.

---

## 1. TL;DR

- **"An OS in a cluster" means four different things.** It can be (1) the **node OS** (Talos, Kairos, Flatcar), (2) a **guest OS** booted as a VM (KubeVirt), (3) a **userland image** run as a sandboxed pod (gVisor, Kata, Sysbox), or (4) a **control plane** that hands out workspaces (agent-sandbox, vcluster, Coder). Only (1) and (2) ship our kernel. In (3) we ship a rootfs and the cluster's runtime picks the kernel. [I]
- **kubernetes-sigs/agent-sandbox is now the default k8s API for agent workspaces.** v1.0.0 shipped 28 Aug 2026 and v1.0.8 on 22 Oct. Its CRDs are `Sandbox`, `SandboxTemplate`, `SandboxClaim` and `SandboxWarmPool` (`agents.x-k8s.io/v1beta1`). GKE's managed version went GA on 21 May 2026. Google claims it allocates 300 sandboxes per second per cluster, with 90% of allocations under 200 ms from a warm pool. [F] VegetableOS should conform to this API, not compete with it. [I]
- **Snapshotting memory and forking a running workspace is the unsolved part.** GKE Pod Snapshots needs gVisor and is GKE-only. Agent Substrate snapshots gVisor or Cloud Hypervisor actors and is pre-1.0. Upstream pod checkpoint/restore (KEP-5823) is only alpha-targeted for v1.37 or v1.38, and excludes volumes, GPUs and cross-node restore. [F] Disk-level fork through CSI `VolumeSnapshot` is the only portable primitive today. [I]
- **Isolation depends on the runtime class, not the OS image.** In-cluster options, weakest to strongest: userns pods (GA in k8s 1.36), Sysbox, gVisor, Kata/Cloud Hypervisor/Firecracker microVMs, KubeVirt full VMs, and Edera's Xen zones. [F/I] The microVM and VM tiers need `/dev/kvm`, which means bare-metal nodes or nested virtualization. gVisor and Sysbox do not. [F/I]
- **GPU support and strong isolation rarely coexist.** KubeVirt VFIO passthrough works, but the NVIDIA GPU Operator dedicates each node to one workload type. Kata GPU support exists mainly on the QEMU path. gVisor's nvproxy works but GPU checkpointing is buggy (issue #12600). [F] Firecracker is not a GPU option. [U]
- **Recommendation: build one image with three outputs and a shared workspace contract.** VegetableOS is an immutable, OCI-built image. From it we produce (a) a bare-metal install image, which can optionally join a cluster as a node, (b) a KubeVirt `containerDisk` for full-fidelity in-cluster VMs, and (c) a **workspace rootfs** OCI image run under agent-sandbox with gVisor or Kata. [I]
- **Do not embed a kube-apiserver in VegetableOS (option C).** Instead, expose a local workspace API that mirrors the agent-sandbox semantics (template, claim, warm pool, suspend). Agent Substrate's design shows that even Google routes high-rate agent traffic around the k8s control plane. [F/I]
- **Egress control is the clearest place for Vej's products.** Standard NetworkPolicy only covers L3/L4. FQDN and L7 rules need Cilium. Nothing standard decides per tool call whether an agent may reach a given host with a given credential. That is exactly a calibrated gate. [I]

---

## 2. Landscape table

| Name | Category | What it is | Status / last release | License | Isolation | k8s integration | Persistence / snapshots | Agent relevance |
|---|---|---|---|---|---|---|---|---|
| **agent-sandbox** (kubernetes-sigs) | Workspace API | CRDs for singleton, stateful, isolated agent pods, with warm pools | v1.0.8 on 22 Oct 2026; v1.0.0 on 28 Aug 2026 [F] | Apache-2.0 [F] | Delegated to RuntimeClass (gVisor or Kata) [F] | Native CRDs and controller; Python, Go and TS SDKs; MCP; sandbox-router [F] | `volumeClaimTemplates` (immutable since v0.5.3); suspend/resume; restore-latency metrics; GKE Pod Snapshot hooks [F] | **Very high.** This is the API to target |
| **GKE Agent Sandbox + Pod Snapshots** | Managed service | Google's managed agent-sandbox with gVisor and snapshots | GA 21 May 2026; Pod Snapshots GA May 2026 [F/U] | Proprietary service | gVisor by default; Kata pluggable [F] | GKE | Whole-pod memory snapshots, gVisor only; no E2; multi-GPU only on L4 [F/U] | High as a reference design; the lock-in is a risk |
| **Agent Substrate** | Actor runtime | Maps many stateful "actors" onto few workers and hibernates them through snapshots | Pre-1.0, no releases [F] | Apache-2.0 [F] | gVisor or Cloud Hypervisor microVM; no plain runc [F] | Runs on k8s with its own minimal control plane [F] | RAM and filesystem snapshots; claims <400 ms resume and >1,500 activations/s [F] | High. Best fit for idle, long-running agents |
| **KubeVirt** | VM-in-k8s | VMs as pods (libvirt/QEMU) | v1.9.0 on 30 Jul 2026; v1.8 on 24 Mar [F] | Apache-2.0 | Full hardware VM | CRDs: VM, VMI, pools, snapshots, clones, instancetypes | `VirtualMachineSnapshot` (disk, guest-agent freeze), clone, CBT incremental backup (1.8) [F]; memory snapshots [U: not found] | High for shipping the real VegetableOS kernel in-cluster |
| **CDI / containerDisk** | VM image delivery | Import or clone disks into PVCs; containerDisk boots from an OCI image | Ships with KubeVirt | Apache-2.0 | n/a | DataVolume CRD | containerDisk is ephemeral; DataVolume is persistent. One vendor measured ~50 s first boot for containerDisk vs 3–4 min for a DataVolume clone [F/U] | High. This is how a VegetableOS image gets distributed in-cluster |
| **Harvester / SUSE Virtualization** | HCI on KubeVirt | Bare-metal HCI built on KubeVirt and Longhorn | 1.8.0 Apr 2026; 1.9.0 16 Sep 2026 [F/U] | Apache-2.0 | VM | It is a k8s cluster | Longhorn snapshots and backups | Medium. Reference for "bare-metal OS that is a k8s cluster" |
| **Kata Containers** | microVM runtime | OCI pods inside lightweight VMs; QEMU, Cloud Hypervisor, Firecracker or Dragonball backends | 4.3.1 on 21 Oct 2026; 4.0 made runtime-rs the default [F] | Apache-2.0 | Hardware VM per pod | RuntimeClass via kata-deploy | Normal PVCs; no first-class memory snapshot [I] | High. Strong in-cluster isolation without managing VMs |
| **gVisor (runsc)** | User-space kernel | Intercepts syscalls with a Go "Sentry" | Active; dated releases such as release-20260126.0 [F] | Apache-2.0 | Syscall boundary, no `/dev/kvm` needed | RuntimeClass | `runsc checkpoint/restore`; app-triggered checkpoints (Jun 2026); GPU C/R via cuda-checkpoint is buggy under nvproxy [F] | High. Cheapest strong-ish isolation and the best snapshot story |
| **Firecracker / firecracker-containerd / Kata-fc** | microVM VMM | Minimal VMM behind AWS Lambda and Fargate | Firecracker 1.15.x (CVE fix in 1.15.1) [U]; firecracker-containerd not archived [F] | Apache-2.0 | Hardware VM, minimal device model | Through Kata-fc or firecracker-containerd; awkward with block devices | Mature VM snapshot/restore | Medium. Better outside k8s, on the bare-metal VegetableOS host |
| **Flintlock** (liquidmetal) | microVM manager | gRPC service for Firecracker or CH microVMs on a host | Not archived; README shows v0.16.x; activity unclear [F/U] | MPL-2.0 [U] | Hardware VM | CAPI provider (CAPMVM) | n/a | Low. Low activity |
| **Cloud Hypervisor** | microVM VMM | Rust VMM with VFIO, hotplug and live migration | v54 on 14 Oct 2026; v53 added an offloaded snapshot/restore daemon [F] | Apache-2.0 / BSD-3 | Hardware VM | Through Kata, Edera-KVM or Agent Substrate | Snapshot/restore (restores paused), live migration, VFIO migration [F] | **Very high** as the VMM for VegetableOS's own workspace layer |
| **Edera Protect / Krata** | Type-1 hypervisor | Xen-based "zones": one kernel per pod | Protect 1.0 Mar 2025; KVM backend early access 2026 [F] | Proprietary (Protect); Krata open [F] | Xen PV/HVM; KVM via CH in EA [F] | RuntimeClass `edera` [F] | Not documented [U] | Medium. Strongest isolation, but it means a vendor and a host-level hypervisor |
| **Sysbox** | System container runtime | Rootless "VM-like" containers that run systemd, Docker and k8s inside | v0.7.1 on 31 Jul 2026; containerd 2.0.5+ or CRI-O; k8s 1.33–1.35 [F] | Apache-2.0 | userns plus syscall trapping; below gVisor and VMs [F] | RuntimeClass `sysbox-runc` [F] | Normal PVCs | High for "full OS userland in a pod" without KVM. Coder uses it for Docker-in-workspace [F] |
| **systemd-in-pod (plain)** | Pattern | systemd as PID 1 in a pod (cgroup v2, tmpfs `/run`, SIGRTMIN+3) | Pattern | n/a | Same as runtime; usually needs privileges without Sysbox [I] | Plain pod | PVC | Medium. Fragile; prefer Sysbox or VM |
| **userns pods** | k8s primitive | `hostUsers: false` | GA in k8s 1.36 (22 Apr 2026) [F] | Apache-2.0 | Shared kernel, unprivileged root | Native | n/a | Baseline hardening for any pod tier |
| **vcluster** | Virtual clusters | Tenant k8s control planes inside a host cluster; private nodes since v0.27 | v0.36 on 21 Jul 2026 [F] | Apache-2.0 core; commercial platform | Control-plane isolation; workloads use the host runtime | Native | n/a | Medium. Gives each agent fleet its own API, not runtime isolation |
| **Talos Linux** | Node OS | API-driven immutable k8s OS; runs in Docker (`talosctl cluster create`) | 1.13.x (1.13.8 Aug 2026); 1.14 announced at TalosCon; Talos Hypervisor alpha Oct 2026, GA planned Dec [F/U] | MPL-2.0 [F] | Host OS | Is the node | n/a | **High as a precedent for option A**; the new hypervisor overlaps VegetableOS |
| **Kairos** | Node OS factory | Turns any distro into an immutable, A/B-updated, k8s-ready OS from OCI images | v4.0.0 on 27 Feb 2026 (Hadron base) [F] | Apache-2.0 | Host OS | k3s/k0s built in; runs as a VM in-cluster | A/B images | **High.** Closest build model for "one OCI artifact, many targets" |
| **OpenShift sandboxed containers** | Enterprise Kata | Kata on OpenShift; "peer pods" launch cloud VMs so no nested virt is needed | 1.12 docs current [F] | Commercial (Kata upstream) | VM | RuntimeClass | Normal PVCs | Medium. Peer pods are the answer for "no `/dev/kvm` on the cloud" |
| **Coder** | Workspace platform | Terraform-provisioned workspaces (pod, VM or Docker); Tasks, Agents beta, Agent Firewall | Coder Agents beta May 2026 [F] | AGPL-3.0 core [U] | Template-defined; Agent Firewall is nsjail or landjail [F] | Pods via Terraform | PVC per workspace | High as a competitor and integrator. Its network allow-listing matches our egress thesis |
| **Eclipse Che / DevWorkspace** | Workspace platform | DevWorkspace CRD; Operator 1.0 adds per-workspace NetworkPolicy; agentic terminal workspaces | 7.124.x (2026) [F] | EPL-2.0 | Pod | Native CRD | PVC per user/workspace | Medium |
| **DevPod** (Loft) | Client-side devenvs | devcontainer.json on any provider, including k8s | 0.6.15 (2025); 2026 activity unclear [U] | MPL-2.0 [U] | Provider-defined | k8s provider | PVC | Low to medium. devcontainer.json is the useful part |
| **Kubeflow Workspaces (Notebooks v2)** | Notebook workspaces | CRD-driven workspace redesign | Beta / 2.0-alpha.3; not for production [F] | Apache-2.0 | Pod | Native | PVC | Low. Shows the PVC-per-workspace pattern |
| **Cilium** | CNI / policy | eBPF CNI with `toFQDNs`, L7 HTTP policy and egress gateway | 1.20.x (Aug 2026) [F/U] | Apache-2.0 | Network | CNI | n/a | **High.** The practical layer for agent egress control |
| **KEP-5823 Pod C/R** | k8s primitive | `CheckpointPod` / `RestorePod` CRI calls; `PodCheckpoint` object | Alpha target v1.37 or v1.38 (sources differ) [F] | Apache-2.0 | n/a | Native, future | Excludes volumes, GPUs and cross-node restore in alpha [F] | High long-term; not usable yet |

---

## 3. Deep dives

### 3.1 kubernetes-sigs/agent-sandbox and GKE Agent Sandbox

**Facts.** agent-sandbox is a SIG Apps project. The core `Sandbox` resource is a singleton, stateful pod with a stable identity. Extensions add `SandboxTemplate`, `SandboxClaim`, which takes a pod from a warm pool, and `SandboxWarmPool`. The API group is `agents.x-k8s.io/v1beta1` [F: GitHub README]. Isolation comes from the RuntimeClass, either gVisor or Kata.

Releases are moving quickly:
- v1.0.0 on 28 Aug 2026.
- v1.0.4 added lifecycle Events and SDK expiration.
- v1.0.5 added an OpenAI Agents SDK integration and deterministic claim adoption.
- v1.0.6 added a multi-cluster warm-pool planner.
- v1.0.7 added `sandboxd` bearer-token auth. It also made warm pools respect scheduling gates such as Kueue.
- v1.0.8 added `failedPodPolicy: Recreate`, GKE Pod Snapshot primitives for RL, and a bounded MCP `execute_command` [F: releases].

The documented roadmap includes pausing with automatic resume on network activity and deep hibernation [F: README, docs]. GKE's GA version pairs it with:
- Pod Snapshots for suspend/resume "in seconds".
- Standby capacity buffers, which are suspended VMs acting as a cold pool that refills the warm pool.
- Default-deny NetworkPolicy.

Google claims 300 sandboxes per second per cluster, with p90 allocation at 200 ms [F: GKE blog]. The Ray docs show a default-deny-egress policy that allows only DNS [F].

**Inference.** This is the de facto k8s-native agent workspace API, and it already has SDKs that coding-agent frameworks use. The snapshot feature that makes it interesting for long-running agents is a GKE product, not part of upstream. VegetableOS should:
- ship a **SandboxTemplate-ready workspace image**;
- treat agent-sandbox as the in-cluster control plane;
- copy the Sandbox, Template, Claim and WarmPool shape in its own bare-metal API, so an agent SDK works against either target.

### 3.2 Agent Substrate

**Facts.** Agent Substrate is open source, Apache-2.0 and pre-1.0. It maps "actors" onto pools of gVisor or Cloud Hypervisor workers, and snapshots RAM plus filesystem when an actor goes idle. It claims resume in under 400 ms and more than 1,500 activations per second. It has its own components: `ateapi`, `atelet`, `atecontroller` and `atenet` [F: repo]. Google describes it as pairing Agent Sandbox's runtime with "a minimal control plane that bypasses some Kubernetes limitations" for "millions of sub-second tool calls" [F: GKE blog].

**Inference.** This is the strongest evidence for avoiding option C. Even within the k8s ecosystem, the hot path for agents (resume, route, snapshot) is moving out of the API server. Its runtime choice, gVisor or Cloud Hypervisor, is also the right pair for VegetableOS's own bare-metal workspace layer. Track it closely. It may become the open-source counterpart to GKE Pod Snapshots.

### 3.3 KubeVirt, CDI and containerDisk (plus Harvester)

**Facts.** KubeVirt released v1.8 on 24 Mar 2026. It added a hypervisor abstraction layer (KVM is still the default), PCIe NUMA awareness for AI/HPC, passt as a core network binding, ContainerPath volumes, and CBT incremental backup. v1.9 (30 Jul 2026) turned on all Beta feature gates by default [F]. Online `VirtualMachineSnapshot` coordinates with the QEMU guest agent [F: Red Hat docs]. A containerDisk boots a VM straight from an OCI image with a throwaway overlay. One vendor measured about 50 s first boot, compared with 3–4 min for a DataVolume clone [F/U: kMetal]. GPU passthrough and vGPU go through the NVIDIA GPU Operator's sandbox-workloads mode. Each GPU node serves exactly one of: containers, passthrough VMs, or vGPU VMs. VM nodes are assumed to be bare metal [F: NVIDIA docs]. Harvester 1.8 and 1.9 (2026) package KubeVirt and Longhorn as a bare-metal HCI [F/U].

**Inference.** This is the only in-cluster path where **the VegetableOS kernel, init, systemd units, eBPF and nested runtimes run unchanged**. It is the right target when a customer wants "VegetableOS as an agent machine, just hosted on our cluster". The costs are boot time in tens of seconds, a QEMU-sized footprint, a bare-metal or nested-virt requirement, and disk-only snapshots (we found no memory snapshot support). For fast fan-out, keep a `VirtualMachinePool` of running VMs, or stop VMs instead of deleting them. Clone with `VirtualMachineClone` or CSI snapshots.

### 3.4 Kata Containers and Cloud Hypervisor

**Facts.**
- Kata 4.x made the Rust runtime (runtime-rs) the default and added Dragonball [F].
- 4.2 (15 Sep 2026) moved to Ubuntu 26.04 rootfs and added GPU images with dcgm-exporter.
- 4.3.0 (20 Oct 2026) bumped Cloud Hypervisor to v53 and fixed two security issues: an annotation allowlist issue (CVSS 7.9) and Dragonball guest-to-host memory access (CVSS 6.4) [F].
- NVIDIA's confidential-containers stack runs Kata with H100 and B200 passthrough on the QEMU path [F/U].
- Talos 1.14 extensions add kata-qemu and kata SEV-SNP [F/U].
- Cloud Hypervisor v53 (Jul 2026) added an offloaded snapshot/restore daemon and same-host VFIO migration. v54 (Oct 2026) added VFIO live migration and migration cancellation [F].

**Inference.** Kata gives you a hardware VM boundary while staying an ordinary pod with the normal PVC, Service and NetworkPolicy semantics. The catch for VegetableOS is that **Kata boots its own guest kernel and agent, not ours**. "VegetableOS in Kata" therefore means the VegetableOS *userland* inside a Kata VM. That is acceptable if the workspace contract lives in userland. The Dragonball CVE is a reminder that the VMM is attack surface too.

### 3.5 gVisor

**Facts.** gVisor supports `runsc checkpoint/restore`, and GPU checkpointing via cuda-checkpoint. An open issue (#12600, Feb 2026) reports GPU C/R failing under nvproxy on an L4. A June 2026 commit added application-triggered checkpoints through `/proc/gvisor` [F]. GKE Pod Snapshots are built on gVisor [F].

**Inference.** gVisor needs no `/dev/kvm`, starts as fast as a container, and has the most production-proven memory snapshotting. That makes it the right **default** in-cluster tier for agent-sandbox. Its weaknesses for an "agent OS":
- syscall compatibility gaps;
- no nested Docker without hacks;
- no systemd-as-PID-1 fidelity;
- performance overhead on I/O-heavy builds.

### 3.6 Sysbox and systemd-in-pod

**Facts.** Sysbox v0.7.0 and v0.7.1 (Jun and Jul 2026) support containerd 2.0.5+ with Kubernetes user namespaces, Ubuntu 24.04 on kernel 6.8+, and k8s 1.33–1.35 [F]. Docker owns it, and Sysbox Enterprise was folded into Docker Desktop [F]. The k3s project notes it historically supported CRI-O only [F]. Its isolation is below gVisor and VMs [F]. Coder documents it for Docker-in-workspace [F]. User namespaces went GA in k8s 1.36 [F].

**Inference.** Sysbox is the cheapest way to run a **VegetableOS userland with real systemd and Docker inside a pod** on clusters without KVM. Coding agents expect `docker build`, `systemctl` and long-lived services, so that fidelity matters. Treat it as the "compat" tier, not a security tier. Its slow release cadence and single-vendor stewardship (Docker) are a risk.

### 3.7 Node-OS precedents: Talos, Kairos, Harvester

**Facts.** Kairos v4.0 (Feb 2026) builds immutable, A/B-updated OSes from OCI images with kairos-init and Factory, now on the "Hadron" base [F]. Talos 1.13.x is current. Sidero Labs announced a native **Talos Hypervisor**, which schedules VMs and containers without k8s, with an alpha at TalosCon (15–16 Oct 2026), GA planned for December, plus the Talos Director VMware-alternative product. The same announcement said Yardi is acquiring Sidero [F/U]. Talos runs in Docker for local clusters (`talosctl cluster create`) [I: background knowledge].

**Inference.** The "immutable, API-driven bare-metal OS that is a k8s node and also hosts VMs" category is being taken. Talos is about to cover it directly, and Harvester covers the HCI side. VegetableOS should not try to be "a better k8s node OS". It should take the Kairos build model (one OCI source, many artifacts) and **differentiate above the node**: the workspace contract, agent identity, gating, and snapshot/fork UX.

### 3.8 Workspace platforms: Coder, Che, DevPod, Kubeflow

**Facts.**
- Coder provisions workspaces with Terraform onto pods, VMs or Docker.
- Coder Tasks runs headless agents.
- Coder Agents entered beta in May 2026.
- Agent Firewall (formerly Agent Boundaries) enforces network and tool allow-lists using nsjail or landjail [F].
- Che bundles DevWorkspace Operator 1.0, which has an optional per-workspace NetworkPolicy, and published an agentic terminal workspace pattern in July 2026 [F].
- Kubeflow Workspaces is in beta and not ready for production [F].

**Inference.** All of these use the **PVC-per-workspace** model, and they compete on control planes, not OS. The opportunity for VegetableOS is to be the **image and runtime these platforms provision**: a Coder template, a Che devfile image, a SandboxTemplate. Coder's Agent Firewall confirms there is demand for per-agent egress policy, and it is where a Vej gate could slot in.

### 3.9 Persistence, fork and egress primitives

**Facts.**
- CSI `VolumeSnapshot` is GA (since k8s 1.20) [I: background knowledge].
- agent-sandbox's `volumeClaimTemplates` give each sandbox its own PVC [F].
- KubeVirt clones and snapshots VMs at disk level [F].
- KEP-5823 (pod C/R) is alpha-only in a future release, with volumes and devices out of scope [F].
- containerd is deprecating the implicit restore-via-CreateContainer path [F].
- Cilium offers `toFQDNs` and L7 HTTP rules beyond L3/L4 NetworkPolicy. 1.19 added multi-level DNS wildcards [F/U].

**Inference.** The portable "checkpoint and fork an agent" recipe today is:
1. Quiesce the workspace (agent-side flush, or `fsfreeze` through the guest agent).
2. Take a `VolumeSnapshot`.
3. Create a new Sandbox whose PVC is sourced from that snapshot.
4. Re-hydrate process state from the agent's own durable log, not from RAM.

**VegetableOS should make step 4 a first-class OS feature**: an append-only session journal plus restartable services. Then disk snapshots are enough everywhere, and memory snapshots become an optimisation. Use Cloud Hypervisor or gVisor C/R on bare metal, and GKE Pod Snapshots or Agent Substrate in-cluster.

---

## 4. Gaps (opportunities)

1. **No portable memory-plus-disk fork.** GKE Pod Snapshots is proprietary. Agent Substrate is pre-1.0. KEP-5823 excludes volumes, GPUs and cross-node restore. Nobody offers a vendor-neutral "fork this running agent onto another node". [F/I]
2. **GPU, strong isolation and snapshots together do not work.** GPU nodes are single-workload-type, and GPU C/R under gVisor is broken. Kata GPU is QEMU-centric. [F/I]
3. **No standard "agent workspace image" spec.** devcontainer.json, Che devfiles, Coder templates and SandboxTemplates all describe containers, not agent-OS contracts. Those contracts cover the tool inventory, the MCP endpoint, the session journal, the credential broker and health/idle signals. [I]
4. **Egress policy is not aware of agent intent.** NetworkPolicy works at L3/L4, Cilium at FQDN/L7, and Coder Firewall uses allow-lists. Nothing attaches a *decision* (allow, deny, escalate to a human) with a confidence to each request. That is Vej's product thesis. [I]
5. **Nested virtualization on managed clouds.** The microVM and VM tiers need bare metal, nested virt, or peer pods (OpenShift). A VegetableOS story that *requires* KVM in-cluster cuts out much of the market. [F/I]
6. **systemd and Docker fidelity in pods** is only solved by Sysbox, which has weaker isolation and one vendor, or by full VMs, which are slow and heavy. [F/I]
7. **Idle cost for long-running agents.** Warm pools burn money. Hibernation exists only in GKE and in pre-1.0 projects. [F/I]

---

## 5. Architecture options

### Option A: VegetableOS is a bare-metal host that can also be a k8s node

The host runs VegetableOS's own workspace daemon, with microVMs via Cloud Hypervisor and gVisor for light sandboxes. Optionally it joins a cluster: k3s or kubelet installed as a system extension, Kata and gVisor RuntimeClasses preinstalled, and an agent-sandbox controller on the cluster side.

- **Pros.** Strongest isolation, because we own the hypervisor tier. GPU passthrough via VFIO works on our terms. Memory snapshots work through Cloud Hypervisor or runsc. No nested virt. One supply chain. [I]
- **Cons.** We compete with Talos, Kairos and Harvester on node lifecycle. Running two schedulers (local daemon plus kubelet) on one box needs clear resource partitioning. Customers with existing managed clusters (EKS, GKE, AKS) cannot use this mode at all. [I]

### Option B: VegetableOS image runs inside an existing cluster

- **B1. KubeVirt VM (containerDisk or DataVolume).** Full fidelity: our kernel and init. Strong isolation and VFIO GPU. Boots in tens of seconds. Needs bare-metal or nested-virt nodes. Disk-level snapshots only. [F/I]
- **B2. microVM pod (Kata with Cloud Hypervisor, QEMU or Firecracker).** Our userland on Kata's kernel. VM boundary, roughly sub-second to ~1 s start [U]. Needs KVM. Normal pod semantics. [F/I]
- **B3. gVisor pod.** Our userland, no KVM needed, fastest start, best snapshots (on GKE). Weaker systemd and Docker fidelity. [F/I]
- **B4. Sysbox system container.** Our userland with real systemd and Docker, no KVM. Weakest isolation of these. [F/I]

All four can sit behind **agent-sandbox `SandboxTemplate`s** chosen by RuntimeClass, except B1, which needs a small adapter from Sandbox to VirtualMachine. That adapter does not exist upstream. [I]

### Option C: VegetableOS embeds a k8s-compatible API for workspaces

Run kube-apiserver, k3s or a kcp-style API inside VegetableOS so local workspaces are CRDs.

- **Pros.** kubectl and GitOps familiarity; the agent-sandbox SDKs work against a single box.
- **Cons.** etcd/API-server overhead and operational weight on every host. Watch and reconcile latency is wrong for sub-second tool calls; Agent Substrate exists *because* of this. We would also inherit k8s RBAC, which knows nothing about agents. [F/I]

### Recommendation: one source image, three outputs, one contract (A + B, with C only as an API shape)

1. **Build.** Define VegetableOS as an immutable OCI image, built Kairos/bootc-style. The pipeline emits:
   - **(i)** a bare-metal installer or disk image;
   - **(ii)** a KubeVirt `containerDisk` and qcow2 with the same kernel and userland;
   - **(iii)** a slim **workspace rootfs** OCI image without kernel or bootloader, for Kata, gVisor and Sysbox. [I]
2. **Put the workspace contract in userland, not the kernel.** It covers the agent supervisor, session journal, MCP and tool endpoints, credential broker client, idle and health signals, and the egress proxy hook. The contract must behave identically in all three outputs. Kernel-dependent features (eBPF tracing, nested KVM) degrade gracefully and advertise themselves as capabilities. [I]
3. **Bare metal (primary, option A without making k8s mandatory).** The local workspace daemon uses Cloud Hypervisor for strong and GPU workspaces and gVisor for light ones. Its local API copies the **agent-sandbox resource model** (Template, Claim, WarmPool, suspend/resume) over gRPC/HTTP, with no etcd. Joining a cluster is an optional system extension that ships Kata and gVisor RuntimeClasses. [I]
4. **In-cluster (secondary, option B).** Ship Helm/kustomize bundles of `SandboxTemplate`s at three tiers:
   - **"secure"**: gVisor, the default. Works on any cluster, including managed ones.
   - **"vm"**: Kata with Cloud Hypervisor, on KVM-capable nodes.
   - **"compat"**: Sysbox, for Docker- and systemd-heavy coding workspaces.

   Offer **KubeVirt VMs as the "full VegetableOS" tier** for customers who want our kernel or GPU passthrough, using a thin Sandbox-to-VirtualMachine adapter that we write and could upstream. [I]
5. **Persistence.** Give each workspace a PVC via `volumeClaimTemplates`. Checkpoint and fork through CSI `VolumeSnapshot` plus the session journal. Treat memory snapshots as an optional accelerator per backend: Cloud Hypervisor or runsc on bare metal, GKE Pod Snapshots or Agent Substrate in-cluster, KEP-5823 later. [I]
6. **Egress.** Default-deny NetworkPolicy, plus a Cilium FQDN/L7 profile where Cilium is available. Every workspace routes egress through a VegetableOS proxy that calls Vej's calibrated gate (Pea/Pepper) per request to allow, deny or escalate. On bare metal, the same proxy runs in the host network namespace. This is the differentiator that carries across both targets. [I]

**Trade-off summary [I]:**

| Tier | Isolation | Start (warm / cold) | Nested virt? | GPU | Persistence / snapshot | Operability |
|---|---|---|---|---|---|---|
| Bare-metal CH microVM | High | ~100s of ms from snapshot [U] / ~1 s | No (we are the host) | VFIO, good | Disk + memory (CH) | We own it all |
| In-cluster gVisor | Medium-high | ~200 ms from warm pool (GKE claim) [F] / seconds | No | nvproxy, partial | PVC + VolumeSnapshot; memory on GKE only | Easiest; works on managed k8s |
| In-cluster Kata-CH | High | ~1 s [U] | Yes (KVM) | QEMU path best | PVC + VolumeSnapshot | Moderate |
| In-cluster Sysbox | Medium-low | Container-fast | No | Device plugin, native | PVC | Moderate; vendor risk |
| In-cluster KubeVirt | High | VM pool warm / ~50 s cold [U] | Yes | VFIO via GPU Operator (whole node) | VM snapshot/clone (disk) | Heaviest; best fidelity |

**What we explicitly do not build [I]:** a node-lifecycle OS that competes with Talos, an embedded kube-apiserver, or a new workspace CRD that competes with agent-sandbox.

---

## 6. Sources

- agent-sandbox repo: https://github.com/kubernetes-sigs/agent-sandbox
- agent-sandbox releases (v0.5.6 → v1.0.8): https://github.com/kubernetes-sigs/agent-sandbox/releases
- agent-sandbox docs: https://agent-sandbox.sigs.k8s.io/docs/
- k8s blog, "Running Agents on Kubernetes with Agent Sandbox" (2026-03-20): https://kubernetes.io/blog/2026/03/20/running-agents-on-kubernetes-with-agent-sandbox
- v0.5.3 notes (volumeClaimTemplates immutable): https://newreleases.io/project/github/kubernetes-sigs/agent-sandbox/release/v0.5.3
- GKE blog, Agent Sandbox GA and Agent Substrate (2026-05-21): https://cloud.google.com/blog/products/containers-kubernetes/bringing-you-agent-sandbox-on-gke-and-agent-substrate
- GKE Agent Sandbox how-to: https://docs.cloud.google.com/kubernetes-engine/docs/how-to/agent-sandbox
- InfoQ, GKE Pod Snapshots benchmarks (Sep 2026): https://infoq.com/news/2026/09/gke-pod-snapshots-benchmarks
- Ray + Agent Sandbox (egress default-deny example): https://docs.ray.io/en/master/cluster/kubernetes/examples/rayjob-agent-sandbox.html
- Agent Substrate: https://github.com/agent-substrate/substrate
- KubeVirt blog index (v1.8, v1.9): https://kubevirt.io/blogs/
- KubeVirt v1.8 announcement: https://kubevirt.io/2026/KubeVirt-v1-8-release.html
- KubeVirt v1.9 beta gates on by default: https://kubevirt.io/2026/Beta-Features-On-By-Default-In-v1-9.html
- KubeVirt v1.7.0 changelog: https://kubevirt.io/2025/changelog-v1.7.0.html
- kMetal VM images (containerDisk boot time, vendor): https://kmetal.clastix.io/docs/admin-guide/configuration/vm-images/
- OpenShift Virtualization backup/restore (online snapshots): https://docs.redhat.com/en/documentation/openshift_container_platform/4.21/html/virtualization/backup-and-restore
- NVIDIA GPU Operator with KubeVirt: https://docs.nvidia.com/datacenter/cloud-native/gpu-operator/23.3.1/gpu-operator-kubevirt.html
- NVIDIA confidential containers release notes (Kata GPU; review build): https://nvidia.github.io/cloud-native-docs/review/pr-518/confidential-containers/latest/release-notes.html
- Harvester 1.8 support matrix: https://www.suse.com/suse-harvester/support-matrix/all-supported-versions/harvester-v1-8-x/
- Harvester (1.9.0 date): https://en.wikipedia.org/wiki/Harvester_(HCI)
- Kata Containers releases: https://github.com/kata-containers/kata-containers/releases
- gVisor checkpoint/restore: https://gvisor.dev/docs/user_guide/checkpoint_restore/
- gVisor issue #12600 (GPU C/R under nvproxy): https://github.com/google/gvisor/issues/12600
- Cloud Hypervisor 53: https://www.phoronix.com/news/Cloud-Hypervisor-53
- Cloud Hypervisor 54: https://phoronix.com/news/Cloud-Hypervisor-54
- firecracker-containerd: https://github.com/firecracker-microvm/firecracker-containerd
- Flintlock: https://github.com/liquidmetal-dev/flintlock
- Edera zones: https://docs.edera.dev/technical-overview/concepts/zone/
- Edera KVM early access: https://docs.edera.dev/guides/install/kvm/
- Edera adds KVM support (TNS): https://thenewstack.io/edera-adds-kvm-support/
- Sysbox releases: https://github.com/nestybox/sysbox/releases
- k3s + Sysbox: https://docs.k3s.io/blog/2025/09/27/k3s-sysbox
- Coder Docker-in-workspaces: https://coder.com/docs/v2.37/admin/templates/extending-templates/docker-in-workspaces.md
- Coder Agents (May 2026): https://coder.com/blog/introducing-coder-agents
- Eclipse Che agentic workspaces (Jul 2026): https://che.eclipseprojects.io/2026/07/22/@rohan.kumar-beyond-human-ides-running-agentic-workspaces.html
- Eclipse Che 7.123.0: https://newreleases.io/project/github/eclipse-che/che/release/7.123.0
- Kubeflow Workspaces: https://www.kubeflow.org/docs/components/workspaces/overview/
- Kubeflow 26.03: https://blog.kubeflow.org/kubeflow-26.03-release/
- vCluster v0.36 changelog: https://loft.featurebase.app/changelog/vcluster-platform-v411-vcluster-v036-operating-tenant-clusters-at-scale
- vCluster private nodes: https://vcluster.com/blog/vcluster-v-027-private-nodes
- Talos 1.13.8: https://newreleases.io/project/github/siderolabs/talos/release/v1.13.8
- Talos extensions 1.14.0-beta.0 (kata): https://newreleases.io/project/github/siderolabs/extensions/release/v1.14.0-beta.0
- TalosCon 2026 recap: https://lucaberton.com/blog/taloscon-2026-amsterdam-day-1-recap/
- Talos Hypervisor timeline (secondary): https://borncity.com/news/talos-linux-hypervisor-und-scheduling-ab-dezember-2026/
- Yardi acquires Sidero (secondary): https://runtimewire.com/article/yardi-buys-sidero-labs-talos-linux-hypervisor
- Kairos v4.0.0: https://kairos.io/blog/2026/02/27/kairos-release-v4.0.0/
- OpenShift sandboxed containers 1.12 (peer pods): https://docs.redhat.com/en/documentation/openshift_sandboxed_containers/1.12/html/deploying_openshift_sandboxed_containers_on_aws/configure-osc-overview_aws-osc
- k8s 1.36 user namespaces GA: https://kubernetes.io/blog/2026/04/23/kubernetes-v1-36-userns-ga/
- k8s 1.36 overview (image volumes GA, DRA): https://cloudsmith.com/blog/kubernetes-1-36-what-you-need-to-know
- KEP-5823 Pod-level C/R: https://www.kubernetes.dev/resources/keps/5823/
- KEP-2008 Forensic checkpointing: https://www.kubernetes.dev/resources/keps/2008/
- LWKD (containerd restore deprecation, KEP-5823 milestone): https://buttondown.com/LastWeekInKubernetes/archive/lwkd-week-ending-august-16-2026/
- Cilium release feed: https://releasebot.io/updates/cilium
- Cilium DNS policies (1.19 wildcard): https://oneuptime.com/blog/post/2026-03-13-cilium-dns-network-policies/markdown
