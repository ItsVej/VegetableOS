# Phase 7 review gate (#VOBP7T6)

**Verdict:** APPROVED-PENDING-LIVE-EVIDENCE after four rounds (link check per commit, GARM runner shipped in the image, no Incus socket in GARM, runner and review model aligned to DEFAULT_MODEL).

Outstanding: #VOBP7T4 (kill tests 3, 7 and 8; kill test 8 exercises the custom Incus adapter), live GARM and runner-escape runs. Founder decisions pending: making the repository public versus collecting fleet-review evidence (fleet CI is private-only), the #VOBP7T5 deviations (GitHub-hosted release builds, configurator verifies owner-picked files, private-only fleet CI), and confirming that row 17's exception covers the single-job JIT runner credential.

## Stack (final commits on the delivery line)

| Task | Commit | Branch | Subject |
| --- | --- | --- | --- |
| VOBP7T1 | `b6b1e683f7f1` | `vob/p7/t1-garm` | Add GARM with Incus provider and admission |
| VOBP7T2 | `9dfd303f4d36` | `vob/p7/t2-runner-vm` | Add ephemeral isolated runner VMs |
| VOBP7T3 | `b9e390d9fe71` | `vob/p7/t3-workflow-policy` | Add fleet OpenCode reviews and workflow policy |
| VOBP7T5 | `21aba4f41ac0` | `vob/p7/t5-releases` | Publish signed releases and enable configurator download |

## Review records

- [`VOBP7.gate.opus.txt`](VOBP7.gate.opus.txt)
- [`VOBP7.gate2.opus.txt`](VOBP7.gate2.opus.txt)
- [`VOBP7.gate3.opus.txt`](VOBP7.gate3.opus.txt)
- [`VOBP7.gate4.opus.txt`](VOBP7.gate4.opus.txt)

## Verification

Per-commit `cargo check --workspace --locked`, `pnpm --filter ui exec tsc --noEmit` and the Markdown link check passed on every commit of the Phase 5-9 stack, and the full `mise run check` passed at every phase boundary (restack/p9-final8 e659b38; handoffs in the gate records). Live evidence listed below is still outstanding.
