# Exit drills (#VOBP9T1)

Run from the repository root with `CARGO_INCREMENTAL=0`:

- `cargo xtask itest drills-all --dry-run`: print the complete inventory as JSON
  lines, including hermetic and live commands; execute nothing.
- `cargo xtask itest drills-all --hermetic`: run credential-free protocol tests,
  local TLS/HTTP stubs and runner controls. Disk-full, hub-down and ten actual
  restore/hash drills remain **pending live run**.
- `cargo xtask itest drills-all --runner-plan /path/to/targets.json`: run both
  hermetic probes and live extensions on the disposable bench. The nonsecret
  JSON array supplies the existing runner-escape options (`--image`,
  `--repository`, `--workspace`, `--lan`, `--fleet-mcp`, `--hub-api`, `--peer-ci`,
  two `--host-port` entries and `--ipv6`). The existing runner reads its scoped
  job token from stdin. Do not put tokens in the targets file or command line.

Live execution requires the existing dev VM prerequisites and a checkout under
`~/Projects/_agent-work`; the runner requires its separate disposable-bench
sentinel and live listeners. This command does not SSH, provision credentials,
change installed fleet policy, or start anything in dry-run/hermetic mode.
Run only on a disposable bench. After the existing egress controls, the disk
drill fills an oversized scratch thin volume until the shared thin pool reaches
100% data usage (recording lvs before, full and after). A peer write at full
pressure may succeed within allocated chunks or fail closed with EIO/ENOSPC.
Removing the scratch volume must restore writes, and local and peer durable
hashes must match after guest cache eviction. This proves preservation of
pre-existing data across shared data exhaustion; it does not promise successful
new writes or survival of metadata exhaustion or a power cut. The fixture sets
`lvchange --errorwhenfull y` on the disposable pool so writes fail at once; an
installed node keeps LVM's default (queue writes, then error after
`no_space_timeout`), which this drill does not exercise.
Hub-down extends owner-plane after signed thaw: a guest-side disposable bridge
namespace first reaches a broker-port fixture listener, then panic freezes the
VM before hub stop.
With the hub down, the VM must remain Frozen, panic tables must persist, and
the same namespace socket must be denied. The namespace probes the guest-side
fence because a Frozen VM cannot execute a probe. A fresh bad thaw must fail
with the specific missing-assertion-id error, and workspace verification remains.
Restore repeats the existing signed restore suite ten times, including deletion,
a false all-clear report (a local echo only), a negative control hashing the
actual post-delete state against expected-hashes, two matching restored disk
hashes, barriers and cleanup.

Each drill prints one JSON status line. The JSON result file
`reviews/p9/drills-results.json` generates `reviews/p9/drills.md`. Logs and their
SHA-256 hashes are recorded under `target/itest/drills-all`. Missing tests,
ignored tests, missing completion/control markers, timeouts and command errors
fail the drill. Results are replaced at startup with NOT RUN rows, updated after
each drill and marked complete only after the whole inventory finishes.

Hermetic PASS establishes the explicitly listed boundary, not installed hardware
acceptance. Adoption uses the existing spoofing/race suite, stolen credentials
use production ingress over real local TLS, and alerts use inclusive thresholds,
persistence and mock Web Push delivery. Physical adoption, installed certificates,
phone delivery and the use/soak criteria in beta-conclusion §6 remain fleet work.
No model output is trusted to authorize an operation or determine a hash match.

Live runs write `reviews/p9/drills-live-results.json` and `drills-live.md`;
hermetic runs cannot overwrite them. Both modes track hermetic and live status
separately; a drill without a live step says **no live probe**.

Execution refuses changes outside these four result files. `--allow-dirty`
explicitly overrides this with a loud warning and `dirty: true`. Provenance
records HEAD, its tree hash, and SHA-256 fingerprints of every drills file and
all reusable integration-suite files. For committed evidence, amend the source
first, run on that clean revision, then amend only the generated result pair.
The recorded SHA/tree identifies that source commit before the evidence-only
amend, not the final containing commit (nor its Git parent). The source files
and recorded fingerprints remain identical in the containing commit; results
are the only changed tree entries. This avoids a self-referential commit hash.
