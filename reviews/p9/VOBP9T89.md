# #VOBP9T89 — Models redesign review record

Branch: `vob/p9/t89-models-redesign`; base: revised T88 `7c43047f`.

## Council

Rounds 0–3 used screenshots at 390px and 1280px, five Models states and the main Workspaces, workspace Set up and Settings pages. Scores use the founder’s ten-category rubric; absent conversation/composer surfaces and unverified motion are excluded from the seven-category mean. The final whole-app mean was 8.52/10, above 8.5. Not all members marked satisfied; the numerical stop condition controlled.

| Member | Round 0 whole app (Models) | Round 1 | Round 2 | Round 3 |
| --- | --- | --- | --- | --- |
| Sol | 8.21 (7.14) | 8.56 (8.54) | 8.59 (8.66) | 8.61 (8.63) |
| Terra | 7.43 (6.43) | 8.57 (8.29) | 8.57 (8.57) | 8.57 (8.57) |
| Opus | 6.86 (4.36) | 7.43 (7.21) | 7.79 (7.71) | 8.39 (8.54) |

Static light-theme fixture review does not certify live provider authentication, passkey ceremonies, dark theme or motion. Round 3 approval-handoff and idle-error copy findings were fixed afterward and regression-tested. Final error screenshots were refreshed. Other visual suggestions were left out after the founder’s target was met.

### Sol final category scores

| Area | Models /10 | Whole application /10 | Evidence |
| --- | ---: | ---: | --- |
| Premium feel | 8.6 | 8.6 | Quiet cards, restrained borders, green actions and common shell feel coherent across the supplied pages. This is a polished utility; no decorative additions are needed. |
| Hierarchy / layout | 8.7 | 8.7 | Accounts, provider connection, catalogue and workspace delivery have clear headings. Device sign-in now has a dominant first action and spaced sequential instructions. Workspace setup retains ordered steps and its desktop summary rail. |
| Typography | 8.8 | 8.6 | Readable heading/body distinction, emphasized account names and legible monospaced device code at both widths. Settings has a denser form hierarchy but remains readable. |
| Colour / themes | 8.8 | 8.8 | Shared green primary/selected states, readable secondary text and blue emergency stop are consistent in light mode. Route and machine states have words as well as colour. Shared theme tokens exist; dark rendering was not inspected. |
| Spacing / alignment | 8.7 | 8.7 | Models rows now consistently stack at 390px; desktop rows share aligned edges. Device instructions, Settings action groups and Safety heading have deliberate separation. Long mobile pages remain usable rather than cramped. |
| Conversation / rich content | N/A | N/A | No conversation or rendered rich-content surface in the reviewed scope. The instructions textarea is a settings field. No chat feature is implied. |
| Composer | N/A | N/A | No message composer. Provider/setup/settings forms are not chat composers. |
| Navigation / context | 8.6 | 8.6 | Three main destinations and selected bottom navigation are clear. Current Settings labels are visible on direct mobile entry; source adjusts only the strip's scrollLeft. Approval handoff can lose its contextual link during reauthentication (finding 1). |
| Motion | N/A — unverified | N/A — unverified | Static captures cannot establish motion quality. CSS has short workspace hover transitions and reduced-motion overrides, but timing, interruption and perceived motion were not exercised. Excluded from means. |
| Accessibility / responsive | 8.2 | 8.3 | All 44 supplied captures fit their 390/1280px CSS widths without visible page-wide overflow. Native labelled select, headings, status regions, focus-visible rules and substantial controls are source-backed. Findings 1–2 weaken predictable recovery; keyboard, screen reader, zoom and live focus continuity remain unverified. |

### Terra final category scores

| Area | Models /10 | Whole application /10 | Evidence |
|---|---:|---:|---|
| Premium feel | 8.5 | 8.5 | Consistent quiet surfaces and controls across Models, Workspaces and Settings; functional rather than especially distinctive. |
| Hierarchy / layout | 8.5 | 8.5 | Account, connection, model inventory and workspace delivery are separately scannable; workspace setup gives actions an ordered structure. |
| Typography | 9 | 9 | Legible headings and body copy at both supplied widths; device code is conspicuous. |
| Colour / themes | 9 | 9 | Supplied light theme uses restrained green for primary actions and readable status text. Assessment covers only the supplied light screenshots and stylesheet, not other themes. |
| Spacing / alignment | 8.5 | 8.5 | Cards, fields and rows align consistently; mobile rows stack cleanly. |
| Conversation / rich content | N/A | N/A | No conversation surface in this product review. |
| Composer | N/A | N/A | No chat composer in this product review; settings text fields are not a composer. |
| Navigation / context | 8.5 | 8.5 | Main navigation identifies location at both widths; settings navigation exposes the active item on mobile. |
| Motion | N/A | N/A | Unverified: static screenshots do not establish motion behavior. |
| Accessibility / responsive | 8 | 8 | Labels, headings, status text and 44px model actions are present; screenshots show usable 390px and 1280px layouts. Keyboard, screen reader and contrast behavior were not independently exercised. |

### Opus final category scores

| Area | Models /10 | Whole application /10 | Evidence |
| --- | --- | --- | --- |
| Premium feel | 8.6 | 8.5 | **Models:** calm cards with one filled primary per state: Connect, Turn on, or Open sign-in (empty, unavailable and device). The error state now reads as an intentional notice. Finding 1's contradictory line is the one remaining crack. **App:** Workspaces and workspace setup are polished. Settings still looks like a slightly different shell (finding 3). |
| Hierarchy / layout | 8.7 | 8.2 | **Models:** the `h1` sits on the canvas, the cards follow a sensible order, and the route status is on the account row. The device steps read 1→2→3 with the correct emphasis. **App:** the Settings frame is inconsistent. The Agent defaults `h1` is inside its card, while Machines and Safety put it outside. The Settings content column is about 150px narrower than Models and Workspaces at 1280 (settings-agent-defaults-1280-full vs models-signed-in-1280-full). |
| Typography | 8.6 | 8.5 | One scale. Card `h2` uses `--fs-lg`, secondary text uses `--text-2`, and the device code is large and monospaced. No new issues. |
| Colour / themes | 8.6 | 8.5 | Token-only CSS. The amber notice now separates "unknown" from "empty", and green is reserved for the primary. Only the light theme was verified. |
| Spacing / alignment | 8.4 | 8.2 | **Models:** the device and error spacing is fixed. In Connected accounts, the sign-out explanation still sits about 10 CSS px under the last row's rule (signed-in-1280-full, y≈225 to 236). The last list rows of every card add a rule just above the card padding. **App:** the Settings pages start their sub-nav and `h1` about 30 to 100 CSS px lower than Models and Workspaces start their `h1` (settings-machines-1280: nav y≈86, `h1` y≈153; Models `h1` y≈57). |
| Conversation / rich content | N/A | N/A | Canopy has no conversation surface. This must not lead to adding one. |
| Composer | N/A | N/A | Canopy has no composer. This must not lead to adding one. |
| Navigation / context | 8.6 | 8.4 | **Models:** the active sidebar and bottom-bar item is clear, and "Provider availability" is tucked away in `details`. **App:** the active Settings link is now visible at 390. Earlier links scroll off to the left with no cue (settings-safety-390-full starts at "Machines"). That is acceptable, but the tabs are underlined text links, unlike the workspace-setup tab bar. |
| Motion | unverified | unverified | The diff adds no motion code, and none can be observed from static screenshots. |
| Accessibility / responsive | 8.3 | 8.4 | **Models:** 44px targets, labelled select, consistent stacking at 390 and no horizontal overflow. However, the `role="status"` region announces a false instruction in the error state (finding 1). **App:** the bottom navigation and the Settings scroller work at 390. |

## Independent Opus code review

PR destination: `master`, head branch `vob/p9/t89-models-redesign`. The PR number is
assigned after this record is committed; the PR description links this record.
Reviewed code commit: `b26a935ab01d569b89eae25ced622b88f8cfb87a`, based on `7c43047f`.
The subsequent amendment contains review documentation and refreshed PNGs only.

Command (on db-xps-02, this worktree):

```bash
claude -p "$(cat /home/lode/.t3/vob-review-archive/VOBP9T89.round3-prompt.txt)" --model opus --add-dir /home/lode/.agents/skills --add-dir /home/lode/.t3/vob-delivery/briefs --allowedTools Read Glob Grep 'Bash(git *)' Agent
```

The prompt loads AGENTS.md, the workspace common brief and `code-review` (Standards
and Spec), with TypeScript/React/security practice. Guidance is also inlined to avoid
permission gaps. Opus reviewed both axes in one session; it did not run tests.

Raw outputs: `/home/lode/.t3/vob-review-archive/VOBP9T89.opus.txt`,
`VOBP9T89.round2.opus.txt`, `VOBP9T89.round3.opus.txt`.
Round 1 reported missing external guidance access; later prompts supplied it inline.

Findings resolved across the three code-review passes:

- Scope terminal Codex verification to a known Codex attempt/resumed device flow;
  show foreign waiting sign-in neutrally with cancellation, retaining provider identity.
- Separate generic polling warnings from callback/cancel errors; preserve approval
  guidance across successful and failed polling. Clear obsolete polling warnings.
- Distinguish active route loading from disabled/unknown route reads.
- Restore the duplicate-link assertion in the repeated-poll approval tests.
- Document the original pre-rebase screenshot baseline accurately. The ten-category
  rubric has seven numeric categories; the observed hostname is db-xps-02.

Validation: 301 UI tests, UI typecheck/build and diff check passed. Full local gate
passed after rebase; it is rerun after the final record amendment before PR creation.
No short-path checkout or remote execution was needed. No dependencies or migrations.

Final verdict, quoted from the raw third review:

> CLEAN REVIEW. I found no actionable problems on either axis.

Full final review output:

```text
**CLEAN REVIEW.** I found no actionable problems on either axis.

I reviewed `git show HEAD` (`b26a935a`, one `#VOBP9T89: Redesign the Models page` commit) against `HEAD^` = `7c43047f`, on host `db-xps-02`. I read the full source diff: `models.tsx`, `provider-login.tsx`, the shared `ChatGPT` and `LoginView` in `start-work.tsx`, `settings-navigation.tsx`, `instructions.tsx`, `replace-passkey.tsx`, `home.tsx`, the route file, the relevant CSS, and the plan hunk. I also checked the new and changed test names and assertions, and the round-2 output. I ran no tests or gate, and did both axes in this one session rather than in sub-agents.

## Spec

**All three round-2 findings are fixed:**
- **Duplicate-link assertion:** `start-work.test.tsx` now checks `expect(screen.getAllByRole("link")).toHaveLength(1)` inside the `it.each([false, true])` body, after the repeated polls and the single `model-route` POST.
- **Another provider's waiting sign-in:** `LoginView` now shows "Another provider sign-in is in progress…" with a Cancel button whenever a waiting reply names a provider other than `codex`.
  - In `act`, cancel no longer resets the state to idle first, so the code stays on screen until the hub replies.
  - The provider lock in Models matches the "Cancel it to choose a provider" copy.
  - The new test "labels a resumed foreign provider login neutrally and keeps cancellation available" covers it.
- **Route stuck on "checking":** the row now uses `route.isLoading`. A disabled query (no hub) isn't fetching, so the row correctly reads "unknown".

**The rest of the spec also checks out:**
- **Codex identity:** `codexAttempt` is set only by a Codex start here, or by a waiting reply that names `codex` or the OpenAI device URL. A `verified` reply without that is dropped to idle, and `failed`, `expired` and `idle` clear the flag. A test covers another provider's verification not being adopted as ChatGPT's.
- **Poll failures:** these go to a separate `pollMessage`. The code, the Cancel button and the action `message` survive, so `approvalReady` (`message.startsWith("Open Approvals")`) keeps the approval handoff through both failed and successful polls. A successful poll, stopped polling and every action clear the warning.
- **Unknown, loading and error states are distinct:** each card has its own "unknown", "Loading…" and empty text. There is one global "Try again" (a test asserts exactly one). Cached data keeps `ProviderLogin` mounted through a background refresh failure. `key={provider}` resets terminal feedback when the provider changes.
- **After sign-in:**
  - A verified ChatGPT login refreshes both the account list and the route.
  - A verified sign-in for another provider refreshes the account list.
  - Callbacks are held in refs, so effects don't loop.
- **Locking:** the provider list and sign-out are locked while a sign-in is busy or waiting. Unmount resets the busy flag. Sign-out warns that model requests pause, then refreshes both the account list and the route.
- **Settings:** the scrolling tab bar's `scrollLeft` maths is correct because `.settings-links` isn't positioned, so both offsets share one offset parent. The secondary actions are now outline buttons inside `settings-actions` groups.
- **Plan:** the T89 entry sits before T38, the PR order is extended, and T38 depends on T89.
- **Security:** device codes and callbacks stay in component state only, no new dependencies, and the passkey-gated `model-route` POST is unchanged. No invariant is touched.

**Note, not a finding:** `LoginView` is shared, so the StartWork setup flow also gets the neutral message for another provider's sign-in. That's better than the old ChatGPT mislabel. Its "choose a provider" wording just doesn't quite fit a flow with no provider choice; I wouldn't block on it.

## Standards

No hard violations: one commit with the correct subject, plain vocabulary in code, scope kept to the task. The small busy-effect and callback-ref duplication between `ChatGPT` and `ProviderLogin` is acceptable, as the brief allows. `codexAttempt` is a clear name.

**Summary:** Spec has 0 actionable findings and Standards has 0. Still for you to finalise: the plan's "Opus review: required before the Phase 9 gate" line and `reviews/p9/VOBP9T89.md`.

```

## Subsequent base update

On 2026-11-06 the parent requested rebasing the same single T89 commit onto
T90 `0e781d61`. Only the plan conflicted: T90 and T89 both remain in the PR
order and T38 dependencies, with T89 stacking on T90. The T89 UI source is
unchanged by this rebase. T90's `t3-login.tsx` reason display and its tests
remain exactly as supplied by the new base. The full gate and Opus rebase
confirmation are rerun before publishing the rebased head; raw evidence is
archived under `VOBP9T89.t90-*` in the same review archive.
