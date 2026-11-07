# VOBP9T112 — T3 Connect DNS recovery

PR [#113](https://github.com/ItsVej/VegetableOS/pull/113), verified before merge.
Reviewed staged tree `d522f0cdfdc904e8a289c549ec80dee56e9344d9`. Branch `vob/p9/t112-t3-dns-recovery`, base
`f0e63fe3b364110e85878cc5067a1f20d159f2ff`.

The owner restarted xps-01 and T3 appeared offline. On veg-hub-01, ws-xps-01
was running, its user t3code.service was active with zero restart failures,
and local HTTP health was 200. Connect was installed, authorized and launched
at boot. Its cloudflared child stalled on DNS and lacked edge connections.
Packet inspection of public DNS questions showed AAAA requests being silently
dropped by the discovery relay. systemd-resolved withheld the valid A result
for approximately 6.15 s, beyond the client's DNS deadline. Direct allowed A
and SRV queries answered in 1 ms.

The relay now answers well-formed denied queries from an approved workspace
with NOERROR and zero answers. It forwards exactly the same three name/type
pairs as before. Unauthorized sources receive nothing; malformed packets keep
the existing rejection path. There is no new DNS, network, credential or
passkey permission, and no T3 sign-in or settings change.

Evidence on db-xps-02: `/home/lode/.cache/vob-t112/dns-red.log` fails because
the real Handler sent no answer. The same handler regression passes for AAAA,
unsupported discovery-feature names and unrelated names, proving no upstream
socket is opened and unapproved sources get no response. Existing grant and
allowed-query tests pass (3 tests total). The first operational trial used
REFUSED; it was replaced with an empty successful answer to avoid resolver
retry/fallback behavior. The committed source uses only empty answers.

Live recovery: the source is read-only bound over the original relay script
using `/etc/systemd/system/vegetableos-t3-dns.service.d/99-vob-t112.conf`.
Original image files are unchanged. Only the DNS relay was restarted and the
guest resolver cache flushed. Six uncached region lookups completed in 4–5 ms;
cloudflared has four registered TCP tunnel connections and local HTTP health
is 200. From db-xps-02, an unauthenticated HTTPS request to the public
`/.well-known/t3/environment` endpoint returned HTTP 200. The guest's own
self-check targets its public `*.t3coderelay.com` hostname, which is outside
its existing exact-host egress grant; its timeout does not describe external
reachability. The egress grant was not widened. The owner then confirmed that xps-01 is back online in T3.

Rollback: remove only the T112 override after matching its recorded hash,
daemon-reload and restart vegetableos-t3-dns.service. Runtime script, override
hashes and deployment details are retained under `/home/lode/.cache/vob-t112`.

Validation: `mise run check` passed, exit 0 in 117.32 s, including 329 UI
tests. The DNS regression is run directly with
`python3 -m unittest discover -s deploy/smokescreen -p test_t3_dns.py` (3 passed);
the existing full gate does not run that Python test. `dns-red.log` predates
the test's final `_empty_` name; it exercises the same failing Handler call.

Independent review invocation: T3 `delegate_task`, title `T112 Opus DNS recovery
review`, role `review`, mode `wait`, target `claudeAgent`, model
`claude-opus-5-5`, options `{effort: "high"}`. The brief supplied the base and
staged tree above and requested both code-review Standards and Spec criteria,
ponytail full, read-only, no children or remote access. Review task ends
`96dff23c-b5b9-428b-87c9-b56aa49beccd`.

> CLEAN REVIEW on both axes.

The reviewer independently ran all 3 tests and checked the Handler against
base using ordinary and EDNS questions. Source authorization, malformed-packet
rejection, unchanged upstream allowlist, zero-answer headers and matching
question/OPT counts were confirmed. No blockers. Nits: update runbook wording
(done); identify the red-test rename (above); cite the direct test rather than
claim full-gate coverage (above). Optional EDNS-version handling remains outside
this fix; ordinary version-0 EDNS was checked by the reviewer. The gate-pending
condition is satisfied by the completed gate; public endpoint acceptance is
recorded above. Only this record, plan status and runbook wording changed after
review; runtime code and tests are the exact reviewed and gated source.
