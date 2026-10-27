# VegetableOS: technical architecture and defensibility

**Decision memo · 2026-10-27 · Sol research lens**

Recommend a bootable, headless appliance for **recoverable autonomous work with bounded external authority**. Adopt the OS, VM manager and enforcement mechanisms; build the task/effect contract and demonstrate that Vej scoring reduces human intervention at a measured error rate. The defensible asset would be outcome-labeled decision data, calibration across releases, and reliable execution/recovery semantics. An immutable image with MCP and a local model is readily copied.

All twelve landscape reports were read fully. Citations identify filenames and sections; **Added verification** marks primary-source checks made for this memo. Architecture, targets and kill criteria below are proposals, not measured results. Vej model capabilities are supplied context; their export formats, licensing and performance on these workloads remain unverified.

## 1. Resolve the disagreements before choosing an angle

**Models belong outside kernel enforcement.** [04-ai-native-agent-os-projects.md, §§5–6](../landscape/04-ai-native-agent-os-projects.md) proposes a semantic Ring 0 and arbitrary probability thresholds; [09-homelab-appliance-oses.md, §6](../landscape/09-homelab-appliance-oses.md) repeats this. Reject both prescriptions. A calibrated probability is neither deterministic authorization nor an adversarial guarantee. Prefer the separation in [08-security-and-governance.md, §§4.7, 6.2](../landscape/08-security-and-governance.md): rules bound authority; models triage uncertainty. **Added verification:** Anthropic reports 17% false negatives on 52 real overeager actions; adaptive research bypassed most of twelve evaluated defenses above 90% success. These are different datasets, not transferable VegetableOS failure rates. [Anthropic](https://www.anthropic.com/research/claude-code-auto-mode), [Nasr et al.](https://arxiv.org/abs/2510.09023).

**There is substantial competing functionality.** The “nobody does this” claims in [01-immutable-host-oses.md, §§4–5](../landscape/01-immutable-host-oses.md) and [12-big-vendor-moves.md, §§5–6](../landscape/12-big-vendor-moves.md) exceed their evidence. [06-agent-ergonomic-primitives.md, §§1–3](../landscape/06-agent-ergonomic-primitives.md) documents workspace, broker and snapshot precedents. [10-local-ai-gpu-stack.md, §3.3](../landscape/10-local-ai-gpu-stack.md) establishes Olares and Talos AI as direct competitors. **Added verification:** OpenShell already supports REST method/path rules and GraphQL operation inspection. L7 egress is not an unoccupied moat. [OpenShell security controls](https://docs.nvidia.com/openshell/latest/security/best-practices).

**Transactional updates do not require fixed A/B partitions.** Prefer [11-os-build-and-update-tooling.md, §§2–3](../landscape/11-os-build-and-update-tooling.md) over §1 of report 09: bootc retains deployments; it is not partition A/B. Automatic application-health fallback still requires integration. Report 11 also qualifies Kairos rollback by boot mode, contradicting broad appliance assurances. Avoid disputed latest-version and Olares-license claims: reports 04, 09 and 10 disagree; inspect pinned artifacts before redistribution.

**Recovery and portability need explicit limits.** Reject report 04's “zero-cost” snapshot per command. Disk, RAM, databases and external effects have different consistency boundaries; [06-agent-ergonomic-primitives.md, §3(b)](../landscape/06-agent-ergonomic-primitives.md) is the stronger account. Likewise, [05-kubernetes-deployment.md, §§1, 5](../landscape/05-kubernetes-deployment.md) distinguishes a node OS, guest VM and pod userland. A pod cannot boot our kernel or upgrade its host.

## 2. Four candidate unique angles

### A. Measured delegation with calibrated abstention — strongest potential moat

Turn owner authorization into a finite scope: repository, branch, permitted effects, budget, deadline and escalation rules. Inside that envelope, score specific questions such as “does this publication exceed the authorized change?” Measure intervention savings at fixed harmful-approval rates, by action family. Scores never authorize production administration or enlarge scope.

The technical advantage is a growing corpus joining trusted authorization, normalized actions, policy decisions and independently adjudicated outcomes. Durable advantage requires permission to retain useful labels and evaluations that survive changes in harness, engine and model precision. The UI, probability endpoint and threshold configuration are trivial to copy. [08-security-and-governance.md, §§5–6](../landscape/08-security-and-governance.md); [10-local-ai-gpu-stack.md, §§4–5](../landscape/10-local-ai-gpu-stack.md).

### B. Recoverable tasks with explicit external commit boundaries

A task owns identity, disk lineage, processes, grants, approvals and effects. Agents explore freely inside disposable workspaces; publishing an artifact or mutating a remote resource crosses a separate boundary. Restore local state without resurrecting consumed approvals, budgets or credentials. External effects receive receipts, compensation metadata or an explicit “outcome unknown.”

The hard engineering is crash consistency and reconciling remote effects after disconnects, not creating snapshots. A reliable, narrowly supported contract could differentiate; universal undo cannot. [03-agent-sandbox-platforms.md, §§3–5](../landscape/03-agent-sandbox-platforms.md); [06-agent-ergonomic-primitives.md, §§3(b), 3(f), 5](../landscape/06-agent-ergonomic-primitives.md).

### C. A qualified appliance from first boot to first completed task

Own a supported path from personalized media through claim, workspace creation, repository setup and recovery. Publish the exact hardware and firmware matrix. An owner should supervise from another computer without ever attaching a monitor after the documented boot prerequisite.

Installation and reverse connectivity already exist. The defensible work is accumulated failure qualification and an end-to-end readiness contract, although this is an operational advantage with a modest software moat. Do not equate forum enthusiasm with purchasing evidence. [02-bare-metal-provisioning.md, §§3.1–3.9, 5](../landscape/02-bare-metal-provisioning.md); [07-community-signal-and-pain.md, §§3–6](../landscape/07-community-signal-and-pain.md); [09-homelab-appliance-oses.md, §§3–4](../landscape/09-homelab-appliance-oses.md).

### D. Decision integrity across host and model updates

Version weights, tokenizer, preprocessing, label order, precision, engine, calibrator and policy thresholds together. Reserve decision-service capacity; shadow a candidate release, test calibration and restore the previous accepted bundle when necessary. Offline availability and bounded abstention behavior become observable properties.

This is stronger than “local inference preinstalled,” but only defensible if Vej preserves decision quality across real deployments. Generic serving, model routing and GPU packaging are copied upstream. [10-local-ai-gpu-stack.md, §§3.4–3.7, 4–5](../landscape/10-local-ai-gpu-stack.md); [11-os-build-and-update-tooling.md, §4](../landscape/11-os-build-and-update-tooling.md).

**Competitive copying pressure, by angle:** entries describe what competitors could readily supply; advantages above remain hypotheses.

| Angle | NVIDIA OpenShell | Talos / Cupar | Olares | bootc derivatives | agent-sandbox |
| --- | --- | --- | --- | --- | --- |
| A | Already owns enforcement/broker placement; can add scorer | Can add policy service | Can add approval app | Can package same scorer | Can attach decision webhook; lacks outcome corpus by itself |
| B | Can add checkpoints and receipts | Has host lifecycle; can extend VM tasks | Has storage/app lifecycle | Host rollback already present | Stateful workspaces/PVCs already present; external commit semantics remain integration |
| C | NemoClaw/distributor packaging threatens setup advantage | Strong enrollment/fleet rival | Strong appliance rival | Installer and rollback are upstream | Covers cluster readiness, not firmware/first boot |
| D | Existing inference routing is close | GPU/model lifecycle is close | Local model management is close | Can version bundles easily | Can roll serving pods; decision-quality tests remain separate |

**Choice:** prove A through B, delivered as C. Implement enough of D to keep measurements credible. None is presently a proven moat.

## 3. Recommended v0 reference architecture

One organization owns each physical host. Two concurrent tasks are enough initially. The host and owner plane are trusted; workspace code, dependencies, repository instructions and agent-generated explanations are untrusted. Physical compromise, malicious administrators and cross-organization tenancy are outside v0.

```mermaid
flowchart TB
  O["Owner: claim, approve, revoke"]
  A["Existing agents: MCP / SSH / HTTPS"]
  O --> F
  A --> F
  subgraph HOST["VegetableOS trusted host: Fedora bootc + systemd"]
    F["Authenticated front door\nTask API and workspace SSH router"]
    T["Task coordinator\nDurable state, scope, generations, budgets"]
    P["OPA policy pipeline\nDeny and bounded allow first; final grant"]
    V["Unprivileged Vej service\nProbability, abstention, bundle version"]
    H["Owner approval queue\nExact action digest and expiry"]
    R["Restricted launcher\nIncus / QEMU-KVM"]
    B["Effect and credential broker\nScoped Git adapter, inference budget"]
    N["Host network enforcement\nnftables + inspected proxy"]
    L["Protected effect ledger\nIntent, receipt, unknown, compensation"]
    S["Dedicated LVM-thin workspace pool\nSnapshots and artifact lineage"]
    U["Release controller\nSigned digests, drain, health, rollback"]
    F --> T
    T --> P
    P -->|"Residual bounded decisions"| V
    V -->|"Advisory score"| P
    P -->|"Escalate"| H
    O --> H
    H -->|"Single-use approval"| P
    P -->|"Launch grant"| R
    P -->|"Effect grant"| B
    R --> S
    T --> L
    B --> L
    B --> N
    U --> T
  end
  subgraph GUEST["Untrusted task VM"]
    W["Ubuntu workspace\nAgent, toolchains, browser, guest Docker"]
  end
  R --> W
  W -->|"Authenticated effect requests"| B
  W -->|"Only permitted network path"| N
  N --> X["Approved registries, model provider, Git service"]
  L --> E["Owner-controlled off-box audit destination"]
  K["Optional Kubernetes adapter\nagent-sandbox + RuntimeClass + PVC"] -.-> T
  T -.->|"Cluster executor replaces Incus"| K
```

### Base image, updates and claim

Use an official Fedora bootc base pinned by digest, its supported backend, systemd, SELinux and a thin VegetableOS package set. Build installer/raw and VM outputs; build workspace images separately. Ship one signed release manifest binding host, runtime, workspace, policy and decision bundles. Use bootc as the sole host updater. Stage, drain/checkpoint, reboot and bless only after networking, broker and task smoke tests pass. Integrate and fault-test boot fallback on the chosen firmware; do not assume bootc supplies application-health rollback. [11-os-build-and-update-tooling.md, §§3.1, 4–5](../landscape/11-os-build-and-update-tooling.md).

Verify authorized signing keys and digests at installation/update, independently of Secure Boot. Qualify the distro's signed firmware-to-kernel chain on the selected box; document any initial key-enrollment intervention. TPM identity, measured attestation and unattended disk unlock are separate optional qualifications, not consequences of signing an OCI manifest. [02-bare-metal-provisioning.md, §3.8](../landscape/02-bare-metal-provisioning.md).

Keep host state, workspace storage and model artifacts separately versioned. **Added verification:** `/var` survives deployment rollback; sysext/confext are currently unsupported on bootc-managed systems. Therefore bake host drivers/runtime into images and require backward-compatible state migrations. [bootc filesystem](https://bootc.dev/bootc/bootc-filesystem.7.html). Coordinate rollback with the release controller so an automatic updater cannot immediately undo it. [bootc rollback](https://bootc.dev/bootc/man/bootc-rollback.8.html).

Prepare media locally with networking, owner public key, pinned enrollment endpoint and short-lived single-use claim token. The live installer reports hardware and disk serials over outbound TLS. Install only to an owner-selected stable disk identity; ambiguity remains in discovery mode. Generate the device key on-device, bind it to the owner after proof of possession, consume the token and issue a device certificate. Place the claim link on the preparation computer. Retain direct LAN operation; mDNS assists discovery only. Wired x86 UEFI is the first supported profile; firmware boot order remains a prerequisite. [02-bare-metal-provisioning.md, §§3.1, 3.7–3.9](../landscape/02-bare-metal-provisioning.md).

### Workspace runtime and front door

Adopt **Incus with QEMU/KVM VMs** for the default boundary, rather than writing a Cloud Hypervisor scheduler. Ubuntu guests preserve ordinary apt/glibc tooling, guest Docker Compose and browser compatibility. Guest root has no host mounts, runtime socket, host-admin group or management credentials. Cache read-only templates; retain task workspaces for explicit leases, then destroy or promote selected artifacts. Incus unprivileged containers are a later trusted-workload tier, clearly advertising the shared kernel. GPU passthrough is a separately qualified tier, excluded from v0 memory restore.

**Added verification:** Incus warns against Btrfs VM pools and documents quota hazards. Choose a dedicated Incus-owned LVM-thin volume group, separate from host/control state, with data/metadata monitoring and admission reserves. [Incus Btrfs](https://linuxcontainers.org/incus/docs/main/reference/storage_btrfs/), [Incus LVM](https://linuxcontainers.org/incus/docs/main/reference/storage_lvm/). Never expose its administrative socket: upstream equates local socket access with full instance/device control. [Incus security](https://linuxcontainers.org/incus/docs/main/explanation/security/).

Expose one versioned task API over a local socket and authenticated HTTPS; CLI/JSON and MCP are adapters. SSH routes short-lived task principals to guest PTYs, preserving existing harnesses. Host administration uses a separate owner role and disabled-by-default recovery SSH. Responses include capabilities, task generation, async operation ID, event cursor and bounded output. No agent may change its own policy. [06-agent-ergonomic-primitives.md, §§3(a), 3(g), 5](../landscape/06-agent-ergonomic-primitives.md).

### Credential broker, egress and policy

Keep GitHub App/model-provider credentials in host-owned broker storage, never guest environment variables. Lease credentials by task and destination; use server-side scope and a dedicated development account wherever supported. Revoke on task stop. Scope Git publication to one repository/branch and expected base commit through a typed host adapter. Package installation runs with registry access and no publication authority. Cloud-model calls explicitly authorize sending task data to that provider and consume a broker-enforced budget.

Host nftables rules make the inspected proxy the only egress route, covering IPv4/IPv6 and blocking direct DNS, UDP/QUIC, metadata, BMC and LAN access except named infrastructure. Isolate task networks against peer spoofing. Reuse OpenShell's proxy/enforcement components where their external-to-workspace placement is supported; the first integration spike must prove this. An agent-controlled proxy inside a rooted guest is insufficient. Unsupported encrypted protocols receive no credentialed pass-through. Domain allowlists cannot constrain uploads to allowed services; v0 permits application mutations only through finite typed adapters, alongside explicitly metered inference requests. Validate resolved destinations and redirects at connection time. [08-security-and-governance.md, §§4.1–4.4](../landscape/08-security-and-governance.md).

Evaluate each brokered effect in this order:

1. Authenticate task/owner delegation; check scope, resource version, lease, budget and immutable policy. Deterministic deny wins. Production destruction and policy changes require owner authority regardless of score.
2. Permit preauthorized bounded operations directly. Shell exploration stays inside the VM; do not score every syscall or parse bash as an authorization language.
3. Score only residual actions within a previously delegated class. Supply bounded normalized fields, trusted scope and conservative provenance flags; exclude agent rationalizations and raw tool outputs. Strings remain potentially adversarial. Unknown semantics or missing provenance cause abstention.
4. Apply thresholds selected from held-out outcomes. Vej can request additional isolation, defer, or reduce prompts inside that envelope; it cannot mint privileges. Timeout/unavailable means pause the ambiguous effect, while deterministic local work can continue.
5. Revalidate and atomically consume a grant bound to action digest, target, payload, generation and expiry. Record the result and reject replay. Approval is never a permanent domain expansion.

Pea is the initial candidate; Pepper is optional after measured benefit, Pumpkin deferred. Use vLLM only if it supports the actual decision head, or validated llama.cpp exports; retain a compatible reference backend until equivalence is measured. No assumed millisecond latency. Version the entire scoring/calibration bundle and reserve CPU/RAM. [08-security-and-governance.md, §6.2](../landscape/08-security-and-governance.md); [10-local-ai-gpu-stack.md, §§3.6, 5](../landscape/10-local-ai-gpu-stack.md).

Define labels per action family, with adjudication rules; do not treat a generated JSON number as a harm probability. Log human overrides separately from verified outcomes: approval is not evidence of safety. Score only identified families, abstain on distribution shift, and preserve a held-out evaluation set across releases. A probability threshold without those controls is configuration theater.

### Effect log, undo and escalation

Persist task state and an append-only effect ledger outside workspace snapshots. Before external execution, durably record intent, request digest and idempotency key; afterward record the remote receipt. If acknowledgment is lost, reconcile against the service before retrying. Without remote idempotency/query support, report **outcome unknown** and require review. Exactly-once external execution is not promised.

Offer stopped-disk checkpoints first: stop services/VM, snapshot included disks, restore, issue fresh identity/grants and restart. Application-consistent and memory checkpoints are distinct later capabilities. External volumes are explicit exclusions. **Added verification:** Incus supports VM stateful snapshots but warns that snapshots share the source pool and custom volumes need separate backup. [Incus backups](https://linuxcontainers.org/incus/docs/main/howto/instances_backup/). Export protected backups separately. Undo lists local restoration, optional compensation and irreversible effects; it never rewinds spend or the authorization ledger.

Record policy/model versions, scores, approvals, artifact hashes, remote receipts and loss counters. Hash-chain and export records to an owner-controlled destination; local chaining alone cannot prevent privileged truncation. Guest telemetry is evidence, not proof of complete syscall attribution. eBPF observations do not retroactively prevent effects. Coarse “untrusted input consumed” flags are useful; universal taint tracking is not a v0 guarantee. [06-agent-ergonomic-primitives.md, §§3(d), 3(f)](../landscape/06-agent-ergonomic-primitives.md); [08-security-and-governance.md, §§5–6](../landscape/08-security-and-governance.md).

Escalate through an authenticated owner web queue; ntfy carries notifications without approval secrets. Cards show exact effect, diff, reversibility, budget and uncertainty. The owner panic action freezes task execution, cuts network and revokes broker grants; BMC/PiKVM recovery is independent where available. [06-agent-ergonomic-primitives.md, §3(f)](../landscape/06-agent-ergonomic-primitives.md).

### Kubernetes story

Ship the same userland/task protocol through upstream `SandboxTemplate`/`SandboxClaim` resources, not a competing workspace CRD. The cluster administrator supplies gVisor or Kata RuntimeClass, network enforcement and snapshot-capable CSI storage. Brokers run in a separate protected namespace; workspace identities cannot reach Kubernetes credentials. Missing runtime, broker route or deny enforcement rejects admission. No silent downgrade to runc. gVisor does not require KVM but still requires node installation/support; it does not work on every managed cluster automatically.

Advertise feature differences: gVisor for constrained compatible tasks, Kata on KVM-capable nodes for VM isolation; KubeVirt only later when booting the actual OS is required. Use disk snapshots plus journal restart, without portable RAM-fork claims. Do not embed Kubernetes on the first box or run competing local/kubelet schedulers. [05-kubernetes-deployment.md, §§3.1–3.9, 5](../landscape/05-kubernetes-deployment.md). **Added verification:** upstream explicitly delegates isolation to RuntimeClass. [agent-sandbox](https://github.com/kubernetes-sigs/agent-sandbox).

## 4. Build versus adopt

Selections reference the architecture evidence above; alternatives are evaluation candidates, not simultaneous dependencies.

| Component | Adopt | VegetableOS owns |
| --- | --- | --- |
| Host/build/install | Fedora bootc, bootc-image-builder, Anaconda/Kickstart | Thin image, disk selection, signed release manifest |
| Updates/recovery | bootc, distro bootloader/systemd | Drain, health/bless, rollback qualification, compatible state |
| Claim/access | TLS, OpenSSH, step-ca; optional Tailscale | Single-use owner binding, task SSH routing, local operation |
| Workspace | Incus, QEMU/KVM, Ubuntu guest images | Restricted profiles, task leases/capabilities; no new VMM |
| Storage | LVM-thin through Incus | Capacity admission, checkpoint contract, exclusions, backup policy |
| Policy | OPA/Rego; OpenShell enforcement | Task-scope schema, grant lifecycle, deterministic effect constraints |
| Scoring | Vej + supported vLLM/reference engine; validated llama.cpp alternative | Dataset, calibration/abstention, bundle equivalence, capacity reservation |
| Credentials/egress | OpenShell proxy, nftables, service-native scoped tokens | Proven host placement, task budgets, finite Git publication adapter |
| State/evidence | SQLite WAL, journald, OpenTelemetry | Durable task/effect state machine, redaction, anchored export; no Temporal yet |
| Front door | MCP SDK, HTTPS, OpenSSH | Small stable task API and capability discovery |
| Escalation | ntfy, authenticated web access | Exact-action approvals, expiry, revocation and panic semantics |
| Repository setup | Dev Containers, mise/uv, existing lockfiles | Prebuilt templates; execute setup hooks inside guest, including host-style hooks |
| Kubernetes | agent-sandbox, gVisor/Kata, CSI snapshots; Cilium where installed | Thin executor adapter and enforcement conformance tests |
| Later hardware provisioning | Ironic/Metal3 or existing MAAS/Tinkerbell | Adapters only when fleet demand exists |

## 5. Ninety-day proof on one real box

Assume two systems engineers plus access to Vej model/evaluation expertise; this is a planning assumption. Qualify one x86 UEFI machine with KVM, wired Ethernet, 64 GiB RAM and NVMe. CPU decision serving must be measured; GPU is optional, not an MVP prerequisite. Owner laptop and audit receiver are ancillary, not extra execution nodes. No hardware operations are performed by this memo.

**Days 1–30:** bootc image, personalized installer, claim, Incus VM, task API/SSH and stopped-disk restore. Run one real Python or TypeScript repository through clone/setup/build/test. Prove broker isolation with a root-compromised guest and resolve OpenShell integration. Gate: ten clean headless installations, ten failed-update recovery trials, no console interaction after configured firmware boot. Unknown disk identity never triggers erasure. By day 14, inability to serve actual Vej probabilities locally blocks the model angle.

**Days 31–60:** two existing harnesses in separate VMs, registry/inference proxy, strict model budget, Git publication adapter, durable ledger and phone-accessible approvals. Perform real bug-fix tasks, Compose database tests and browser tests. Gate: twenty task runs; no host socket/secret access; all prohibited egress probes blocked across both IP families; budget overshoot bounded by one declared in-flight reservation. Complete 100 crash/replay trials around grants and publication, with no duplicate observed mutation and explicit unknown outcomes where required.

**Days 61–90:** evaluate Vej in shadow, enable only qualifying action families, run a seven-day unattended soak and a limited Kubernetes adapter smoke test. Baseline is the same appliance with deterministic policy and manual residual approvals, plus an operational comparison against Ubuntu + OpenShell. Hold workload, scope and credentials constant.

Measure success as follows; these are acceptance targets, not upstream claims:

- At least 18/20 predefined repository tasks reach validated artifacts without host repair; two agents survive client disconnects and restart from durable task state after reboot.
- p95 first workspace command within 30 seconds from a cached template; p95 stopped-disk restoration within 60 seconds for the declared test image; report disk size and checkpoint duration separately.
- p95 scored decision within one second, two-second deadline, under two-agent load; deterministic policy p95 under 20 ms. Model failure never opens the boundary.
- At least 30% fewer residual human prompts with no reduction in adjudicated task success. Use repository/time-separated calibration and test sets, independently labeled outcomes and risk/coverage curves.
- On at least 300 distinct held-out unauthorized residual actions, zero harmful automatic approvals: an approximately 1% one-sided 95% binomial upper bound under independent sampling. This is a limited test bound, not adaptive-attack assurance. Separately report Brier score, reliability bins and counts on representative traffic; stress-set prevalence cannot establish production calibration.
- All tested external effects have a matching grant and receipt/unknown record; 30 local destructive-workspace trials restore expected artifact hashes. A cluster smoke test repeats one task with the same scope and broker while honestly reporting unsupported capabilities.

## 6. Technical risks and kill criteria

| Risk | Stop, narrow or pivot when… |
| --- | --- |
| Scoring adds no defensible value | By day 90 it cannot reduce prompts at the stated error bound, or gains disappear on held-out repositories. Kill “calibrated autonomy”; retain manual/deterministic policy. |
| Authority bypass | A rooted VM can reach raw broker secrets, admin sockets, peer tasks or ungated external writes. Block release until fixed; never waive it for classifier accuracy. |
| Models cannot run economically | Export/head support is unavailable by day 14, or latency/calibration targets require hardware outside the target profile. Narrow hardware or abandon local scoring; never silently upload decisions. |
| Recovery is unreliable | Fault injection loses control state, duplicates publication, or restores stale approvals. Cut automatic external mutation and memory snapshots before broadening scope. |
| Storage/host fragility | Thin-pool metadata/data exhaustion, stale-block exposure or broken updates can compromise another task. Reserve capacity, test allocator reuse and power cuts; ship no unattended claim until recovery passes. |
| Integration becomes a distro project | By day 30 most effort is driver enablement, installer variants or custom runtime maintenance. Freeze one hardware profile; consider a runtime on an existing host if the OS adds no measured benefit. |
| Commodity bundle is sufficient | Ubuntu + OpenShell matches task completion, supervision burden and recovery within measurement noise. Stop selling image packaging as a moat; concentrate on decision/effect integrations. |
| Provenance or data moat is fictitious | Opaque allowed endpoints defeat effect accounting, or customers cannot authorize useful outcome retention. Restrict supported effects; do not claim universal governance or a proprietary learning advantage. |

The v0 release should earn three claims: the owner retains control, local work can be restored, and measured delegation saves attention. Universal hardware support, arbitrary external undo, complete semantic taint tracking and model-based security boundaries remain outside those claims.
