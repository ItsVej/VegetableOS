# Review record: #VOBP5T2 (verified recipe catalog with Codex recipe)

- **Branch:** `vob/p5/t2-catalog`, stacked on #VOBP5T1; started from `da709d4`, restacked as `6971a8a`.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T2; ...)` line);
  skills: `code-review`, `security-review`; focus: supply chain, manifest semantics.
- **Implementation:** GPT-6.1 Sol on `db-xps-02` (`/home/lode/.t3/worktrees/vegetableos/t3-514949be`). Round 1 fixes by the same agent. No PR was opened.
- **Later change:** founder decision 52 added a required `licenses` field to the recipe manifest. That change was made in #VOBP5T3 (the Codex manifest digest was recomputed there), not in this task.

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T2.round1.opus.txt) | NOT CLEAN (1 medium, 3 low), at `e8fc20d` | the integration test's launcher-refusal checks used `!` under `set -e`, so they could never fail; `install.py` had no automated test; old licence copies were left in the template; staging was not atomic |
| Opus 2 | [`round2`](VOBP5T2.round2.opus.txt) | **CLEAN REVIEW** (at `f932606`) | none needing action |

**Final verdict: CLEAN REVIEW** (Opus round 2, at `f932606`).

## Outstanding evidence

- `cargo xtask itest recipe-codex` (live Incus) and the template and ISO assembly have not run. They need the ProBook dev bench, in an isolated checkout under `~/Projects/_agent-work/...`.
- The shell mock of the launcher refusals is not live VM evidence.
- Trust note from round 2: `recipes/codex/manifest.sha256` sits next to the manifest it pins, so one PR can change both. Phase 6 needs pins that come from somewhere other than the recipe directory.

## Implementation and remediation log

Written by the implementer. It is implementation evidence, not review approval.

### What was built

- `recipes/schema.json` plus node-side strict verification (`crates/veg-node/src/recipe.rs`): manifest SHA-256, artifact SHA-256, canonical names and paths, HTTPS-only artifact locations, pinned installer, unique file names, canonical egress endpoints, pinned skill references.
- `VerifiedRecipe` owns the verified manifest, digest and bytes. Any ports, credential types or egress outside the owner-approved set classify as `requires_change_set`, and `free_payload` refuses them. There is no approval flag. Phase 6 consumes `manifest()` and `digest()`.
- `veg-node recipe-stage` stages only verified free-install payloads into a new directory, with no network, execution or policy change.
- The Codex 0.166.0 definition moved from the workspace template into `recipes/codex/`. The launcher and broker-only config moved byte for byte. The default template still includes Codex, now from the verified catalog. Template version stays 3.2.0; no production egress policy changed. Rakazo is untouched.
- `cargo xtask itest recipe-codex` reinstalls the catalog bytes offline in a fresh workspace, checks the version and launcher refusals, runs the synthetic broker syscall proof and compares the production policy and firewall state. `--dry-run` describes it without a VM.

### Round 1 remediation (amended to `f932606`)

- M1: explicit success rejection plus exact launcher-message matching for `codex login` and `codex exec -c model_provider=openai`; a local-gate test covers a mocked refusal, an unexpected success and an unrelated failure.
- L2: a unit test runs `install.py` against a synthetic archive and checks the file set, modes, config bytes, the three home configs and that notices go only under `usr/share/doc`.
- L3: the old template `codex.LICENSE` and `codex.NOTICE` are deleted; the template README points at `recipes/codex/`.
- L4: staging writes into a sibling temp directory and publishes with an atomic no-replace rename; a failure-injection test checks that nothing is left behind.
- Extra Rust tests cover unsafe URLs (HTTP, userinfo, query, fragment), traversal in artifact names, and refusal of an existing output directory.

### Validation (all on `db-xps-02`)

- Final tree: `mise run check` and `mise run deny` passed; `cargo test -p veg-node --lib recipe` passed (8 tests); `python3 recipes/codex/test_codex.py` passed (4 tests); `node --test scripts/containment2.test.mjs` passed (3 tests); `cargo xtask itest recipe-codex --dry-run` passed.
- The pinned public npm archive was staged and installed offline into a disposable directory, and the synthetic broker proof passed against the installed binary.
- Not run: the live Incus suite, the template or ISO build, any browser or phone check.
