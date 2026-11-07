# #VOBP9T107 — Callback hotfix provenance

Branch `vob/p9/t107-callback-provenance`, base `cb3e54b4`.
PR [#108](https://github.com/ItsVej/VegetableOS/pull/108); reviewed commit
`e37f76a17ab8d246f3df96b6dd490376ee0ee7bf`. Documentation-only correction; no runtime change.

The T106 record copied the last container ID from a build log as an executable
checksum. The expected-hash guard refused installation before changing the
service. The actual builder `binary-final.sha256`, owner-host executable and
installed hub executable independently match:
`96ab38c42f36e39f1683a3b38bf040859ee80e3daf16d329b95bc20a9f2a5f2e`.
The same executable passed the networkless old/new daemon comparison, so no
source or executable replacement was needed to correct the record.

The exact source, checksums and installed service evidence are in
`/home/lode/.cache/vob-t106-deploy` on db-xps-02; in particular
`binary-final.sha256`, `veg-node-t106`, `daemon-smoke.log` and `live-install.log`.
The parent corrected the T106 record and added the observed runtime path,
ExecStart-only override ownership hash and eventual removal/rollback details.
All sandbox settings and model grants remain unchanged. Actual owner Google
consent/token exchange has not been inspected or simulated.

Validation: the T106 full gate passed (122.17 s, 329 UI tests). This documentation-only
follow-up reruns the full gate and receives an independent read-only Opus
provenance review before merge. Results and PR metadata pending.


## Independent review and final gate

Read-only Opus review of immutable head
`e37f76a17ab8d246f3df96b6dd490376ee0ee7bf` against `cb3e54b4` returned
**"CLEAN REVIEW"**, no blockers on Standards or Spec. Invocation: T3 Code
`delegate_task`, provider `claudeAgent`, model `claude-opus-5-5`,
`options: {effort: high}`. Skills: `ponytail` full and `code-review` criteria
for both axes, evaluated in the single bounded documentation review with no
child agents, branch changes or remote actions. No shell invocation is claimed.

The reviewer independently hashed the local executable and matched it with the
builder manifest and the installed-hub log. It verified the exact override
path/hash, live ExecStart and preserved service hardening. It found no scope
creep or overstatement of real Google consent/entitlement.

The parent corrected the spacing nit, clarified that the source record now
contains the hashes as well as the local record, and distinguished deploy-script
lock/RPC checks from properties independently visible in the service log. The
unnecessary LAN address was removed from the new deployment paragraph.
No new runtime behavior or artifact changed.

`mise run check` passed, exit 0, 135.94 s, all 329 UI tests:
`/tmp/vegetableos-t107-check.log`. The isolated bench checkout and task-owned
Docker stage tags were removed after the executable and manifests were
transferred and verified; the live runtime and unit override remain active.
PR metadata is completed before merge. Final verdict: **CLEAN REVIEW**.
