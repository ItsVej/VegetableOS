# VOBP9T115 — Fleet joining and shared models

Branch `vob/p9/t115-fleet-model-access`, base
`18abbef100b92091d4b5001e94f961c396e3a3cc`. PR [#116](https://github.com/ItsVej/VegetableOS/pull/116), verify its number before merge.
User explicitly requested working node joining and once-authenticated shared hub
subscriptions across physical machines (decision 77).

The live hub has no fleet-media state. The previous adoption-config unit and
bootstrap both required fleet.json, leaving no adoption fence or listener. The
reproduction `sudo nft list table inet veg_adoption` reported missing. The fix
creates only a generic discovery identity, without a join credential, and keeps
existing media identities untouched. Generic console pairing and personalised
fleet join both retain their node-verified owner passkey approval. Discovery and
the exact-uplink firewall are reconciled even when configuration is unchanged.

Models use the existing enrolled-node mTLS ingress with certificate/path binding.
The spoke broker keeps local usage, capabilities, revocation, pause and restore
barriers. Its root loopback relay has no provider credentials. A distinct root
hub ingress alone inserts the adapter key after checking the initial connection;
the serving hub only connects to its peer-checked Unix socket. Requests are
limited by endpoint, not duplicated provider schemas/models/byte/token/duration
policies. Session headers and original bodies pass unchanged; authorization,
cookies and arbitrary headers do not. A response drop aborts its HTTP driver;
hub enrollment is rechecked every five seconds. Native generations no longer
inherit the node control connection's old 30-second lifetime.

Source validation and authorized independent review are complete; deployment
and updated install media are pending. Evidence is on db-xps-02 in
`/home/lode/.cache/vob-t115`. Provider OAuth stores, TLS private material and
actual owner sessions are never copied into evidence or test fixtures. New
relay services require updated node software; do not claim old install media
have acquired those services from a hub-only runtime deployment.


The founder explicitly approved independent GPT-6.1 Sol review for this task
on 2026-11-08 after two T3 Opus attempts failed with "Claude API rate limit
reached". Neither failed attempt produced a review verdict. This is a task-only
owner override of the project's Opus requirement, not a permanent policy edit.
Invocation: native `spawn_agent`, task `t115_final_review`, `fork_turns:none`,
model `gpt-6.1-sol`, `reasoning_effort:high`; read-only Standards and Spec using
code-review criteria and ponytail full, no children or remote actions. Base at
review: `18abbef100b92091d4b5001e94f961c396e3a3cc`, source before minor fixes
`8a3685e2bc2b0c6c35411fdb74d5971e9d00c02d`.

Raw Standards verdict: **CLEAN REVIEW**. Spec found three concrete issues:

1. The ingress namespace hid its role file. Added the exact read-only role bind.
2. An empty capability set prevented socket group assignment. Added
   `Group=veg-hub`, retaining the empty capability set and peer-UID verification.
3. Retained response headers could reflect the host key. Redaction now scrubs
   header values as well as bodies, including split-frame body matches. The
   existing actual HTTP fixture reflects the key in X-Request-Id and body frames;
   both are scrubbed while native payload/session headers remain intact.

The reviewer states: "After the header fix and planned sandbox verification,
no remaining blockers identified." All conditions are satisfied by the parent:
`review-fixes-tests.log` passes 4/4 transport tests, and a transient same-sandbox
unit on veg-hub-01 passed with no capabilities, the role bind, Group=veg-hub,
read-only credential namespace and socket chown/mode checks (`sandbox-live.log`).
It created and removed only its owned probe socket; no production service was
changed for that probe. Final source gate `mise run check` passed, exit 0 in
123.83 s, 332 UI tests and 116 script tests, at source tree
`2000e6e4b57f011f519157a401c0f0ad8ec97bf5`. Only this record/plan status changes
after that source gate. Release binaries also build successfully. Full adoption
spoofing/expiry/pairing/batch/activation hermetic suite passes via
`cargo xtask itest adoption-spoofing --hermetic`.

Final verdict: **CLEAN REVIEW**, using the founder-authorized Sol substitution
and parent verification of the review's explicit remaining conditions. Live
physical-node and install-media acceptance remains separate. The ProBook has
8.9 GiB free, below the ISO builder's documented approximately 25 GiB requirement;
a bounded isolated Docker build on the workstation is used for this delivery.
Provider and release-signing credentials must remain on their owning hosts.
