# Phase 6 review gate (#VOBP6T7)

**Verdict:** APPROVED-PENDING-LIVE-EVIDENCE. Round 1 was NOT APPROVED (veg-hub mcp issue/revoke route after T6); confirmed resolved in round 2.

#VOBP6T4 (Vej shadow scoring) is delivered at the top of the Phase 9 stack, after #VOBP9T55, because it depends on Phase 9 hub code; it is reviewed there (documented plan deviation). Outstanding: #VOBP6T5 (Rakazo through the change-set executor, kill test 10) with its publication prerequisites, and the live operator and chat runs.

## Stack (final commits on the delivery line)

| Task | Commit | Branch | Subject |
| --- | --- | --- | --- |
| VOBP6T1 | `49f208ded56c` | `vob/p6/t1-operator-vm` | Add isolated OpenCode operator VM |
| VOBP6T2 | `96ed92cb6b38` | `vob/p6/t2-changesets` | Add passkey change sets and pinned skills |
| VOBP6T3 | `838ce5a6ce55` | `vob/p6/t3-chat` | Add assistant chat to Canopy |
| VOBP6T6 | `637ec81bc899` | `vob/p6/t6-hub-privilege` | Run the hub unprivileged |

## Review records

- [`VOBP6.gate2.opus.txt`](VOBP6.gate2.opus.txt)
- [`VOBP6.gate3.opus.txt`](VOBP6.gate3.opus.txt)

## Verification

Per-commit `cargo check --workspace --locked`, `pnpm --filter ui exec tsc --noEmit` and the Markdown link check passed on every commit of the Phase 5-9 stack, and the full `mise run check` passed at every phase boundary (restack/p9-final8 e659b38; handoffs in the gate records). Live evidence listed below is still outstanding.
