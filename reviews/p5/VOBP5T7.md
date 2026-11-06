# Review record: #VOBP5T7 (workspace size option and template upgrade path)

- **Branch:** `vob/p5/t6-workspace-size` (the task was first numbered T6; the branch keeps that name), stacked on #VOBP5T6 in the restacked chain (`d490a64`). Reviewed at `8028758` (round 1), `74c6588` (round 2) and `df42e65` (round 3). No PR was opened.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP5T7; ...)` line);
  skills: `code-review`, `security-review`, `tdd` (round 3 applied them directly, without sub-agents); focus: isolation config unchanged by migration.
- **Implementation:** GPT-6.1 Sol on `db-xps-02` (`/home/lode/.t3/worktrees/vegetableos/t3-d59305ca`). The commit subject was renamed from `#VOBP5T6` to `#VOBP5T7` after round 1 (finding P1).

## Review rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP5T7.round1.opus.txt) | NOT CLEAN (1 medium, 4 low, 1 process) | after an upgrade nothing showed the guest was still on the old image (the label said 3.2.0 while the disk was 3.1.0); a deleted workspace could be recreated under an old egress policy; the thin-metadata estimate did not grow with size; test gaps; no direction or format check on the source version; task ID did not match the plan |
| Opus 2 | [`round2`](VOBP5T7.round2.opus.txt) | NOT CLEAN (1 low) | all six round 1 findings fixed; an existing `guest-image.json` was trusted without checking it belongs to the current VM (after an interrupted delete) |
| Opus 3 | [`round3`](VOBP5T7.round3.opus.txt) | **CLEAN REVIEW** (at `df42e65`) | none; three optional notes |

**Final verdict: CLEAN REVIEW** (Opus round 3, at `df42e65`). Round 3 found nothing that widens isolation: the upgrade changes only the template metadata key and re-checks the whole configuration exactly.

## Outstanding evidence

- `cargo xtask itest workspace` and `cargo xtask itest restore` have not run. Both need the ProBook bench. The template-bump fixture is synthetic metadata, not a second image build.
- Round 3 optional notes: a missing `volatile.base_image` skips the fingerprint check (cannot happen for VMs made by `create`); one comment sits two lines above its code; one stale record makes all of `workspace list` fail (fails closed).
- The branch name and plan numbering still say T6 in places. The plan renumbering was left to the parent.

## Implementation and remediation log

Written by the implementer. It is implementation evidence, not review approval.

### What was built

- `workspace create <name> [--size <n>GiB]`, whole numbers from 1 to 1024 GiB, default 4 GiB. Existing volumes are never resized, and repeated creation needs a matching size. New volumes are charged at the requested size plus headroom after the live 85% pool gate.
- Snapshots record the template version. Explicit `workspace upgrade` needs a stopped instance and no restore barrier, verifies the live config and all snapshot configs exactly (only template metadata may differ), writes a durable source and target authorisation and patches only the template metadata key. Isolation config is never rewritten. Guest software and disk contents are not upgraded.
- The fleet MCP is unchanged: it only starts existing workspaces.

### Round 1 remediation (amended to `74c6588`)

- M1: a durable, root-owned `guest-image.json` (outside guest rollback) keeps the original `image.version` and base-image fingerprint; `verify`, `status`, `list` and `snapshots` show "guest image X, config Y".
- L1: `create` refuses an old-template reservation; `start` accepts it only with an explicit upgrade authorisation for the current target.
- L2: thin metadata is charged as `ceil(bytes / chunk) x 64 B + 32 MiB`, with a 64 KiB chunk fallback.
- L3: four missing unit tests added; the itest checks the exact `workspace config mismatch: security.guestapi` message.
- L4: canonical numeric versions, downgrade refusal, direction recorded, docs on removing an incompatible snapshot pair.

### Round 2 remediation (amended to `df42e65`)

`guest_image` refuses a stored record whose fingerprint differs from the live `volatile.base_image` ("stale guest-image record; inspect"), and a fresh create refuses leftover provenance (`require_no_guest_image`), with a unit test.

### Validation (all on `db-xps-02`)

- Round 1 final: `mise run check` passed (155.75 s), `mise run deny` passed, `cargo test -p veg-node --locked --offline` passed (109 binary, 4 library and 2 integration tests).
- Round 2 final: `mise run check` and `mise run deny` passed; `cargo test -p veg-node --locked --offline guest_provenance` passed (2 tests).
- Opus round 3 reran `cargo test -p veg-node --locked --offline` (4 + 110 + 2 tests, 0 failed). It did not rerun `mise run check`.
- Not run: the Incus integration tests.
