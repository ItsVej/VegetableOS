# Bare-metal provisioning and fleet lifecycle

Research date: **2026-10-27**. Primary documentation, release metadata and source repositories were checked online. **Fact** means documented behavior, not hardware-tested behavior; **assessment/proposal** identifies inference. **U** means current release, price or compatibility remains unverified. Release dates below are publication dates, not documentation rebuild dates. This is a broad decision map, not a claim to enumerate every vendor or firmware implementation.

## 1) TL;DR

- **Assessment:** the best default for one consumer PC is a personalized, signed USB installer containing networking and a single-use claim credential. PXE becomes attractive when several wired machines already permit network boot.
- For servers, Redfish virtual media plus one-time boot avoids much DHCP/PXE setup; Ironic already implements this, including DHCP-less ramdisk boot. [Redfish driver][s1]
- **AuroraBoot is a serious direct comparator:** its released v0.28.0 documentation includes a fleet server, REST API, registration tokens, remote commands and Secure Boot key management—not merely ISO generation. [Release README][s2]
- Talos/Omni offers strong API-first fleet management, but traditional Talos has no SSH. Sidero was acquired by **Yardi in September 2026** and announced **Talos Linux for AI / Cupar in October**. “An OS for AI” is already occupied positioning. [Acquisition][s3], [AI announcement][s4]
- MAAS, Foreman, Tinkerbell and Metal3/Ironic solve substantial lifecycle problems. **Assessment:** their infrastructure assumptions outweigh their benefits for a first mini-PC.
- Archived repositories can mislead: Smee moved into Tinkerbell; Butane moved into Ignition. Neither move means the functionality was abandoned. [Smee][s5], [Butane][s6]
- Equinix Metal actually ended service **June 30, 2026**; its documentation disappeared October 1. Treat Packet/Metal as design history, not an available platform. [Official shutdown notice][s7]
- **Proposal:** VegetableOS should own “first safe agent task completed,” including identity, network diagnostics, isolated workspaces and recovery. Installation, enrollment and attestation individually already have strong precedents.

## 2) Landscape table

Agent-relevance judgments are assessments. Architectures describe supported families, not universal board compatibility. OSS means self-hostable source; it does not imply a free managed service.

| Name | Category / what it is | Status / last release observed | License / business model | Deploy targets | Headless / API story | Agent relevance |
|---|---|---|---|---|---|---|
| [PXE / iPXE / HTTP Boot][s8] | Firmware boot and scripted network loader | iPXE **2.0.0, Mar 6 2026** | GPL-family; build-dependent | BIOS/UEFI x86; selected ARM UEFI | DHCP/TFTP bootstrap; HTTP(S) payloads; scripts | Reuse transport; provides neither ownership nor workspaces |
| [netboot.xyz][s9] | iPXE OS/rescue menu and self-hostable assets | **3.0.3, Aug 29 2026** | Apache-2.0; OSS | x86; ARM64 boot assets | USB/ISO/netboot; custom menus | Excellent rescue source; menu alone is not unattended lifecycle |
| [Ignition / Butane][s6] | Early-boot declarative storage/users/services | Ignition **2.28.0, Oct 15 2026**; old Butane repo archived Aug 25 after merger | Apache-2.0 | CoreOS/Flatcar-family images; image-dependent architectures | Config embedded or fetched; Butane YAML supported by Ignition since 2.27 | Strong immutable-host bootstrap |
| [cloud-init / Ubuntu autoinstall][s10] | First-boot config plus installer automation | cloud-init **26.2, Jul 29 2026** | Apache-2.0 or GPLv3; distro support | Broad Linux x86/ARM | NoCloud seed media/URL; SSH keys, networking, scripts | Lowest integration cost for familiar coding hosts |
| [Kairos / AuroraBoot][s2] | Image-built OS and bootstrap/fleet toolkit | Kairos **4.4.0, Oct 26**; AuroraBoot **0.28.0, Oct 7 2026** | Apache-2.0; optional Spectro Cloud support | amd64/arm64; selected RISC-V/boards | USB, PXE, Redfish; fleet REST API; node commands | Closest reusable small-fleet foundation |
| [Canonical MAAS][s11] | Inventory, commissioning, deployment and release | Snap stable **3.7.4, Oct 16 2026**; 3.8 beta/edge separate | AGPL-3.0; free self-support, paid support | x86/ARM servers; custom images | REST/CLI, power drivers, DHCP/PXE | Mature fleet backend; controller overhead |
| [Tinkerbell][s12] | Container-action provisioning workflows | **0.25.0, Jul 31 2026**; active monorepo | Apache-2.0; CNCF/community | Bare metal; image/Hook hardware-dependent | Network/ISO boot, metadata, BMC, Kubernetes resources | Extensible backend; workflow assembly required |
| [Smee / Boots][s5] | Tinkerbell DHCP/TFTP/HTTP boot component | Standalone **0.15.2, Jan 13 2025**; archived Dec 2 after migration | Apache-2.0 | Network-bootable hardware | Reservations or ProxyDHCP; file/Kubernetes data | Use monorepo implementation; Boots is former name |
| [OpenStack Ironic / Bifrost][s13] | Complete hardware lifecycle; standalone deployment tooling | Ironic **39.0.0, Sep 21 2026** | Apache-2.0; vendor support ecosystem | BMC-equipped servers, multiple architectures | REST; inspection, image writes, cleaning, RAID/firmware drivers | Best mature server adapter; no full OpenStack required |
| [Metal3][s14] | Kubernetes BareMetalHost operator over Ironic | BMO **0.14.2, Oct 15 2026** | Apache-2.0; CNCF/community | Servers managed from Kubernetes | CRDs, Ironic Standalone Operator, Cluster API | Good optional cluster integration; bootstrapping dependency |
| [Talos + Omni][s15] | Immutable API OS and managed fleet/control plane | Talos **1.14.5, Oct 26**; Omni **1.12.4, Oct 7 2026** | Talos MPL-2.0; Omni BSL/commercial | Supported x86_64/ARM64; physical/virtual | ISO/Image Factory, reverse management link, acceptance API | Strong model; coding agents need workloads/VMs rather than host SSH |
| [Matchbox][s16] | MAC-selected iPXE/Ignition profile service | Latest release **0.11.0, Mar 24 2024**; repo not archived, Oct 2026 activity | Apache-2.0 | x86/ARM boot chains | HTTP + authenticated gRPC API; external DHCP | Small useful primitive; incomplete fleet product |
| [Foreman][s17] | Provisioning, inventory and configuration lifecycle | **5.0.1**, announced Oct 6 2026 | GPLv3; commercial downstream ecosystem | Multi-OS physical/virtual fleet | REST, Hammer CLI, Smart Proxies, discovery/templates | Broad integration; substantial platform administration |
| [RackN Digital Rebar][s18] | Commercial Day-0–2 infrastructure pipelines | **4.17**, Aug 2026; docs at 4.17.2 | Commercial subscription; quote-based | Multi-vendor servers/OSes | API/CLI, discovery, BIOS/RAID, repeatable pipelines | Strong enterprise comparator; procurement friction |
| [Cobbler][s19] / [FOG][s20] | Network installation / disk imaging | Cobbler **3.3.10, Sep 18**; FOG site offers **1.6.0-RC-17, Oct 26 2026** (RC) | GPLv2 / GPLv3 | Primarily PC fleets | PXE, profiles/tasks; imaging server | Useful imaging; less ownership and policy integration |
| [Warewulf][s21] / [xCAT][s22] | HPC provisioning/cluster management | **4.7.1, Sep 15** / **2.19.1, Sep 25 2026** | BSD-style / EPL-1.0 | Linux compute clusters | Network images, node profiles, power automation | Valuable scale lessons; cluster-specialist UX |
| [nixos-anywhere + disko][s23] | Declarative remote replacement install | Current docs; latest release **U** | MIT; OSS | Supported NixOS x86/ARM | SSH → kexec installer → partition/install | Excellent migration path once SSH already exists |
| [Raspberry Pi Imager][s24] | Personalized boot-media writer | Current official headless docs; latest version **U** | Apache-2.0; free | Raspberry Pi / compatible images | Preseed Wi-Fi, SSH and user before boot | Best consumer onboarding benchmark |
| [Ubuntu Core][s25] | Signed snap appliance OS | Maintained docs; latest image/channel **U** | Component OSS + commercial device services | Supported PC/ARM gadget/kernel combinations | Model/serial assertions, custom image and user provisioning | Strong appliance trust; packaging constraints for coding tools |
| [balenaOS / balenaCloud][s26] | Container edge OS and fleet platform | Documented provisioning; latest release **U** | Apache-2.0 core; paid cloud; current price **U** | Supported x86/ARM device types | Image fleet key exchanges for per-device API identity | Mature phone-home precedent; container app focus |
| [EVE-OS / ZEDEDA][s27] | Edge virtualization and device management | Current onboarding/TPM docs; latest release **U** | Apache-2.0 EVE; commercial controller, quote **U** | Supported x86/ARM edge boxes | Device certificates, onboarding keys, single-use installers | Especially relevant for TPM identity and VM isolation |
| [FIDO Device Onboard][s28] | Ownership-voucher onboarding standard | Current **2.0** spec; implementation-specific activity | Standard; multiple OSS implementations | Pre-initialized devices, TPM optional by implementation | Rendezvous + cryptographic ownership transfer | Future OEM channel; doesn't bootstrap an arbitrary blank PC |
| [Keylime][s29] | Remote TPM boot/runtime attestation | **7.14.3, Jul 6 2026** | Apache-2.0 | TPM2 Linux hosts | Registrar/verifier APIs; push mode documented experimental | Gate credentials/work by measured machine state |
| [Tang / Clevis][s30] | Network-bound LUKS unlock | Current documentation; latest releases **U** | GPLv3; distro-supported | Linux encrypted hosts | Early-boot network unlock; TPM and threshold options | Enables unattended reboot; not fleet ownership |
| [Redfish / IPMI / PiKVM][s31] | BMC standards and external remote console | Living standards/products; no single release | Standards/vendor firmware; PiKVM OSS + hardware | Servers; consumer PCs with added KVM wiring | Power/boot control, virtual media, console/API | Recovery beyond a broken host OS |
| [Equinix Metal][s7] | Former API bare-metal cloud | **Ended Jun 30 2026** | Former commercial service | Former provider fleet | Historical API/iPXE rescue model | Historical precedent only |

## 3) Deep dives

### 3.1 Personalized media: the single-box baseline

**Fact:** CoreOS Installer can customize ISO/PXE artifacts with destination disk, Ignition, network keyfiles, trusted CAs and install hooks; specifying a destination can trigger automatic installation and reboot. Networking applies to both installer and installed system. Ubuntu autoinstall accepts on-media configuration or cloud-init NoCloud. [CoreOS customization][s32], [Ubuntu][s10]

**Assessment:** put SSID/credentials, an authorized owner key and an expiring enrollment credential on locally generated media. Full Linux networking is more practical than relying on preboot wireless drivers. Keep disk selection explicit: `/dev/sda` is not a safe universal target. Boot into an enrolled live environment first when disk identity is ambiguous; let the owner authorize the concrete target remotely. This adds a step but avoids unattended data loss.

**Limit:** removable media cannot force arbitrary firmware to boot it. Existing OS boot order, disabled USB boot or firmware passwords can still require physical intervention. Raspberry Pi Imager demonstrates the achievable UX when the hardware boot path is standardized. [Pi guide][s24]

### 3.2 Kairos/AuroraBoot: investigate before building a replacement

**Fact:** v0.28.0 documents generated registration tokens, phone-home nodes, a dashboard/REST interface and remote upgrade/reboot/reset/config/shell commands. It builds ISO, UKI and raw artifacts from Kairos images. Kairos also documents automatic installation with cloud-config. [Released README][s2], [Automated install][s33]

AuroraBoot's network path uses ProxyDHCP on the target segment. A Kubernetes deployment may require host networking or an appropriate layer-2 attachment; an ordinary Service is insufficient for PXE broadcasts. Its UKI HTTP-boot flow requires compatible firmware **already in Secure Boot Setup Mode** for automatic key enrollment. [Reference][s34]

**Assessment:** this is the strongest prototype base, especially if VegetableOS wants an image-managed Linux host with SSH. Benchmark its actual registration security, failed-upgrade behavior and Wi-Fi hardware coverage before assuming a gap. **U:** no physical qualification was performed here.

### 3.3 Talos/Omni: strong operational model, changing competitive scope

**Fact:** Omni's bare-metal provider requires an Omni instance, Image Factory access, DHCP and a local provider service; the documented automated flow uses BMCs. Machines boot agent mode, establish SideroLink and await acceptance. It replaces the maintenance-oriented Sidero Metal path. [Provider tutorial][s35], [Provider source][s36]

Traditional Talos removes SSH and exposes authenticated APIs. Omni's listed Startup plan is **$25/node/month, ten-node minimum: $250/month minimum**; Enterprise is listed at $100/node/month with ten nodes and self-hosting. Its current BSL grant permits personal home labs but requires commercial licensing for environments on which a customer's business/development depends. [FAQ][s37], [Pricing][s38], [License][s39]

**Assessment:** learn from acceptance, reverse connectivity and declarative recovery. Avoid treating the host as a mutable coding workstation. The October AI announcement targets inference, fine-tuning, GPU allocation and RAG; Cupar is Limited Availability, with GA planned March 2027. That leaves a potentially distinct coding-agent workflow, not an uncontested AI-OS market. [Announcement][s4]

### 3.4 Tinkerbell/Smee/Boots: reusable provisioning machinery

**Fact:** today's monorepo advertises ISO/network boot, cloud-init integration, hardware discovery, ProxyDHCP, BMC protocols including Intel AMT and serial-over-SSH. The established model combines Smee boot services, Hook's installation environment, metadata and containerized provisioning workflows. Standalone Smee was formerly Boots and is now migrated, not an independently maintained choice. [Source][s12], [Migration][s5]

**Assessment:** valuable when VegetableOS needs auditable disk-image and hardware preparation workflows across a rack. It is unnecessary as a mandatory first-box dependency. Also distinguish an installer worker called an “agent” from a long-running AI work environment: successful image writing says nothing about repository access, sandboxing or credentials.

### 3.5 MAAS, Foreman and Digital Rebar: lifecycle completeness has a cost

**Fact:** MAAS's current stable snap is newer than its release-notes page: **3.7.4 versus 3.7.3**. Use the distribution channel as version evidence. Canonical lists free self-support; standalone support for **non-Ubuntu** machines is $30/$50/$100 per machine/year across tiers. Those are support prices, not installation fees. [Snap][s11], [Pricing][s40]

Foreman layers Smart Proxies and provisioning/configuration services; Digital Rebar sells provisioning-only Factory versus ongoing Lifecycle workflows, with quote-based pricing. [Foreman][s17], [RackN licensing][s18]

**Assessment:** excellent when managing inventory, networks, hardware profiles and repeatable rebuilds is already someone's job. Poor starting UX when the user owns two heterogeneous laptops and wants a coding agent online tonight. Offer adapters to existing installations rather than rebuilding their enterprise feature sets.

### 3.6 Ironic/Metal3: the server and Kubernetes integration path

**Fact:** Ironic runs standalone as well as under OpenStack; Bifrost simplifies deployment. Its Redfish driver supports virtual media, HTTP boot, inspection, BIOS, firmware and RAID operations, subject to implementation support. Metal3 exposes hardware as Kubernetes resources and uses Ironic beneath its Bare Metal Operator. [Ironic][s13], [Driver][s1], [Metal3][s14]

**Assessment:** prefer Redfish virtual media for a few servers when DHCP control is awkward; use PXE where the provisioning network already exists. Prefer Metal3 when a management cluster already exists. Do not require Kubernetes to provision VegetableOS's first host, or imply that a controller Pod gains BMC credentials and layer-2 access automatically. Without a BMC, power/boot changes still require a human or separate mechanism. [Hardware mechanics][s41]

### 3.7 Enrollment: keys and ownership before discovery polish

**Fact:** balena embeds a fleet provisioning key, exchanges it for a device API key and removes the provisioning key from the device. EVE generates a TPM-backed device identity when available and supports externally registered certificates; ZEDEDA also documents single-use installers. FDO separates device initialization, ownership vouchers and deployment-time rendezvous. [balena][s26], [EVE][s27], [FDO][s28]

**Proposal:** generate a single-use owner-bound image credential; have the device create its own key, call out over TLS and receive narrowly scoped identity after acceptance. Show the claim QR/link **on the owner's preparation computer or installer packaging**, not solely on the headless device. mDNS can advertise local presence; it cannot establish ownership and will fail across many VLANs. A QR code is a credential transport or lookup aid, not proof by itself. Outbound overlay access can follow enrollment; Tailscale already offers tagged, pre-approved automation keys. [Auth keys][s42]

### 3.8 Attestation, Secure Boot and remote unlock are separate concerns

**Fact:** signed upstream iPXE and shim now provide Secure Boot paths; “disable Secure Boot for all netboot” is stale advice. Payload support remains chain-specific. Kairos's owner-key enrollment route needs Setup Mode. Keylime verifies TPM-backed boot/runtime evidence; TPM presence alone does not prove owner identity. [iPXE][s8], [netboot container][s43], [Keylime][s29]

systemd supports LUKS2 TPM enrollment and signed PCR policies, allowing approved kernel/initrd updates without binding only to one brittle measurement. Clevis/Tang supports network-bound unlock; Tang is stateless and does not authenticate clients or store their encryption keys. Reachability is not an ownership decision. [systemd][s44], [NBDE][s30]

**Proposal:** use vendor-trusted signed boot initially; make owner-key enrollment an explicit supported-hardware workflow. Offer TPM unlock plus separately stored recovery material, or documented network unlock with early-boot connectivity. Neither fixes a dead NIC, inaccessible Wi-Fi nor broken firmware. Keep measured integrity checks deterministic; model probabilities must not replace signature or attestation validation.

### 3.9 Hardware exceptions and out-of-band recovery

**Fact:** Asahi requires internal-storage changes and retaining internal macOS for installation/repair; pure external-USB boot is unsupported. Its documented boot-selection recovery includes physically holding the power button. Its FAQ says Apple LOM has not been reverse engineered. Therefore a generic ARM ISO is not an Asahi installer. [Asahi FAQ][s45]

**Assessment:** qualify Intel Mac minis separately from Apple Silicon, and Apple Silicon by exact SoC/model. For old laptops test lid-close suspend, AC restoration, battery state and wireless firmware. Preseed Wi-Fi on media; use USB Ethernet or tethering when supported. A proposed temporary Wi-Fi AP cannot work on a radio lacking suitable drivers/AP mode. The September Talos Wi-Fi proposal demonstrates interest, **not verified upstream release support**. [Open proposal][s46]

For genuine recovery after OS/network failure, use server BMC virtual media/console, supported AMT, serial or external PiKVM. PiKVM offers virtual storage and HTTP API, with ATX power control requiring wiring; laptop power buttons complicate that path. [Handbook][s31] **Proposal:** maintain a signed recovery environment and boot-count rollback; call it out explicitly when no independent recovery channel exists.

## 4) Gaps & pain points nobody solves well

These are **assessments across the surveyed tools**, not proof no product addresses them:

- **Unknown consumer firmware:** software cannot universally resolve a disabled boot path, missing NIC driver or owner authorization before it executes.
- **Trust without a screen:** generic media, shared tokens and LAN discovery make “which device did I claim?” surprisingly hard. Factory vouchers work best when OEM integration already exists.
- **Offline Wi-Fi failures:** wrong credentials, enterprise EAP, captive portals, VLAN isolation and missing firmware leave no route to send diagnostics. A second physical path remains necessary.
- **Safe unattended disk selection:** heterogeneous NVMe/SATA/USB naming and existing data defeat simplistic auto-install recipes.
- **Useful recovery on cheap boxes:** rollback helps only if firmware, bootloader, storage and networking still function. Wake-on-LAN and a smart plug are not a remote console; laptop batteries can defeat power cycling.
- **Agent readiness:** SSH availability does not demonstrate a usable toolchain, credential boundary, persistent task supervisor, rollback or an agent's ability to clone, build and test a real repository.

## 5) Implications for VegetableOS

**Build on:** benchmark AuroraBoot/Kairos against a thin Ubuntu autoinstall/cloud-init implementation and an Ignition/CoreOS implementation on identical hardware. Reuse upstream signing, networking and disk tooling. Integrate Ironic/MAAS/Tinkerbell for existing fleets; add Metal3 as an optional Kubernetes-facing adapter. Keep a standalone single-host control path.

**Avoid:** a new PXE stack, mandatory management cluster, shared permanent enrollment secrets, default arbitrary disk erasure, blanket Secure Boot disabling, and promises of universal headless Asahi installation. NixOS-anywhere is an excellent already-SSH-accessible migration option, not a solution to first contact. [Mechanism][s23]

**Candidate unique angles — proposals:**

1. **An Imager for agent computers:** prepare media, claim the host and complete a real sandboxed coding task; price and operate sensibly at one to ten machines.
2. **One readiness contract across substrates:** bare metal and Kubernetes-backed workspaces report the same capabilities, task API, credentials policy and recovery state. Keep OS provisioning distinct from provisioning a workspace inside Kubernetes.
3. **Explainable recovery:** independent health signals, boot history and a concrete next action when enrollment fails; publish tested hardware/firmware recipes instead of “any ARM.”
4. **Vej-native decision gates:** use calibrated models to triage logs, route repair tasks and estimate whether human help is needed. Enforce disk identity, authorization, signatures and destructive-operation constraints deterministically; escalate ambiguous evidence rather than granting a model unrestricted BMC access.

**Commercial status:** Sidero's 2024 $4m round is historical; its September 2026 Yardi acquisition is the current ownership event. Spectro Cloud, Kairos's sponsor/support provider, announced **over $100m Series D / $260m total** in July 2026. Equinix acquired Packet in 2020 before shutting Metal down in 2026. Funding is evidence of backing, not a maintenance guarantee. Other current cap tables/acquisition histories and all **U** prices were not verified. [Sidero funding][s47], [Acquisition][s3], [Spectro funding][s48], [Packet transaction][s49], [Kairos support][s50]

## 6) Sources

All accessed 2026-10-27. Links inline and below are primary sources. Exact GitHub release metadata was checked directly; later unauthenticated API requests hit rate limiting, so missing versions remain marked **U**. No installation, firmware operation or hardware test was run. Research and file validation ran locally on `db-xps-02`, Linux, in `/home/lode/.t3/projects/vegetableos`; no remote jobs or cleanup remain.

- Boot: [iPXE Secure Boot][s8], [iPXE release](https://github.com/ipxe/ipxe/releases/tag/v2.0.0), [netboot.xyz release][s9], [Secure Boot container implementation][s43].
- Declarative setup: [CoreOS Installer][s32], [Ignition release](https://github.com/coreos/ignition/releases/tag/v2.28.0), [Butane migration][s6], [cloud-init release](https://github.com/canonical/cloud-init/releases/tag/26.2), [NoCloud](https://docs.cloud-init.io/en/latest/reference/datasources/nocloud.html), [Ubuntu autoinstall][s10].
- Kairos: [v4.4.0](https://github.com/kairos-io/kairos/releases/tag/v4.4.0), [AuroraBoot v0.28.0][s2], [boot reference][s34], [automatic install][s33], [commercial support][s50].
- Fleet systems: [MAAS channels][s11], [MAAS support][s40], [Tinkerbell source][s12], [v0.25.0](https://github.com/tinkerbell/tinkerbell/releases/tag/v0.25.0), [Smee migration][s5], [Ironic 39.0.0][s13], [Redfish driver][s1], [Metal3 release][s14], [hardware mechanics][s41].
- Sidero: [Talos release](https://github.com/siderolabs/talos/releases/tag/v1.14.5), [Omni release][s15], [provider tutorial][s35], [provider architecture][s36], [pricing][s38], [license][s39], [FAQ][s37], [Yardi acquisition][s3], [AI products][s4], [funding][s47], [Wi-Fi proposal][s46].
- Alternatives: [Matchbox release][s16], [Foreman announcement][s17], [RackN licensing][s18], [RackN 4.17](https://docs.rackn.io/v4.17.2/resources/summaries/release_v417/), [Cobbler][s19], [FOG][s20], [Warewulf][s21], [xCAT][s22], [nixos-anywhere][s23], [Raspberry Pi][s24], [Ubuntu Core][s25].
- Trust/recovery: [balena provisioning][s26], [EVE registration][s27], [ZEDEDA onboarding](https://help.zededa.com/hc/en-us/articles/4440282818715-Edge-Node-Overview), [FDO][s28], [Keylime][s29], [Keylime release](https://github.com/keylime/keylime/releases/tag/v7.14.3), [systemd][s44], [NBDE][s30], [Tailscale][s42], [PiKVM][s31], [Asahi][s45].
- Business history: [Spectro Series D][s48], [Packet acquisition][s49], [Metal shutdown][s7].

[s1]: https://docs.openstack.org/ironic/latest/admin/drivers/redfish.html
[s2]: https://github.com/kairos-io/AuroraBoot/blob/v0.28.0/README.md
[s3]: https://www.siderolabs.com/blog/sidero-labs-joins-yardi
[s4]: https://www.siderolabs.com/blog/announcing-talos-linux-for-ai-and-talos-cupar
[s5]: https://github.com/tinkerbell/smee
[s6]: https://github.com/coreos/butane
[s7]: https://docs.equinix.com/goodbye-metal/
[s8]: https://ipxe.org/secboot
[s9]: https://github.com/netbootxyz/netboot.xyz/releases/tag/3.0.3
[s10]: https://canonical-subiquity.readthedocs-hosted.com/en/latest/tutorial/providing-autoinstall.html
[s11]: https://snapcraft.io/maas
[s12]: https://github.com/tinkerbell/tinkerbell
[s13]: https://pypi.org/project/ironic/39.0.0/
[s14]: https://github.com/metal3-io/baremetal-operator/releases/tag/v0.14.2
[s15]: https://github.com/siderolabs/omni/releases/tag/v1.12.4
[s16]: https://github.com/poseidon/matchbox/releases/tag/v0.11.0
[s17]: https://community.theforeman.org/t/foreman-5-0-1-is-now-available/47825
[s18]: https://rackn.com/platform/licensing/
[s19]: https://github.com/cobbler/cobbler/releases
[s20]: https://vm.fogproject.org/download.php
[s21]: https://warewulf.org/news/
[s22]: https://github.com/xcat2/xcat-core
[s23]: https://github.com/nix-community/nixos-anywhere/blob/main/README.md
[s24]: https://www.raspberrypi.com/documentation/computers/getting-started.html
[s25]: https://documentation.ubuntu.com/core/reference/assertions/model/
[s26]: https://docs.balena.io/learn/introduction/primer
[s27]: https://github.com/lf-edge/eve/blob/master/docs/REGISTRATION.md
[s28]: https://fidoalliance.org/fido-device-onboarding/
[s29]: https://keylime-docs.readthedocs.io/en/latest/design/overview.html
[s30]: https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/9/pdf/security_hardening/Red_Hat_Enterprise_Linux-9-Security_hardening-en-US.pdf
[s31]: https://docs.pikvm.org/
[s32]: https://coreos.github.io/coreos-installer/customizing-install/
[s33]: https://kairos.io/docs/installation/automated/
[s34]: https://kairos.io/docs/reference/auroraboot/
[s35]: https://github.com/siderolabs/omni-docs/blob/main/tutorials/setting-up-the-bare-metal-infrastructure-provider.md
[s36]: https://github.com/siderolabs/omni-infra-provider-bare-metal/blob/main/AGENTS.md
[s37]: https://www.siderolabs.com/faq
[s38]: https://www.siderolabs.com/pricing
[s39]: https://github.com/siderolabs/omni/blob/main/LICENSE
[s40]: https://canonical.com/maas
[s41]: https://github.com/metal3-io/metal3-docs/blob/main/design/baremetal-operator/how-ironic-works.md
[s42]: https://tailscale.com/kb/1085/auth-keys
[s43]: https://github.com/netbootxyz/docker-netbootxyz/blob/master/README.md
[s44]: https://www.freedesktop.org/software/systemd/man/259/systemd-cryptenroll.html
[s45]: https://asahilinux.org/docs/project/faq/
[s46]: https://github.com/siderolabs/talos/issues/14224
[s47]: https://www.siderolabs.com/blog/hiro-capital-leads-4-0-million-investment-in-sidero-labs-to-accelerate-development-of-kubernetes-solutions
[s48]: https://www.spectrocloud.com/news/spectro-cloud-raises-100-million-series-d-to-accelerate-production-ai-adoption
[s49]: https://www.sec.gov/Archives/edgar/data/1101239/000156459020008270/d895177dex991.htm
[s50]: https://kairos.io/blog/2025/08/08/growing-stronger-introducing-commercial-support-for-kairos/
