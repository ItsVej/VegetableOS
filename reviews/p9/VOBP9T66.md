# #VOBP9T66: Edit AGENTS.md per workspace

Branch `vob/p9/t66-workspace-agents-md`, stacked on T65
`cca5686482e5bb40f723e2d34b6851793384ce6e`. No push or PR.

Optional workspace text uses the owner-session instructions API and the existing
host-pushed/start-time delivery. Guests receive only their workspace addition.
The installed order is built-in guidance, fleet text, then workspace text. Both
file limits and safe file traversal are inherited from fleet guidance. Empty maps
are omitted from persisted configs so existing settings keep their revision;
legacy owner edits preserve workspace text when its field is omitted.

Validation on db-xps-02 in this checkout: full `CARGO_INCREMENTAL=0 mise run check`
passed, including scoped shared validation/migration, hub replacement/conflict,
CLI show/set/clear/limits, guest merge/clear/hostile-path and Canopy draft/save/clear/
UTF-8 tests. Initial UI tests selected a labelled section instead of the textarea;
the corrected selector passed the final full gate.
Gate archive: `/home/lode/.t3/vob-review-archive/VOBP9T66.gate.txt`.

Opus round 1 (`b4bb3af2a9cd4096334d51e14b5efcbed7d81232`): **CLEAN REVIEW**; no Critical, High or Medium findings and no invariant conflicts. Non-blocking notes: deleted workspace settings remain available through CLI and are reused on same-name recreation; upgrade the hub before using the new CLI; Reload discards the current draft. Raw output:
`/home/lode/.t3/vob-review-archive/VOBP9T66.opus.txt`.
Independent Opus 5.5 high-effort review uses T3 cross-provider delegation, required
by the runtime instead of the brief's CLI invocation. It reads the common brief,
repository guidance, code-review skill and Rust/TypeScript/security practice and
reviews `git show HEAD` along Standards and Spec without editing the repo.

No SSH, images, external writes or invariant conflicts. Upgrade nodes before
saving the new configuration fields; older nodes retain their last configuration
until upgraded. Parent bench image/live-fleet validation and merging the Set up
section with T63 when restacking remain required.
