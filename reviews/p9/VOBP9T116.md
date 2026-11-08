# VOBP9T116 — Fleet image checks

Base merged T115 `8bf923c421aa9cfe500036598fdaacdbe7a06ab0`, branch
`vob/p9/t116-fleet-image-checks`. PR [#117](https://github.com/ItsVej/VegetableOS/pull/117), verify its number before merge.

The canonical Docker build on the ProBook reached its final image checks and
failed because units.sh still asserted a mandatory provider-key mount. T115
correctly made that mount optional for keyless spokes and updated the dedicated
CLIProxyAPI image check, but missed the second assertion. No runtime security
policy changes here: align that assertion and lock down the two actual startup
prerequisites from T115 (visible role file and socket-group membership).

The regression extracts and executes the actual image shell check against the
shipped broker unit: it failed before the fix (`image-check-red.log`). It now
passes, and removal of the broker mount, ingress role bind or ingress group
fails. No fake successful image-build evidence is substituted. Full gate,
founder-authorized independent Sol review and resumed image build are pending.
Evidence: `/home/lode/.cache/vob-t116`; the original failure remains in
`/home/lode/.cache/vob-t115/bench-image-build.log`.


Independent review invocation: native `spawn_agent`, task
`t116_image_checks_review`, `fork_turns:none`, model `gpt-6.1-sol`, low reasoning,
read-only Standards and Spec with code-review criteria and ponytail full. The
founder authorized Sol substitution for completing this delivery after Opus rate
limits. No children, edits or remote actions.

The reviewer found no production or standards problem, but caught one test
fixture error: replacing the first role-path occurrence modified ExecCondition,
not its BindReadOnlyPaths mount. The fixture now targets the complete broker-plus-
role suffix in that binding. This is the requested smallest fix; the production
check is unchanged. The final real-shell regression passes 2/2, including missing
mount/group negatives (`image-check-final.log`). No new delegate is used for this
small finding.

Final `mise run check` passed, exit 0 in 117.21 s, 332 UI and 118 script tests,
at source tree `85c121d82317fcb5aa5d23f3c82649fe4b093680`. Only this record and
plan status change after that source gate. Earlier gate failure is retained and
not counted as passing evidence. Final verdict: **CLEAN REVIEW**, after parent
verification of the reviewer's exact fixture correction and full gate.

The image build is resumed from this corrected source; no completed image/ISO
claim is made until the canonical build and lint return success. The immutable
Fedora base pin is retained. The fresh workstation builder could not fetch that
older registry digest; the ProBook's verified cached base is used, with public
image archives transferred for packaging. No credentials or signing keys move
between machines.
