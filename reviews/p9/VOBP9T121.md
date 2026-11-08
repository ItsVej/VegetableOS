# #VOBP9T121 — mise install defaults

PR #122, reviewed production commit
`312171f5e31ee2d265c16d45ce092aa5ec2629bf` (final amendment only completes this record). Branch `vob/p9/t121-mise-network`, base
`0fff09b098555392adc35aa0e0929f1827ef4722`.

The owner reported mise install refusing Bun 1.4.3 because offline mode was enabled.
Live inspection found MISE_OFFLINE=1 in template-managed runtime environment files;
it was a client-side refusal before any network attempt. New defaults use 0.
Existing network permissions/proxy/fences remain authoritative, with no new network
grants or automatic package installation/activation. Volta retains Node ownership.

The node runs a fixed migration at successful workspace network setup. It changes
only the known exact template defaults in four files (PAM, user-manager, Bash,
Fish), preserving other lines, ownership and mode with atomic replacement. Missing
files/custom values are preserved; file/immediate-parent symlinks are refused.
Existing processes can retain inherited environment; the running user's manager
is updated live without restarting T3, and new shells load the corrected defaults.

Evidence on db-xps-02: `/home/lode/.cache/vob-t121`. `red.log` shows the real template
runtime test failing before the change. `green.log` covers new defaults and the
retained-file migration, idempotence, custom settings and symlink refusal. Live
migration/installation evidence is recorded separately; no owner credentials or
repository files are read or changed.

## Independent review

The founder's standing Sol substitution was used: native
`spawn_agent(task_name="t121_review", fork_turns="none", model="gpt-6.1-sol",
reasoning_effort="low")`, read-only against the fixed base with `code-review`
Standards/Spec and `ponytail`. The brief required exact retained-default migration,
file metadata preservation, unchanged network enforcement and Volta ownership,
and honest treatment of inherited environments. The reviewer ran the focused
runtime tests successfully and found Spec clean, with one low Standards finding:
fchown after fchmod can clear special mode bits. Ownership is now applied before
mode. A new regression failed first (`mode-red.log`) and passed after this exact
fix (`final-focused.log`). No extra delegate was started for the small fix.

Live default migration passed. Fish reports offline=false, Bun 1.4.3 installed in
2.9 s and executes as 1.4.3 (`bun-install.log`). Even a subprocess retaining the
old offline=1 value can now install that cached pin (`cached-offline.log`). No
workspace/T3 restart or owner repository change occurred.

The gate also caught the new embedded helper missing from the explicit Docker
context/stage copies. Its single-file allowlist and builder COPY are now included;
focused build-context and runtime tests pass.

## Final validation

`mise run check` passed on db-xps-02 in 115.57 s: complete Rust gate, 119 script,
332 UI, 46 configurator and 92 install-config tests, formatting, lint, typecheck,
build, licence and link checks. `check-final.log` is the full result.

Final parent verdict after resolving the independent metadata finding and build
packaging checks: **CLEAN REVIEW**. Deployment is retained in the local operational
receipt. New shells use offline=0; an existing interactive shell can explicitly
set MISE_OFFLINE=0 without restarting the workspace. The requested Bun pin is
already cached and works even under the old inherited value. No owner project
config or global Node activation was changed.
