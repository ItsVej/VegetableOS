# Review record: #VOBP7T5

- Branch: `vob/p7/t5-signed-releases`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `6dc410780b587b2ea7ea9be1fb69486b827f66c1`.
- Restacked reviewed SHA before review-record insertion: `9289590857dd5bcf32a062a7ec57a0e40d7c98e1` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

Production release key provisioning/backup and trusted pin swap; owner tag protection/public GHCR checks; real tag build, actual ISO size measurement, signed release publication and CLI/browser downloaded ISO/manifest/signature verification.

Integration changes and their independent review: `reviews/p8/restack-p6-p8.md` (added by P8T3).

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP7T5.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP7T5 (signed releases and configurator download) in ItsVej/VegetableOS. Load and apply repository guidance (CLAUDE.md, AGENTS.md; install-media decisions 34-36, 39-41) and the code-review, security-review and tdd skills directly (no subagents). Inspect only git diff ca3a69a a523591, the plan entry #VOBP7T5 in plans/beta-phased-plan.md, reviews/p4/gate.md M2, and the handoff /tmp/vob-p7t5-handoff.md. Parent decisions to respect (not findings): GitHub-hosted release builds (pending founder confirmation), file-pick verification because GitHub release downloads send no CORS headers (connect-src stays 'self'), owner-run offline publish with the owner's gh session. Focus: Ed25519 signature verification correctness in Rust (ring) and browser (WebCrypto) — exact bytes signed/verified, canonical form, key pinning and the TEST pin refusal in publish, unknown-field and format-version refusal; streaming SHA-256 of the full ISO before any personalisation/write, no bypass, mismatch handling; key handling in keygen/sign/publish (permissions, symlinks, repo paths, zeroisation, never in CI); release.yml permissions/triggers and its workflow-policy entry; publish's artifact selection (exact tag + commit, GHCR digest check) and TOCTOU; 2 GiB asset limit; test vectors adequacy (good, bad signature, wrong key, swapped ISO, unknown key, wrong format) in both Rust and UI; docs accuracy. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-common -p xtask --locked --offline', 'pnpm --filter configurator test', 'node --test scripts/workflow-escalation.test.mjs'. Report findings by severity with file:line. If nothing actionable remains apart from the live signed release, state 'CLEAN REVIEW apart from the live signed release'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter configurator test:*)" "Bash(node --test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T5.round1.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
I didn't sign this off as clean. One Medium finding needs a code change, and a few Low ones are listed below. I reviewed only `ca3a69a..a523591`, the plan entry, gate M2 and the handoff, against the parent decisions (hosted builds, picking files locally instead of fetching, owner-run publish). No subagents were used.

**Tests I ran, all passing locally:**
- `CARGO_INCREMENTAL=0 cargo test -p veg-common -p xtask --locked --offline release`: `shared_vectors` and `key_guards` pass.
- `pnpm --filter configurator test`: 22 of 22 pass.
- `node --test scripts/workflow-escalation.test.mjs`: 28 of 28 pass.

I also tried to recheck each fixture signature against the pinned key with Node WebCrypto, but that command needed approval and didn't run. So I haven't confirmed independently that the `unknown-key` and `wrong-format` signatures are valid.

## Medium

**M1. Every verifier this revision ships trusts a key whose private half is public.**
- **Where:** `releases/keys.json:4-5`, `crates/veg-common/src/release.rs:391,517-531`, `apps/configurator/src/release.ts:258,308-317`, `xtask/src/release.rs:1072-1078`.
- **Problem:** `keys.json` is the production pin list, and the release build bundles it through `include_str!` and the JSON import. It contains only the TEST key, whose seed `fixtures/releases/README.md` publishes (32 bytes of `0x01`).
- **Scenario:** anyone can produce a schema-valid `manifest.json` and signature for a backdoored ISO. The `url` field only has to match a string, not where the file actually came from. The deployed configurator and `xtask release verify` would both say "Validated" and the stick would get personalised. That breaks the plan's stated goal: "owners can trust a downloaded ISO without trusting the website."
- **Docs are wrong here:** `docs/releases.md` says "no production release can be authenticated by that key". Verifiers accept it exactly like a production key. Only `publish` refuses it.
- **The `publish` guard is too narrow:**
  - It only checks the signing key's label, with `!k.label.contains("TEST")`.
  - It doesn't refuse when the TEST entry is still in the pin set. The rotation docs say "add the next public key", so after the first production key is added beside the TEST entry, verifiers would keep trusting the public seed.
  - It matches a label substring, not the actual key.
- **Fix:**
  - Ship `releases/keys.json` as `[]`, so verifiers fail closed with "no release key pinned" until the owner pins a production key.
  - Move the TEST public key into `fixtures/releases/keys.json`, and pass the key set in: `verify_with(keys, …)` in Rust and a `keys` parameter on `verifyRelease` in the UI. Tests use the fixture set; production uses the pinned one.
  - In `publish`, and ideally in a unit test, refuse whenever the pin set contains the fixture public key, compared by bytes.
  - Correct the sentence in `docs/releases.md`.

## Low

- **L1. A signature or checksum failure is reported as "Check Local generic ISO."** (`apps/configurator/src/app.tsx:172-178` with `report` at `:107-122`). The message "Release verification failed" is thrown away. Users can't tell a bad signature from a corrupt ISO or a wrong manifest, and no error is attached to the manifest or signature fields. The UI test asserts the generic text, which hides this. Show a specific release-verification message.
- **L2. `locate(iso)` reads the ISO before it's authenticated** (`app.tsx:166-171`). Nothing is written, so the "verify before any personalisation or write" requirement still holds. Still, running `verifyRelease` first would avoid parsing unauthenticated media at all, and costs nothing.
- **L3. The test vectors don't pin down why each case is refused.**
  - Rust `shared_vectors` (`release.rs:560-583`) only asserts `is_ok() == (name == "good")`. The UI only asserts `rejects.toThrow()`. So `unknown-key` and `wrong-format` would still pass if their signatures were broken, and they don't show that schema refusal works on its own.
  - Missing vectors:
    - a validly signed non-canonical manifest (whitespace or reordered keys), so the canonical-form check is never exercised;
    - a signature file with a trailing newline or uppercase hex.
  - Missing test: `publish` refusing the TEST or an unpinned key. This is a stated focus and has no test.
  - Fix: assert the error kind ("release signature refused" vs schema or noncanonical), and add the two vectors.
- **L4. The Rust and browser verifiers can disagree on `created`** (`release.rs:490-495` vs `release.ts:302-303`). Rust accepts any 20-character string the `time` crate parses as RFC 3339, which likely includes a lowercase `t`/`z` and leap second `:60`. The UI requires `^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$`. `publish` always writes the strict form, so this only matters for hand-made manifests. Apply the same regex in Rust so the two verifiers accept exactly the same bytes.
- **L5. `publish` doesn't confirm the remote tag still points at the local commit** (`xtask/src/release.rs:1079-1094,1144-1153`). The run is matched to the local `refs/tags/{tag}` commit, but `gh release create --verify-tag` attaches the release to whatever the remote tag points at now. If the tag was moved after the build (protection not applied or bypassed), the release lands on a different commit than the one the manifest names. Resolve the remote tag with `gh api repos/{REPO}/git/ref/tags/{tag}`, peel it to a commit, and require it to equal `sha` before creating the release.
- **L6. "Read buffers zeroized" in the handoff is accurate, but it's only the read buffer.** The ring `Ed25519KeyPair` in `load_key` and the PKCS#8 bytes `keygen` generates (`xtask/src/release.rs:1021-1032`) aren't zeroised. That's acceptable for an owner-run offline tool. Just don't let the docs or PR description claim more than this.

## Checked and found sound
- **Exact bytes signed and verified:**
  - Rust verifies the raw input only after `parse` confirms `canonical() == bytes`.
  - The UI verifies the raw bytes after `JSON.stringify(m) === text` and an exact, ordered key check.
  - Because the string fields are restricted to plain ASCII patterns, both sides accept the same canonical form.
  - Duplicate keys are refused on both sides: serde rejects a duplicate field, and in the UI the stringify comparison fails.
- **Unknown fields and format version:** `deny_unknown_fields` and `exact()` refuse unknown fields, and `format == 1` is required in both. The signature must be exactly 128 lowercase hex characters (enforced in the UI, and by ring's length check in Rust).
- **ISO hashing:** the full ISO is hashed in 1 MiB pieces, its size is compared first, and verification has to succeed before `setPrepared`. Changing a form field clears `prepared`, and there's no unsigned bypass.
- **2 GiB limit:** `2^31 - 1` is enforced the same way in the workflow, Rust and UI.
- **`release.yml`:**
  - Triggers on `v*` tags only, with `contents: read` at both workflow and job level.
  - Actions are pinned by SHA, `persist-credentials: false`, and no secrets or signing are involved.
  - The policy entry plus its seven mutation fixtures lock in the trigger, runner and permissions.
- **Key file handling:** `keygen` creates the key with `create_new` at 0600. `sign` and `publish` refuse paths inside the repository, symlinks, non-regular files, and keys readable by group or others.
- **Artifact selection:** `publish` picks the run by workflow, `push` event, success, exact tag name and commit. It downloads into a private tempdir, cross-checks the artifact's own checksum file, and compares the image digest with the one used for the ISO build, failing closed. CSP keeps `connect-src 'self'`.

Fixing M1 is the one code change I'd require before calling this clean. After that, what's left is the live signed release, plus the L items if you want them.
````

### Round 2

[Raw Opus output](VOBP7T5.round2.opus.txt).

```bash
claude -p "Round 2 confirmation of PR #VOBP7T5 (signed releases and configurator download) in ItsVej/VegetableOS. Apply code-review, security-review and tdd directly (no subagents). Round 1 findings: /home/lode/.t3/vob-review-archive/VOBP7T5.round1.opus.txt (M1 production pin list held the public TEST key; L1 generic error; L2 locate before verify; L3 vectors do not pin refusal reasons + missing vectors + publish refusal test; L4 created regex parity; L5 remote tag commit check; L6 zeroisation claims). The task was rebased onto #VOBP7T3 a9185c7 and amended to d48f68b: review git diff a9185c7 d48f68b; notes under 'Round 1 remediation' in /tmp/vob-p7t5-handoff.md. Verify each fix, that production verifiers fail closed with an empty pin set, publish refuses the fixture key by bytes, Rust and browser accept exactly the same bytes, and release.yml is accepted by both the JS policy and the Rust publisher contract. Parent decisions (not findings): GitHub-hosted release builds, file-pick verification, owner-run offline publish. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-common -p xtask -p veg-publisher --locked --offline', 'pnpm --filter configurator test', 'node --test scripts/workflow-escalation.test.mjs'. State 'CLEAN REVIEW apart from the live signed release' if that is all, else findings by severity with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter configurator test:*)" "Bash(node --test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T5.round2.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not a clean review.** Every round 1 fix holds up, and nothing is Medium or higher. There are three Low findings left: two are byte-acceptance mismatches between the Rust and browser verifiers that you asked me to rule out, and one is stale UI copy.

## Low

**L1. The browser accepts dates that Rust refuses.** `apps/configurator/src/release.ts:74-75` vs `crates/veg-common/src/release.rs:104-117`
- **Problem:** the browser checks the `created` shape with a regex, then calls `Date.parse(...)`. Rust checks the same shape, then parses with `time`'s RFC 3339 parser, which checks real calendar dates.
- **Where they disagree:**
  - V8's ISO parser accepts any day from 1 to 31, so `2026-02-30T00:00:00Z` becomes 2 March.
  - The ECMAScript spec allows hour `24:00:00`.
  - Rust refuses both.
- **Scenario:** if the key holder signs a manifest with `created = "2026-02-30T00:00:00Z"`, the configurator says it's valid and `xtask release verify` refuses it. Only the key holder can trigger this, and `publish` always writes `date -u` output, so it isn't exploitable. It does break "exactly the same bytes", though.
- **Caveat:** I couldn't run a Node probe to confirm this (writing and running the probe file needed approval). It's based on V8's documented parsing behaviour.
- **Fix:** make the browser check that the value round-trips, i.e. `new Date(c).toISOString() === c.replace("Z", ".000Z")`. Add Feb-30 and `T24` cases next to the lowercase-`t`/`z` and `:60` tests on both sides.

**L2. The browser accepts a manifest that starts with a UTF-8 BOM; Rust refuses it.** `apps/configurator/src/release.ts:51`
- **Problem:** `TextDecoder("utf-8", { fatal: true })` drops a leading BOM by default (`ignoreBOM: false`). So `text` comes out canonical and `JSON.stringify(m) === text` passes. The signature is then checked over the raw `bytes`, BOM included. `serde_json::from_slice` refuses a BOM.
- **Scenario:** a signed `EF BB BF` + canonical manifest passes in the browser and is refused by the CLI. Same reachability as L1 (key holder only).
- **Fix:** use `{ fatal: true, ignoreBOM: true }`, or refuse when `bytes[0] === 0xEF`. Add a validly signed BOM vector to `fixtures/releases`.

**L3. The UI still says a TEST key is pinned.** `apps/configurator/src/app.tsx:305`
- "This revision pins a TEST key only; production releases require the owner to replace it" is wrong after the M1 fix. The production pin set is `[]`, and the banner says "No release key pinned yet".
- **Fix:** say that no key is pinned and verification refuses until the owner pins a production key.

## Round 1 fixes verified
- **M1:**
  - **Pins:** `releases/keys.json` is now `[]`.
  - **Rust fails closed:** `verify` → `verify_with`, which refuses an empty set with "no release key pinned" before parsing anything. A test asserts this through `verify(b"", "")`.
  - **Browser fails closed:** `App` defaults to the production pins, and `verifyRelease([])` refuses with "No release key pinned yet". There's a test for that.
  - **Publish refuses the fixture key by bytes:** `publish_key_allowed` (`xtask/src/release.rs`) checks bytes, not labels. It refuses an empty set, the fixture key anywhere in the set (including next to a production key), and an unpinned signer, then accepts a matching key that isn't the fixture.
  - **Test link:** the test loads `fixtures/releases/keys.json`, so it also proves the hardcoded fixture hex matches that file.
- **L1 and L2:** each failure is reported on its own field with its own message. Verification runs before `locate(iso)`, and failing vectors assert `locate` wasn't called.
- **L3:** both suites assert the exact refusal reason for all 8 vectors plus the swapped ISO. The new non-canonical, trailing-newline and uppercase-signature vectors are refused the same way on both sides, and nothing is trimmed.
- **L4:** both sides now enforce the same shape. L1 above is the remaining gap in calendar checking.
- **L5:** `check_remote_tag` peels tags in at most 16 steps and requires the commit to equal the manifest commit right before `gh release create`. Tests cover lightweight and annotated tags, matches, mismatches, non-commit objects and API failures.
- **L6:** the docs now state the zeroisation limits accurately.
- **Rest of browser/Rust parity:**
  - The `tag`, `commit`, `size`, `sha256`, `url`, `ref` and `digest` rules match.
  - Signatures must be exactly 128 lowercase hex characters on both sides.
  - Both refuse duplicate keys, escaped strings, floats and trailing whitespace.
  - Neither treats a malformed pinned key as trusted. On a mixed list, Rust skips the bad entry and the browser throws; you control the list, so this is informational only.
- **`release.yml`:** accepted by the JS policy (37 of 37 tests) and by the Rust publisher contract (`committed_workflows_pass_real_tree…` and `release_workflow_contract_refuses_escalations`).
  - Both sides enforce the exact triggers, exact workflow and job permissions, and the `ubuntu-24.04` runner. `persist-credentials: false` is set.
  - The tag reaches the script only through `env` and is checked against a regex. Actions are pinned by SHA, and no secrets or write permissions are used.

## Tests run (local worktree, host db-xps-02)
- `CARGO_INCREMENTAL=0 cargo test -p veg-common -p xtask -p veg-publisher --locked --offline`: all pass (one test ignored, as it already was).
- `pnpm --filter configurator test`: 28 of 28 pass.
- `node --test scripts/workflow-escalation.test.mjs`: 37 of 37 pass.

None of the three findings blocks merge on security grounds, but fixing L1 and L2 is needed before the "same bytes in Rust and the browser" claim holds. The live signed release is still outstanding, as the handoff says.
````

### Round 3

[Raw Opus output](VOBP7T5.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP7T5 (signed releases) in ItsVej/VegetableOS. Apply code-review, security-review and tdd directly (no subagents). Round 2 (/home/lode/.t3/vob-review-archive/VOBP7T5.round2.opus.txt) left L1 created-date parity (Feb-30, T24), L2 UTF-8 BOM parity, L3 stale UI copy. The task was rebased onto #VOBP7T3 dc141a0 (repository-keyed policy/workflows.json) and amended to 44dd592: review git diff dc141a0 44dd592, focusing on the fixes and on the release.yml contract now living under the ItsVej/VegetableOS key in both the JS policy and the Rust publisher. Notes under 'Round 2 remediation' in /tmp/vob-p7t5-handoff.md. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-common -p xtask -p veg-publisher --locked --offline', 'pnpm --filter configurator test', 'node --test scripts/workflow-escalation.test.mjs'. State 'CLEAN REVIEW apart from the live signed release' if that is all, else findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter configurator test:*)" "Bash(node --test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T5.round3.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Verdict line (quoted):

> Once L1′ is fixed, I expect this to be a CLEAN REVIEW apart from the live signed release.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not a clean review.** L2, L3 and most of L1 are fixed, and the `release.yml` contract holds under the repository key on both sides. One Low finding remains, and it's what's left of L1.

## Low

**L1′. Rust accepts a month-end leap second; the browser refuses it.** `crates/veg-common/src/release.rs:111-115` vs `apps/configurator/src/release.ts:73-75`
- **Cause:** `time` 0.3.55 (the version in `Cargo.lock`) accepts RFC 3339 `23:59:60` on the last day of a month in UTC. It reads it as `23:59:59.999999999` (see `time-0.3.55/src/parsing/parsable.rs:858-884`, `is_valid_leap_second_stand_in`). In the browser, `Date.parse` returns NaN for any second of `:60`.
- **Scenario:** a key holder signs `created = "2026-06-30T23:59:60Z"`. `xtask release verify` accepts it and the configurator refuses it. The existing `:60` vector (`2026-11-02T00:00:60Z`) isn't at the end of a month, so it can't catch this.
- **Reach:** only the key holder can trigger it, and `publish` writes `date -u`, which never emits `:60`. Like round 2's L1/L2, it isn't exploitable, but it breaks the "same bytes in both verifiers" claim.
- **Fix:** in `validate`, refuse `&self.created[17..19] == "60"` (or require the time to round-trip through the parser). Add `2026-06-30T23:59:60Z` to both created-refusal lists: `release.rs:205-210` and `release.test.tsx:85`.

## Round 2 fixes verified
- **L1 (Feb-30 and T24):** the browser now requires the value to round-trip through `toISOString()` (`release.ts:75`). Both suites refuse `2026-02-30T00:00:00Z` and `T24:00:00Z`, alongside lowercase `t`/`z` and the mid-month `:60`.
- **L2 (BOM):** the browser decoder now uses `ignoreBOM: true` (`release.ts:51`), so `JSON.parse` sees the BOM and fails. The new `bom` vector is in both the Rust shared vectors and the UI table, and both assert "invalid release manifest". The UI case also asserts that `locate` and `personalize` are never called.
  - I couldn't confirm independently that `bom.json` starts with `EF BB BF` and carries a valid signature from the fixture key, because my Node check needed approval. The handoff says this was checked. If that vector were simply unsigned, the browser test would have passed even before the fix.
- **L3 (UI copy):** `app.tsx:304-306` now says no release key is pinned and verification refuses until the owner pins one. The TEST-key wording is gone.
- **`release.yml` contract after the rebase:** the contract now lives under `repositories["ItsVej/VegetableOS"]` in `policy/workflows.json`. Rust embeds that file and looks the repository up case-insensitively, and the JS checker reads the same key.
  - Both sides enforce exactly the `push` trigger with `tags: ["v*"]`, exactly `contents: read` at workflow and job level, and the pinned `ubuntu-24.04` runner. An `ubuntu-latest`, `vegetableos-ci` or self-hosted runner is refused for this job.
  - Actions are SHA-pinned and checkout uses `persist-credentials: false`. The tag reaches the script only through `env` and is regex-checked.
  - Other repositories still fall back to the conservative default policy.
  - Extracting `pinned_action` changes no behaviour, and no other workflow contract gained a top-level `permissions` or `runner` key.
  - On job permissions, JS compares with `JSON.stringify` (sensitive to key order) and Rust compares `Value`s (not). JS is the stricter side, the same as the existing `review.yml` check, so this is informational only.

## Tests run (local worktree `/home/lode/.t3/worktrees/vegetableos/t3-a0450627`)
- `CARGO_INCREMENTAL=0 cargo test -p veg-common -p xtask -p veg-publisher --locked --offline`: all pass (one test ignored, as before).
- `pnpm --filter configurator test`: 31 of 31 pass.
- `node --test scripts/workflow-escalation.test.mjs`: 37 of 37 pass.

Once L1′ is fixed, I expect this to be a CLEAN REVIEW apart from the live signed release.
````

### Round 4

[Raw Opus output](VOBP7T5.round4.opus.txt).

```bash
claude -p "Round 4 confirmation of PR #VOBP7T5 in ItsVej/VegetableOS. Apply code-review and tdd directly. Round 3 (/home/lode/.t3/vob-review-archive/VOBP7T5.round3.opus.txt) left L1-prime: Rust accepted a month-end leap second. Review git diff 44dd592 HEAD (crates/veg-common/src/release.rs, apps/configurator/src/release.test.tsx). You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-common --locked --offline' and 'pnpm --filter configurator test'. State 'CLEAN REVIEW apart from the live signed release' if that is all, else findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(pnpm --filter configurator test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T5.round4.opus.txt 2>&1
```

Transcript occurrences: 1; repeated invocations use the same command.

Verdict line (quoted):

> **CLEAN REVIEW apart from the live signed release.**

Findings, reviewer-verified fixes and checks (verbatim):

````text
**CLEAN REVIEW apart from the live signed release.**

The round 3 finding (Rust accepted a month-end leap second) is fixed:

- **Rust (`crates/veg-common/src/release.rs:113-114`):** `validate` now refuses any `created` whose seconds are `60`, before `time::OffsetDateTime::parse` runs. The slice `[17..19]` can't panic: the checks just before it (line 105 onwards) already require exactly 20 bytes, all ASCII, and stop on the first failure.
- **Both test suites:** `2026-06-30T23:59:60Z` is now in the refusal list at `release.rs:225` and `release.test.tsx:88`. On the Rust side the test calls `m.validate()` directly and expects `"invalid release manifest"`, so the new case goes through the new check rather than failing somewhere else. The browser already refused this value; its new test just guards against a regression.
- **Same rules on both sides:** Rust and the browser now accept and refuse the same `created` values, including lowercase `t`/`z`, any `:60` second, Feb 30 and `T24`.

Tests, run in this worktree:
- `CARGO_INCREMENTAL=0 cargo test -p veg-common --locked --offline`: all pass (55 + 2 + 0, none failed).
- `pnpm --filter configurator test`: 32 of 32 pass (round 3 had 31; the extra one is the new leap-second case).

I couldn't do the TDD red check, where I'd temporarily remove line 114 and confirm the Rust test fails: the command needed approval and wasn't run. Round 3's reading of `time` 0.3.55 (it accepts `23:59:60` at month end) suggests that without the new check the new case would have parsed and the test would have failed, but I haven't seen it fail myself.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# VOBP7T5 implementation handoff

- Commit: a5235917bdbf5ee7781f96b737c7f3c97e265822
- Subject: #VOBP7T5: Publish signed releases and enable configurator download
- Branch: vob/p7/t5-signed-releases
- Base: ca3a69a (#VOBP7T3); T4 records can be restacked between later.
- Host: db-xps-02 (Linux x86_64).
- Worktree: /home/lode/.t3/worktrees/vegetableos/t3-a0450627
- Working tree clean after commit. reviews/p7/kill-tests.md untouched.

## Changes

- New read-only v-tag-only release.yml, ubuntu-24.04, SHA-pinned actions,
  persist-credentials false. Reuses public GHCR publication from image.yml;
  bounded wait for image availability, then builds ISO by immutable digest.
  Uploads ISO, SHA-256 and built image digest as workflow artifact (7 days).
  Does not sign, publish an image, or create a GitHub Release.
- cargo xtask release keygen/manifest/sign/verify/publish. Uses existing ring
  Ed25519 implementation (no additional crypto implementation). Private PKCS#8
  key exclusive creation at 0600 outside checkout; sign/publish refuse repository
  paths, symlinks, nonregular files and group/world access. Read buffers zeroized.
  Owner publish selects successful tag-push artifact for exact tag/local commit,
  recomputes SHA, checks current GHCR digest against ISO-build digest, validates
  schema/size, signs exact canonical bytes, verifies pin, creates release using
  owner's gh session. No production signing credentials in source or CI.
- veg_common::release shared strict version-1 schema/canonical bytes, exact
  release origin/name, unknown-field refusal, pinned Ed25519 verification,
  streaming ISO verification. Single public pin file releases/keys.json.
  Bundled TEST ONLY pin; publish explicitly refuses it/unpinned keys.
- Configurator uses normal release-page download link + local selection of ISO,
  manifest and detached signature. Mandatory signature and entire ISO SHA-256
  before preparing/saving personalisation, no unsigned local bypass. WebCrypto
  Ed25519 and MIT @noble/hashes 2.0.1 SHA-256 with bounded 1 MiB slices.
  Both existing CSP declarations retain connect-src 'self'. Media format unchanged.
- Shared exact-byte fixtures: good, bad signature, valid wrong-key signature,
  same-size swapped ISO, validly signed unknown field and wrong format version.
  Rust verifier and six UI cases consume them. Biome excludes exact signed bytes.
- Workflow-policy release allowlist and positive/negative fixtures; runbook
  inventory updated; docs/releases.md covers owner procedure, format, key backup,
  rotation/revocation, trust limits, CORS, size and pending founder deviation.

## Validation (all local, CARGO_INCREMENTAL=0)

- mise run install: PASS (frozen lockfile; fresh worktree dependencies).
- cargo test -p veg-common -p xtask release::tests --locked: PASS (2 release tests).
- pnpm --filter configurator test: PASS (4 files, 22 tests).
- cargo clippy -p xtask -p veg-common --all-targets --locked -- -D warnings: PASS.
- mise run check: PASS, exit 0, 162.59 seconds. Includes fmt, full workspace
  clippy/tests/build, TS typechecks/tests/builds, dependency deny, JS licences,
  Markdown links, script tests (including workflow escalation). TS suites:
  install-config 91, UI 40, configurator 22 tests, all passed.
- mise run deny: PASS, exit 0: advisories ok, bans ok, licenses ok, sources ok.
  Existing duplicate-crate/unused allowed licence warnings are nonfatal.
- cargo xtask release verify --manifest fixtures/releases/good.json --signature
  fixtures/releases/good.sig --iso fixtures/releases/good.iso: PASS, exit 0,
  prints 'Verified v0.0.0-test'.
- git diff --cached --check: PASS before commit; git status clean afterward.
- Logs: /tmp/vob-p7t5-{check,deny,ts,rust-test,clippy,cli,install,commit}.log.
- Initial check attempt stopped at JS licences because only configurator deps
  were installed. Repository frozen install resolved it; complete rerun passed.
  Initial targeted tests/lint exposed fixture formatting and fresh wiring issues;
  fixed before successful final runs. No gates weakened.

## CORS and size evidence

Read-only HEAD+GET on 2026-11-02, with Origin https://config.vegetableos.com:
https://github.com/cli/cli/releases/download/v2.83.0/gh_2.83.0_checksums.txt
302 from github.com -> release-assets.githubusercontent.com -> 200.
Neither response included Access-Control-Allow-Origin. Browser fetch is blocked;
file-pick verification chosen, CSP stays self. Raw headers at
/tmp/vob-p7t5-cors.txt and /tmp/vob-p7t5-cors-get.txt (redirect query values are
transient public asset URLs; docs record sanitized origins only).
GitHub docs about-releases: each file must be under 2 GiB. Historical T12 ISO
2,031,865,856 bytes, T14 2,068,981,760 bytes; current size is unmeasured. Workflow
and manifest/publish fail closed at >=2,147,483,648 bytes. If exceeded, slim
operator image before release; no truncation, splitting or altered media format.

## Open questions / live-only work

- Founder confirmation pending: hosted release builds instead of plan's fleet
  runners. Before public visibility, owner must drain/remove VegetableOS fleet
  admission and verify no public/fork jobs can reach owner hardware.
- Production key generation/backup and public pin swap required. Ship updated
  trusted verifier before first real release. TEST pin is intentionally public.
- Owner applies/verifies tag protections and public GHCR, runs tag build, measures
  actual ISO size, reviews artifact, creates a real signed release and verifies
  downloaded ISO + manifest + signature with CLI and browser. This task does NOT
  satisfy plan evidence that a real signed release exists.
- Actual hosted build, GHCR/tag artifact selection and owner publication require
  live integration. Existing protected-tag policy and owner review remain needed.
- Independent parent review remains to be done; no review was delegated by this
  implementation child.
- No publish command executed, release created, GitHub mutation, push, SSH,
  credential use, extra worktree or remote job. No cleanup outside local build
  outputs required.

## Round 1 remediation

This section supersedes the initial pin, validation and base notes above.

- Rebased the single task commit onto a9185c7 (#VOBP7T3 round-1 fixes).
  release.yml now uses the shared policy/workflows.json contract in both JS
  and Rust. Added the release workflow to publisher real-tree acceptance
  coverage and added publisher negative fixtures for trigger, runner,
  permissions and checkout credential escalation.
- M1: releases/keys.json ships as []; production CLI fails closed with
  "no release key pinned", and the configurator displays "No release key
  pinned yet". TEST keys live only in fixtures/releases/keys.json. Rust tests
  explicitly call verify_with(keys, ...); browser verifyRelease takes keys,
  with App passing production pins by default and tests injecting fixture pins.
  Publish refuses empty pins, fixture public-key bytes anywhere in the set
  (including beside a production key), and an unpinned signer. Unit tests cover
  each refusal and acceptance of a matching nonfixture key.
- L1/L2: release errors retain specific signature/checksum/manifest messages
  on signature/iso/manifest fields respectively. Authentication and ISO checksum
  verification precede locate(iso); failed vectors assert locate was not called.
- L3/L4: Rust and browser tests assert each shared vector's exact refusal
  reason. Added validly signed noncanonical manifest, newline signature and
  uppercase signature vectors. Signature whitespace/newlines and uppercase hex
  are refused, never trimmed. Both created validators enforce the same ASCII
  YYYY-MM-DDTHH:MM:SSZ shape; tests refuse lowercase t/z and a leap second.
- L5: immediately before release creation, publish resolves the GitHub remote
  tag ref, peels annotated tag objects with a bounded traversal, and requires
  the resulting commit to equal the manifest commit. Stubbed API tests cover
  lightweight and annotated matches/mismatches plus API/invalid-object failures.
  No GitHub API call or release creation was performed during remediation.
- L6: explicit private-key zeroisation covers only load_key's file read Vec.
  This tool does NOT explicitly zeroise ring's Ed25519KeyPair or keygen's
  generated PKCS#8 document. docs/releases.md records these limits.
- The earlier CLI fixture verification PASS is historical: production CLI
  verification now intentionally refuses that fixture because production pins
  are empty. Shared tests authenticate fixtures only with the injected TEST set.
- Local validation, host db-xps-02, worktree
  /home/lode/.t3/worktrees/vegetableos/t3-a0450627, CARGO_INCREMENTAL=0:
  - cargo test -p veg-common -p xtask release::tests --locked: PASS.
  - cargo test -p veg-publisher --test publish release_workflow_contract --locked:
    PASS; full publisher suite also passes in the gate.
  - node --test scripts/workflow-escalation.test.mjs: PASS, 37 tests.
  - mise run check: PASS, exit 0, 68.98 seconds; includes all Rust/TS tests,
    formatting, lint, typechecks, builds, deny, licenses, links and script tests.
    Configurator: 28 tests passed. Existing nonfatal lint/dependency warnings.
  - mise run deny: PASS, exit 0; advisories/bans/licenses/sources all OK.
  - Logs: /tmp/vob-p7t5-r1-{check,deny,rust,ui,policy,publisher}.log.
    The initial targeted UI run caught an obsolete pre-authentication ISO-error
    expectation; corrected for verification-before-locate and full gate passed.
- No SSH, pushes, credentials, mutating GitHub calls, release creation, remote
  jobs, new worktrees or delegated agents. Live-only evidence remains outstanding
  as described above. Production pin provisioning is required before release.
- Amended commit: d48f68b3ccb3f8b420f180665a7af9cdbb3ce705.
- Parent: a9185c7350134ccbc8304e0dd5033416c9687357.
- Subject preserved exactly; author email lode@lodekennes.com. Pre-commit gate
  passed; final working tree clean; git diff --cached --check passed.

## Round 2 remediation

- Work performed locally on db-xps-02 (Linux), exclusively in
  /home/lode/.t3/worktrees/vegetableos/t3-a0450627, branch
  vob/p7/t5-signed-releases. Rebased with git rebase --onto dc141a0 a9185c7.
  Kept both the new generic-repository publisher tests and release-contract
  tests, adapting the latter to workflow_policy_file(source, filename, repo,
  default). Moved release.yml under repositories["ItsVej/VegetableOS"].
- L1: browser created validation now requires an ISO UTC round trip after the
  shape/finite-date checks. Rust and browser regressions refuse February 30 and
  T24:00:00, alongside lowercase t/z and leap-second cases.
- L2: browser fatal UTF-8 decoding uses ignoreBOM: true, preserving the BOM so
  JSON parsing refuses it. Added shared bom.json/bom.sig signed with the existing
  deliberately public fixture seed. Confirmed the detached Ed25519 signature
  against fixtures/releases/keys.json using Node crypto before writing it.
  Both verifier suites assert the invalid-manifest refusal reason; the browser
  UI case also asserts no media locate or personalisation is offered.
- L3: UI explains that no release key is pinned yet and verification refuses
  until the owner pins a production key.
- Combined T3/T5 workflow validation exceeded Clippy's 100-line function limit;
  extracted the unchanged action-pin predicate, then applied Clippy's collapsed
  if requirement. No policy grant or lint gate was relaxed.
- Initial full gate stopped on Clippy and also reported the existing installer
  personalisation_is_deterministic_private_and_partition_only test as failed
  before cancellation. Targeted cargo test -p veg-cli
  personalisation_is_deterministic_private_and_partition_only --locked passed
  (1/1); log /tmp/vob-p7t5-r2-retest.log.
- No SSH, pushes, credentials, GitHub mutations, release creation, remote jobs,
  extra worktrees or delegated agents. Earlier live-only requirements remain;
  production key provisioning and a real signed release are still outstanding.
- Final validation, local worktree above, CARGO_INCREMENTAL=0:
  - mise run check: PASS, exit 0, 62.58 seconds;
    /tmp/vob-p7t5-r2-check-final.log. Includes full Rust/TS tests, format, lint,
    typechecks, builds, dependency deny, licences, links and script tests.
    Configurator 31/31, UI 40/40, install-config 91/91; workflow script tests
    56/56; release publisher escalation and real-tree tests pass. Existing
    ignored/live tests remain ignored; existing nonfatal warnings remain.
  - mise run deny: PASS, exit 0; advisories/bans/licenses/sources all OK;
    /tmp/vob-p7t5-r2-deny.log.
  - git diff --check and git diff --cached --check: PASS before amend.
  - Commit log: /tmp/vob-p7t5-r2-commit.log. Working tree clean after amend.
- Final amended commit: 44dd59255591f1eef4accb1bc8b2863281d391dc
- Parent: dc141a0812a65b5aff50d2f17c073ab7306db5af
- Subject: #VOBP7T5: Publish signed releases and enable configurator download
- Author email: lode@lodekennes.com

## Round 3 remediation (parent)
L1-prime: Rust refuses any :60 seconds before parsing (time accepts a month-end leap second; the browser does not). 2026-06-30T23:59:60Z added to both refusal lists. mise run check passed locally; configurator 32/32.
````
