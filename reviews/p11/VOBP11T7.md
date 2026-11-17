# #VOBP11T7: Startup installs and peer SSH certificate refresh

Branch: `vob/p11/t7-startup-and-peer-ssh-fixes`; base: `5255d714`.
Scope: resolve the two runtime findings from the fresh Sol reviews of PR #126.

## Change

Missing native CLI installations share a two-minute monotonic startup budget.
The installer is bounded inside the VM, with five seconds of outer transport
headroom. Budget exhaustion records unavailable clients and permits the existing
core startup path to continue. Root broker wrappers still refresh; native vendor
installers and update commands retain ownership of their installations.

The peer SSH service uses systemd's existing `Restart=on-failure` with
`RuntimeMaxSec=1d`. Daily restarts load renewed fleet certificates without another
reload implementation. Active relay sessions disconnect at that restart; the
workspace disks and processes remain untouched.

## Validation

Host: db-xps-02 (Linux). Focused checks passed:

- `cargo test -p veg-node --locked workspace_clis -- --nocapture`: two tests.
- `PYTHONDONTWRITEBYTECODE=1 python3 deploy/workspace-clis/test-runtime.py`.
- `PYTHONDONTWRITEBYTECODE=1 python3 templates/ubuntu-26.04/test_workspace_ssh.py`.
- `node --test scripts/first-stable-runtime.test.mjs`.
- `systemd-analyze timespan 1d`: parsed as 86,400 seconds.

`mise run check` passed in 131.54 seconds, including Rust formatting, Clippy,
workspace tests/build, JS typechecks/tests/build, licence/advisory checks,
Markdown links and all 120 script tests. The first run was interrupted without
an assertion failure; the complete rerun passed. Missing JS dependencies were
restored using `mise run install` with the unchanged frozen lockfile.
Log: `/home/lode/.t3/vegetableos-p11t7-check.log`.
No image build, live fleet changes, certificate-aging run or actual cross-node
SSH session is claimed.

## Independent review

Claude Opus 5.5 at high effort, read-only through T3 `delegate_task`, using the
`code-review` and `ponytail` skills. No shell `claude -p` command is claimed.
The review compares `git diff 5255d714` while the source changes are uncommitted;
runtime blob identities pin the exact reviewed files:

- `workspace_clis.rs`: `96799e5cd8cfc95ecbbf416a0b063944120d297f`.
- `vegetableos-peer-ssh.service`: `0e99ff5180b42d2bf94bbc3d8a585c6060f75e4c`.

Verdict: **CLEAN REVIEW**. The review found no blockers on either axis and
confirmed both Sol findings are fixed. It verified timeout-expiry restart
behavior with a throwaway two-second user unit on systemd 262 (`NRestarts=1`,
active again). It ran no Cargo tests; the parent ran the checks above.

Accepted non-blocking limits: the Antigravity launcher switches only after its
runtime is ready, and exhausting the install budget can mark later clients
unavailable without checking them. An optional download that always takes more
than two minutes may remain missing on slow links; native manual installation
is available for ordinary clients. Fractional timeout parsing and process-group
cleanup were not exercised in a real Ubuntu 26.04 guest. The host timeout still
bounds startup. No new updater or background installation service was added.

The reviewed runtime blobs are unchanged. Only this evidence and the plan's
completion checkbox were finalized after the clean review and full gate.
