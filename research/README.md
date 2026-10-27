# VegetableOS research

This folder holds the research done on 2026-10-27. It is the evidence behind the beta plan.

**Start with [`council/beta-conclusion.md`](council/beta-conclusion.md), the final beta plan.** It was reviewed by a council of Claude Opus, GPT Sol and Grok over 10 rounds, and all three signed off at 9/10 on v7.1.

## Layout

| Folder | Contents | Authors |
|---|---|---|
| [`landscape/`](landscape/) | 12 landscape reports: immutable host OSes, bare-metal provisioning, agent sandbox clouds, "AI OS" projects, Kubernetes, agent-ergonomic primitives, community signal, security and governance, homelab and appliance OSes, local AI and GPUs, OS build tooling, big-vendor moves | Opus ×3, Sol ×4, Grok ×3, Gemini ×2 |
| [`angles/`](angles/) | Four independent takes on positioning: strategy, technical architecture, red team, and product/UX | Opus, Sol, Grok, Gemini |
| [`bots/`](bots/) | Research into an always-on Grok Bot-style agent: landscape, technical fit, and mobile UX | Grok, Sol, Gemini |
| [`council/`](council/) | The final beta plan, including founder decisions (§8) and the council history | Chair, with the Opus/Sol/Grok council |

## Reliability caveats

- **Report 04** (AI-native "agent OS" projects) contains known factual errors, including OpenClaw's star count. Use it for ideas, not evidence.
- **Report 09** (homelab and appliance OSes) has weak sourcing, and its probability thresholds are invented. Use it for ideas, not evidence.
- **`bots/03`** has some UX details that are unverified. Where they conflict, prefer the source-level review in `bots/02`.
- Model-generated reports mark unverified claims inline. Check those before relying on them.
