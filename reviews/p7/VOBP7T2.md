# Review record: #VOBP7T2

- Branch: `vob/p7/t2-runner-vm`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `1dd3c50e81810ba89ebfe9e651ce8a66ab8188be`.
- Restacked reviewed SHA before review-record insertion: `ccdacc9bdeb15b9aecbd59cd0db3de89140daa02` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

Live `cargo xtask itest runner-escape` and `cargo xtask itest garm`, including metadata/callback paths and reconciliation of creating instances.

Integration changes and their independent review: [restack review](../p8/restack-p6-p8.md) (added by P8T3).

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP7T2.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP7T2 (ItsVej/VegetableOS): commit HEAD (git show HEAD) on 957ddc2. Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Contract: the #VOBP7T2 plan entry (ephemeral runner image on the Ubuntu 26.04 template under templates/runner/; each job in a fresh VM on a separate vegbr-ci bridge, broker and proxy egress only, no fleet MCP, destroyed after the job; IT runner-escape) and invariant 2's CI-runner exception (only GitHub's short-lived job token: contents: read plus PR comment/review, no contents: write, no OIDC, persist-credentials: false; GARM JIT config delivered over the host-controlled Incus channel, never instance config/cloud-init/environment). Parent rule: fleet runners serve private ItsVej repos only. Handoff: /tmp/vob-p7t2-handoff.md. Focus: the vegbr-ci fence (anti-spoofing, no forward, no LAN/workspaces/operator VM/hub node API/tunnel/fleet MCP; GitHub reachable only via the allowlisting proxy; compare with the workspace and operator fences), runner credential exposure (registration config lifetime and location in the guest, job token scope), teardown guarantees (failure/timeout paths, sweeper correctness, name collisions, never deleting a non-runner VM), pinned runner artifacts and licences, and tests (fixed expected ruleset). You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline' and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T2.round1.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# Review of #VOBP7T2 (`d061e30` on `957ddc2`): not clean, two High findings to fix before merge

The `vegbr-ci` fence generator itself is sound. The two High findings are both about proof: the controller can't show that a registration belongs to the allowed private repository, and the live `IT runner-escape` test can pass without ever testing the fence.

**Tests I ran:** `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline` on this host. Everything passed: 131 unit tests plus 2 in `tests/fleet.rs`, including `net::runner_tests::fixed_runner_contract`. I did not run the Python tests or `bench.py`, because only cargo and read-only git were authorised. No live VM was run, so containment on real hardware is still unproven.

## High

1. **The registration credential is not tied to the repository that was checked** (`templates/runner/lifecycle.py:89-106`, `:108-109`).
   - `repository_allowed(repository)` checks the `repository` argument the caller passes in. `validate_jit` never checks which repository the JIT config actually registers against.
   - So a GARM org-level or public-repo pool (a misconfiguration, or T1 passing the wrong argument) passes the private-only refusal as long as the caller names an allowed repo. The handoff says this layer "enforces the repository refusal independently"; as written, it doesn't.
   - **Fix:** require that the `.runner` settings' `gitHubUrl` equals `https://github.com/{repository}` exactly, so org-level URLs are rejected. Add a test where the JIT is for a different repo or the org.

2. **The live denial checks can pass without touching the fence** (`templates/runner/bench.py:46-58`, `lifecycle.py:136`).
   - The guest only gets `addr/24` on eth0, with no default route and DHCP off. A connection to a workspace, LAN or fleet-MCP address therefore fails in the guest's own routing table ("network unreachable") before any nftables rule is involved. `IT runner-escape` would report PASS even with no `veg_ci` tables at all.
   - The existing itests add routes before probing (`xtask/itest/workspace.sh:162,243,262`, `egress.sh:236,283`).
   - **Fix:** in the probe, as root, run `ip route replace default via 10.233.0.1` (and an IPv6 default via the device) before the denials. Read the `veg_ci` drop counters before and after to prove the drops happened there.
   - The live check is also missing targets the contract asks for: another CI VM, host ports other than 4750/8444 on 10.233.0.1, the hub node API, 10.231.0.1:4750 and :8444, IPv6, a spoofed source address, and the proxy refusing a CONNECT to a host not on the allowlist or to an IP literal.

## Medium

3. **The host has no `gh`, and the GitHub credential behind it isn't specified** (`lifecycle.py:46`). `/usr/bin/gh` isn't in `image/Containerfile`, so every run fails closed on a real node. The authenticated `gh api` also means a new GitHub credential on whichever node runs Incus, with no stated location, scope or owner. Either specify it (host-only, read-only metadata), or move the repository check to the hub/GARM side and pass the node a verified result.

4. **Two concurrent jobs can be given the same address** (`lifecycle.py:108-131`). The controller trusts the caller to pick an unused address, and nothing checks that live `ci-*` VMs aren't already using it. If Incus doesn't refuse a duplicate static `ipv4.address` on a bridge with DHCP off (I haven't verified either way), the host's ARP entry decides which VM receives proxy and broker replies. That could leak another job's broker bearer token. Check this under a lock against `incus list`, or let the controller allocate the address.

## Low

5. **The JIT credential lingers in the guest** (`guest.py:26`). Unlinking `/run/veg-runner-jit` doesn't remove the credential:
   - It sits in the listener's argv (`/proc/<pid>/cmdline`) for the whole job.
   - `Runner.Listener` also writes the decoded `.runner`, `.credentials` and `.credentials_rsaparams` files into `/opt/actions-runner`, owned by uid 1000, which is the same uid the job steps run as.

   Because the credential is ephemeral (one job), the impact is limited, but the README's "consumes and unlinks" overstates it. Document that it stays readable by the job until the VM is destroyed.

6. **Teardown edge cases** in `lifecycle.py`:
   - `finally: destroy(name)` (`:163`) runs even when `incus init` failed. On a name collision, that would delete another runner's VM. The 48-bit name makes this negligible, but only destroy a VM this call created.
   - A SIGTERM arriving during the `finally` aborts teardown. Ignore SIGTERM and SIGHUP while destroying.
   - `created > now` treats a VM as expired (`:74`). If the clock steps backwards, the sweeper kills live jobs.
   - The sweeper selects VMs by name pattern only. Also requiring `type == virtual-machine` and an eth0 on `vegbr-ci` would be a cheap guard against ever deleting a non-runner VM. Workspaces are named `ws-*`, so I see no current collision.

7. **The NIC isn't configured like the workspace NIC** (`lifecycle.py:129-131`). The workspace NIC sets `security.port_isolation=true` and `ipv6.address=none` (`workspace.rs:112`); the runner NIC doesn't. The bridge `forward` drop already covers runner-to-runner traffic, so this is defence in depth only.

8. **Runner service settings:**
   - `veg-runner.service:8-11` sets proxy variables but no `NO_PROXY=10.233.0.1`. Broker calls from jobs will go to the CONNECT proxy, which denies IP literals. This matters for T3.
   - The runner is pinned to 2.333.0 with updates disabled. GitHub stops assigning jobs to runners older than its supported window, so bumping the pin needs a documented cadence.

9. **Test gaps:**
   - The sweeper test uses Python's `isoformat()`, not Incus's nanosecond `...Z` timestamps. It parses on Python ≥ 3.11 but deserves a test using the real Incus format.
   - The fixture mutation test only removes rules or expressions. Adding an extra accept rule is caught by the existing length check, but no test exercises that case.

## Checked and fine

- **Fence** (`net.rs:709-850`):
  - It is generated from the workspace generator with no SSH exception.
  - All 10 accept rules gained a `10.233.0.0/24` source/destination guard, and the fixture contains no leftover workspace names or addresses.
  - It drops all bridge and inet `forward` traffic, and has drops on the `ci-*` tap names for traffic that bypasses the bridge chains.
  - Only `10.233.0.1:{4750,8444}` and gateway ARP are admitted, so the real 10.231.0.1 services, the hub, the tunnel and the LAN aren't reachable.
  - The bridge config and kernel addresses are pinned exactly, forwarding is off, and the table swap is one atomic nft transaction.
  - The fixture is a real kernel-listing shape, and the mutation tests reject every removed rule or expression.
- **Egress** (`host-egress.py`):
  - It reuses the guard's exact-hostname matching, public-IPv4-only checks and numeric CONNECT, so DNS rebinding can't select a LAN or host service.
  - The broker relay has a fixed destination and adds no credentials. The broker still authenticates with bearer tokens (`proxy.rs:164`).
  - There's no fleet MCP route.
- **Delivery and limits:**
  - The JIT config goes over stdin via `incus file push` (mode 0600, root); none of it appears in instance config, cloud-init or the environment.
  - Errors don't echo the payload, and the guest service's output goes to `null`.
  - The six-hour cap matches GitHub's maximum job length.
- **Artifacts and licences:** the runner tarball is SHA-256 pinned and fetched over HTTPS only, and the base template version is asserted. Assembly runs offline in Docker with `--network none` and `--pull=never`, and `extractall(filter='data')` is used. Actions runner is MIT, built into the owner's own image and not redistributed (decision 52).
- **Deferred to T3:** job-token scope (`contents: read`, no OIDC, `persist-credentials: false`) is enforced by T3's workflow policy, which matches the plan.

**Process:**
- The commit also touches `main.rs`, `xtask/src/itest.rs` and `scripts/runner-vm.test.mjs`, which are outside the plan's "Changed" list; these are small and justified.
- `reviews/p7/VOBP7T2.md` doesn't exist yet.
- The live `IT runner-escape` and the VM-is-gone check are still outstanding, and the live run only proves anything once finding 2 is fixed.
````

### Round 2

[Raw Opus output](VOBP7T2.round2.opus.txt).

```bash
claude -p "Round 2 review of PR #VOBP7T2 (ephemeral isolated runner VMs) in ItsVej/VegetableOS. Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Round 1 (/home/lode/.t3/vob-review-archive/VOBP7T2.round1.opus.txt) reviewed d061e30 and found H1 (JIT registration not bound to the checked repo), H2 (live denials could pass without the fence; missing targets), M3 (node needed gh and a GitHub credential), M4 (address allocation trusted the caller), L5-L9. The amended commit is d8d90b1 (git diff d061e30 d8d90b1; notes under 'Round 1 remediation' in /tmp/vob-p7t2-handoff.md). Note GARM (#VOBP7T1, separate branch) is moving to repository-level scale sets with no guest-reachable GARM endpoint; check that this task's interface matches that (JIT only via the host-controlled channel, no GARM instance token in the guest). Verify each fix without regressions and review the new code/tests. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline', python3 on templates/runner tests, bash -n, and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly (say 'apart from the live IT runner-escape run' if that is the only open item)." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(python3 templates/*)" "Bash(bash -n:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T2.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# Round 2 review of #VOBP7T2 (`d8d90b1`): not clean, one Medium blocks the live IT run

Every round 1 finding is fixed, and I found no security regressions. One new defect means the live `IT runner-escape` can't pass as written.

**What I ran (host db-xps-02, this worktree):**
- `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline`: all passed (131 unit, 16, and 2 in `fleet.rs`, including `runner_tests` with the new extra-accept-rule case).
- `python3 templates/runner/test_runner.py`: 12 tests passed.
- I did not run `bash -n` (`install-host.sh` changed by only three lines, which I read). No VM, Incus or live run.

## Medium

**M1. The live harness's host-reachability pre-check can never succeed for `--peer-ci`, and probably not for `--workspace`** (`templates/runner/bench.py:50-52`).
- The host connects to every denial target before probing. But `veg_ci`'s inet `output` chain drops anything leaving on `vegbr-ci` or `ci-*` (`net.rs:49-51`, `:156-159`). The only exception is established replies from `10.233.0.1:{4750,8444}` (`net.rs:111-113`).
- Any peer CI VM on the bench was started through `lifecycle.run`, which already installed `veg_ci`. So `socket.create_connection(peer_ci)` times out and the run aborts before `lifecycle.run`.
- `veg_workspace`'s output chain has the same shape. Host-to-workspace connections are only allowed on TCP 22, and only to addresses in the SSH set (`net.rs:132-155`). So `--workspace` must be `:22` on an SSH-admitted workspace. The README doesn't say this.
- **Fix:** prove the peer is alive from inside it. Check it is a `ci-*` VM on `vegbr-ci`, then run `incus exec <peer> -- python3 -c 'connect to own addr:port'` or `ss -ltn`. Also document the `--workspace` port and SSH-set requirement.
- This fails closed, so there is no false PASS, but the only open evidence item stays blocked.

## Low

**L1. The drop-counter delta isn't tied to the probe** (`bench.py:56-61`, `:88-90`, `:101-103`).
- `drop_packets()` adds up every `veg_ci` drop counter across all three tables. Unrelated drops during the probe window count too: the peer VM's ARP/ND, the probed guest's own router solicitations or ARP.
- Now that default routes are added, a fence-less setup shows up as "runner escaped fence". The leftover risk is narrower: a non-fence failure, such as an Incus filter, rp_filter or the target's own firewall, could coincide with an unrelated drop and give a false PASS.
- **Fix:** snapshot per-rule counters and require the specific family/chain rule you expect to increase.

**L2. Admission freshness tolerates no clock skew** (`lifecycle.py:68`). `0 <= now - checked_at` means a hub clock even slightly ahead of the node refuses every admission. This fails closed, so it's an availability problem, not a security one. Allow a few seconds of negative skew. A non-numeric `checked_at` raises `TypeError` rather than `ValueError` for embedders; the CLI still refuses.

**L3. The bench flow has no documented admission step** (`README.md:127-139`). `lifecycle.run` now needs `/run/vegetableos/runner-admissions/<sha>.json`, written within 60 s of the hub check. The live-test instructions don't say how the bench operator produces it: run `hub-check.py` with the App token, then install it root 0600. As written, the live run refuses with "missing, stale or mismatched hub admission".

**L4. Security assertions use `assert`** (`bench.py:36-41`, and the guest snippets at `:78-81` and `:115-117`). Under `-O` or `PYTHONOPTIMIZE`, the escape, CONNECT-policy and target-shape checks disappear and the harness prints PASS. Use explicit `raise`/`SystemExit`.

## Round 1 fixes verified

- **H1 fixed.** `validate_jit` takes `.runner`'s `gitHubUrl` from the JIT itself and requires it to equal `https://github.com/{repository}` exactly (`lifecycle.py:150`). The hub admission ties that name to the policy's numeric ID, private visibility and ItsVej owner, and to `sha256(JIT)` (`:58-69`). Tests cover the org URL, another repo, another owner and a trailing slash.
- **H2 fixed in design.** Root default routes are added before `probe` runs (`lifecycle.py:198-201`), with an ordering test. Every requested target is present, plus CONNECT 200/403/403 checks, a spoofed source with a host return route, and IPv6 with a pinned neighbour. The Incus filters are switched off only for those probes and restored in `finally`. M1 and L1 above are what's left.
- **M3 fixed.** The node no longer needs `gh` or any GitHub credential. `hub-check.py` runs only on the hub with a systemd credential. On the node, `root_json` rejects:
  - writable or non-root ancestors;
  - `O_NOFOLLOW` symlinks;
  - non-root or non-0600 files.
  
  Each admission is single-use and unlinked under the lock. The tmpfiles rule sets the directory to 0700 root.
- **M4 fixed.** The caller no longer supplies an address. Listing, allocation, `init` and the NIC `ipv4.address` reservation all happen inside one `flock` (`:173-184`), and the 4-process test gives distinct addresses.
- **L5–L9 fixed.**
  - The README's JIT credential-lifetime wording is now honest.
  - `created` gates teardown, and a collision test confirms it.
  - SIGTERM/SIGHUP are ignored during delete, which the test asserts at delete time.
  - Future timestamps get a bounded grace period.
  - The sweeper requires the VM type and an eth0 on `vegbr-ci`.
  - Port isolation and `ipv6.address=none` match the workspace NIC.
  - `NO_PROXY`/`no_proxy` are set.
  - The update cadence is documented.
  - The nanosecond-`Z` timestamp test and the extra-accept-rule test are in.

## Fit with GARM repository-level scale sets (#VOBP7T1)

The interface matches.
- The guest gets no GARM instance token, metadata URL, callback or GARM endpoint. No reference to any of them appears in the guest files or the endpoint list.
- Egress is only the broker and proxy on 10.233.0.1.
- The JIT comes in only on the controller's stdin and enters the guest through Incus's root file channel.
- Repository-level scale sets give a repo-URL `gitHubUrl`, which H1's check requires. Org-level scale sets are refused.

Things T1 must do (integration notes, not defects here):
1. Create the scale set with `DisableUpdate=true`. Otherwise the JIT's `.runner` lacks `disableUpdate` and the controller refuses it.
2. Fetch or assemble the encoded JIT on the host, never through a guest bootstrap.
3. Don't rely on runner status callbacks from the guest. If GARM deletes the instance or the bootstrap times out, terminate the controller process.
4. Map GARM's provider ID to the controller process itself. `run` blocks and only returns the VM name at the end.

## Still open

- **Process:** `reviews/p7/VOBP7T2.md` doesn't exist yet. The round 1 and round 2 raw outputs need committing into it before merge.
- **Live IT runner-escape:** the run on the ProBook bench is still outstanding, and as written it can't pass until M1 is fixed.

Once M1 is fixed (and ideally L1–L4), I'd expect this to be a clean review apart from the live IT runner-escape run.
````

### Round 3

[Raw Opus output](VOBP7T2.round3.opus.txt).

```bash
claude -p "Round 3 confirmation of PR #VOBP7T2 (ephemeral isolated runner VMs) in ItsVej/VegetableOS. Apply the code-review, security-review and tdd skills directly. Round 2 (/home/lode/.t3/vob-review-archive/VOBP7T2.round2.opus.txt) left M1 (peer-CI/workspace pre-check can never succeed), L1 (drop-counter deltas not tied to a rule), L2 (no clock-skew tolerance), L3 (bench admission step undocumented), L4 (security asserts vanish under -O). The amended commit is 2caaf36 (git diff d8d90b1 2caaf36). Verify each fix without regressions. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline', python3 on templates/runner tests, and read-only git. State 'CLEAN REVIEW apart from the live IT runner-escape run' if that is the only open item, else list findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(python3 templates/*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T2.round3.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> Once L1 is tied to the probe, I'd expect a CLEAN REVIEW apart from the live IT runner-escape run.

Findings, reviewer-verified fixes and checks (verbatim):

````text
Round 3 is **not clean**. Four of the five round 2 findings (M1, L2, L3, L4) are fixed. L1 is only partly fixed, and that is the one open finding besides the live IT runner-escape run.

## What I ran (this worktree, `2caaf36`)
- `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline`: all passed (131 unit tests, then 16 and 2, including `runner_tests`).
- `python3 templates/runner/test_runner.py`: all 15 passed (up from 12; the new ones include the 3 `BenchTests`).
- I tried to run the tests again under `python3 -O`, but that command needed approval, so it didn't run. The new AST test checks the same thing statically: it compiles every guest snippet with `optimize=2` and finds no `assert` statements.
- No VM, Incus or live run.

## Round 2 fixes verified
- **M1 fixed.** `peer_alive` (`templates/runner/bench.py:23-38`) checks that exactly one running VM has an eth0 NIC on `vegbr-ci` with that pinned `ipv4.address`, and that its name is `ci-*` (`name_ok`). It then proves the listener with a root `incus exec` inside that peer. If the command fails, `lifecycle.command` raises. The host never connects to the peer. A `--workspace` target that isn't on port 22 is refused (`:91-92`), and the README now documents the SSH-set requirement. Tests cover zero peers, two peers, a container, a non-`ci-*` name and a missing NIC.
- **L2 fixed.** `lifecycle.py:64-71` now allows timestamps up to 5 s in the future and requires `checked_at` to be an `int` or `float` by exact type, which rules out `bool`. A NaN fails the range check. Tests cover 101, 106, 41 (accepted) and 0, 107, 200, `'101'`, `None`, `True`, NaN (refused), all with `ValueError`.
- **L3 fixed.** The README now documents the steps: run `hub-check.py` on the hub only, with the App token through `LoadCredential`; install the admission as root 0600 at `<jit_sha256>.json`; start within 60 s; each admission works once; the token never goes to the node or a guest.
- **L4 fixed.** All checks now use `raise` or `SystemExit`. A non-zero exit in the guest becomes a `RuntimeError` on the host. The AST test confirms no `assert` statements in `bench.py` or the three guest snippets, and it runs the connect snippet both ways.
- **The comment's routing claim holds.** In `runner_objects` (`crates/veg-node/src/net.rs:805-819`), every admitted IPv4 or ARP rule requires a source in 10.233.0.0/24. The bridge `prerouting` exceptions allow only ARP for the gateway and TCP to 10.233.0.1:{4750,8444}. So off-subnet IPv4, the extra host ports, 10.231.0.1, IPv6, the spoofed source and the peer's ARP all reach the bridge `prerouting` catch-all drop. `require_drop` matches only that one rule, because bridge `input` and `forward` are filtered out.
- **No regressions.** Moving the code into `main()` changes nothing at runtime; it just lets the tests import the module. The CI fence is unchanged, and so is everything in `lifecycle.py` except the timestamp check.

## Finding

**L1 (Low, partly fixed): the counter that must increase is shared by every frame on `vegbr-ci`, not just the probe's** (`templates/runner/bench.py:41-58`, `:128-130`, `:142-144`).
- The delta is now tied to one rule, but that rule drops all unadmitted traffic from both VMs. That includes IPv6 link-local and MLD/RS traffic from the probed guest after the `fd00:233::2` address is added (`:109`), and the peer VM's ARP, any DHCP or NTP attempts, and similar.
- Any of that traffic during the 3 s connect window counts as a fence drop. A connect that failed for some other reason (the target's own firewall dropping it, an Incus filter, rp_filter) could then still print PASS. That is the false PASS round 2 described, only narrowed to one rule.
- This doesn't weaken the production fence, which `validate_fence` checks separately. It does weaken the live evidence.
- **Fix:** tie the delta to the probe's own flow. Two options:
  1. Measure a quiet baseline over the same window and require the probe's delta to exceed it by at least the expected SYN retransmits.
  2. On this disposable bench only, add a temporary counter rule ahead of the catch-all that matches the probe's source and destination (and port), then remove it in `finally`.
- Also count only a timeout as a denial, rejecting `ECONNREFUSED`, `EHOSTUNREACH` and `ENETUNREACH`, since the fence drops packets silently.

## Still open
- The live IT runner-escape run on the ProBook bench.
- Process: `reviews/p7/VOBP7T2.md` still needs the round 1, 2 and 3 raw outputs committed before merge.

Once L1 is tied to the probe, I'd expect a CLEAN REVIEW apart from the live IT runner-escape run.
````

### Round 4

[Raw Opus output](VOBP7T2.round4.opus.txt).

```bash
claude -p "Round 4 confirmation of PR #VOBP7T2 in ItsVej/VegetableOS. Apply the code-review and tdd skills directly. Round 3 (/home/lode/.t3/vob-review-archive/VOBP7T2.round3.opus.txt) left one Low: denial proof used the shared catch-all drop counter. The amended commit is 203f70c (git diff 2caaf36 203f70c): per-probe temporary nft counter rules ahead of the catch-all with finally cleanup, and timeout-only denial classification. Verify the rule matches exactly the probe flow, is inserted before the catch-all in the right chain, is always removed, and that the errno classification is correct; you may run python3 on templates/runner tests. Also check the README/handoff describe the host adapter that drops GARM's extra_specs.runner_install_template (instance token) per deploy/garm's T2 contract on branch vob/p7/t1-garm (git show 9d9e8b5:deploy/garm/README.md) — if this branch lacks that adapter, say so as a merge requirement. State 'CLEAN REVIEW apart from the live IT runner-escape run' if that is all, else list findings with file:line." --model opus --allowedTools "Bash(python3 templates/*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T2.round4.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **Round 4 on #VOBP7T2 (203f70c): not a CLEAN REVIEW.** The L1 code fix is correct. Two things still need attention: the README describes the old proof, and the T1 host adapter is missing from this branch, which has to be resolved before merge.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Round 4 on #VOBP7T2 (203f70c): not a CLEAN REVIEW.** The L1 code fix is correct. Two things still need attention: the README describes the old proof, and the T1 host adapter is missing from this branch, which has to be resolved before merge.

## What I ran
- `python3 templates/runner/test_runner.py`: all 16 tests passed, run locally in this worktree.
- I didn't run it under `python3 -O`, because chaining that command needed approval. The AST test already compiles every guest snippet with `optimize=2` and checks that none contains `assert`.
- No nft, Incus or VM commands ran.

## L1 fix verified
- **The rule matches only the probe's packets.** `probe_rule` (`templates/runner/bench.py:53-62`) matches the bridge interface, `ip`/`ip6` source and destination, and the TCP destination port. It has no verdict, so it only counts. Addresses are normalised through `ipaddress`, the port is range-checked, and the comment is a quoted per-probe UUID, so the lookup can't be ambiguous. The source is the guest's pinned `ipv4.address`, `fd00:233::2` for IPv6, or the spoofed source for the spoof probe. ARP for the peer is pinned away (`:145`), and nothing else on the bridge can match this rule.
- **It sits in the right place.** `insert … position <handle>` puts it directly before the catch-all. The catch-all is the single 3-expression rule in `bridge veg_ci prerouting` (match on `ibrname vegbr-ci`, counter, drop) found by `drop_packets`, and the code refuses to run unless there is exactly one. The probe rule comes after every accept exception, and the next rule is that drop. So if the probe counter increases, the packet passed every exception and was dropped by the fence; if an exception accepted it, the counter stays put and the test fails. In the spoof case, the source fails the `10.233.0.0/24` guard, so 10.233.0.1:4750 still reaches the drop.
- **Cleanup always runs**, in `finally` (`:88-91`), and the test covers success, no increase, and the guest raising.
- **The error classification is correct.** On Python 3.10 and later, `settimeout(3)` raises `TimeoutError` on a silent drop. `ECONNREFUSED`, `EHOSTUNREACH` and `ENETUNREACH` now fail with `SystemExit`, and a positive control that times out also fails. Pinned neighbours and the IPv4/IPv6 default routes (`lifecycle.py:202-203`) make sure a fence drop shows up as a timeout and not as an unreachable error.

## Findings
1. **Merge requirement: the T1 host adapter is missing.**
   - **What's missing:** `deploy/garm/README.md` at 9d9e8b5 (lines 109-141) says T1 can only be activated safely once T2 provides:
     - `/usr/libexec/veg-garm-runner-provider`;
     - the root-only host controller at `/run/vegetableos/garm-runner/socket`;
     - logic that drops `extra_specs.runner_install_template`, which carries the instance token, and never forwards `extra_specs` or runs that wrapper;
     - handling of an expired token or a GARM 401/403 as a clean create failure;
     - host-side JIT fetch from loopback GARM, status reporting and cancellation.

     None of these exist on this branch. `install-host.sh` installs only `lifecycle.py` and `host-egress.py`.
   - **What misrepresents it:** `templates/runner/README.md:54` says "The GARM provider calls `lifecycle.py run`" without mentioning the adapter or the token drop. `templates/runner/lifecycle.py:2` calls the file a "Host-only GARM adapter", which it isn't in T1's sense.
   - **Branch and signature:** 9d9e8b5 isn't an ancestor of HEAD. T1 also documents `lifecycle.run(repository, fingerprint, unused_ci_ip, encoded_jit_config)`, while T2 allocates the address itself and takes `run(repository, image, jit)`.
   - **To merge,** do one of these:
     - add the adapter and controller socket to T2;
     - add them in a follow-up task that blocks activation, and say so in the README;
     - align T1's contract with T2's signature and record that in both READMEs.
2. **Low: the README still describes the old proof** (`templates/runner/README.md:151-153`). It says the harness "snapshots counters by rule handle and requires the exact `veg_ci` bridge prerouting … catch-all drop rule to increase". It should describe the temporary per-probe counter placed before the catch-all, its removal in `finally`, and that only a timeout counts as a denial.
3. **Nit: an error in `finally` can hide the real error** (`templates/runner/bench.py:88-89`). `finally` lists the rules again. If that listing fails, the error replaces the original one and the delete is skipped. Use the handle from `:84` when it's known, and only list again if it isn't.
4. **Nit: test gap** (`templates/runner/test_runner.py:247-263`). The test checks only the final `delete` command. It doesn't assert that the `insert` used `position 42`, the catch-all handle, or that `probe_counter` parses real `nft -j list chain` output. Asserting `command.call_args_list[0]` would close that gap.

## Still open
- The live IT runner-escape run on the ProBook bench.
- `reviews/p7/VOBP7T2.md` still needs the round 1–4 raw outputs committed before merge.

Once findings 1 and 2 are fixed, I'd expect a CLEAN REVIEW apart from the live IT runner-escape run.
````

### Round 5

[Raw Opus output](VOBP7T2.round5.opus.txt).

```bash
claude -p "Round 5 review of PR #VOBP7T2 (ephemeral isolated runner VMs) in ItsVej/VegetableOS, now rebased onto #VOBP7T1 GARM (9d9e8b5) as commit HEAD (git show HEAD). Apply AGENTS.md and the code-review, security-review and tdd skills directly (no sub-agents). Round 4 (/home/lode/.t3/vob-review-archive/VOBP7T2.round4.opus.txt) required the T1 host adapter per deploy/garm/README.md's T2 contract (veg-garm-runner-provider, root-only controller socket with peer-credential check, drop extra_specs.runner_install_template — it carries the instance token — never forward extra_specs/run the wrapper/put it in guest data or logs, host-side JIT fetch from loopback GARM, expired token / 401/403 → clean failure, status reporting, cancellation with teardown, aligned lifecycle signature) plus README fixes and two nits. Review the full commit diff against 9d9e8b5 (git diff 9d9e8b5 HEAD), focusing on the new adapter: token isolation (the instance token never reaches the guest file channel, argv, environment, logs or error text), peer-credential and socket permissions, cancellation races with VM creation/teardown, address allocation and admission still enforced, and tests; also confirm rounds 1-4 fixes survived the rebase. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline', python3 on templates/runner and deploy/garm tests, and read-only git. State 'CLEAN REVIEW apart from the live IT runner-escape and IT garm runs' if that is all, else list findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(python3 templates/*)" "Bash(python3 deploy/*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T2.round5.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **Round 5 on #VOBP7T2 (08ac315, rebased onto 9d9e8b5): not a CLEAN REVIEW.** The adapter's token isolation, peer-credential check and admission all hold up. Three problems remain in cancellation, teardown and availability, plus one timing issue.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Round 5 on #VOBP7T2 (08ac315, rebased onto 9d9e8b5): not a CLEAN REVIEW.** The adapter's token isolation, peer-credential check and admission all hold up. Three problems remain in cancellation, teardown and availability, plus one timing issue.

## What I ran (locally, in this worktree)
- `python3 templates/runner/test_runner.py`: 17 tests passed.
- `python3 templates/runner/test_controller.py`: 8 tests passed.
- `python3 deploy/garm/test_provider.py`: 1 test passed.
- `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline`: all passed (16, 137 and 2 tests).
- I did not run `build.py --dry-run` on its own, but it is part of `scripts/runner-vm.test.mjs`.
- No live Incus, nft or GARM runs.

## Verified
- **The instance token stays out of the guest, argv, environment, logs and error text.**
  - It travels only through the worker's stdin pipe (`controller.py:151-156`) and the loopback `Authorization` header (`controller.py:44`).
  - `bootstrap()` copies an allowlist of keys, so `extra_specs` and the wrapper are dropped (`controller.py:59`).
  - The worker's stderr goes to `DEVNULL`, all errors are generic, and `log_message` is silenced.
  - `lifecycle.command` redacts its errors. The guest only receives the JIT, by `incus file push` over stdin.
  - The container client keeps the token in curl's stdin (`--data-binary @-`, `-q`).
- **401/403:** any non-200 from GARM raises `GarmRefused`. The worker then sends no status callback and makes no further request, and no VM exists yet. The test covers this.
- **Peer credentials and socket:** `SO_PEERCRED` must report uid 0, checked before the body is read. The runtime directory is 0700 and the socket 0600, with `UMask=0077`, and `check.sh` asserts both. The container runs as `User=0:0`, so this matches.
- **Admission and address allocation:**
  - The hub admission is bound to the JIT digest and consumed once.
  - `allocate_address` and the NIC reservation stay inside the `flock`, and callers never supply an address.
  - All other GARM operations now go through the adapter, and Start is refused.
- **Rounds 1–4 survived the rebase.**
  - The probe counter is placed before the catch-all and removed in `finally`, using the known handle (`bench.py:83-91`).
  - The test now asserts `insert … position 42` (`test_runner.py:242,261`).
  - The README describes the per-probe counter (`README.md:173-180`) and the adapter (`README.md:56-67`).
  - `lifecycle.py` no longer calls itself the GARM adapter.
  - The runner nft JSON test passes.

## Findings
1. **Medium: cancelling or timing out during `incus init` leaves a VM behind** (`templates/runner/lifecycle.py:180-183`).
   - `created = True` is only set after `incus init` returns.
   - If SIGTERM arrives during the init (create disconnect, Delete or RemoveAll), `subprocess.run` kills only the incus client. The same happens on its 60 s timeout.
   - The Incus daemon still finishes creating the VM, and `finally` skips `destroy`. The controller's create error path can't fall back to `_destroy` either, because it doesn't know the `provider_id` yet (`controller.py:167-171`).
   - The VM is never started, but it stays until the sweeper's 6 h limit. Meanwhile `serve()` refuses to start while any `ci-*` VM exists (`controller.py:255`), so a controller restart is blocked for up to 6 h.
   - **Fix:** set `created = True` before `incus init`. `_destroy` checks first, so it is already safe when nothing exists. Add a test where `init` raises after the instance exists.
2. **Low–medium: a controller restart cuts GARM off from the socket** (`templates/runner/veg-garm-runner.service:9`).
   - Without `RuntimeDirectoryPreserve=`, systemd deletes and recreates `/run/vegetableos/garm-runner` on every stop and restart, including `Restart=on-failure`.
   - The GARM container bind-mounts that directory (`deploy/garm/garm.container:24`). After a restart the mount still points at the old, deleted directory, so every provider call fails until GARM itself restarts. It fails closed, but silently.
   - **Fix:** add `RuntimeDirectoryPreserve=yes` (`serve()` already unlinks and recreates the socket), or bind-mount a parent directory that persists. Also add `After=`/`Wants=veg-garm-runner.service` to `garm.container`.
3. **Low: `cancel` waits less time than teardown can take** (`controller.py:134,138-139`; same in `:169`).
   - `process.wait(timeout=180)` is shorter than the worker's worst-case `destroy`: list 60 s + delete 120 s + list 60 s = 240 s.
   - On a timeout, `TimeoutExpired` is raised before the independent `lifecycle._destroy` and the `del self.jobs[key]`. A `RemoveAllInstances` loop then stops partway through. This contradicts the README's "waits for its finally-block teardown, and independently confirms absence".
   - **Fix:** wait at least 240 s, which needs `TimeoutStopSec` raised above that, or call `_destroy` in a `finally` even after the wait times out.
4. **Low: the registry lock is held for the whole create** (`controller.py:146-166`).
   - A create blocks every other operation (Get, List, Delete, other creates) for up to 240 s.
   - The container client's `curl --max-time 300` (`templates/runner/provider.sh:8`) counts the time spent waiting for the lock. A second concurrent create therefore gets only about 60 s to boot before curl gives up, and its disconnect then cancels it. With `min-idle` above 1 this will fail regularly.
   - **Fix:** release the lock while waiting for the worker to report ready. Reserve the key under the lock, then insert the job under it. At minimum, document that creates run one at a time.

## Still open
- The live IT `runner-escape` and IT `garm` runs. These also need to confirm the exact GARM metadata and callback paths (`credentials/<file>`, `status`) and the payload format, which the unit tests can't check.
- `reviews/p7/VOBP7T2.md` still needs the raw outputs from rounds 1–5 committed before merge.

Once findings 1 and 2 are fixed, and 3 is fixed or explicitly accepted, I'd expect a CLEAN REVIEW apart from the live IT runner-escape and IT garm runs.
````

### Round 6

[Raw Opus output](VOBP7T2.round6.opus.txt).

```bash
claude -p "Round 6 confirmation of PR #VOBP7T2 in ItsVej/VegetableOS. Apply the code-review, security-review and tdd skills directly. Round 5 (/home/lode/.t3/vob-review-archive/VOBP7T2.round5.opus.txt) found 1 Medium (VM left behind on cancel during incus init), 2 Low-medium (runtime dir recreated on restart breaks GARM's bind mount), 3 Low (cancel wait shorter than teardown), 4 Low (registry lock held across create). The amended commit is 1dd3c50 (git diff 08ac315 1dd3c50). Verify each fix without regressions, in particular that the token isolation and admission from round 5 are intact. You may run python3 on templates/runner and deploy/garm tests, 'CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline', and read-only git. State 'CLEAN REVIEW apart from the live IT runner-escape and IT garm runs' if that is all, else list findings with file:line." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(python3 templates/*)" "Bash(python3 deploy/*)" "Bash(git show:*)" "Bash(git diff:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP7T2.round6.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **CLEAN REVIEW apart from the live IT runner-escape and IT garm runs.**

Findings, reviewer-verified fixes and checks (verbatim):

````text
**CLEAN REVIEW apart from the live IT runner-escape and IT garm runs.**

I reviewed `git diff 08ac315 1dd3c50` locally in this worktree (host is CachyOS Linux), using the code-review, security-review and tdd checklists myself rather than through subagents.

## What ran (all passed)
- `python3 templates/runner/test_runner.py`: 16 tests passed. There is one fewer than in round 5 because `test_failed_init_does_not_destroy_collision` was removed on purpose; see note 2.
- `python3 templates/runner/test_controller.py`: 10 tests passed (8 before, plus 2 new ones).
- `python3 deploy/garm/test_provider.py`: 1 test passed.
- `CARGO_INCREMENTAL=0 cargo test -p veg-node --locked --offline`: 16, 137 and 2 tests passed.
- I did not run `node --test scripts/runner-vm.test.mjs`, because it wasn't on the list of commands you allowed. I checked what its new assertions test by reading the unit files instead.

## Round 5 fixes
1. **Medium, VM left behind on cancel during init: fixed.** `created = True` is now set before `incus init` (`templates/runner/lifecycle.py:181`). `_destroy` lists the VMs first, so it does nothing when no VM exists (`lifecycle.py:100-107`). The new subtests `init`, `init-timeout` and `init-cancel` create the VM and then raise. They assert `alive == []` (`test_runner.py:29,39-42,65`), which would fail on the old ordering.
2. **Low–medium, runtime directory recreated on restart: fixed.** The unit now has `RuntimeDirectoryPreserve=yes` (`veg-garm-runner.service:11`). `serve()` still removes and recreates the socket with mode 0600 (`controller.py:277-279`). `garm.container:3-4` adds `After=` and `Wants=veg-garm-runner.service`.
3. **Low, cancel waits less than teardown takes: fixed.** The wait is now `TEARDOWN_WAIT=300`, which is at least the 240 s teardown. If it times out, the controller kills the worker and waits again. In both cases a `finally` block runs `_destroy` and only then removes the job from the registry (`controller.py:131-148`). `TimeoutStopSec=660` is long enough for the workers' parallel cgroup SIGTERM teardown. The new test covers a timeout during `RemoveAllInstances` across two jobs and checks the order: destroy first, then the registry entry is dropped.
4. **Low, registry lock held across create: fixed.** The name is generated on the host, and the job is registered as `creating` while the lock is held only around `Popen`. Booting happens without the lock, and the result is checked against the reserved name (`controller.py:159-180`). If a concurrent Delete or RemoveAll cancels a pending create, the create fails safely: `key not in self.jobs` triggers a `RuntimeError` or a read at end of file, and `finish_create` also checks the key (`controller.py:254`). The new barrier test shows two creates booting at the same time.

## Round 5 guarantees still intact
- **Token isolation.** The `creating` registry entry holds only `provider_id`, `name` and `status`. The token still reaches the worker only over its stdin pipe and only appears in the loopback `Authorization` header. The `bootstrap()` allowlist still drops `extra_specs` and the wrapper, and error text is still generic. Because `bootstrap()` doesn't copy `provider_id`, GARM can't influence the VM name, and the worker checks it again with `name_ok` (`lifecycle.py:171`).
- **Admission.** The hub-check, the JIT-digest admission record, and `repository_allowed` plus `allocate_address` inside the `flock` are unchanged. The 401/403 path still fails before any admission or VM is created (the test passes).

## Non-blocking notes (not findings)
- **Lock held during cancel on failure paths.** The create error path and Delete still call `cancel()` while holding `self.lock` (`controller.py:183-185,208-209`). In the worst case this is about 600 s, but it is usually seconds, because the worker has already exited or deletes its VM quickly. Round 5's finding was about the normal create path, which is now fixed.
- **Removed collision test.** The removed test protected a colliding VM name from being destroyed. Destroying on init failure is now intended. Collisions are negligible: the name is a 48-bit random value generated on the host, and `serve()` refuses to start while any `ci-*` VM exists.
- **`creating` status in List and Get.** List and Get now report `creating` for pending jobs. That is a valid GARM instance status, but the live IT garm run should confirm that GARM reconciles the partial instance record, along with the metadata and callback paths it still has to check.

## Still open before merge
- The live IT `runner-escape` and IT `garm` runs.
- Commit the raw outputs from rounds 1–6 into `reviews/p7/VOBP7T2.md`.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
# #VOBP7T2 implementation handoff

- Host: db-xps-02 (uname: Linux x86_64); all work local at `/home/lode/.t3/worktrees/vegetableos/t3-df694d68`.
- Base: `957ddc2`; branch: `vob/p7/t2-runner-vm`.
- One commit: `d061e3001d6fffe3b63713ac93f88e0fdfd6ef85` — `#VOBP7T2: Add ephemeral isolated runner VMs`.
- Required `Co-Authored-By: GPT 6.1 Sol <noreply@openai.com>` trailer included.
- Clean working tree after commit. No push or PR. No extra checkout, remote work or VM. All cargo builds used CARGO_INCREMENTAL=0; target lives on /home.

## Implemented

- `templates/runner/`: Ubuntu 26.04 **3.2.0** overlay, digest-locked Actions runner **2.333.0** (checksum verified against GitHub's release asset metadata). Offline image overlay uses existing Docker template builder, verifies base artifact record, outputs an Incus qcow2/metadata pair. `build.py --dry-run` executed; actual image assembly reserved for the bench.
- Guest single-job root boot service consumes/unlinks a root-only `/run/veg-runner-jit` capability, drops to uid/gid 1000 and executes the runner. No credentials in image, instance config, cloud-init or environment.*. Host delivery is Incus stdin file push, matching #VOBP5T8.
- Host `lifecycle.py`: refuses non-private/non-ItsVej/unlisted/changed repository IDs using authenticated host GitHub metadata; immutable image fingerprint; JIT file grammar plus ephemeral/disable-update validation before VM creation; fresh VM with no inherited profiles, autostart off, guest API off, resource limits, pinned CI tap and Incus MAC/IPv4/IPv6 anti-spoofing; static address; startup readiness; job timeout; forced teardown with absence confirmation on ordinary exits, failure and cancellation.
- Six-hour orphan sweeper uses Incus creation time, not guest metadata; all matching stale CI VMs processed even if one deletion fails. Root systemd timer runs every 30s and after boot. Host/daemon failure still delays destruction; this is explicitly documented.
- `net.rs` + tiny `main.rs` dispatcher: `veg-node runner-network` installs independent bridge/inet/ARP `veg_ci` tables and `vegbr-ci` 10.233.0.1/24, following operator commit 25125a7's style. Deny all forwarding, IPv6, protected peers and host services, except gateway ARP and broker/proxy TCP. Covers ci-* taps and reserved-MAC input, validates bridge/kernel settings and exact rules. No SSH or fleet MCP exception.
- Host CI egress services: public-IP-only CONNECT allowlisting through the existing smokescreen guard/backend, plus a fixed destination broker relay. These are needed because existing production services bind only to the workspace gateway. No fleet MCP relay or auth injection. Host package install hook provided; not invoked here.
- `xtask itest runner-escape`: dry run executes lifecycle tests and explains unexecuted live evidence; live mode requires a disposable bench marker, authoritative positive target controls, broker/proxy guest controls, protected target denials, one JIT job and verified VM absence. No fake claim of live containment.
- Fixed expected nftables fixture, guard-removal mutation tests, seven lifecycle tests including timeouts, partial create, job failure, interruption, sweeper selection/failure, daemon outage, invalid JIT and repository refusal. Python tests/image dry-run integrated into `mise run check` via `scripts/runner-vm.test.mjs`.

## Validation (all on db-xps-02)

PASS:
- `CARGO_INCREMENTAL=0 mise run check` — final run `/tmp/vob-p7t2-check-commit.log`, ends `Finished in 115.67s`.
- `CARGO_INCREMENTAL=0 mise run deny` — `/tmp/vob-p7t2-deny-final.log`, advisories/bans/licenses/sources all OK.
- `CARGO_INCREMENTAL=0 cargo test -p veg-node runner_tests --locked` — `/tmp/vob-p7t2-net-final.log`.
- `python3 templates/runner/test_runner.py` — 7 tests pass.
- `node --test scripts/runner-vm.test.mjs` — pass.
- `CARGO_INCREMENTAL=0 cargo xtask itest runner-escape --dry-run` — `/tmp/vob-p7t2-itest-final.log`.
- `python3 templates/runner/build.py --dry-run` — pass.
- `bash -n templates/runner/build.sh templates/runner/install-host.sh`; `python3 -m py_compile templates/runner/*.py`; staged diff whitespace check.

Existing Biome warnings/infos (including the intentional image symlink) remain; no gate errors.

## Parent integration / remaining evidence

1. Restack onto T1. Do not silently leave GARM using a direct Incus path: provider admission must call `lifecycle.run(repository, fingerprint, unused_ci_ip, encoded_jit_config)` (or its blocking CLI), and terminate that controller on cancellation. It must send JIT over stdin, never instance metadata. No T1 deploy/admission files were changed here.
2. Binding private-only scope: configure **repository-scoped GARM pools**, never org/public pools, plus root `/etc/vegetableos/runner-repositories.json` mapping exact `ItsVej/name` to numeric repo ID. Controller defaults to deny all and rechecks private visibility/ownership/ID before each creation. Actual GARM pool wiring belongs to T1; this layer enforces the repository refusal independently. Founder confirmation remains pending per `/tmp/vob-p7-common.md`.
3. GARM must request ephemeral JIT with **DisableUpdate=true**. Controller refuses registration otherwise. Root packaging must run `bash templates/runner/install-host.sh` on the disposable node; controller requires the sweeper and both listeners to be active.
4. GitHub regional runner and artifact endpoints vary by pool. Pin exact regional hostnames in the owner's root endpoint policy before the live job; the committed initial list intentionally has no wildcard. Unknown endpoints fail closed, so the initial live job may refuse until this inventory is completed. Do not widen to arbitrary CONNECT.
5. Build/import the actual runner image on the ProBook dev bench and run live `IT runner-escape` there. Root marker is `/run/vegetableos-disposable-bench`. See `templates/runner/README.md` for flags. Neither a live VM/job nor image assembly was run here, as requested.
6. No independent Opus review was started: this task explicitly made this agent an implementation child with no further delegation. Parent must obtain/record the required review before opening the PR.
7. When integrating the newer operator branch, keep its shared `validate_fence` extraction only once; this change deliberately uses the same extraction/signature. main.rs and xtask dispatch additions are small shared-file edits to retain during restacking.

No remote jobs or cleanup remain. Local logs above are review artifacts; `/tmp` handoff is intentionally outside the repository commit.

## Round 1 remediation

Work performed only on db-xps-02 in `/home/lode/.t3/worktrees/vegetableos/t3-df694d68`, branch `vob/p7/t2-runner-vm`, starting at d061e30. Read the archived Opus round 1 and `/tmp/vob-p7-common.md`. No Incus commands, VMs, remote jobs, push or PR were run/created. All explicit build/gate cargo/mise invocations used `CARGO_INCREMENTAL=0`.

- H1: JIT `.runner.gitHubUrl` must equal `https://github.com/{repository}` exactly. Tests refuse another repo, org URL, other owner and trailing slash.
- H2: probe callbacks get root IPv4 default via 10.233.0.1 and IPv6 default via eth0 before denials (ordering tested). Live harness verifies host-reachable denial listeners and requires per-probe `veg_ci` drop-counter increases. Targets include workspace, LAN, fleet MCP, hub API, another CI VM, two forbidden gateway host ports, 10.231.0.1:4750/:8444, IPv6 with pinned L2 neighbor, and spoofed IPv4 source with a temporary host return route. Incus IPv6/source filters are temporarily disabled for those particular disposable probes and restored in finally, so Incus filtering cannot substitute for fence proof. Broker/proxy TCP positive controls, allowed github.com CONNECT and forbidden hostname/IP-literal CONNECT responses are checked. Live execution remains outstanding by instruction; dry-run proves no containment.
- M3: removed node `gh`/GitHub credential dependency. New **hub-only** `templates/runner/hub-check.py` checks authoritative GitHub metadata with GARM's metadata-read App installation token supplied as a hub systemd credential. Provider must securely provision its result root-only on the node, bound to the JIT SHA-256. Node enforces root ownership/private modes/no symlinks or writable ancestors, repo/immutable ID/visibility/owner, <=60s freshness, no future result, and single use under flock. Host packaging installs the volatile admission directory's tmpfiles rule. T1/provider integration must deliver these records through its authenticated host channel; no fallback and no node GitHub token. README describes the bounded visibility-change race and pool drain requirement.
- M4: removed caller address from CLI/API. Controller lists live ci-* NIC addresses, allocates and reserves under flock. Four-process concurrent allocation test proves distinct addresses. Init attaches vegbr-ci so interrupted init remains identifiable by sweeper; NIC configuration occurs before boot.
- L5: README explicitly states JIT remains job-readable in listener argv and runner files until destruction. Existing run.sh --jitconfig delivery retained; no file/stdin JIT interface was established for this pin. Root stdin delivery file is still unlinked, but is no longer claimed to erase the credential.
- L6: teardown ownership begins only after successful init; failed init/name collision never destroys another VM (test). SIGTERM/SIGHUP ignored inside shared destroy helper, restored afterward (tests), covering sweeper too. Future creation times within one lifetime are not expired; larger offsets are treated as corrupt state. Sweeper requires exact name, virtual-machine type and eth0 NIC on vegbr-ci; container/other-network/future cases tested.
- L7/L8: NIC port isolation and ipv6.address=none; uppercase/lowercase NO_PROXY for gateway; weekly upstream release checks/monthly rebuild and immediate security-update cadence documented.
- L9: real nanosecond-Z creation timestamp test; Rust fixture test rejects an appended accept rule.

Validation on db-xps-02 in this worktree: `python3 templates/runner/test_runner.py` (12 tests passed), `CARGO_INCREMENTAL=0 cargo xtask itest runner-escape --dry-run` (passed, no VM), `git diff --check` (passed). Full required gates logged at `/tmp/vob-p7t2-round1-check.log` and `/tmp/vob-p7t2-round1-deny.log`. No live containment/real runner job/image assembly was attempted; a fresh Opus review remains the parent task's next step.

Final result: amended commit `d8d90b16384bbb163c563bfb2bb2ba842e0628cc`; original subject and Co-Authored-By trailer preserved. `mise run check` exited 0 (final run 79.15s); `mise run deny` exited 0 (advisories/bans/licenses/sources OK). Pre-commit fmt/clippy/Biome passed with existing non-failing warnings. Working tree clean. The amend's automatic pre-commit hook accidentally inherited the host incremental default rather than CARGO_INCREMENTAL=0; explicit build/gate runs used 0. No generated artifacts were committed.

## Round 2 remediation

- Host/worktree: db-xps-02, `/home/lode/.t3/worktrees/vegetableos/t3-df694d68`, branch `vob/p7/t2-runner-vm`, starting HEAD `d8d90b16384bbb163c563bfb2bb2ba842e0628cc`. Read `/tmp/vob-p7-common.md` and the archived Opus round 2 review. No Incus commands, VM/image builds, remote jobs, push or PR. All cargo/mise commands, including the amend's pre-commit hook, inherited exported `CARGO_INCREMENTAL=0`.
- M1: peer liveness no longer connects from host to CI. Resolve the supplied address to exactly one running `ci-[0-9a-f]{12}` virtual machine with an eth0 NIC on `vegbr-ci`, then root `incus exec` Python connects to that peer's own address/port. Other denial targets retain host-side liveness checks. Workspace target is required to use port 22; README requires a listening SSH service and owner-controlled workspace SSH admission.
- L1: snapshot ingress catch-all drop counters by `(family, chain, handle)` and require the existing exact bridge/prerouting `ibrname == vegbr-ci` catch-all rule's counter to increase. Other families/chains, other drop expressions, and a new/replaced handle cannot satisfy the probe. This is the first fence rule reached by denied IPv4, IPv6, spoofed-source traffic and peer ARP. Regression tests use the committed nft fixture without executing nft.
- L2: freshness accepts up to 5 seconds of negative clock skew while retaining the 60-second age ceiling. Non-numeric (including bool/null/string) checked_at explicitly raises ValueError; NaN and out-of-window values refuse. Boundary and refusal tests added.
- L3: README live-test instructions now explicitly require hub-only hub-check.py with the App installation token via systemd credentials, the same JIT on stdin, authenticated delivery of only the JSON, atomic root mode-0600 installation in the root mode-0700 admission directory, matching node policy, and bench invocation within 60 seconds. App token stays off the node and guests.
- L4: replaced every bench/guest security assert with explicit ValueError, RuntimeError or SystemExit. Made bench helpers importable for mocked tests. Tests compile all socket guest snippets and verify failed positive controls and successful forbidden connections still refuse under optimize=2. No containment checks are removed by Python optimization.
- Validation: `python3 templates/runner/test_runner.py` passed 15 tests; `CARGO_INCREMENTAL=0 mise run check` exited 0 in 55.63s (`/tmp/vob-p7t2-round2-check.log`); `CARGO_INCREMENTAL=0 mise run deny` exited 0, advisories/bans/licenses/sources OK (`/tmp/vob-p7t2-round2-deny.log`); `CARGO_INCREMENTAL=0 cargo xtask itest runner-escape --dry-run` passed, explicitly no VM/live containment (`/tmp/vob-p7t2-round2-dry-run.log`); `git diff --check` passed. Pre-commit gate passed (`/tmp/vob-p7t2-round2-amend.log`) with existing non-failing Biome warnings.
- Amended commit: `2caaf36188d819fc2d214703983c5807ac206c75`. Subject `#VOBP7T2: Add ephemeral isolated runner VMs` and original Co-Authored-By trailer preserved. Worktree clean. No cleanup or active jobs remain. Live ProBook containment/job evidence and subsequent independent review remain with the parent; neither was run here.

## Round 3 remediation

- Host/worktree: db-xps-02, `/home/lode/.t3/worktrees/vegetableos/t3-df694d68`, branch `vob/p7/t2-runner-vm`, starting HEAD `2caaf36188d819fc2d214703983c5807ac206c75`. Read common notes and archived round 3 Opus review. Exported `CARGO_INCREMENTAL=0` for every cargo/mise command and before amending.
- L1: each denial now installs a uniquely tagged temporary nft counter immediately before the existing bridge/prerouting catch-all. It matches vegbr-ci ingress, the probe's exact IPv4/IPv6 source and destination, TCP protocol and destination port; it has no verdict, so the production catch-all still drops the packet. Require this counter to increase and delete the temporary rule by handle in `finally`, including guest failures and missing deltas. Peer neighbor delivery is pinned to the bridge MAC on the disposable guest so the peer test exercises its exact TCP flow rather than blocked ARP. Spoofed-source probes use their exact spoofed source in the counter rule.
- Guest connection failures count only when they are TimeoutError (including socket timeouts); ECONNREFUSED, EHOSTUNREACH, ENETUNREACH and other OSError failures explicitly fail the proof. Unit tests cover IPv4/IPv6 rule construction and insertion position, counter deltas and cleanup on success/failure, plus timeout versus errno classification under Python optimize=2.
- Validation: 16 Python runner tests passed; `CARGO_INCREMENTAL=0 mise run check` exited 0 on the final code (`/tmp/vob-p7t2-round3-check-final.log`); `CARGO_INCREMENTAL=0 mise run deny` exited 0, advisories/bans/licenses/sources OK (`/tmp/vob-p7t2-round3-deny.log`); `CARGO_INCREMENTAL=0 cargo xtask itest runner-escape --dry-run` passed (`/tmp/vob-p7t2-round3-dry-run.log`); `git diff --check` passed. No live nft/Incus/VM containment run, remote job, push, or PR was performed. Live ProBook evidence and subsequent independent review remain with the parent.
- Final amended commit: `203f70cc6edc6d842bed3e825a1e89a49d8feb40`. Original subject and Co-Authored-By trailer preserved. Pre-commit gate passed (`/tmp/vob-p7t2-round3-amend.log`). Worktree clean; no active jobs or cleanup remain.

## Round 4: GARM host adapter

- Host/worktree: db-xps-02 (Linux x86_64), `/home/lode/.t3/worktrees/vegetableos/t3-df694d68`, branch `vob/p7/t2-runner-vm`. Started at `203f70cc6edc6d842bed3e825a1e89a49d8feb40`. Read common notes and exported `CARGO_INCREMENTAL=0` for all cargo/mise commands and before the amend.
- Rebased using `git rebase --onto 9d9e8b5 957ddc2`. Resolved the `xtask/src/itest.rs` conflict retaining both GARM and runner-escape dispatch/help entries. Final single amended commit: **`08ac315dd3966f4f0a52cd5a5a3897d70a42c1e3`**, directly on `9d9e8b51e57fb7e94797361ea0f50304c66e7bda`. Required subject `#VOBP7T2: Add ephemeral isolated runner VMs` and original Co-Authored-By trailer preserved. Worktree clean.
- Added standalone Bash/curl container client installed root:root 0700 at `/usr/libexec/veg-garm-runner-provider`, using only tools preflight already verifies in the exact offline container. It calls the host `/run/vegetableos/garm-runner/socket` through `/run/runner-controller/socket`. Host controller socket is mode 0600 in a root-only systemd RuntimeDirectory and checks Linux SO_PEERCRED uid 0 before dispatch.
- Host bootstrap uses an explicit field allowlist: all `extra_specs`, including the rendered `runner_install_template`, are discarded. The wrapper is never parsed or executed. Only host memory/stdin carries the instance token; no GARM token, wrapper or callback/metadata URL enters guest startup config, guest file delivery, argv or logs. Fetches use fixed loopback GARM HTTP endpoints and Authorization headers, with no proxy, redirect, response logging or retries. A 401/403 discards the response without reading/logging its body, fails before VM creation and makes no further request with that token.
- Host worker fetches the already-issued runner/credentials/RSA JIT files, validates the GARM runner name and exact repository plus existing ephemeral/disableUpdate checks, obtains a fresh JIT-bound hub admission through hub-check.py, and atomically installs that admission root-only. The hub helper now accepts T1's bounded expiring metadata-only credential (PAT or renewed installation token), with the actual expiry supplied via systemd credentials. It never copies this credential into the guest. Existing locked single-use admission and locked address allocation remain mandatory.
- **Interface decision:** updated **T1's `deploy/garm/README.md` in this commit**, plus the runner README, to document `lifecycle.run(repository, fingerprint, encoded_jit_config, ready=callback)`; no caller-supplied address. The blocking CLI remains a bench interface. The worker signals readiness after boot and JIT delivery, then waits for acknowledgement that the HTTP create response was sent before proceeding through job completion/teardown. GARM therefore receives a real live instance, while the supervised worker stays alive through deletion.
- All list/get/delete/stop/remove-all operations now use this adapter's controller/pool/provider-ID registry, rather than upstream Incus-provider state/tags. GARM runner name is retained, provider ID is the actual ci-* VM name. Start remains refused. Delete/Stop signals only the owned worker, waits for its finally-block teardown and independently confirms absence. Create disconnects cancel too; T1's wrapper now forwards termination to its client and cleans up its private bootstrap file. Host-only status callbacks report installing/terminated/failed. Systemd groups the daemon and workers; after daemon restart, activation refuses outstanding ci-* VMs until the existing sweeper removes them. Registry persistence is intentionally not claimed.
- Corrected lifecycle header and both READMEs to describe the actual token/JIT flow. Runner README now describes the exact per-probe non-verdict counter inserted immediately before the production catch-all, matching source/destination/TCP/port and requiring timeouts plus counter deltas. bench.py cleanup uses its known temporary rule handle before attempting another listing. Tests assert the actual inserted catch-all handle position, cleanup without a redundant query, and parsing of nft's JSON chain/metainfo/rule structure.
- Validation, all local on db-xps-02: 17 runner tests and 8 adapter tests passed (no real network/GARM/Incus). Adapter tests execute the actual lifecycle with mocked host operations to inspect guest argv and stdin delivery, verify no instance-token/wrapper leakage, 401/403 clean failure, peer refusal through the HTTP handler, real lifecycle cancellation-before-status ordering, owned teardown, create readiness supervision and create-disconnect cancellation. `python3 deploy/garm/test_provider.py` passed. `bash -n templates/runner/provider.sh templates/runner/install-host.sh deploy/garm/provider.sh` passed. `git diff --check` and final committed diff whitespace check passed.
- Required gates: `CARGO_INCREMENTAL=0 mise run check` **passed**, final log `/tmp/vob-p7t2-round4-check-final2.log` (45.52s). `CARGO_INCREMENTAL=0 mise run deny` **passed**, advisories/bans/licenses/sources OK, log `/tmp/vob-p7t2-round4-deny.log`. Amend log: `/tmp/vob-p7t2-round4-amend.log`. Existing non-failing warnings remain.
- No Incus commands, live VM/job, image build, remote execution, delegation, push or PR occurred. No active jobs or cleanup remain. Actual pinned GARM/Incus integration and ProBook per-probe containment/job evidence remain unexecuted, as instructed; the parent still owns independent review and bench evidence before merge.

## Round 5 remediation

- Host/worktree: `db-xps-02` (Linux x86_64), `/home/lode/.t3/worktrees/vegetableos/t3-df694d68`, branch `vob/p7/t2-runner-vm`. Started at `08ac315dd3966f4f0a52cd5a5a3897d70a42c1e3` on `9d9e8b51e57fb7e94797361ea0f50304c66e7bda`. Read `/tmp/vob-p7-common.md` and the archived round 5 Opus review. Exported `CARGO_INCREMENTAL=0` for every mise command and before amending.
- Finding 1: lifecycle now sets `created=True` before invoking init, covering cancellation and timeouts after Incus has created the instance. Controller allocates the provider name before spawning, passes it through host-only stdin, and uses that same name for independent cleanup on create errors before readiness. Worker result must match that allocated name. Tests inject init failure, timeout and cancellation after the simulated instance exists and assert it is removed. Replaced the previous contradictory failed-init/no-destroy test.
- Finding 2: added `RuntimeDirectoryPreserve=yes`, retaining the directory inode across service restarts while serve recreates the socket. GARM's container has both After and Wants for `veg-garm-runner.service`. Script tests assert directory preservation and both ordering/dependency settings.
- Finding 3: worker wait is now 300 seconds (above the 240-second destroy bound); a wait timeout kills/reaps the worker, and a finally block independently calls `lifecycle._destroy` before registry removal. Cleanup failure retains the registry entry for retry. `TimeoutStopSec=660` covers the 300-second wait, 60-second reap and independent 240-second destroy with margin. Tests cover wait timeout, destroy-before-removal and RemoveAll proceeding through two timed-out workers; script tests assert the service timeout.
- Finding 4: reserve the pending job under the registry lock, release it for bootstrap/boot/readiness waiting, then complete the entry under the lock. Pending jobs are visible and cancellable, and completion cannot resurrect a cancelled entry. HTTP acknowledgement safely handles a concurrent cancellation. A two-thread barrier test requires both creates to reach the boot wait concurrently within 3 seconds, far below curl's 300-second budget; checks both jobs complete with distinct names.
- Validation on db-xps-02: `python3 templates/runner/test_controller.py` passed 10 tests; `python3 templates/runner/test_runner.py` passed 16 tests (expanded lifecycle subcases). `CARGO_INCREMENTAL=0 mise run check` passed, exit 0, 62.90s (`/tmp/vob-p7t2-round5-check.log`), including runner image dry-run and service assertions. `CARGO_INCREMENTAL=0 mise run deny` passed, exit 0, advisories/bans/licenses/sources OK (`/tmp/vob-p7t2-round5-deny.log`). Existing non-failing warnings remain. Working and committed diff whitespace checks passed.
- Amended single task commit: `1dd3c50e81810ba89ebfe9e651ce8a66ab8188be`, directly on `9d9e8b5`; original subject `#VOBP7T2: Add ephemeral isolated runner VMs` and Co-Authored-By trailer preserved. Amend log: `/tmp/vob-p7t2-round5-amend.log`. Worktree clean.
- No Incus invocation, live GARM/VM/containment test, image build, remote execution, delegation, push or PR occurred. No active task jobs or cleanup remain. Parent still owns subsequent independent review, review archive consolidation and live ProBook runner-escape/GARM evidence before merge.
````
