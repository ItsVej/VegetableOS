# Review record: #VOBP1T20 (`veg cloudflare setup`)

- **Branch:** `vob/p1/t20-cloudflare-setup`, stacked on #VOBP1T19 (PR #13). The commit was kept local and amended until
  clean. It also records the OAuth spike ([`VOBP1T20-oauth-spike.md`](VOBP1T20-oauth-spike.md)) and the founder's
  amendment of decision 41.
- **Reviewers:**
  - Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`, `tdd`.
  - Claude Fable for UX and copy (`claude -p "<UX brief>" --model fable`), skill `ui-ux-pro-max`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench through round 7; the parent made the
  round-8 and round-9 changes.

## Founder and parent decisions

- **Token now, OAuth later (founder, 2026-10-29).** OAuth exists but needs a registered client, and the Tunnel, Access
  and DNS-edit scopes are unconfirmed. Setup takes a pasted user token from a pre-filled link. The founder-present dry
  run lists the account's OAuth scopes for a follow-up.
- **Token lifetime:** active, with 15 minutes to 48 hours remaining (Cloudflare's TTL picker is date-based).
- **Hardware key:** Access independent MFA restricted to `security_key`. Setup reads the organisation first and stops
  before creating anything unless MFA is not disabled, security keys are allowed and a session is set. It never changes
  organisation settings and does not require MFA on unrelated apps.
- **Resource ownership:** only a CNAME pointing to setup's previous tunnel is updated; pre-existing Access apps covering
  the hostnames and shared reusable policies are refused. Read-back compares only what matters and requires exactly the
  one owner policy across both policy models.
- **Fleet binding:** the fleet ID is generated when empty and stored in `hub.toml`; setup asks for the output path first
  and binds the ID to the file actually chosen; `--force` replaces only a hub block from setup, valid or damaged;
  personalise refuses or repairs a fleet-ID mismatch and never writes media with one.
- **Tunnel:** unchanged from #VOBP1T17; installed hubs keep the tunnel off until the owner's Access acknowledgement.

## Rounds

| Round | Opus | Fable | Main findings |
| --- | --- | --- | --- |
| 1 | [NOT CLEAN, 9 should-fix](VOBP1T20.round1.opus.txt) | [6/10](VOBP1T20.ux1.fable.txt) | org MFA unchecked; strict read-back would fail on the real API; silent CNAME takeover; token link format; MFA wording on every error; token form, fleet ID and SSH prompt dead ends |
| 2 | [NOT CLEAN, 3](VOBP1T20.round2.opus.txt) | [8/10](VOBP1T20.ux2.fable.txt) | org MFA response shape; rerun dropping reusable policy attachments; wizard fleet-ID bypass; unpasteable token link; random rerun fleet ID |
| 3 | [NOT CLEAN, 2](VOBP1T20.round3.opus.txt) | [9/10](VOBP1T20.ux3.fable.txt) | `mfa_required_for_all_apps` dead end; missing `app_count` bypass |
| 4 | [**CLEAN**](VOBP1T20.round4.opus.txt) | [9/10](VOBP1T20.ux4.fable.txt) | interactive `--force` rebinding another fleet; lost rotation warning |
| 5 | [NOT CLEAN, 2](VOBP1T20.round5.opus.txt) | [9.5/10](VOBP1T20.ux5.fable.txt) | output path typed at the prompt bypassed the fleet binding; damaged-block advice looped |
| 6 | [**CLEAN**](VOBP1T20.round6.opus.txt) | [9/10](VOBP1T20.ux6.fable.txt) | unrelated files replaceable under `--force`; no no-flag session |
| 7 | [**CLEAN**](VOBP1T20.round7.opus.txt) | [9/10](VOBP1T20.ux7.fable.txt) | unreadable file reached a wrong refusal after every prompt; refusal copy |
| 8 | [NOT CLEAN, 1](VOBP1T20.round8.opus.txt) | [**CLEAN**, 9/10](VOBP1T20.ux8.fable.txt) | binary files still replaceable under `--force` |
| 9 | [**CLEAN REVIEW**](VOBP1T20.round9.opus.txt) | — | confirms the round-8 fix on every path |

## Final evidence

- **ProBook dev bench** (`lk-db-probook-01`, hostname `db-probook-01`) at `4b1e5ce`: `mise run check` and `mise run deny`
  pass with 187 Rust tests (offline Cargo and the cached advisory database, because the implementer was barred from
  contacting GitHub).
- **At the final commit:** `mise run check` passes here and on the bench; `mise run deny` passes here with a fresh
  advisory database (advisories, bans, licences, sources ok).
- **Recorded sessions:** 21 sessions in an 80×40 PTY against a loopback mock of the Cloudflare API, re-recorded at the
  final code: first run (decorated, plain, and with no flags), rotation, rotation with a wrong fleet ID, security-key
  policy rejected, organisation MFA off, DNS conflict, SSH entry declined, output path of another fleet, damaged hub
  file under `--force`, a file that is not a hub block, and personalise import, empty fleet ID, mismatch Yes/No, fleet
  change after import and wrong file. Every row fits 80 columns except the deliberately unframed token link. The
  recorder asserts the fake token and tunnel secrets never appear in any transcript. Plain-text copies:
  [`VOBP1T20-sessions/`](VOBP1T20-sessions/).
- **Nothing contacted Cloudflare.** Behaviour against the real API is unproven until the founder-present dry run in
  `docs/runbooks/hub-bootstrap.md`.

## Final verdict

**CLEAN REVIEW** (Opus rounds 6, 7 and 9; round 9 at the final code). UX **9/10, clean** (Fable round 8).

## Before the first real run (founder-present dry run checklist)

- Organisation MFA response with independent MFA on and off (redacted), and the dashboard menu path.
- A login without a security key is denied on both hostnames.
- The app's attached policies and the read-back shape match the code; a `--force` rotation succeeds.
- The token link pre-fills as expected and the TTL check accepts the date picker's expiry.
- `GET /oauth/scopes` for the OAuth follow-up; then revoke the token.

## Follow-ups

- OAuth path, if the dry run shows the scopes exist.
- Mid-label wildcard Access apps are not detected (documented as unsupported).
- A file over 1 MiB chosen in personalise reports "not a hub block" rather than "damaged" (cosmetic).
