# #VOBP9T91 — T3 account-portal verification URL review record

Branch: `vob/p9/t91-t3-accounts-url`; base: `master` at `569c6678` (merge of #91).

## Problem

Live T3 0.1.6 `t3 connect login --headless` in workspace `snoepje` (2026-11-06) printed
`https://accounts.t3.codes/device?user_code=XXXX-XXXX`. The node parser accepted only
`https://clerk.t3.codes/`, so Canopy showed "Invalid T3 verification URL". The
`clerk.t3.codes` OIDC discovery document still lists the device and token endpoints on
`clerk.t3.codes`; the account portal is only opened by the owner's browser.

## Change

- `crates/veg-node/src/t3_login.rs`: accept exactly the authorities `clerk.t3.codes` and
  `accounts.t3.codes` (prefix ends in `/`), with tests for the live output shape and for
  suffix-host, userinfo, port and subdomain refusals.
- `docs/runbooks/t3-code.md`: document the second authority and why guest egress is unchanged.
- Guest egress (`t3_connect::HOSTS`, `deploy/smokescreen/guard.py`) is unchanged.

## Verification

- `cargo test -p veg-node --all-features --bin veg-node t3_login`: 3 passed.
- `CARGO_INCREMENTAL=0 mise run check` in `/home/lode/.t3/w91`: `GATE_EXIT=0`
  (log archived as `VOBP9T91.gate.log`).

## Opus review

Command: `claude -p "<independent reviewer prompt for 989c503b, code-review + security-review checklists>" --model opus`.
Raw output: `/home/lode/.t3/vob-review-archive/VOBP9T91.round1.opus.txt`.

Verdict: **CLEAN REVIEW**. Optional notes, not blocking:

1. The guest still chooses path and query on an allowed host; pinning the account-portal
   form to `/device?user_code=<code>` would narrow it further. Deferred: the guest can
   already start its own device flow, the risk decision 58 accepts.
2. Add this review record before the Phase 9 gate. Done here.
