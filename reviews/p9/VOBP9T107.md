# #VOBP9T107 — Callback hotfix provenance

Branch `vob/p9/t107-callback-provenance`, base `cb3e54b4`.
PR and reviewed commit pending. Documentation-only correction; no runtime change.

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

Validation: the T106 full gate passed122.17s/329UI. This documentation-only
follow-up reruns the full gate and receives an independent read-only Opus
provenance review before merge. Results and PR metadata pending.
