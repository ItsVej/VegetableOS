# #VOBP4T8 implementation notes

## Round 1 remediation

Branch: `vob/p4/t8-web-configurator-r1`. Reviewed source: `c1248f9`, cherry-picked
onto `08648f0` (#VOBP3T8). This is an implementation record, not a new independent
review or a clean-review verdict. No PR was created. The original independent
review verdict was **not a clean review**, reproduced below. No further review
was delegated by this implementation sub-agent.

- **M1** — `apps/configurator/src/app.tsx:131`: Refuse config-file plus separate hub-block imports before reading or writing. The message directs owners to the CLI merge, then complete-config import. This deliberately avoids Rust/JS serialization drift; no hub block is silently dropped. Regression test covers refusal.
- **M2** — `crates/veg-common/tests/fixtures/browser-parity.json:11`: Rebased onto the largest-SSD implementation. Added fleet profile and override parity fixture and digest, plus shared false/missing wipe, extra-key, wrong-version and bad-policy rejections in both positions. Removed the stale base limitation.
- **M3** — `crates/veg-common/tests/browser_parity.rs:19`: Rust and Vitest read the same full-input accept/reject schema vectors covering hub credentials, SSH framing, DNS, adoption addresses, join bounds, claims, targets and TOML quirks. The actual form encoder is extracted to config.ts; Vitest requires its output to equal form-generated.toml, which Rust parses. Shared vectors exposed and fixed float-as-integer and numeric Access-team parity differences.
- **M4** — `apps/configurator/src/app.tsx:253`: Authenticated downloads stay disabled. A signed-release task must land first, defining release origin, manifest, signature format, pinned verification key, streaming hashing/CORS/CSP and shared rejection vectors. The parent owns that separate task; the plan and open #VOBP4T8 checkbox are unchanged.
- **L5** — `packages/install-config/src/media.ts:101`: Real byte progress, cancellation checks around chunk I/O, abort on failures, post-close re-open, locate() and SHA-256 comparison of the saved partition. Blob output is verified too. UI attempts handle removal after failure/cancel and explicitly asks for manual removal when unsupported or unsuccessful. Tests cover cancellation, write failure, corruption and progress.
- **L6** — `apps/configurator/src/app.tsx:113`: Validate config, keys and ISO before offering Save. A second user gesture opens the picker, retaining browser activation. Dialog cancellation has a separate status. Nonempty existing files are refused before createWritable; visible copy warns that the browser cannot distinguish an existing empty file from a new file. Tests cover ordering, cancelled dialog and refusal.
- **L7** — `apps/configurator/src/app.tsx:7`: Per-field errors name visible labels, set aria-invalid, use each field’s own error description, and focus the first invalid field after re-enabling the form. Required fields have required attributes. noValidate permits importing a full config without completing its replacement form; schema validation and an explicit acknowledgement check still gate saving. Axe and invalid-field focus tests pass.
- **L8** — `apps/configurator/src/app.tsx:149`: Public copy removes internal decision numbers and founder hostnames, uses “Erase this disk”, and removes USB from the internal-rule menu (the shared schema still accepts it to match Rust). View and export controls expose the exact private TOML for CLI reuse.
- **L9** — `apps/configurator/public/_headers:1`: Committed static-host CSP including frame-ancestors none, nosniff and no-referrer; Vite copies it into dist. Hosts must support this headers-file convention or translate it to equivalent response headers.

### Manual evidence still required

Not performed or claimed in this checkout:

- Real-browser network capture with secret canaries: static assets only; no secrets in requests, URLs, logs, storage, uploads or third-party traffic. Confirm enforced hosting CSP and built SRI.
- Keyboard and screen-reader pass, contrast and mobile wrapping in a rendered browser. jsdom axe disables contrast because it has no layout engine.
- Multi-GiB save and Blob fallback on supported browsers, with memory/disk observations and saved-output verification.
- Real save-dialog cancellation, mid-copy cancellation, disk-full/write-failure and read-back-failure runs; confirm partial-file removal where available and manual cleanup guidance elsewhere.

The signed-release task and this manual evidence are prerequisites to completion;
this remediation does not declare #VOBP4T8 complete. No secrets, remote machines,
pushes, PRs or deployment were used.

### Validation

All commands run on `db-xps-02`, checkout
`/home/lode/.t3/worktrees/vegetableos/t3-0d80c76b`. Final validation results:

- `mise run check`: passed, including Rust fmt/clippy/build/tests, TS typecheck/build/tests, JS licences, Markdown links and script tests. Final transcript: `/tmp/vob-p4t8-check-final3.log`.
- `mise run deny`: passed; advisories, bans, licences and sources OK (existing duplicate-crate and unused-allowance warnings). Transcript: `/tmp/vob-p4t8-deny.log`.
- `cargo test -p veg-cli`: 78 passed, 2 existing ignored PTY tests; `/tmp/vob-p4t8-cli.log`.
- `cargo test -p veg-common`: 22 unit and 2 integration tests passed; `/tmp/vob-p4t8-common.log`.
- `pnpm --filter @vegetableos/install-config test`: 91 passed, including shared schema and byte-parity vectors, cancellation and read-back corruption; rerun by the final gate.
- `pnpm --filter configurator test`: 6 passed, including axe in both modes, field focus, hub-block refusal, form-to-Rust fixture, save ordering, dialog cancellation and existing-file refusal; rerun by the final gate.
- Built `_headers` compared byte-for-byte with the source. `git diff --check` passed. CLI production code, Rust schema, ISO format and plan are unchanged.

An initial gate run failed while new UI regressions were being developed; those failures were corrected and the final full gate passed. No manual browser evidence is implied by these automated results.

## Round 2 remediation

Branch: `vob/p4/t8-web-configurator-r2`, based on `7c38513` (parent `08648f0`).
This records fixes to the four round 2 Low findings; it is not a new independent
review or a clean-review verdict. No review was delegated.

- **Low 1 — ERASE:** Shared schema and form validation now throw `ValidationError` with a field key. Exact key lookup replaces message-substring routing. Destructive confirmation errors identify and focus ERASE, leaving Target valid. Regression test covers the real form submission.
- **Low 2 — imported config and ISO:** Config validation failures for imported bytes are explicitly attributed to the config input. Missing ISO and every `locate()` failure carry the ISO key independently of config import. Tests use a valid imported config with missing and corrupt GPT input and assert ISO error text, invalid state and focus.
- **Low 3 — hub block and integers:** Oversized hub blocks carry the hub-block key. All four numeric inputs use `step=1`; the encoder checks active fields for nonempty safe integers before TOML encoding and reports the numeric field with “Enter a whole number.” Tests cover hub-block size and decimals in use cap, expiry and both disk-size bounds, including focus and absence of Save.
- **Low 4 — accessible names:** Help and error elements are siblings of labels for every field, select, textarea and checkbox. Explicit `htmlFor` and per-control `aria-describedby` remain. Tests assert exact accessible names before/after errors, help/error descriptions and no `small` elements inside labels, including acknowledgement and wipe checkboxes. Axe runs in both form modes.

### Validation

Run locally on `db-xps-02`, checkout
`/home/lode/.t3/worktrees/vegetableos/t3-33b35d35`:

- `mise run check`: passed (Rust fmt/clippy/build/tests, JS formatting/lint/typecheck/build/tests, dependency policy, Markdown links and script tests); transcript `/tmp/vob-p4t8-r2-check.log`.
- `mise run deny`: passed, advisories, bans, licences and sources OK; existing duplicate-crate and unused-allowance warnings. Transcript `/tmp/vob-p4t8-r2-deny.log`.
- `pnpm --filter @vegetableos/install-config test`: 91 passed; `/tmp/vob-p4t8-r2-install-config.log`.
- `pnpm --filter ./apps/configurator test`: 15 passed; `/tmp/vob-p4t8-r2-configurator.log`.
- After removing redundant JSX fragments, `pnpm exec biome format .`, `pnpm exec biome lint apps/configurator/src packages/install-config/src/index.ts`, `pnpm -r typecheck`, `pnpm -r build` and `pnpm -r test` all passed; workspace JS transcripts `/tmp/vob-p4t8-r2-typecheck.log`, `/tmp/vob-p4t8-r2-build.log` and `/tmp/vob-p4t8-r2-js.log`.
- `git diff --check`: passed.

An initial focused run exposed a whitespace-only description assertion mismatch;
the initial full gate exposed unsupported `exact` options on role queries in the
new tests. Both test issues were corrected before the final validation run.
The plan remains unchanged. The manual browser evidence and signed-release work
listed above remain outstanding; no new manual evidence or task-completion claim
is made. No SSH, credentials, pushes, PRs or deployment were used.

## Original round 1 review (verbatim)


# Review of #VOBP4T8 (c1248f9 against 2e5e1e1): not a clean review

There are four medium findings to fix. No exfiltration path turned up. The FAT16 writer is byte-identical to the CLI, and the GPT checks match. Most of the problems are about parity and clarity, not security.

**Tests I ran on this host:**
- `pnpm --filter @vegetableos/install-config test`: 47 passed.
- `pnpm --filter ./apps/configurator test`: 1 passed.
- `cargo test -p veg-cli`: 77 passed, 2 ignored.
- I also ran a production `vite build` to check the CSP and SRI. Its `dist/` output is gitignored.

## What checks out

- **No exfiltration path.**
  - The built `dist/index.html` keeps the meta CSP: `default-src`, `connect-src` and `script-src` are all `'self'`, plus `form-action 'none'` and `base-uri 'none'`.
  - There are no inline scripts, and the entry JS and CSS carry SHA-384 SRI.
  - I found no `fetch`, storage use, analytics or remote fonts. Error text never echoes input; the test checks this with a `SECRET` canary.
  - Runtime dependencies are only `react`, `react-dom` and `smol-toml`.
- **FAT16 parity.** `configPartition` (`packages/install-config/src/index.ts:348-403`) matches `veg_common::media::fat::image` field for field: BPB, the two FATs, LFN checksum, the 1980 timestamp (0x21) and the v2 SHA-256 at offset 62. Both sides check the same `browser-parity.json` manifest and digests.
- **GPT handling.** `locate()` (`media.ts:11-92`) mirrors the Rust `locate_gpt` and `config_extent` (CRCs, backup at end of file, primary and backup agreement, bounds, overlap, FAT identity). It is tested against the shared `iso-rejections.v1.txt` vectors.
- **Streaming.** The File System Access path copies 1 MiB chunks and keeps one 16 MiB partition in memory. The Blob fallback is built from slices of the source file, and output is aborted on any error. The doc admits the browser may still hold large data internally.
- **The download deferral is honest and safe.**
  - The download button is disabled and labelled "(not configured)".
  - The UI says plainly that local GPT checks "do not authenticate the publisher".
  - No trust root is invented, and no user-supplied checksum is passed off as authentication.
  - `docs/personalised-install.md:518-527` lists what must exist before downloads are turned on.
- **The stick-is-a-key warning** comes before the form, and a required acknowledgement checkbox gates the save.

## Medium

1. **The CLI's `--config` + `--hub-block` flow has no browser equivalent, and the hub block is silently dropped** (`apps/configurator/src/app.tsx:112-117`).
   - When a `vegos.toml` file is chosen, the page uses its raw bytes and never reads the `hub_block` file, even though that field is still shown.
   - **v1 hub:** `cloudflare` is optional (`index.ts:251`), so the page quietly produces hub media with no tunnel or Access settings.
   - **v2 fleet profile without a hub block:** it fails with a generic message, while `veg iso personalize --config fleet.toml --hub-block hub.toml` succeeds (`crates/veg-cli/src/iso.rs:51-84`).
   - Even if this were wired up, the CLI re-serialises with `toml::to_string` and the browser with smol-toml's `stringify`. The bytes, and the v2 digest, would differ for that input pair.
   - **Fix:** either reject a hub block when a config file is chosen, or implement import with a defined serialisation and add a `config + hub-block` vector to `browser-parity.json`.

2. **The browser accepts a target that this base's CLI and installer reject** (`index.ts:38-42`, `app.tsx:287`, `290-303`).
   - The Rust `Target` enum in `crates/veg-common/src/install_config.rs:77-81` only has Blank, Serial and Rule.
   - So the page can build "largest internal SSD" media that `veg iso personalize` refuses for the same input, and that the installer would refuse at boot.
   - The doc admits this (`docs/personalised-install.md:529-533`), but the UI still offers the option.
   - **Fix:** hide the option until the decision 46 work is underneath this commit.
   - **The rebase must add:**
     - `Target::Largest` (version, largest, wipe) in the Rust schema, including fleet `overrides[].target`.
     - The `veg iso` wizard path for it.
     - The #VOBP3T8 installer's selection and abort logic.
     - A shared parity fixture using `largest` in `browser-parity.json`.
     - Shared rejection vectors for: `wipe = false`, extra keys, wrong version, and a bad `largest` value.
     - Removal of the "until rebased" paragraph.

3. **CLI parity is proven only for two passing inputs; there are no shared schema-rejection vectors.**
   - The JS validator (`index.ts:236-330`) is a hand-written copy of the Rust one: `validHub`, the SSH key framing, `dns`, the claim checks, TOML parser quirks.
   - Any drift produces media that one side accepts and the other rejects. That shows up only when the installer aborts on the target machine.
   - **Fix:** add a schema-vector file read by both `cargo test` and vitest (like `iso-rejections.v1.txt`): each input with expected accept/reject. Also add a test that runs form-generated TOML through the Rust `MediaConfig::parse`.

4. **The deferred requirement is not tracked in the plan.** `plans/beta-phased-plan.md` is not in the diff, yet three things in the #VOBP4T8 entry (lines 1401-1410) are unmet:
   - downloading the published ISO and verifying its checksum and signature;
   - the network-capture evidence;
   - a real-browser accessibility pass (the doc lists these as not done, `docs/personalised-install.md:556-564`).

   **The plan should add** a task, ideally the release task that comes before this one, that:
   - defines the release origin, a checksum manifest, and a signature format and key (for example Ed25519, which WebCrypto can verify);
   - pins that key in both the CLI and the page;
   - adds streaming SHA-256 in JS (WebCrypto has no incremental digest) and CORS on the release host;
   - narrows `connect-src` to that exact origin;
   - adds signed-release rejection vectors shared by Rust and JS.

   The #VOBP4T8 checkbox should stay open until that lands. Until then, the manual evidence (network capture with secret canaries, screen-reader pass, multi-GiB save, cancel and write-failure runs) should be recorded in `reviews/p4/VOBP4T8.md`.

## Low

5. **No progress, cancel or verification on multi-GiB writes** (`app.tsx:121`; `media.ts:100-134`).
   - The progress callback passed is `() => {}`, so the status says "Validating local config and ISO…" for the whole copy. There is no `<progress>` and no way to cancel.
   - The CLI re-reads and verifies its output (`iso.rs:150-160`). The browser could re-open the saved file after closing it, re-run `locate()`, and compare the partition hash.

6. **The save dialog opens before validation** (`app.tsx:106-111`).
   - The owner picks a destination, then gets a validation error.
   - Cancelling the dialog shows the misleading "Personalisation stopped… ISO GPT checksums" message.
   - An existing file is silently overwritten, whereas the CLI refuses an existing output path.

7. **Accessibility of errors (WCAG 3.3.1 and 3.3.2)** (`app.tsx:27`, `142-146`, `416`).
   - Errors name TOML paths ("Check owner.ssh_keys.") instead of the visible labels.
   - Nothing sets `aria-invalid` or moves focus to the field at fault.
   - Every input's `aria-describedby` points at the same page-wide alert.
   - Required fields (hostname, SSH keys, join secret, expiry, use cap) have no `required` attribute.
   - Axe passes in jsdom, but with the contrast rule off. My reading of the CSS is that contrast is fine (#44403c on #fafaf9 is about 10:1).

8. **Copy on a public page** (`app.tsx:278`, `292`, `300`, `323` vs `343`).
   - It names an internal decision number and the founder's own host: "Decision 46 permits erasing the internal disk on veg-xps-01".
   - The wipe checkbox says "I explicitly set wipe = true", which is TOML jargon.
   - The rule bus list offers `usb`, but the help text says "Only internal disks can match a rule, regardless of bus", while the serial help says USB disks must use the serial option.
   - `docs/personalised-install.md:510` says to "pass that same TOML to the CLI for identical output", but the page has no way to view or export the TOML it generated.

9. **Hosting headers are only documented.** `frame-ancestors 'none'` and `nosniff` are described in the doc, but no headers file for the static host is committed. Add one alongside the deploy work.

Nothing breaks the garden-vocabulary rule: code and identifiers use plain words.

## Round 3 remediation

- **Low 1 (round 3), unmapped errors blamed the config import:** `fallbackFields` in `apps/configurator/src/app.tsx`
  sends an error with no field of its own to the config import only when a config file was chosen, otherwise to
  the fleet overrides JSON when it is non-empty, and otherwise to no single field, with a form-level message and
  focus on the alert. A unit test covers all three cases. (A full jsdom form test is not possible here: jsdom's
  `FormData` does not see files assigned in tests, and fleet mode requires an imported hub block.)

## Review rounds

- Opus command form: `claude -p "<OPUS template>" --model opus`; skills per the plan's `OPUS(#VOBP4T8; ...)` line: `code-review`, `security-review`, `ui-ux-pro-max`, `design:accessibility-review`; focus: no exfiltration path, CLI parity, clarity.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T8.round1.opus.txt) | NOT CLEAN (4 medium, 5 low) | a config plus hub block was silently dropped; the browser accepted a target the CLI rejects; no shared schema-rejection vectors; deferred download verification not tracked in the plan |
| Opus 2 | [`round2`](VOBP4T8.round2.opus.txt) | NOT CLEAN (4 low) | error messages pointed at the wrong field (ERASE, imported config, unmapped errors); help and error text read as part of field names |
| Opus 3 | [`round3`](VOBP4T8.round3.opus.txt) | NOT CLEAN (1 low) | some form errors fell back to the "Existing vegos.toml" input even when nothing was imported |
| Opus 4 | [`round4`](VOBP4T8.round4.opus.txt) | **CLEAN REVIEW** | none |
| Restack | [`VOBP4-restack-p3t6`](VOBP4-restack-p3t6.opus.txt) | NOT CLEAN (1 high, 1 medium, 2 low) | chain-level review of the restack onto #VOBP3T6; none of its findings name this task |
| Rework | [`VOB-integration-r2`](VOB-integration-r2.opus.txt) | CLEAN REVIEW | this task changes nothing in `templates/`, `deploy/smokescreen/`, `workspace.rs` or `docs/workspaces.md`; it builds 3.2.0 unchanged |

**Final verdict: CLEAN REVIEW** (Opus round 4). The later restack onto #VOBP3T6 was reviewed only at chain level (`VOBP4-restack-p3t6`, then `VOB-integration-r2`, CLEAN); neither raised a finding against this task.

## Outstanding evidence

- Real-browser network capture with secret canaries: static assets only, nothing secret in requests, URLs, logs, storage or third-party traffic; confirm the enforced hosting CSP and built SRI.
- Keyboard and screen-reader pass, contrast and mobile wrapping in a rendered browser (jsdom axe cannot check contrast).
- Multi-GiB save and the Blob fallback on supported browsers; save-dialog cancel, mid-copy cancel, disk-full and read-back-failure runs.
- The signed-release task (download, checksum and signature verification) is a prerequisite to completing #VOBP4T8 and is still not in `plans/beta-phased-plan.md`; the parent owns adding it. The plan checkbox stays open until it lands.
