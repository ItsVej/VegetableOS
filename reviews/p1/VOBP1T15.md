# Review record: #VOBP1T15 (hub-host bootstrap with Access SSH)

- **Branch:** `vob/p1/t15-hub-host`, stacked on #VOBP1T14 (PR #8). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench, in `~/Projects/_agent-work/vegetableos/VOBP1T15`,
  barred from contacting other hosts and Cloudflare (its logs show neither). Its first session ended at model capacity
  before the final validation; the remediation run did the full clean validation detached on the bench.
- **Status:** software half complete and reviewed. **Hardware evidence is pending the owner**, so the PR is a draft.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| 1 | [`VOBP1T15.round1.opus.txt`](VOBP1T15.round1.opus.txt) | NOT CLEAN (medium) | M1: four negative S8 assertions (`! cmd`) never ran under `set -e`, including "invalid override leaves sshd stopped"; M2: only a local acknowledgement stood between the tunnel and sshd, so Access was enforced at the edge only; L1–L6 |
| 2 | [`VOBP1T15.round2.opus.txt`](VOBP1T15.round2.opus.txt) | **CLEAN REVIEW** | four informational notes |

## Final evidence (software)

ProBook `lk-db-probook-01` (hostname `db-probook-01`), clean checkout of a commit whose tree (`f13fa06e…`) is identical
to the reviewed commit's, before this record was added.

- `mise run check` and `mise run deny` pass (also locally); 64 Rust tests.
- `cargo xtask image`, `cargo xtask iso` and `cargo xtask itest installer` pass **S1–S8**. S8 (`hub-init`) runs
  `veg-node init --hub` on an installed node with a test-only owner key and a fake tunnel, and asserts:
  - hostname `veg-xps-01` written once, role `hub`, correct SELinux labels on every written path;
  - key-only SSH over the loopback-forwarded port; password, keyboard-interactive, wrong-key and non-root logins refused;
  - an invalid override makes `init` fail **and** leaves sshd stopped; Fedora's `$OPTIONS` cannot bypass the config;
  - the rendered tunnel config carries `originRequest.access` (`required: true`, team, AUD) and passes
    `cloudflared tunnel ingress validate`; the tunnel unit stays inactive without credentials; a changed team, AUD or
    hostname invalidates the owner's Access acknowledgement;
  - `editor no` in the ESP's `loader.conf` before and after each `bootc switch` and `bootc rollback` reboot, and the
    facts service reports `esp_editor == "no"`;
  - rerunning `init` is a byte- and metadata-identical no-op.

## Hardware evidence (pending the owner)

From the plan and `docs/runbooks/hub-bootstrap.md` step 9: `veg-xps-01` boots headless from its SSD through the
removable-media fallback path across a power cycle and a `bootc switch`; the internal CachyOS disk is untouched
(`lsblk`); `cloudflared access ssh` works from the workstation, including with origin-side Access validation on
`ssh://` (record the result either way; do not disable the check); a hardware `bootc upgrade` and `bootc rollback`
drill is recorded in `reviews/p1/rollback-drill.md`; `editor no` refuses edits at the menu.

## Final verdict

**CLEAN REVIEW** (round 2) for the software half. The task is complete when the hardware evidence above is recorded.

## Follow-ups (round 2, informational)

- The overview warns unless the ESP editor value is exactly `no`; `0`, `false` and `off` also disable it.
- Rapid `init` reruns can hit sshd's start limit; `systemctl reset-failed sshd.service` recovers (owner at the console).
- Rollback restores a deployment's own `/etc`, including an older tunnel config with its matching acknowledgement.
- Once guests exist, nftables must keep them off host port 22 (invariant 4); sshd listens on all interfaces for
  key-only LAN SSH by design.
