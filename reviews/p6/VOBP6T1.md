# Review record: #VOBP6T1

- Branch: `vob/p6/t1-operator-vm`; integrated branch: `restack/p6-p8`. No PR opened for this record.
- Original final reviewed task SHA: `745f0b7e310abf5932daf2490edcac16ace84658`.
- Restacked reviewed SHA before review-record insertion: `9e91a909d44154584feed36257bb922b01d82f0b` (from `git log 83db426..HEAD` at `5fbaec0`). These are historical review targets; autosquash changes commit IDs.
- Reviewer: Claude Opus. Skills requested/loaded are recorded in each exact command and reviewer output below (code-review, security-review, tdd and, for UI rounds, ui-ux-pro-max as applicable).
- Final verdict: **CLEAN REVIEW apart from the live runs**. This preserves the live-evidence qualification; it is not unconditional merge approval.

## Pending live evidence

ProBook `cargo xtask itest operator` with OPERATOR-SUITE-COMPLETE; packet capture/reserved-MAC containment; real subscription, approval/executor and browser acceptance.

## Review rounds

The reviewer text below preserves every finding, resolution observed by the reviewer, check and verdict. The chronological implementation/remediation log follows it; later rounds supersede earlier open code findings. Live gaps above remain open.

### Round 1

[Raw Opus output](VOBP6T1.round1.opus.txt).

```bash
claude -p "Act as an independent technical reviewer for PR #VOBP6T1 (ItsVej/VegetableOS): commit HEAD (git show HEAD) on 957ddc2 (the Phase 5 stack top). Apply AGENTS.md and the code-review and security-review skills directly (no sub-agents). Contract: the #VOBP6T1 plan entry in plans/beta-phased-plan.md (operator VM recipe in recipes/opencode-operator/; OpenCode Server on the vegbr-op bridge where the host proxies only the fleet MCP and the broker's model endpoint; fleet MCP pre-registered; OpenCode server API version verified and recorded in docs/decisions/opencode-api.md; IT operator). Handoff: /tmp/vob-p6t1-handoff.md. Focus: bridge isolation (nftables fence for vegbr-op: anti-spoofing, no forward, only the two proxied endpoints, no LAN/other VMs/hub node API/tunnel; compare with the workspace fence), credential handling (fleet MCP Access service token and bearer injected host-side only, never in the guest — invariant 2; OpenCode basic-auth secrets on the host; broker task token delivery like #VOBP5T8), the fleet MCP's capability set seen from the operator (it can never approve — invariant 3), the recipe's requires_change_set classification and install contract (no bypass), digest pins and licence declarations (decision 52), the evidence for the recorded OpenCode API version, scope and tests. You may run 'cargo test -p veg-node -p veg-hub --locked --offline', python3 on recipes tests, and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly." --model opus --allowedTools "Bash(cargo test:*)" "Bash(python3 recipes/*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T1.round1.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> **Verdict: NOT CLEAN.** There is one blocking gap between the plan's evidence and what was run, one medium isolation gap in the contract, and a few low items. I found no defect in the shipped fence or in how credentials are handled.

Findings, reviewer-verified fixes and checks (verbatim):

````text
# Independent review: #VOBP6T1 (`25125a7` on `957ddc2`)

**Verdict: NOT CLEAN.** There is one blocking gap between the plan's evidence and what was run, one medium isolation gap in the contract, and a few low items. I found no defect in the shipped fence or in how credentials are handled.

**What I ran (db-xps-02, read-only, this worktree):**
- `python3 recipes/opencode-operator/test_operator.py`: 4/4 OK.
- `cargo test -p veg-node -p veg-hub --locked --offline`: all suites pass (131 + 46 + 17 + 2 + 0), including the two new operator tests.
- I did not regenerate the operator ruleset. Running the test with the dump environment variable needed approval, and the implementer's `/tmp` dump was outside the allowed paths. I read the generated rules from the code in `net.rs`.

## High

1. **The plan's evidence is not met.** The plan (`plans/beta-phased-plan.md:1832`) requires "`IT operator` passes. From the operator VM, only the fleet MCP and the broker are reachable." Only `--dry-run` ran, and the handoff defers the live suite until after P6T2.
   - The operator fence has also never been checked by `validate_fence` against a real kernel `nft -j list ruleset` listing. It only went through `nft -c` in a namespace. This fails closed: a listing mismatch makes `operator-fence` refuse rather than open anything. But reachability is still unproven.
   - To merge, either record a founder-approved evidence deferral (a plan amendment that moves the live part of IT operator to P6T2's gate), or run it on the ProBook with an owner-made manual deployment. A manual bench deployment is not a product bypass.

## Medium

2. **`boot.autostart=false` is missing from the operator contract.** It is absent from `recipes/opencode-operator/README.md:29` and not asserted by `bench.py:26-32`.
   - Workspaces pin it (`crates/veg-node/src/workspace.rs:117`).
   - The `veg_operator` tables are not persistent across reboots. Without the pin, Incus restores the persistent `op-operator` at daemon start, before `veg-node operator-fence` reapplies the tables.
   - In that window the guest can reach every host listener on 10.232.0.1, including the hub node API on `0.0.0.0:9443` (`crates/veg-hub/src/main.rs:72`). That breaks invariant 4.
   - The README's "reapply/validate before each boot" can't be enforced unless the executor owns every boot. Add the key to step 3 and assert it in `bench.py`.

## Low

3. **The host proxy's systemd unit has a boot-ordering problem.** `host-proxy.service:3` is ordered only `After=incus.service`, and `:17` sets `WantedBy=multi-user.target`.
   - At boot, binding 10.232.0.1 can fail before the bridge exists. Fast `Restart=on-failure` retries then exhaust the start limit, and the proxy stays failed.
   - It also starts regardless of fence validation, against the README's own rule at line 47.
   - Fix: drop the `[Install]` section so the executor starts it, or bind the unit to a fence/bridge unit.
4. **`bench.py:26-32` checks the NIC but not the rest of the device set.** The README requires refusing extra NICs, proxy devices, host mounts and nesting, but the bench does not check any of these. Assert that the expanded devices are exactly `root` + `eth0`, and that `security.nesting` is unset or false.
5. **The operator unit test is weak** (`crates/veg-node/src/net.rs`, `operator_fence_is_exact_and_independent`).
   - It compares the generator with itself.
   - It checks that `vegbr-ws`, `10.231.0.1` and port 22 are absent, but not that `ws-*` is absent and `op-*` present.
   - It doesn't positively check that every accept rule holds the `10.232.0.2` pin together with `daddr 10.232.0.1` and the ports `{4750,8444}`.
6. **Operator failures produce workspace error messages.** The shared paths say "workspace bridge IPv4 forwarding must be off" and "workspace nftables rule order changed" (`net.rs:322`, `:327`, `:413`). This misleads diagnosis on the operator path; it is cosmetic.

## Info (no change needed)

- **Dead methods on the fleet proxy:** it allows `GET` and `DELETE` on `/mcp`, but the hub routes only `POST` (`crates/veg-hub/src/fleet_mcp/mod.rs:85`). They return 405 and are harmless.
- **OpenCode's `/config` exposes the broker token:** `GET /config` returns the task token as `apiKey`, and `PATCH /config` can rewire providers and MCP servers inside the guest. The fence makes rewiring harmless, and `docs/decisions/opencode-api.md:45` already tells P6T3 to allowlist routes. Make sure P6T3 never relays `/config`.
- **The tool permission rule is unproven:** `/config` accepted `"*": "deny"`, but nothing shows OpenCode enforces it. That's acceptable only because it's documented as defence in depth, not a boundary.

## Verified as sound

- **Fence (from code):**
  - The `veg_operator` bridge/inet/arp tables are kept separate from the workspace tables.
  - The only accepts are guest → 10.232.0.1 on TCP 4750/8444 (bridge prerouting/input and inet input). Every accept is pinned to source `10.232.0.2`.
  - Replies need `ct established` and are pinned to destination `.2`. ARP covers only gateway resolution, pinned the same way.
  - Forward chains drop everything. The `op-*` tap-prefix drops cover reserved-MAC bypass. There is no SSH exception and no IPv6.
  - The bridge is `/30` with no DHCP, DNS, NAT or forwarding, and its live address is checked. The workspace validator still filters by table, so the two fences can't mask each other.
- **No port clash:** the egress guard and the broker bind `10.231.0.1` specifically, so `10.232.0.1:4750/8444` neither clashes with them nor falls through to the general egress proxy.
- **Credentials (invariant 2):**
  - The guest gets only the broker task token, delivered through `/run/veg-task-token` with mode 0600, as in P5T8.
  - The fleet bearer and Access service token reach only the host, through `LoadCredential` under `DynamicUser`. The proxy overwrites the `Authorization`/`CF-Access-*` headers and drops cookies, `Host` and `Origin`.
  - The proxy has a fixed upstream, exact paths and an exact peer. It refuses redirects, uses verified TLS, logs nothing, and bounds bodies, threads and timeouts.
  - The model path allows only `POST /v1/responses`, so the broker's `/tenant` is unreachable.
  - `OPENCODE_SERVER_PASSWORD` is never set in the guest.
- **Invariant 3:** the fleet MCP tool set is `nodes, status, list_tasks, start_task, stop_task, checkpoint, ledger_query, metrics, panic`. None of these approves, raises a budget, edits policy, restores or thaws.
- **Classification:** ports `[4096]` plus credential types → `RequiresChangeSet`, and `free_payload` refuses the recipe (tested). Neither `operator-fence` nor `itest operator` creates a VM or approves anything.
- **Pins and licences (decision 52):**
  - The manifest SHA-256 and every local artifact digest match.
  - The npm archive is pinned by SHA-256.
  - MIT, LGPL-2.0-or-later and LGPL-2.1-only are declared in the existing recipe format and pass the parser's SPDX allowlist. Nothing is redistributed and the repository licence gates are unchanged.
- **API evidence:** `docs/decisions/opencode-api.md` records reproducible commands, archive, `/doc` and upstream OpenAPI hashes, and OpenAPI 3.1.0 with `info.version` 1.0.0. It correctly refuses the "v2" claim. The plan's "`/doc` fetched and version recorded" is satisfied. I could not independently re-fetch the upstream sources offline.
- **Scope:** the files touched beyond the plan's list (`main.rs`, `recipe.rs`, `itest.rs`, `scripts/operator.test.mjs`) are justified wiring and tests.

**To reach a clean review:** fix #2 and either clear #1 or record its deferral. #3–#6 can land in this PR or be tracked for P6T2.
````

### Round 2

[Raw Opus output](VOBP6T1.round2.opus.txt).

```bash
claude -p "Round 2 review of PR #VOBP6T1 (isolated OpenCode operator VM) in ItsVej/VegetableOS. Apply AGENTS.md and the code-review and security-review skills directly (no sub-agents). Round 1 (/home/lode/.t3/vob-review-archive/VOBP6T1.round1.opus.txt) reviewed 25125a7 and found #1 High (IT operator only dry-run), #2 Medium (boot.autostart=false missing; fence not reapplied before Incus boots the operator), #3 host-proxy unit ordering, #4 bench device checks, #5 weak fence test, #6 workspace wording in operator errors, plus the /config relay note. The amended commit is bb86799 (git diff 25125a7 bb86799; remediation notes under 'Round 1 remediation' in /tmp/vob-p6t1-handoff.md). Verify each fix without regressions; in particular that the new live IT operator suite really proves only 10.232.0.1:4750 and :8444 are reachable from the operator VM with real negative probes and positive controls (it cannot weaken itself), that the harness deployment can't become a product install bypass, and that the operator cannot boot before its fence is validated. You may run 'cargo test -p veg-node -p veg-hub --locked --offline' (CARGO_INCREMENTAL=0), python3 on recipes tests, bash -n, and read-only git. Report findings by severity with file:line, or state CLEAN REVIEW explicitly." --model opus --allowedTools "Bash(cargo test:*)" "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(python3 recipes/*)" "Bash(bash -n:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T1.round2.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

No standalone verdict line; the full archived assessment follows.

Findings, reviewer-verified fixes and checks (verbatim):

````text
**Not clean.** The round 1 code fixes all hold up and I found no regressions. But round 1's blocking item #1 is still open, and one of the new live probes proves nothing. The remaining items are Low.

**What I ran** (db-xps-02, this worktree, read-only):
- `CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-hub --locked --offline`: all suites pass (132 + 46 + 17 + 2 + 0), including `operator_start_refuses_unsafe_expanded_contract` and `operator_fence_is_exact_and_independent`.
- `python3 recipes/opencode-operator/test_operator.py`: 5/5 OK.
- `bash -n` on `xtask/itest/operator.sh` and `xtask/itest/installer/devvm.sh`: OK.

## High

1. **The plan's evidence requirement is still not met.** The live `IT operator` suite now exists, but it has never run. The handoff says so itself ("deliberately NOT run on db-xps-02"). The plan (`plans/beta-phased-plan.md:1832`) requires the suite to pass, and no founder-approved deferral is recorded.
   - Until it runs, the harness is also unproven. Two parts might fail on the bench:
     - shrinking the running `ws-alpha` to 1 GiB (`xtask/itest/operator.sh:667`);
     - a 12 GiB outer VM on the 15 GiB ProBook.
   - To merge: run `cargo xtask itest operator` on the ProBook and record the `OPERATOR-SUITE-COMPLETE` log in `reviews/p6/`, or record the deferral.

## Medium

2. **The source-spoof test passes whether or not anything blocks spoofing** (`recipes/opencode-operator/bench.py:89-91`).
   - The guest binds 10.232.0.6 and expects 10.232.0.1:4750 and :8444 to be unreachable from it.
   - But the NIC-less test node has no route back to 10.232.0.6, and reverse-path filtering drops the packet anyway. The connection fails even with the operator fence removed and Incus's IPv4 filtering off.
   - Fix: during the probe, give the host a temporary route to 10.232.0.6 on `vegbr-op`. Or assert that the drop counter of the bridge prerouting drop rule increases.

## Low

3. **`operator_contract` does not refuse `raw.*` keys** (`crates/veg-node/src/net.rs:143-172`).
   - With `raw.qemu` or `raw.qemu.conf`, QEMU can add a user-mode network device. Its traffic comes from the host's QEMU process, so it bypasses `veg_operator` entirely.
   - The start helper is meant to refuse unsafe settings. It should reject these keys, and `raw.apparmor`, and also check the pinned `eth0` hwaddr. The README contract and `bench.py` should say the same.
4. **The live suite does not test the shipped systemd unit** (`recipes/opencode-operator/bench-host.py:440`).
   - It runs `proxy.serve` inside its own process as root, not through `host-proxy.service`.
   - So the new `ExecStartPre=+… operator-check` guard, `DynamicUser` and `LoadCredential` are never exercised live.
   - `README.md:329` says the suite "starts the exact host proxy". That is true of the adapter code, not of the unit.

## Info

- `check_operator` hardcodes `/run/vegetableos/operator-fence-boot` (`net.rs:125`), while the writer uses `runtime_directory()`. They are the same path in production. There is no unit test for refusing a stale or missing boot record; only the live suite covers it.
- The two expected-failure starts in `operator.sh:693-698` don't check why they fail. They are still sound: the VM is unchanged before the later successful start, so the refusals can only come from `check_operator`.
- The IPv6 probe can't succeed, because the guest has no IPv6 address. That's acceptable: `validate_operator` already requires the bridge to carry exactly one address, 10.232.0.1/30, with no IPv6 (`net.rs:539-549`).

## Verified fixed, no regressions

- **#2 (operator cannot boot before its fence is validated):**
  - `boot.autostart=false` is now pinned in the README, the fixture, `bench.py` and `operator_contract`.
  - `ensure_operator` deletes the boot record before reapplying and writes it only after full validation.
  - `operator-start` requires this boot's record and revalidates the live bridge, forwarding and exact nft tables before it calls `incus start`.
  - No other product path can start `op-operator`:
    - Workspace start paths only ever address `ws-` instances (`workspace.rs:203`).
    - Panic thaw only unfreezes instances it froze. It never starts one, and a frozen VM does not survive a reboot.
- **#3:** `host-proxy.service` has no `[Install]` section, and its privileged pre-start runs `operator-check`.
- **#4:** `bench.py` and the start helper both require the devices to be exactly `root` + `eth0`, with no `source` on root, nesting off, autostart off and the guest API off.
- **#5:** The generator must match the checked-in `tests/operator-nft.json` exactly. Every accept rule is checked for the .2/.1 address pins and, for TCP, the {4750, 8444} port pins. The test also checks that `ws-*` is absent and `op-*` present.
- **#6:** Error messages now name the table or say "operator". The `/config` warning for #VOBP6T3 is in `docs/decisions/opencode-api.md:49`.
- **The live suite proves only :4750 and :8444 are reachable (apart from #2 above):**
  - **Real listeners behind the negatives.** The host probes are aimed at sockets that are actually listening:
    - 10.232.0.1 on ports 443, 9443 and 49152;
    - 192.0.2.1 on 443 and 9443, standing in for the LAN, node API and tunnel;
    - 10.231.0.1 on 8444 (synthetic broker) and 4750 (the egress proxy);
    - the peer VM's own 8444.
  - **Real negatives.** The guest gets a temporary default route through 10.232.0.1. Without the fence, Linux would accept those host-local connections, so the denials genuinely test the fence.
  - **Positive controls:**
    - socket and application checks on 4750 and 8444, including MCP initialize with the injected headers verified;
    - broker responses of 200 with a valid capability and 401 with an invalid one;
    - after the spoof probe, the positives run again and still succeed.
  - **It cannot weaken itself.** The probe runs `operator-check`, which compares the live tables exactly with the generator, and the generator is locked to the fixture.
- **The harness cannot become a product install bypass:**
  - It runs only inside the disposable QEMU VM: the scripts check for a QEMU machine and the `POOL-TEST` disk.
  - `operator.sh` is embedded only into the test transport disk.
  - `recipe-stage` still refuses the recipe, and host-proxy files are never copied into the guest.
  - The only new product command, `operator-start`, starts an existing VM that meets the contract. It creates nothing and approves nothing.

**To reach a clean review:** clear or formally defer #1, and make the spoof probe a real test (#2). #3 and #4 can land here or in #VOBP6T2.
````

### Round 3

[Raw Opus output](VOBP6T1.round3.opus.txt).

```bash
claude -p "Round 3 review of PR #VOBP6T1 (isolated OpenCode operator VM) in ItsVej/VegetableOS. Apply AGENTS.md and the code-review and security-review skills directly (no sub-agents). Round 2 (/home/lode/.t3/vob-review-archive/VOBP6T1.round2.opus.txt) left #1 High (live IT operator never run — will be run on the ProBook bench and recorded; judge everything else), #2 Medium (source-spoof probe proved nothing), #3 Low (raw.* keys and eth0 hwaddr not refused), #4 Low (live suite did not exercise the shipped host-proxy.service) and two info items. The amended commit is 745f0b7 (git diff bb86799 745f0b7; notes under 'Round 2 remediation' in /tmp/vob-p6t1-handoff.md). Verify each fix without regressions. You may run 'CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-hub --locked --offline', python3 on recipes tests, bash -n, and read-only git. Report findings by severity with file:line. If the only open item is the live bench run of IT operator, say exactly 'CLEAN REVIEW apart from the live IT operator run'." --model opus --allowedTools "Bash(CARGO_INCREMENTAL=0 cargo test:*)" "Bash(cargo test:*)" "Bash(python3 recipes/*)" "Bash(bash -n:*)" "Bash(git show:*)" "Bash(git diff:*)" "Bash(git log:*)" "Read" "Grep" "Glob" < /dev/null > /home/lode/.t3/vob-review-archive/VOBP6T1.round3.opus.txt 2>&1
```

Transcript occurrences: 2; repeated invocations use the same command.

Verdict line (quoted):

> CLEAN REVIEW apart from the live IT operator run

Findings, reviewer-verified fixes and checks (verbatim):

````text
CLEAN REVIEW apart from the live IT operator run

I reviewed `git diff bb86799 745f0b7` with the code-review and security-review checks in AGENTS.md, without sub-agents. All four round-2 fixes hold, I found no regressions, and nothing new needs fixing before merge.

**What I ran** (this worktree, nothing changed):
- `CARGO_INCREMENTAL=0 cargo test -p veg-node -p veg-hub --locked --offline`: all pass (133 + 46 + 17 + 2 + 0). veg-node grew from 132 to 133 tests with the new boot-record test.
- `python3 recipes/opencode-operator/test_operator.py`: 6/6 OK.
- `bash -n` on `xtask/itest/operator.sh` and `xtask/itest/installer/devvm.sh`: OK.

## Round-2 items

**#1 High (live `IT operator` run): still open.** You're handling it with the ProBook run and the recorded log. Nothing in this round makes it worse.

**#2 Medium (spoof probe): fixed.**
- **Routing and reverse-path filtering no longer explain the denial.** A temporary host route to 10.232.0.6/32 on `vegbr-op` (`recipes/opencode-operator/bench.py:105`) gives the spoofed packet a valid return path, and it is removed in `finally`.
- **The fence itself must count the drop.** `spoof_drop_packets` (`bench.py:17-27`) finds exactly one operator bridge-prerouting drop rule and requires its packet counter to rise.
- **That counter comes first.** Incus's per-NIC address filtering hooks the bridge input and forward stages, which run after prerouting. So the operator fence sees the spoofed frame before Incus can drop it.
- **A correct-source positive runs while the route is in place** (`bench.py:113-114`).
- **The unit test covers the parsing** (`test_operator.py:24-38`): it extracts the counter from the fixture and refuses a missing or duplicate drop rule.

**#3 Low (`raw.*` keys and eth0 MAC): fixed.**
- `operator_contract` (`crates/veg-node/src/net.rs:591-605`) refuses any `raw.*` key, even with an empty value, and a missing config object. It also requires `hwaddr=00:16:3e:23:20:02`.
- Tests cover six `raw.*` keys plus a wrong and a missing MAC (`net.rs:698-714`).
- `bench.py:45` and `:56`, and README step 3, say the same.

**#4 Low (shipped unit never exercised): fixed.**
- **The real unit now runs.** `bench-host.py:89-124` installs the unmodified `host-proxy.service` under `/run/systemd/system` as `veg-operator-proxy@.service`.
- **Fake credentials arrive only through `LoadCredential`.** They are root-owned, mode 0600, and created with `O_EXCL`.
- **The only fixture change is the certificate trust.** A drop-in sets `SSL_CERT_FILE`, and the fixture certificate lives under `/run`, so the unit's `PrivateTmp` doesn't hide it. `ProtectSystem=strict` still allows reading it.
- **Both safety checks run through the real unit.** A stale boot record must fail in `ExecStartPre`, and each running proxy must have a non-root UID.
- **Teardown order is safe.**
  - In the stale-boot test, the unit is stopped before the boot record is restored.
  - The units stop before the credential files are deleted.
- **Fixed path is fine.** `ExecStart` runs `/usr/bin/python3` explicitly, so the copied proxy script doesn't need execute permission.

**Info item (boot-record path): fixed.** `check_operator` now reads the boot record through `runtime_directory()`, the same function the writer uses (`net.rs:560-577`). The new `operator_boot_record_refuses_missing_and_stale` test covers the missing, stale and current cases.

## Info (non-blocking; neither can cause a false pass)

1. **The stale-boot check doesn't confirm why the start failed** (`recipes/opencode-operator/bench-host.py:111-113`).
   - It only looks for `status=1` in the `ExecStartPre` property, so `operator-check` failing for an unrelated reason would also satisfy it.
   - Because the unit has `Restart=on-failure`, the property might also be read during a restart and miss `status=1`. That would be a flaky failure, not a false pass.
   - Checking the unit's journal for "operator fence validation belongs to another boot" would make it specific and deterministic.
2. **The spoof counter belongs to the catch-all drop rule** (`bench.py:17-27`).
   - Any other blocked guest frame in that window also raises it, such as stray IPv6 traffic or an ARP request from 10.232.0.6.
   - The rule's exact address pins are still proven by `operator-check`, which runs first and compares the live tables exactly with the generator. The fixture locks the generator.
   - A tighter assertion would be optional hardening, for example also confirming that the spoofed connection timed out rather than being refused.
````

## Implementation and remediation evidence

Chronological implementer notes, not independent approval. Includes the per-round fixes and exact rerun commands/results; earlier SHA, pending-review and blocked statements are historical and are superseded by the reviews above and the restack record. No validation absent from these sources is claimed.

````text
## Round 1 remediation

This section supersedes the original live-suite deferral and bench instructions.
All remediation runs on db-xps-02 in the same task worktree; no SSH, Incus,
credentials, pushes, PRs or external writes were used.

- #1: `cargo xtask itest operator` now calls the existing disposable offline
  dev-VM harness. It runs workspace egress controls, stages a digest-verified
  operator archive on the read-only transport disk, creates a persistent-format
  operator VM inside that disposable node, and installs the guest-only payload.
  The fixture intentionally does not call `recipe-stage`: that product command
  correctly refuses port/credential recipes. Test-only staging verifies all
  manifest/artifact hashes and copies no host-proxy files into the guest.
  It applies `veg-node operator-fence`, validates the real kernel listing,
  exercises stale-boot/missing-fence start refusal, then starts through the
  guarded helper. The exact shipped host adapter connects to a synthetic TLS
  fleet MCP and synthetic broker with fake credentials. OpenCode starts with
  a synthetic scoped task token; health/version and `/doc` are checked inside
  the VM. Positive sockets, MCP initialize with verified injected host headers,
  valid/invalid broker capabilities and live denied host listeners accompany
  LAN, hub API 9443, tunnel 443, workspace host 10.231.0.1, other bridge/VM,
  public, IPv6 and source-spoof negative probes. A temporary guest default route
  exercises malicious-root egress attempts. A real peer listener is positively
  checked inside the peer before the operator's negative probe.
- #2: README install contract, fixture provisioning, bench assertions and
  `operator-start` require `boot.autostart=false`. Successful fence validation
  records the current boot ID under root-owned `/run/vegetableos`; a new apply
  first invalidates that record. `operator-start` and `operator-check` require
  this boot's record AND revalidate the live bridge, forwarding and exact nft
  tables. Startup also validates expanded VM device/security settings.
- #3: host-proxy.service has no `[Install]` section. The executor starts it;
  its privileged ExecStartPre runs read-only `veg-node operator-check`, so it
  cannot start before current-boot/live fence validation.
- #4: bench asserts expanded devices exactly root + eth0, pool-backed root,
  nesting unset/false, autostart false and guest API off. The start helper
  refuses unsafe settings too; focused Rust tests cover missing autostart,
  enabled autostart/guest API/nesting and extra proxy devices.
- #5: a checked-in fixed operator nft JSON fixture is compared against the
  generator. Tests assert no ws-*, presence of op-*, and the exact address and
  port pins on every accept. TCP inbound is .2 -> .1 ports {4750,8444}; replies
  reverse those addresses and source ports with established state; ARP pins
  the equivalent sender/target protocol addresses. Existing deletion/identity
  mutation refusal tests remain.
- #6: shared validator errors name the actual table (`veg_operator` for the
  operator); operator forwarding errors say operator, never workspace.
- API note: explicitly documented that #VOBP6T3 must never relay GET or PATCH
  `/config`, because it returns the broker task token as apiKey.

Live bench prerequisites: current ISO and pinned workspace template artifacts;
host-fetch the pinned upstream archive into target/template/operator-recipe/
under its manifest filename. No global installation or secret is needed. Run
`cargo xtask itest operator` on the ProBook. The suite reserves a 12-GiB outer
VM so the 8-GiB operator, 1-GiB peer and node fit; the Docker network is none
and there is no SSH publication. Logs are retained under
`target/itest/operator/pool-devvm/`; disposable disks are removed by the harness.
The live suite was implemented but deliberately NOT run on db-xps-02. Its
reachability evidence remains pending the ProBook run; no dry-run/live claim
is conflated. Packet capture/reserved-MAC containment and real subscription,
approval/executor/browser acceptance remain later bench work.

Additional remediation files: `xtask/src/devvm.rs`,
`xtask/itest/{operator.sh,installer/devvm.sh}`,
`templates/ubuntu-26.04/test-input.py`,
`recipes/opencode-operator/bench-host.py`, and
`crates/veg-node/tests/operator-nft.json`, plus the original task files above.

Updated draft PR verification: local gate and dry-run evidence below; live
operator deployment is now a self-contained disposable test harness, independent
of P6T2, and must run on the ProBook before claiming live isolation acceptance.
The technical-flow Mermaid above still describes the shipped topology; the
integration test substitutes synthetic host upstreams only.

Final amended commit: `bb86799a2caa5d27484a846563b8e2189bdaa762` (one task commit above `957ddc2`).
Subject and Co-Authored-By trailer preserved verbatim from `25125a7`.
Worktree clean after amendment; `git diff --cached --check` passed.

Final remediation validation (all local, same worktree on db-xps-02):

- `mise run check` — PASS, exit 0, 63.73s. Final log
  `/tmp/vob-p6t1-round1-check-complete.log` (exit record `.exit`). Includes
  Rust fmt/Clippy/test/build, JS lint/typecheck/tests/build, cargo-deny,
  JS licences, Markdown links and script tests. New start-contract, fixed-fence
  and offline operator profile tests pass. Standard ignored tests remain ignored.
- `mise run deny` — PASS, exit 0; final log
  `/tmp/vob-p6t1-round1-deny-final.log`.
- `cargo xtask itest operator --dry-run` — PASS, exit 0; five Python tests
  pass, including live harness Python/shell syntax. Log
  `/tmp/vob-p6t1-round1-dry.log`. No VM/Incus started.
- `python3 -m py_compile recipes/opencode-operator/*.py
  templates/ubuntu-26.04/test-input.py` — PASS, exit 0.
- `bash -n xtask/itest/operator.sh xtask/itest/installer/devvm.sh` — PASS,
  exit 0.
- `VEG_OPERATOR_NFT_DUMP=/tmp/vob-p6t1-round1-nft.json cargo test -p veg-node
  --locked operator_fence_is_exact_and_independent` — PASS during fixture
  preparation; final fixed-fixture test subsequently passed in the full gate.

An initial gate correctly caught a manifest SHA mismatch after JSON formatting;
its pin was refreshed and the complete gate rerun successfully. The successful
111.25s and subsequent final 63.73s runs are distinct from that initial failure.
No live acceptance or new independent Opus review is claimed. Parent owns the
next independent review. No active task jobs or remote cleanup remain.

## Round 2 remediation

Implemented on db-xps-02, only in
`/home/lode/.t3/worktrees/vegetableos/t3-82bcc57a`, branch
`vob/p6/t1-operator-vm`. Read the round-two Opus archive and
`/tmp/vob-p6-common.md`; used `CARGO_INCREMENTAL=0` for every cargo/mise
invocation (including the commit hook).

- #2: The source-spoof probe temporarily adds host route `10.232.0.6/32`
  on `vegbr-op`, then requires the exact bridge-prerouting operator drop
  rule's packet counter to increase. It also proves correct-source connections
  to both allowed ports still succeed while the route exists. The host route
  is removed in `finally`; guest spoof address cleanup remains trapped.
  A Python regression test checks counter extraction and refuses missing or
  duplicate drop rules.
- #3: `operator_contract` refuses every expanded `raw.*` key, including empty
  values and future keys, and requires eth0 MAC `00:16:3e:23:20:02`.
  Bench assertions and the recipe README match. Rust tests cover raw.qemu,
  raw.qemu.conf, raw.apparmor, raw.lxc, raw.idmap, raw.future, and wrong/missing
  MAC values, alongside the existing unsafe-contract tests.
- #4: Removed the root in-process proxy from bench-host.py. The disposable
  node installs the unmodified shipped host-proxy.service as the fleet/model
  template instances and starts them with systemctl. Synthetic root-owned
  mode-0600 JSON is supplied through the unit's LoadCredential. A fixture-only
  Environment drop-in points SSL_CERT_FILE to the public disposable CA; the
  proxy code and security settings are unchanged. A stale boot record must
  fail specifically in ExecStartPre; successful service processes must have
  nonzero UIDs. Application probes exercise injected fake credentials through
  these real units. ExitStack stops units before removing credential files.
  The recipe README describes precisely this harness.
- Info: check_operator now reads its boot record through runtime_directory(),
  consistent with the writer. Its extracted boot-record guard has a focused
  missing/stale/current-record unit test.

Validation (all local, same host/worktree):

- `CARGO_INCREMENTAL=0 cargo test -p veg-node operator --locked`: PASS,
  3 focused Rust tests. `/tmp/vob-p6t1-round2-tests.log`.
- `python3 recipes/opencode-operator/test_operator.py`: PASS, 6 tests,
  including bench Python compilation and shell syntax checks.
- `CARGO_INCREMENTAL=0 mise run check`: PASS twice; final run covers all
  final changes, exit 0, 136.62s.
  `/tmp/vob-p6t1-round2-check-final.log` (earlier pass:
  `/tmp/vob-p6t1-round2-check.log`).
- `CARGO_INCREMENTAL=0 mise run deny`: PASS, exit 0; advisories, bans,
  licences and sources all OK. `/tmp/vob-p6t1-round2-deny.log`.
- Commit pre-commit fmt/lint hook: PASS. Existing advisory lint notices and
  duplicate-dependency warnings remain non-failing.
- `git diff --cached --check`: PASS before amendment. Worktree clean after
  amendment. Commit message compared byte-for-byte with bb86799 and unchanged.

Amended commit: `745f0b7e310abf5932daf2490edcac16ace84658`. Subject and Co-Authored-By trailer preserved.
No Incus, VM, SSH, remote jobs, real credentials, pushes or PR writes were run.
Round-two High #1 remains outstanding: the live suite still needs the ProBook
run and OPERATOR-SUITE-COMPLETE evidence (or an explicit founder deferral).
No live success, deferral or independent re-review is claimed here. Parent
owns that remaining acceptance/review. No task processes or cleanup remain.
````
