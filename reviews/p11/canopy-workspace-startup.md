# Canopy workspace startup and Windows controls

[PR #139](https://github.com/ItsVej/VegetableOS/pull/139) uses `t3/windows-pilot-canopy`.
Opus 5.5 reviewed `32fc92b` and rechecked `32fc92b..2e4ec45` in the shared
workstation checkout using the T3 review delegate. The request followed
`requesting-code-review` and asked for a read-only review of startup, lifecycle,
admission, the node command grammar and rollout health retries.

Final verdict: **CLEAN REVIEW**. The first review identified risks when stopping
older Windows pilots, shutdown order during an update, invalid new VM cleanup,
whole-machine admission and the owner-facing error text. The fixes keep strict
isolation on Start, stop Windows before changing Ubuntu during an update, clean
an invalid VM created under the operation lock and count opted-in Windows VMs
when deciding whether the whole machine can be allocated.

The recheck passed the node Windows and whole-machine tests, hub workspace and
lost health reply tests, common validation tests and the two command grammar
suites. It passed Clippy for `veg-node` and `veg-hub`. It noted that a guest
which fails graceful shutdown requires operator attention and that unsuccessful
Incus cleanup can leave an instance that an operator must inspect.

`mise run check` passed on workstation at `2e4ec45`, including 326 UI tests.
The installed Windows 11 Pro pilot on Aubergine started and stopped through
the new control commands. The hub's existing Ubuntu workspace started after
its metadata upgrade and owner-approved recovery, mounted its workspace disk
and received its broker token. Its observed peak was 271,708 KiB.

The subsequent cold clone test on Aubergine exposed a second acquisition of
the workspace lock under the real `workspace-create` dispatcher. The regression
test reproduced that refusal and passed after the duplicate lock was removed in
`1de1c8a`. Opus 5.5 rechecked the delta and returned **CLEAN REVIEW**. The review
confirmed exactly one lock on owner creation, unchanged admission before the
first write, and passing Windows node tests. `mise run check` passed again.
