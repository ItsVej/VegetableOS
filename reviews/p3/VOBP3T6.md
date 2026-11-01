# VOBP3T6 review record

Branch: `vob/p3/t6-codex-live-r1`. Original reviewed commit:
`cac744e606d32a6e0196db5a229687498052e38b` (parent `01a7d7b`). No PR or push.

Round 1 independent review was supplied verbatim in `/tmp/vob-p3t6-fix1.md`.
Verdict: **"This is not a clean review."** The original reviewer command and
loaded skills were not supplied; no new independent review is claimed here.
The supplied review reported `cargo test -p xtask --locked` passing on db-xps-02,
and identified H1–H3, M1–M3, L1–L5 and the decision citation nit below.

## Round 1 remediation

Implementation and validation take place only in the assigned checkout on
`db-xps-02` (Linux), with no SSH, credentials, external writes, builds on the hub,
or hardware-drill claims. The single original task commit is amended, retaining
its exact subject and author. Independent re-review remains pending.

| Finding | Change |
| --- | --- |
| H1 | Ship the empty 3.1.0 policy and Containerfile COPY. Move workspace TEMPLATE to 3.1.0 and derive imported-image version validation from it. The existing policy test now also compares TEMPLATE with template.json, so a future template bump without matching node/policy/image changes fails. |
| H2 | Egress cleanup stops synthetic listeners, removes lo/IPv6 addresses and static neighbors, restores hosts/policy/filtering/sysctls, deletes the upstream namespace/veth, and restarts alpha to clear guest routes/addresses/processes. Readiness and clean-address/route assertions precede the next suite. A script test dry-runs the actual cleanup with stubbed network commands and verifies ordering. Containment uses address replace. |
| H3 | Runbook exports only the reviewed shell/Python scripts with checked SHA-256s. Hub command is sudo bash, never Cargo. Document temporary changes, cleanup, interruptions, and mandatory wipe/reinstall of the dedicated test installation before owner go-live. Update xtask guidance. |
| M1 | The node fixture runs TCP, UDP echo and ICMP; host loopback 8317/8443 is routed onto the wire using a guest /32 and route_localnet. A private network namespace supplies a real routed target. Run identical probes with both fences, inet only, bridge only, and neither; require surviving drop-counter increases and guest-side positives. Restore only the saved veg_workspace tables, never unrelated firewall policy. |
| M2 | Disable Incus IPv6 anti-spoof filtering during the experiment, assign guest source and static return/forward neighbors, and demand the identical guest IPv6 probe succeeds without the fence. Restore filtering and IPv6 state. |
| M3 | Record ss -ltnH across all families and probe every discovered TCP port at the bridge address. For loopback/IPv6-only ports, supply bridge-side sentinels as needed. The two intentional allow ports are tested separately through broker admission and proxy refusal. |
| L1 | Read the actual broker MainPID's CapEff from host procfs. In the broker PID/mount namespace enumerate proc entries and reject the adapter's identity (start time plus full cmdline hash), in addition to auth-path and cmdline checks. No host-PID mem-open or pre-dropped probe capability claim. |
| L2 | Inspect explicit sendmsg/sendmmsg destinations as well as connect/sendto; reject io_uring_setup. Document that Unix resolver IPC and inherited connected sockets are not classified; avoid claiming complete DNS coverage. |
| L3 | Parse launcher command/option positions, skip option values, recognize positional prompts, and honor -- while still checking options after prompts. Reject real auth subcommands and provider/config/profile flags, including attached short flags. Tests exercise refusals, prompt literals and environment scrubbing. |
| L4 | Missing target/debug/veg-broker now fails staging explicitly. |
| L5 | Fetch and retain the upstream rust-v0.166.0 NOTICE; install it beside LICENSE. Install all licence/notice/copyright files and licence-directory contents in the verified npm archive, including voice notices, without shipping unused voice binaries. |
| Nit | Remove the decision 51 reference. |

### Upstream checks

On 2026-11-01 the public npm artifact was downloaded without authentication.
Its SHA-256 matched downloads.json:
`cbc00a26d3d0e2ceefc4be8891f8a81ef1e349b3b175bc0ae308762bc001fd93`.
The upstream [pinned NOTICE](https://github.com/openai/codex/blob/rust-v0.166.0/NOTICE)
was HTTP 200; committed asset SHA-256:
`9d71575ecfd9a843fc1677b0efb08053c6ba9fd686a0de1a6f5382fd3c220915`.
The npm archive includes voice/NOTICE.md and voice/licenses; the installer retains
these too. These are upstream-supplied notices, not a newly generated exhaustive
static dependency attribution inventory.

### Validation

- `mise run install`: PASS, frozen lockfile; populated checkout-local dependencies.
  Initial full gate had failed JS licence inspection before dependencies existed.
- `mise run deny`: PASS (advisories, bans, licences, sources).
- `cargo test -p xtask --locked`: PASS, 22 tests.
- `python3 -m unittest discover -s templates/ubuntu-26.04 -p 'test_*.py'`:
  PASS, 26 tests (includes launcher/config and cache tests).
- `cargo test -p veg-node shipped_egress_policy_matches_the_workspace_template --locked`:
  PASS, one targeted test.
- `node --test scripts/containment2.test.mjs`: PASS, two tests.
- `python3 templates/ubuntu-26.04/test_codex.py --binary /tmp/vob-codex-test/package/vendor/x86_64-unknown-linux-musl/bin/codex`:
  PASS against the downloaded hash-verified binary; synthetic broker, no credentials.
- Executed the exact build.sh CODEX heredoc against the hash-verified archive
  in a temporary root: PASS, binary plus one npm NOTICE and seven licence files.
- `bash -n templates/ubuntu-26.04/build.sh xtask/itest/egress.sh xtask/itest/containment-2.sh`:
  PASS. `python3 -m py_compile` for containment2.py, codex-launch.py, test_codex.py
  and test-input.py: PASS. Embedded guest/stub Python snippets also compile.
- Full `mise run check`: PASS, exit 0 (all component gates). An intermediate run caught
  an unnecessary Rust type qualification; fixed before the final run.

No Incus, QEMU or hardware drill ran here: the required bench/hub are outside this
checkout and remote execution is forbidden by this task. Hardware evidence and
the live owner task remain blocked. No background remote jobs or remote cleanup.
Local downloaded test artifacts/logs are under `/tmp/vob-*` and build outputs
under this checkout's ignored target/node_modules directories.

### Exact hardware procedure (pending)

On the ProBook bench, in the reviewed checkout:

```bash
cargo xtask iso
cargo xtask template
cargo xtask itest template
cargo xtask itest containment-2
```

Export the two scripts and SHA256SUMS from the accepted commit using the exact
commands in [the runbook](../../docs/runbooks/codex-live.md). On the disposable hub
installation, after separately comparing the manifest to the bench record:

```bash
cd /var/tmp/containment2-transfer
sha256sum -c SHA256SUMS
sudo bash containment-2.sh --node-fixture
```

Retain the complete matrix/counter logs and hashes. Verify restoration and wipe
and reinstall the dedicated test installation before go-live as the runbook
requires. These commands are pending, not observed results.

### Script transfer hashes

For the amended implementation's two hub files:

```text
d6df9e5130fdb7c3331fe6898a375b2369517e4a4197889cb76b8a4e1adfc435  containment-2.sh
43dbd9b287bed3bf36fc42776286b5de86df3f1e6670cedcb366dc7d98283f29  containment2.py
```

Logs: `/tmp/vob-t6-check-final.log`, `/tmp/vob-t6-deny-final.log`,
`/tmp/vob-t6-xtask-final.log`, `/tmp/vob-t6-template-final.log`,
`/tmp/vob-t6-policy.log`, `/tmp/vob-t6-codex-live.log`.

## Round 2 remediation (parent)

- **R2-H1, the drill crashed before testing anything:** the broker-capability check and the adapter identity moved from
  `network_matrix()` (where `process` was still `None` and `pid` undefined) into `isolation()`, after `pid` is read, so
  they run on every `isolation()` call. `ruff check --select F821` flags the old version's undefined names and passes
  on this one; a script test that runs the drill with its system calls stubbed is a follow-up.
- **R2-M1, temporary listeners kept their ports:** TCP listeners are shut down (`SHUT_RDWR`) before close and their
  threads joined; the UDP echo polls with a timeout and stops on an event, so port 8317 is free before the stub binds.
- **R2-L1, `codex -a never login` passed the refusal:** `-a/--ask-for-approval` and `--add-dir` are known value
  options, and `login`/`logout` in any positional slot is refused unless a known subcommand came first, so unknown
  value-taking options cannot shift the subcommand past the check (round 3 showed two of them could); a prompt that is
  literally one of those words goes after `--`. Tests cover both.
- **R2-L2:** the transfer hash for `containment2.py` above is regenerated for this commit.
- **Round 4 (Opus): CLEAN REVIEW.** Its informational note (`codex mcp login` would store a third-party OAuth token in
  the guest) is closed by refusing `mcp login` and `mcp logout` in the launcher, with tests; this only adds a refusal.
