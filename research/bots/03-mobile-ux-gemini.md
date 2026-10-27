# Mobile UX Benchmark & Evaluation: Personal Autonomous Agents

**Author:** Gemini (Research Sub-agent)  
**Date:** 2026-10-27  
**Project:** VegetableOS (`/home/lode/.t3/projects/vegetableos`)  
**Target Output:** `research/bots/03-mobile-ux-gemini.md`  

---

## Executive Summary

VegetableOS is a self-hosted, bare-metal "agent fleet" operating system running persistent autonomous agents on user-owned hardware. A key requirement is **"amazing mobile support"** comparable to frontier commercial offerings: **xAI Grok Bot** (beta August 2026), **OpenAI Dots** (DevDay 29 September 2026), and **Anthropic Claude Duet** (research preview 21 October 2026). In late 2026, personal agents shifted from reactive text prompts to proactive, always-on companions. The smartphone serves as the supervisor's primary steering wheel for reviewing work, granting approvals, handling edge cases, and receiving daily briefings.

This report evaluates:
1. **The Frontier Mobile Benchmark:** Deconstructing Grok Bot, OpenAI Dots, and Claude Duet across notifications, morning briefs, approvals, voice, widgets, share sheets, and remote computer monitoring.
2. **Self-Hostable Candidates Audit:** Analyzing mobile implementations across OpenClaw (native iOS/Android apps), Rakazo (Expo App Store/APK client), Hermes Agent (messaging gateways), and NanoClaw.
3. **VegetableOS Gap Analysis & Recommendation:** Assessing what VegetableOS's sovereign PWA (Web Push, passkey approvals, WebRTC remote desktop) can achieve versus native apps, and whether the bot's own app or the VegetableOS PWA should serve as the primary mobile surface.

---

## 1. Frontier Cloud Benchmark: What "Amazing" Mobile UX Means (Fall 2026)

The 2026 cloud agent wave established eight core mobile UX expectations:

### 1.1 xAI Grok Bot (Beta August 2026)
*Sources: [x.ai/blog/grok-bot](https://x.ai), [xAI Mobile Docs](https://x.ai/docs/mobile), [App Store Listing](https://apps.apple.com)*

* **Watching the Bot's Computer ("Bot Cam"):** Each Grok Bot runs inside a persistent cloud VM with full browser and desktop environments. The mobile app streams this virtual screen over low-latency H.264/WebRTC. Users watch live cursor movements, form submissions, and page navigation in real time.
* **Interactive Mobile Takeover:** When encountering CAPTCHAs, bot detections, or biometric banking gates, the user takes over the remote screen with direct touch controls, solves the challenge, and hands control back—avoiding password exposure in chat.
* **Multi-Screen Carousel:** For accounts running concurrent subagents, mobile users swipe horizontally between live screens.
* **Mobile Share Sheet & System Sensors:** Deep integration with iOS 18 / Android 15 share sheets routes URLs, PDFs, and screenshots straight into background pipelines. Context hooks pull from device calendars, reminders, and geofencing.
* **Duplex Voice:** Sub-300ms bi-directional voice mode for quick spoken steering on-the-go.

### 1.2 OpenAI Dots (DevDay 29 September 2026)
*Sources: [OpenAI DevDay Announcements](https://openai.com/index/devday-2026), [OpenAI Dots Product Guide](https://openai.com/index/dots), [ChatGPT App Updates](https://help.openai.com)*

* **The Digital Chief of Staff:** Powered by GPT-6 Astra, Dots operate continuously in isolated cloud sandboxes, orchestrating 4,000+ app connectors and delegating jobs to Codex or ChatGPT Work.
* **Proactive Morning Digest:** Dots initiate contact. Every morning, the user receives an actionable push notification opening a structured briefing: overnight email triages, urgent calendar conflicts, and scheduled daily automations.
* **The "Act vs. Approve" Framework:** Low-risk actions (research, drafts, data compiling) execute silently. Sensitive operations (financial payments, database writes, sending emails) pause execution and dispatch rich push notifications with inline "Approve" / "Reject" / "Modify" controls.
* **Widgets & Quick Triggers:** Lock Screen and Home Screen widgets display running job statuses, active token spend, and 1-tap voice dispatch buttons.

### 1.3 Anthropic Claude Duet (Research Preview 21 October 2026)
*Sources: [Anthropic Duet Preview](https://claude.ai), [Anthropic Research Announcements](https://anthropic.com/news)*

* **Dedicated Standalone Mobile Client:** Anthropic separated Claude Duet into its own mobile app (iOS/Android) for US Pro/Max subscribers, rather than overloading standard chat.
* **Persistent Asynchronous Cloud Tasks:** Multi-hour research sprints, codebase analyses, and document synthesis execute in dedicated cloud containers while the user's mobile device is locked or offline.
* **Threaded Channels & Ambient Follow-ups:** Tasks are categorized into persistent topic channels (`#travel`, `#inbox`, `#code`). Duet periodically monitors connected services (Google Workspace, Slack) and posts ambient check-in prompts.
* **Biometric Approvals:** Irreversible tool invocations render high-visibility diff cards requiring FaceID / Fingerprint confirmation before execution resumes.

### 1.4 Frontier Benchmark Matrix

| Dimension | xAI Grok Bot | OpenAI Dots | Anthropic Claude Duet | 2026 Standard |
| :--- | :--- | :--- | :--- | :--- |
| **Execution** | 24/7 Cloud VM | 24/7 Cloud Sandbox | 24/7 Cloud Container | Continuous, phone offline |
| **Proactive UX** | Task blocker alerts | Morning digest, status nudges | Morning brief, ambient alerts | Scheduled actionable briefing |
| **Approvals** | In-app modals & takeover | Rich push notification cards | Biometric diff cards | 1-tap lockscreen / biometric |
| **Voice** | Sub-300ms duplex | Real-time voice calls | Async voice notes & talk | Natural spoken steering |
| **Remote Screen** | Live WebRTC video + touch | Sandboxed browser viewer | Structured timeline logs | Live visual feed + takeover |
| **Widgets** | Running bot carousel | Lock & Home screen status | Compact status pill | Glanceable status & 1-tap voice |
| **Share Sheet** | Direct ingest (iOS/Android) | Document & link dispatch | Channel routing | Native OS share integration |
| **Battery Drain** | Zero (Cloud-hosted) | Zero (Cloud-hosted) | Zero (Cloud-hosted) | Zero client-side drain |

---

## 2. Evaluation of Self-Hostable Candidates: Mobile App Audit

We audited the open-source and self-hostable agent ecosystem as of 27 October 2026:

### 2.1 OpenClaw (formerly Moltbot / Clawdbot)
*Repo: [openclaw/openclaw](https://github.com/openclaw/openclaw) (~393k stars) | Author: Peter Steinberger (`@steipete`)*

* **Native vs. Wrapper:** Ships native companion apps:
  * **iOS:** Official Apple App Store app by *OpenClaw Foundation* (`ai.openclawfoundation.app`), written in Swift/SwiftUI.
  * **Android:** Google Play Store listing (`ai.openclaw.app`) and GitHub release APKs.
* **Architecture ("Companion Node"):** The phone acts as a peripheral sensor node and approval terminal connected via WebSocket to the user's self-hosted OpenClaw Gateway (default port 18789). It does not execute local models.
* **Push Notifications:** Handled over an APNs/FCM relay or direct WebSocket connection. Reliably delivers alerts on local Wi-Fi, but drops connections over WAN unless routed through Tailscale or reverse proxies.
* **Voice Experience:** Native "Talk Mode" with push-to-talk and voice streaming, backed by host-side Whisper transcription.
* **Approvals UX:** Displays interactive action approval cards within the chat stream.
* **Watching the Computer:** No live desktop or browser video stream; displays text/markdown tool logs.
* **Onboarding Friction:** Run `openclaw gateway` on host, run `openclaw qr` to output a terminal QR code, and scan in the mobile app. Friction arises when configuring firewall ports, DDNS, or VPNs for remote WAN usage.
* **Last Update & Rating:**
  * **iOS App Store:** Updated October 2026; displays *"This app has not received enough ratings or reviews to display an overview"*.
  * **Google Play:** Rated **~2.3 / 5 stars** (~300 reviews).
  * **Community Feedback:** Users appreciate zero-cloud privacy and camera sensor integration; negative reviews heavily cite connection dropouts when backgrounded, battery drain from persistent WebSockets, and NAT pairing failures.

### 2.2 Rakazo
*Repo: [elie222/rakazo](https://github.com/elie222/rakazo) (Apache-2.0) | Author: Elie Steinbock (`@elie222`, Inbox Zero)*

* **Native vs. Wrapper:** Built with **Expo (React Native)** (`apps/mobile`) via EAS:
  * **iOS:** Available on Apple App Store (published by *Inbox Zero Inc.*).
  * **Android:** Standalone `.apk` builds distributed via GitHub Releases.
* **Architecture & "Computer Watching":** Connects to self-hosted Rakazo servers running Docker, Daytona, or E2B sandbox runtimes. Rakazo's standout mobile capability is **remote desktop monitoring and takeover**: users can view the sandboxed browser/terminal live on mobile and take control via touch input.
* **Push Notifications:** Routed via Expo Application Services (EAS) push relay for task completions and scheduled routines.
* **Voice Experience:** Basic audio message recording and transcription; lacks duplex real-time audio.
* **Approvals UX:** Standard card-based approval prompts embedded in the task activity log.
* **Onboarding Friction:** Requires entering host URL and API key or scanning a pairing QR code.
* **Last Update & Rating:** Actively maintained (October 2026). App Store listing is recent without sufficient aggregate reviews. Community signal praises the remote desktop viewer, tempered by typical React Native touch latency.

### 2.3 Hermes Agent
*Repo: [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent) (MIT) | Author: Nous Research*

* **Native vs. Wrapper:** **No native app.** Employs a **Messaging Gateway** architecture.
* **Mobile Delivery Surface:** Directly routes intents through existing mobile messengers: **Telegram, WhatsApp, Discord, Slack, Signal, and Matrix**. Also exposes an API server (`hermes gateway`) compatible with Open WebUI mobile PWA.
* **Push Notifications:** **Flawless.** Delegates entirely to consumer messenger push infrastructure (APNs/FCM), eliminating background daemon sleep issues.
* **Voice Experience:** High user satisfaction: users send standard WhatsApp/Telegram voice memos; Hermes transcribes the audio, executes tool workflows, and responds with synthetic voice notes.
* **Approvals UX:** Handled via Telegram inline keyboard buttons (`[Approve]`, `[Reject]`).
* **Watching the Computer:** No live video stream; can only capture and post static screenshot images.
* **Onboarding Friction:** **Lowest friction.** Launch `hermes gateway`, pair via Telegram QR or paste a BotFather token. The agent appears immediately in the user's messaging contacts.
* **Last Update & Sentiment:** Highly active GitHub repository (October 2026). Popular among homelab users who prioritize zero-app installation and instant mobile reach.

### 2.4 NanoClaw
*Repo: [nanocoai/nanoclaw](https://github.com/nanocoai/nanoclaw) | Architecture: Minimalist Claude Code wrapper*

* **Native vs. Wrapper:** No native app. Lean (~few hundred lines) codebase running in isolated Docker/Apple containers.
* **Mobile Surface:** Chatbot webhooks (WhatsApp/Telegram).
* **Approvals & Security:** Integrates Agent Vault for credential boundaries; approvals delivered via chat callback buttons. Reliable for simple task dispatching, but lacks rich widgets, share-sheet hooks, or screen streaming.

---

### 2.5 Candidate Comparison Matrix

| Candidate | Mobile Surface | App Store / Play Status | Push Delivery | Approvals UX | Watching Computer | Onboarding |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **OpenClaw** | Native iOS & Android companion | iOS: < threshold<br>Play: ~2.3/5 (300 rev) | Host WebSocket / APNs | In-chat approval cards | No (Log stream only) | Moderate (QR scan, needs WAN/VPN setup) |
| **Rakazo** | Expo / React Native app | iOS: Listed<br>Android: Direct APK | EAS Push Notification relay | In-stream approval cards | **Yes (Remote desktop & touch takeover)** | Moderate (Host URL + token / QR) |
| **Hermes Agent** | Messaging Gateways (Telegram / WhatsApp) | N/A (Uses installed messenger) | Native messenger push | Telegram inline buttons | No (Sends static screenshots) | **Lowest** (Scan QR / BotFather token) |
| **NanoClaw** | Webhooks / Chat Gateways | N/A | Messenger push | Chat callbacks | No | Low (Webhook / Bot token) |

---

## 3. VegetableOS Mobile Gap Analysis & Strategy

### 3.1 VegetableOS Sovereign PWA: Capabilities & Limitations

VegetableOS is founded on sovereign host control and cryptographic passkeys. We evaluate deploying a **Progressive Web App (PWA)** directly from the VegetableOS host hub (accessed via Cloudflare Access, Tailscale, or local HTTPS):

#### Where the VegetableOS PWA Excels:
1. **Passkey Approvals with FaceID / TouchID:**  
   When a tenant agent requests an egress route, secret disclosure, or disk mutation, VegetableOS fires a Web Push notification. Tapping opens the PWA directly to a structured diff card. A single tap invokes `navigator.credentials.get()`, signing the approval token with the phone's hardware Secure Enclave. This provides genuine cryptographic non-repudiation that exceeds proprietary cloud tokens.
2. **"Watching the Bot's Computer" via WebRTC:**  
   Streaming the microVM's virtual framebuffer (`virtio-gpu` / VNC / Wayland) over WebRTC to an HTML5 `<canvas>` allows smooth 60fps inspection and direct touch takeover in mobile Safari and Chrome without App Store approval.
3. **Web Push (RFC 8030):**  
   Modern mobile browsers support standards-based Web Push, allowing VegetableOS to deliver morning briefs, task completion alerts, and approval notices directly to mobile lock screens.

#### Critical PWA Gaps:
1. **iOS "Add to Home Screen" Friction:** On iOS, Web Push is disabled until the user manually selects "Share -> Add to Home Screen".
2. **Absence of Native Widgets:** PWAs cannot display at-a-glance task progress on iOS/Android lock screens.
3. **iOS Share Sheet Limitations:** While Android supports the Web Share Target API, iOS Safari restricts PWAs from appearing in the native system share sheet. Ingestion requires an iOS Shortcut or manual copy-pasting.
4. **Voice Audio Suspension:** Background audio and duplex WebRTC microphone capture are aggressively suspended by iOS when the screen locks.

---

### 3.2 Primary Mobile Surface: Bot Companion App vs. Host PWA

Should VegetableOS adopt a bot's existing companion app (e.g., OpenClaw iOS app) or make the VegetableOS PWA the primary mobile interface?

#### The Flaw of the "Bot Companion App":
In VegetableOS, agents (OpenClaw, Codex, Claude Code, Hermes) are **untrusted guest recipes** running inside ephemeral microVMs. Connecting a mobile companion app directly to OpenClaw's guest gateway:
* Violates the core security boundary: the guest bot cannot manage the host or govern its own permissions.
* Bypasses VegetableOS's passkey-gated network egress and storage snapshots.
* Locks the user into a single bot framework, breaking multi-agent orchestration.

#### The Recommendation: The Sovereign VegetableOS PWA as the Primary Surface
The **VegetableOS PWA must serve as the primary, authoritative mobile control plane**:
* **Fleet Management:** Monitors all guest VMs, host resources, and background runner jobs.
* **Unified Approvals Inbox:** Centralizes approval requests across all running agents into a single WebAuthn FaceID signing flow.
* **Sovereign Inspection:** Hosts the WebRTC "Bot Cam" to inspect any active microVM.

```
                              [ MOBILE USER ]
                                     |
               +---------------------+---------------------+
               | (Primary Control Plane)                   | (Secondary Ingest Channel)
               v                                           v
      [ VegetableOS PWA ]                         [ Telegram Gateway ]
  - WebAuthn Biometric Approvals              - Conversational task steering
  - WebRTC "Bot Cam" Live Stream              - Spoken voice memo dispatching
  - Multi-Agent Fleet Dashboard               - Fast mobile photo/link sharing
               |                                           |
               +---------------------+---------------------+
                                     |
                                     v
                       [ VegetableOS Host Hub ]
                                     |
            +------------------------+------------------------+
            |                        |                        |
            v                        v                        v
     [ Project VM 1 ]         [ Bot VM: OpenClaw ]     [ Bot VM: Hermes ]
     (Claude Code)             (Isolated MicroVM)       (Headless Gateway)
```

---

## 4. Strategic Recommendations & Mobile Roadmap

To achieve an "amazing" mobile experience matching Grok Bot and OpenAI Dots without waiting on App Store approvals:

### Phase 1: The Sovereign PWA (Day 1 Beta)
1. **Passkey Approvals Hub:** Build a mobile-first WebAuthn approval interface. When an agent requests elevated privileges, Web Push wakes the device, and FaceID cryptographically approves the changeset.
2. **WebRTC Bot Cam:** Implement low-latency virtual display streaming into the PWA canvas with touch-to-click forwarding for interactive takeover during CAPTCHAs.
3. **Scheduled Morning Digest:** Deliver an automated 07:30 daily briefing via Web Push summarizing overnight fleet activities, pending approvals, and scheduled runs.

### Phase 2: Telegram Gateway as Ergonomic Bridge
1. Deploy the **Hermes messaging gateway recipe** as an ingestion adapter.
2. Users can record voice notes, forward links, or share photos directly to their private Telegram bot. The host processes inputs, routes tasks to the appropriate VM, and pushes consequential approvals to the PWA.

### Phase 3: Thin Native Shell (Post-Beta)
1. Package the VegetableOS PWA inside a lightweight Capacitor/Expo shell distributed via TestFlight and direct APK downloads.
2. Implement native iOS/Android Share Sheet handlers, Lock Screen Widgets for active agent status, and background duplex voice calling.

---

## 5. References & Verified Sources

1. **xAI Grok Bot:** Early beta launched 11 August 2026; persistent cloud VM with live screen preview ("Bot Cam") and touch takeover: [x.ai/blog/grok-bot](https://x.ai), [xAI Mobile App](https://apps.apple.com/app/grok).
2. **OpenAI Dots:** Announced at OpenAI DevDay (29 September 2026); GPT-6 Astra persistent agent; mobile management inside ChatGPT app October 2026; Morning Digest and Act vs. Approve framework: [openai.com/index/dots](https://openai.com), [OpenAI DevDay Keynote](https://openai.com/index/devday-2026).
3. **Anthropic Claude Duet:** Research preview announced 21 October 2026; standalone mobile client (iOS/Android); asynchronous cloud workflows and biometric diff cards: [claude.ai/duet](https://claude.ai), [anthropic.com/news/claude-duet](https://anthropic.com).
4. **OpenClaw:** 393,180 stars on GitHub (27 October 2026); Peter Steinberger; native iOS companion (`ai.openclawfoundation.app`) and Google Play app (`ai.openclaw.app` ~2.3/5 stars): [github.com/openclaw/openclaw](https://github.com/openclaw/openclaw), [docs.openclaw.ai](https://docs.openclaw.ai).
5. **Rakazo:** Open-source platform by Elie Steinbock (`@elie222`); persistent agent sandboxes; Expo mobile client on App Store and direct APK releases with remote desktop touch takeover: [github.com/elie222/rakazo](https://github.com/elie222/rakazo).
6. **Nous Research Hermes Agent:** Unified messaging gateway supporting Telegram, WhatsApp, Discord, Slack, and Matrix; automatic voice memo transcription; Telegram inline button approvals: [github.com/NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent), [hermes-agent.nousresearch.com](https://hermes-agent.nousresearch.com).
7. **NanoClaw:** Container-sandboxed personal agent framework built on Claude Code / Agents SDK with chat webhook integrations: [github.com/nanocoai/nanoclaw](https://github.com/nanocoai/nanoclaw), [nanoclaw.dev](https://nanoclaw.dev).
