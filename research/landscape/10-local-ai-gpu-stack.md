# Local AI and GPU stack for VegetableOS

Research date: **2026-10-27**. Primary-source desk research; no installation or performance tests. **Fact** means documented upstream behavior, not independently tested behavior. **Assessment/proposal** identifies inference. Vej model names, sizes, and calibration capabilities are supplied context; their downloadable formats, licenses, architecture compatibility, and on-device performance remain **unverified**. Coverage includes every named option and selected adjacent competitors; exhaustive discovery and market-share rankings cannot be established.

## 1. TL;DR

- An AI-ready Linux installation is already a commodity: DGX OS, Lambda Stack, RHEL AI, and AMD’s Halo software integrate substantial GPU stacks. [DGX][s1] · [Lambda][s3] · [Red Hat][s4] · [AMD][s9]
- **Olares is a direct positioning competitor**, explicitly offering an OS for always-on agents, Kubernetes infrastructure, local inference, and installable hardware images. [Olares][s7]
- **Talos Linux for AI and Cupar were announced October 1, 2026**. Immutable infrastructure plus model/GPU management is occupied territory; general availability and production maturity need further verification. [Announcement][s10]
- Bluefin already combines image-based Linux, agent tooling, RamaLama, and local GPU inference. Bazzite demonstrates integrated driver updates and rollback, but targets gaming. [Bluefin][s6] · [Bazzite][s8]
- Headless inference is well served: Ollama, llama.cpp, vLLM, SGLang, LocalAI, Lemonade, and now LM Studio’s standalone **llmster** daemon. [LM Studio][s18]
- **Do not start a new serving engine**. TGI is in maintenance mode and explicitly recommends alternatives including vLLM and SGLang. [TGI][s20]
- The hard boundary is keeping kernel, firmware, driver, container integration, engine, and model mutually compatible through unattended updates. CDI standardizes device injection; it does not install drivers or guarantee compatibility. [CDI][s15]
- **Proposed wedge:** a persistent, calibrated local decision service governing remote frontier agents, with protected capacity, explicit abstention, and upgrade-time calibration checks. “Local + cloud routing” alone is insufficient: NVIDIA OpenShell already supplies policy-controlled local/frontier routing. [OpenShell][s29]

## 2. Landscape table

Release tags/dates below were verified through upstream GitHub release metadata; dates are 2026 unless stated. “Current docs” means maintained documentation was verified, but a latest release was not established. Licenses describe the project, not model weights or every bundled dependency. Agent-relevance is assessment.

| Name | Category / what it is | Status / last release verified | License / business | Deploy targets | Headless / API story | Agent-relevance |
|---|---|---|---|---|---|---|
| [DGX OS / Spark][s1] | Ubuntu-derived vendor AI OS | 7.6.0, Sep 14; 8.1 technical preview, Sep 22 | Mixed OSS/NVIDIA terms; hardware/support | Qualified DGX; Spark ARM64 | SSH; preconfigured drivers/toolkit, NGC | Strong appliance reference; hardware-bound |
| [Ubuntu + NVIDIA][s2] | General OS plus signed GPU packages | 26.04 LTS documented | OSS + vendor components; optional support | Bare metal, VMs, cloud | CLI driver installation, server automation | Pragmatic baseline; not full inference appliance |
| [Ubuntu + AMD Halo][s9] | OEM-validated ROCm/PyTorch/inference image | Current Halo user guide | Mixed OSS/vendor software; hardware | Strix Halo developer platform | SSH, remote access; llama.cpp/vLLM/Lemonade | Serious turnkey AMD competitor |
| [Lambda Stack][s3] | Curated Ubuntu GPU packages/images | 22.04/24.04 image families | Free installer, mixed packages; hardware/cloud | NVIDIA servers/workstations/cloud | Noninteractive installer; container toolkit | Low setup friction; mutable package lifecycle |
| [Pop!_OS][s5] | Developer desktop with NVIDIA image | 24.04 LTS available | OSS plus proprietary drivers; hardware | x86/ARM desktops | CLI usable; installation desktop-oriented | Driver convenience, not headless orchestration |
| [RHEL AI][s4] | Bootable enterprise inference image | 3.5.1, Sep 18 | Subscription; OSS + accelerator terms | Bare metal, VMs/cloud | bootc image; CLI/API | Strong image lifecycle; verify support for Vej models |
| [SUSE AI / AI Factory][s11] | RKE2/Rancher AI platform and blueprints | AI 1.0 docs; Factory guide Oct 22 | Enterprise subscriptions; OSS stack | Existing Linux + Kubernetes | Helm, Ansible, operator; Ollama/vLLM | Broad enterprise integration, heavier footprint |
| [Fedora AI/ML][s12] | Distro packaging/SIG, not separate AI OS | Active Sep 24 meeting/docs launch | Community OSS | Workstation/server/Atomic | CLI packages, ROCm and inference tooling | Upstream ecosystem; not certified full stack |
| [Bluefin / Universal Blue][s6] | Image-based developer OS with AI tooling | Spring 2026 documentation | Community OSS; mixed GPU components | Primarily desktops | RamaLama CLI; agent tooling | Much closer than “desktop distro” suggests |
| [Bazzite][s8] | Universal Blue gaming OS | Rolling images; current docs | Community OSS + vendor drivers | Desktops/handhelds | Containers possible; GUI-centered | Reuse driver/rollback patterns, avoid gaming payload |
| [ROCm-supported Linux][s13] | Ubuntu/RHEL/SLES/Debian/Rocky/etc. | Versioned GPU/OS/kernel matrices | Mixed component licenses; vendor support | Instinct, selected Radeon/Ryzen | Containers/CLI; device permissions required | “AMD GPU works” is too broad a claim |
| [Olares][s7] | Personal AI cloud OS/app platform | Active ISO/script/Compose docs; latest tag unverified | AGPL-3.0 plus other license files; hardware/services | x86 bare metal/Linux; Spark path | CLI install; web/LarePass activation | Direct competitor; NVIDIA-only GPU support documented |
| [Jetson / JetPack][s14] | Embedded OS/BSP plus NVIDIA AI stack | JetPack 7.2/7.2.1 repository available | Mixed OSS/vendor; modules/devkits | Thor/Orin by SDK matrix | Flashing, SSH, container inference | Edge agents; separate BSP qualification burden |
| [Talos / Talos AI][s10] | Immutable API-managed Kubernetes OS | [1.14.5](https://github.com/siderolabs/talos/releases/tag/v1.14.5), Oct 26; AI announcement Oct 1 | MPL-2.0 core; commercial Cupar | Bare metal/VM/cloud | Declarative machine API; no ordinary host shell | Strong Kubernetes foundation and new competitor |
| [Flatcar][s16] | Immutable container host with sysexts | Current signed/prebuilt NVIDIA extension docs | OSS distribution | Bare metal/VM/cloud | Ignition, systemd, container APIs | Useful non-Kubernetes-exclusive base |
| [Bottlerocket][s17] | Container host with NVIDIA variants | [1.67.0](https://github.com/bottlerocket-os/bottlerocket/releases/tag/v1.67.0), Oct 13 | OSS; AWS ecosystem | Primarily AWS/EKS/ECS GPU nodes | Settings API, host containers | Good cluster pattern, weaker generic appliance fit |
| [bootc][s23] | Bootable OCI-image lifecycle mechanism | Current upstream docs | OSS; distro-dependent support | Bare metal/VM | Build image, deploy/reboot/rollback | Foundation, not AI distribution |
| [Kairos / Hadron][s24] | Image-based edge/Kubernetes OS builder | [4.4.0](https://github.com/kairos-io/kairos/releases/tag/v4.4.0), Oct 26 | Apache-2.0 core; mixed images | Bare metal/edge, including Jetson paths | Declarative provisioning/image upgrades | Flexible; GPU integration remains explicit |
| [Ollama][s19] | Model manager and inference daemon | [0.40.11](https://github.com/ollama/ollama/releases/tag/v0.40.11), Oct 24 | MIT core; optional commercial cloud | Linux/macOS/Windows | HTTP, CLI, systemd; hardware-specific backends | Easiest broad local UX; audit custom-head support |
| [llama.cpp server][s21] | Lightweight quantized inference | [0.7.0](https://github.com/ggml-org/llama.cpp/releases/tag/v0.7.0), Oct 15 | MIT | CPU/CUDA/HIP/Metal/Vulkan, backend-dependent | REST, batching, constrained JSON, rerank | Excellent appliance baseline if architecture supported |
| [vLLM][s22] | High-throughput inference/pooling server | [0.32.0](https://github.com/vllm-project/vllm/releases/tag/v0.32.0), Oct 18 | Apache-2.0 | Linux accelerators/CPU by backend | OpenAI-compatible generation; classification/scoring APIs | Best initial candidate for actual classifier heads |
| [SGLang][s25] | Optimized LLM/multimodal serving | [0.5.22](https://github.com/sgl-project/sglang/releases/tag/v0.5.22), Oct 19 | Apache-2.0 | GPU servers; platform-specific support | HTTP/OpenAI interfaces; logprob implementation | Alternative when measured latency warrants it |
| [LM Studio / llmster][s18] | Desktop and standalone model daemon | Headless available from 0.4; latest release unverified | Proprietary app; free work use; redistribution unverified | Linux/macOS/Windows | `lms daemon up`; GUI unnecessary | No longer dismissible as GUI-only |
| [LocalAI][s26] | Multi-backend/multimodal runtime | [4.12.1](https://github.com/mudler/LocalAI/releases/tag/v4.12.1), Oct 23 | MIT | CPU/GPU hosts, containers/Kubernetes | OpenAI/Anthropic APIs, model gallery, agents | Broad appliance feature overlap |
| [TGI][s20] | Hugging Face text-generation server | [3.3.7](https://github.com/huggingface/text-generation-inference/releases/tag/v3.3.7), Dec 19 **2025**; maintenance | Apache-2.0 | GPU servers/containers | HTTP serving | Maintain existing installs; avoid new foundation |
| [Lemonade][s27] | AMD-sponsored GPU/NPU inference manager | [2026.43.3](https://github.com/lemonade-sdk/lemonade/releases/tag/v2026.43.3), Oct 21 | Apache-2.0 | Linux/Windows/macOS, supported backends | `lemond`, systemd, model management/API | Important Strix Halo/NPU integration candidate |
| [Docker Model Runner][s28] | Engines + OCI model distribution | [1.2.9](https://github.com/docker/model-runner/releases/tag/v1.2.9), Oct 22 | Apache-2.0; Desktop terms separate | Engine Linux; Desktop; standalone `dmr` | CLI, OpenAI/Ollama APIs | Reusable registry/cache, not policy enforcement |
| [RamaLama][s30] | Container-native model manager | [0.25.0](https://github.com/containers/ramalama/releases/tag/v0.25.0), Sep 25 | MIT | Podman/Docker Linux; platform-dependent others | CLI serving, accelerator/backend selection | Strong image-native alternative to bespoke plumbing |
| [KServe][s31] | Kubernetes predictive/generative serving | [0.21.0](https://github.com/kserve/kserve/releases/tag/v0.21.0), Sep 25 | Apache-2.0 | Kubernetes | CRDs, inference APIs, cache/canary/autoscale | Optional cluster adapter, not single-box prerequisite |
| [llm-d][s32] | Distributed inference orchestration | [1.0.0](https://github.com/llm-d/llm-d/releases/tag/v1.0.0), Oct 20 | Apache-2.0 | Kubernetes GPU infrastructure | Distributed serving, routing, QoS | Relevant at scale; excessive for one small gater |
| [GPUStack][s33] | GPU cluster/model-serving manager | Active current repository; latest unverified | Apache-2.0 | GPU hosts/clusters | Inference services, SSH-accessible instances | Adjacent control-plane competitor |
| [NVIDIA OpenShell][s29] | Agent sandbox, policy and inference routing | Active docs; latest tag unverified | OSS runtime; NVIDIA ecosystem | Local hosts, containers, Kubernetes | Out-of-process controls; agent/provider integration | Direct overlap with proposed hybrid-agent governance |

## 3. Deep dives

### 3.1 Vendor images: DGX, Ubuntu, Lambda, AMD Halo

**Facts.** DGX OS 7.6 targets qualified systems and distinguishes Spark’s ARM64 driver/kernel from other DGX machines. DGX OS 8.1 is a technical preview restricted to preproduction Vera Rubin NVL72, not a Spark upgrade recommendation. Ubuntu documents signed precompiled NVIDIA modules and warns that external driver sources can break Secure Boot. Lambda supports unattended installation, but its cloud docs retain an explicit Ubuntu 24.04 `dist-upgrade` failure warning. AMD Halo now includes Linux inference engines, model caches, ROCm, developer tooling, and remote-access/update controls. [DGX 7][s1] · [DGX 8][s34] · [Ubuntu][s2] · [Lambda caveat][s35] · [Halo][s9]

**Assessment.** These establish the minimum bar: boot, SSH, GPU-container smoke test, model loaded. VegetableOS should validate a narrow hardware matrix rather than promise arbitrary Linux/GPU combinations. A vendor image is often the fastest credible prototype base.

### 3.2 RHEL AI and SUSE AI: enterprise lifecycle exists

**Facts.** RHEL AI uses bootc; current downloads include CUDA and ROCm 3.5.1 artifacts. Its older 3.0 guide’s NVIDIA-only statement must not be generalized to current releases. The support policy restricts covered models and use of bundled vLLM/GPU components; arbitrary Vej models are not automatically covered. SUSE AI deploys an existing OS plus RKE2, GPU Operator and serving components; its Node Installer explicitly does not install an OS. Factory adds version-controlled blueprints. [Downloads][s4] · [Support policy][s36] · [SUSE][s11]

**Assessment.** Neither subscriptions nor OCI packaging alone differentiates VegetableOS. RHEL is an architectural reference; confirm contractual/model scope before choosing it as a redistribution base. SUSE is a cluster-platform comparator, not a lightweight OS equivalent.

### 3.3 Olares and Talos AI: closest strategic threats

**Facts.** Olares supports fresh ISO, existing Ubuntu/Debian, Compose, and Spark-specific installation. GPU support is documented as NVIDIA Turing or newer; setup includes LarePass identity/activation. Talos AI’s announcement claims NVIDIA/AMD support, serving, fine-tuning, and RAG; Cupar adds commercial GPU/model/data management. [Olares installation][s7] · [Talos announcement][s10]

**Assessment.** Olares is the strongest “personal AI appliance” competitor; Talos AI is the strongest new immutable-cluster competitor. Neither cited material establishes Vej-style calibrated action decisions with an operational accuracy contract. That is a research gap, **not proof competitors lack it**. Test unattended enrollment, recovery, tenancy, and offline boot before asserting superior headlessness.

### 3.4 Immutable drivers: ownership matters more than immutability

**Facts.** Talos extensions supply kernel-version-specific NVIDIA modules plus matching userspace/toolkit tracks; AMDGPU firmware/modules are also available. Flatcar recommends prebuilt NVIDIA sysexts, signed alongside its kernel; legacy first-boot compilation takes approximately 5–10 minutes and cannot supply its Secure Boot path. Bottlerocket’s NVIDIA variants bundle GPU components: AWS instructs disabling duplicate Operator driver, toolkit **and device-plugin** installation. bootc embeds kernel/initramfs in the OCI OS image; GPU integration belongs to the image author. [Talos extensions][s37] · [Flatcar][s16] · [Bottlerocket][s17] · [bootc][s23]

Kairos Hadron bakes GPU modules into its image and uses driver-less GPU Operator. Its documentation pins Operator 25.10.1 because a newer device-plugin/CDI hook expects a toolkit flag absent from its 1.18-era stack. NVIDIA’s current support matrix lists 25.10 and older as end-of-support. This is a concrete compatibility-versus-maintenance conflict, not a universal Kairos failure. [Kairos][s24] · [Operator matrix][s38]

**Assessment.** Select exactly one driver owner: OS image or operator. Signed sysexts do not make arbitrary modules kernel-independent. For an appliance, ship tested OS/kernel/firmware/driver/toolkit bundles, keep weights on a separate data volume, and gate update promotion on real inference, not merely `nvidia-smi`.

### 3.5 Operators, CDI and AMD support

**Facts.** NVIDIA GPU Operator can manage drivers, runtime integration, discovery, scheduling and telemetry, with switches for preinstalled components. AMD GPU Operator uses kernel-module management and requires exclusive ownership of `amdgpu` when managing it. CDI improves portable/rootless device injection. NVIDIA Toolkit 1.18+ automatically refreshes CDI specifications at installation/update/reboot, but MIG reconfiguration and driver removal require explicit handling. [NVIDIA installation][s39] · [AMD Operator][s40] · [CDI][s15]

**Assessment.** An operator cannot turn every immutable distribution into a supported driver target. In existing Kubernetes, VegetableOS should consume the administrator’s GPU capability rather than silently replacing host drivers. AMD’s open kernel driver still leaves firmware, ROCm architecture support, userspace and permissions to qualify.

### 3.6 Serving engines versus model managers

**Facts.** llama.cpp offers quantized CPU/GPU inference, continuous batching, constrained JSON and reranking. vLLM has explicit `/classify`, `/score` and pooling endpoints for supported architectures. These are more relevant to a task model than chat compatibility alone. LocalAI multiplexes backends; Ollama emphasizes installation/model convenience; LM Studio now provides a GUI-free daemon; Lemonade’s Linux daemon and service configuration are explicit. [llama.cpp][s21] · [vLLM][s22] · [LocalAI][s26] · [Ollama][s19] · [LM Studio][s18] · [Lemonade][s27]

**Assessment.** Start with vLLM for supported classification heads and llama.cpp for validated GGUF decoder exports. A custom adapter may be necessary. A generated JSON number is not automatically a calibrated probability; token logprobs are not interchangeable with a trained classifier head. Exact Vej export support remains unverified.

### 3.7 Model lifecycle and Kubernetes serving

**Facts.** Docker Model Runner packages GGUF/Safetensors as OCI artifacts; its docs warn the reachable API is unauthenticated. Its vLLM wrapper has narrower platform support than upstream vLLM. RamaLama chooses containerized accelerator backends. KServe provides predictive and generative lifecycle, caching, canaries and autoscaling; llm-d targets distributed serving and now advertises multi-tenant QoS and agent-aware serving. [Docker][s28] · [RamaLama][s30] · [KServe][s31] · [llm-d][s32]

**Assessment.** Reuse registry/cache/serving machinery, but add artifact provenance, admission control and readiness checks. Keep the decision model warm: scale-to-zero and opportunistic unloading are bad defaults when every agent action waits on it. KServe/llm-d should be optional cluster integrations.

### 3.8 Hardware targets in 2026

These are documented target classes, **not verified popularity rankings**. No comparable hardware benchmark was run.

| Target | Verified capability / constraint | VegetableOS assessment |
|---|---|---|
| [Mac mini / Studio][s41] | Apple silicon unified-memory systems; current retail pages change by generation | Important companion inference endpoint using Metal/MLX; do not assume Linux replacement retains acceleration. Historical SKU availability unverified. |
| [Strix Halo mini-PC / AMD Halo][s9] | Large shared memory; AMD supplies a configured developer platform | Attractive AMD profile; qualify exact board, BIOS memory allocation, kernel and ROCm. |
| [DGX Spark][s42] | GB10 ARM64, 128 GB coherent memory; vendor AI software | Strong ARM/CUDA appliance target; x86 images/extensions cannot be assumed compatible. |
| [RTX workstation][s19] | Ollama documents RTX 30/40/50 and RTX PRO support by architecture | Best initial discrete-GPU profile; select exact VRAM tiers and engine builds. |
| [Jetson Thor][s14] | Embedded BSP/JetPack-specific acceleration; Thor product advertises up to 128 GB | Valuable edge extension; defer until embedded/robotic demand justifies separate qualification. |

AMD documents Strix Halo fixes in kernel 6.18.4+ and specific vendor-backport exceptions. Its ROCm production and preview streams have differed; do not interpret the highest version number or an Instinct distro matrix as Radeon/Ryzen certification. [Strix Halo requirements][s43] · [Version streams][s44]

## 4. Gaps and pain points not solved consistently

The following are **cross-stack assessments**, not claims that no product has a partial solution.

- **Unattended first boot is weaker than headless steady state.** Identity activation, Secure Boot key enrollment, disk unlock, firmware flashing and recovery can still require a human. SSH availability is not zero-touch provisioning.
- **Rollback stops at different boundaries.** Rolling back an OS does not necessarily roll back weights, tokenizer, calibration, engine image, CDI state or firmware. A working GPU after rollback can still produce changed decisions.
- **Small-model service quality is neglected.** Interactive chat can evict the gater, consume KV memory, or dominate GPU queues. Time slicing is not a hard memory/latency partition; hardware partition features are device-specific.
- **Scoring portability is poor.** Classification heads, quantization, label ordering, prompts and truncation differ across backends. OpenAI-compatible HTTP does not guarantee equivalent scores or preserved calibration.
- **“Local” is operationally ambiguous.** Download authentication, licenses, update services and remote fallbacks can still be required. Offline operation needs tested caches, deterministic startup and declared outbound dependencies.
- **No unified decision/update contract emerged from the reviewed material.** Existing infrastructure handles much of deployment; demonstrating calibrated abstention and bounded action latency across upgrades remains a credible opportunity, pending competitor validation.

## 5. Implications for VegetableOS

**Build on:** initially a qualified Ubuntu/NVIDIA profile or bootc-derived image with prebuilt drivers, a CPU fallback, and an inference adapter. Benchmark Talos AI for Kubernetes-native deployments and Flatcar for a minimal container host. Reuse OCI model distribution, CDI, existing inference engines and metrics.

**Avoid:** maintaining a new kernel/driver stack, claiming universal GPU support, making Kubernetes mandatory on a single box, exposing a model-management API to agent sandboxes, or selling “Ollama preinstalled” as differentiation. Do not promise enterprise support for custom models without checking vendor scope.

**Candidate unique angle — proposed local decision appliance:** remote Claude/Codex-class reasoning proposes actions; an independently supervised local service evaluates normalized tool calls; deterministic policy applies thresholds and capability limits before execution. Vej’s Pea 2B can be the default resident model, Pepper 8B an escalation tier, and Pumpkin 27B an optional high-capacity tier. This tiering is a proposal, not a validated accuracy/cost hierarchy.

Weight-only arithmetic at four bits gives approximately **1/4/13.5 GB** for 2B/8B/27B parameters, versus **4/16/54 GB** at BF16. These are decimal estimates excluding quantization metadata, activations, KV cache, runtime allocations and concurrent agents; they are not purchasing specifications. CPU-only 2B latency and quantized calibration require measurement.

The product contract should bind **weights + tokenizer + preprocessing + precision + engine + calibration + thresholds** to a versioned artifact. Reserve inference capacity, bound input length, expose probability/abstention/model-version/latency fields, and escalate unavailable or uncertain decisions according to explicit policy. Test calibration and task accuracy on representative tool-call distributions before promotion; shadow upgrades and preserve the last accepted artifact.

A model score must never grant itself privileges or replace sandbox enforcement. Integrate with an external executor/capability boundary; gate the actual tool arguments and bind approval to the exact action to reduce time-of-check/time-of-use substitution. Measure p95/p99 decision latency, calibration drift, false approvals and escalation load. NVIDIA OpenShell already covers substantial enforcement/routing territory: VegetableOS’s defensible claim would be **measured decision quality and reliable on-box operation**, not merely hybrid inference.

## 6. Sources

All links are primary sources inspected during this research. GitHub release tags in the landscape table provide release evidence; mutable docs may describe newer behavior than the tagged release. License/business summaries are orientation, not redistribution clearance.

- [S1 DGX OS 7 release notes][s1]; [S34 DGX OS 8 preview scope][s34]; [S42 Spark product][s42].
- [S2 Ubuntu driver lifecycle][s2]; [S3 Lambda Stack][s3]; [S35 Lambda image/upgrade caveats][s35]; [S5 Pop!_OS downloads][s5].
- [S4 RHEL AI downloads][s4]; [RHEL AI bootc guide](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux_ai/3.0/pdf/getting_started/Red_Hat_Enterprise_Linux_AI-3.0-Getting_started-en-US.pdf); [S36 support restrictions][s36]; [S11 SUSE deployment][s11]; [Factory blueprints](https://documentation.suse.com/suse-ai-factory/latest/html/AI-Factory-bp-creating/index.html).
- [S6 Bluefin AI tooling][s6]; [S8 Bazzite drivers][s8]; [Bazzite rollback](https://bazzite.gg/); [S12 Fedora SIG meeting][s12].
- [S7 Olares installation][s7]; [Olares source/licenses](https://github.com/beclab/Olares).
- [S10 Talos AI announcement][s10]; [S37 Talos extensions][s37]; [S16 Flatcar NVIDIA][s16]; [S17 Bottlerocket GPU components][s17]; [S23 bootc images][s23]; [S24 Kairos GPU integration][s24].
- [S15 CDI lifecycle][s15]; [S38 NVIDIA support matrix][s38]; [S39 NVIDIA Operator installation][s39]; [S40 AMD Operator ownership][s40].
- [S9 AMD Halo guide][s9]; [S13 ROCm Linux support][s13]; [S43 Strix Halo requirements][s43]; [S44 ROCm release streams][s44]; [S14 Jetson support matrix][s14]; [JetPack package releases](https://repo.download.nvidia.com/jetson).
- [S18 LM Studio headless][s18]; [LM Studio work-use terms announcement](https://lmstudio.ai/blog/free-for-work); [S19 Ollama GPU support][s19]; [S20 TGI maintenance notice][s20].
- [S21 llama.cpp server][s21]; [S22 vLLM pooling APIs][s22]; [S25 SGLang][s25]; [S26 LocalAI][s26]; [S27 Lemonade operations][s27].
- [S28 Docker Model Runner][s28]; [Docker source/standalone daemon](https://github.com/docker/model-runner); [S30 RamaLama serving][s30]; [S31 KServe][s31]; [S32 llm-d][s32]; [S33 GPUStack][s33].
- [S29 OpenShell governance/routing][s29]; [S41 Apple specifications][s41]; [Mac Studio specifications](https://www.apple.com/mac-studio/specs/).

[s1]: https://docs.nvidia.com/dgx/dgx-os-7-user-guide/release_notes.html
[s2]: https://ubuntu.com/server/docs/nvidia-drivers-installation/
[s3]: https://lambda.ai/lambda-stack-deep-learning-software
[s4]: https://developers.redhat.com/products/rhel-ai/download
[s5]: https://system76.com/download-pop/
[s6]: https://docs.projectbluefin.io/blog/bluefin-spring-2026-2/
[s7]: https://www.olares.com/docs/manual/get-started/install-olares
[s8]: https://docs.bazzite.gg/General/FAQ/
[s9]: https://developer.amd.com/playbooks/user-guide/
[s10]: https://www.siderolabs.com/blog/announcing-talos-linux-for-ai-and-talos-cupar
[s11]: https://documentation.suse.com/suse-ai/1.0/html/AI-deployment/ai-alternative-deployments.html
[s12]: https://discussion.fedoraproject.org/t/fedora-ai-ml-sig-meeting-2026-09-24/202806
[s13]: https://rocm.docs.amd.com/projects/install-on-linux/en/docs-7.0.2/reference/system-requirements.html
[s14]: https://github.com/NVIDIA/TensorRT-Edge-LLM/blob/main/docs/source/user_guide/getting_started/support-matrix.md
[s15]: https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/cdi-support.html
[s16]: https://www.flatcar.org/docs/latest/os-config/host-config/using-nvidia/
[s17]: https://docs.aws.amazon.com/eks/latest/userguide/ml-eks-optimized-ami.html
[s18]: https://lmstudio.ai/docs/developer/core/headless
[s19]: https://docs.ollama.com/gpu
[s20]: https://huggingface.co/docs/text-generation-inference/main/en/index
[s21]: https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md
[s22]: https://docs.vllm.ai/en/stable/models/pooling_models/
[s23]: https://github.com/bootc-dev/bootc/blob/main/docs/src/bootc-images.md
[s24]: https://kairos.io/hadron-docs/nvidia/
[s25]: https://github.com/sgl-project/sglang
[s26]: https://localai.io/docs/overview/index.html
[s27]: https://lemonade-server.ai/docs/guide/configuration/
[s28]: https://docs.docker.com/ai/model-runner
[s29]: https://developer.nvidia.com/blog/run-autonomous-self-evolving-agents-more-safely-with-nvidia-openshell
[s30]: https://ramalama.ai/docs/commands/ramalama/serve/
[s31]: https://kserve.github.io/website/docs/intro
[s32]: https://llm-d.ai/
[s33]: https://github.com/gpustack/gpustack
[s34]: https://docs.nvidia.com/dgx/dgx-os-8-user-guide/latest/release-notes.html
[s35]: https://docs.lambda.ai/public-cloud/on-demand/
[s36]: https://access.redhat.com/support/policy/updates/rhelai/policy
[s37]: https://github.com/siderolabs/extensions
[s38]: https://docs.nvidia.com/datacenter/cloud-native/gpu-operator/latest/platform-support.html
[s39]: https://docs.nvidia.com/datacenter/cloud-native/gpu-operator/latest/getting-started.html
[s40]: https://instinct.docs.amd.com/projects/gpu-operator/en/main/drivers/installation.html
[s41]: https://www.apple.com/mac-mini/specs/
[s42]: https://www.nvidia.com/en-us/products/workstations/dgx-spark/
[s43]: https://rocm.docs.amd.com/en/docs-7.2.0/how-to/system-optimization/strixhalo.html
[s44]: https://rocm.docs.amd.com/en/7.13.0-preview/release/versions.html
