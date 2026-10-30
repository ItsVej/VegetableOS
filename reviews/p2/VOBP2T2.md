# Review record: #VOBP2T2 (versioned Ubuntu 26.04 guest template)

- **Branch:** `vob/p2/t2-template`, stacked on #VOBP2T1 (PR #17). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP2T2; …)` line);
  skills: `code-review`, `security-review`, `tdd`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench.
- **Founder decisions during the task (2026-10-29):**
  - **Ubuntu 26.04 LTS instead of 24.04** for the guest template: decision 43, amending council row 6. Kill test 1's
    Ubuntu host fallback is unchanged.
  - **Keep Ubuntu 26.04's default uutils coreutils.** Ubuntu's `coreutils-from-gnu` switch needs a package-protection
    override, which the founder declined. GNU coreutils stays installed as `gnu*` commands. `tools.json` records both.
- **Network for this task:** anonymous HTTPS downloads of public, version-pinned artifacts only, each verified against a
  committed SHA-256; no credentials, no authenticated APIs, no pushes.

## What it does

`templates/ubuntu-26.04/` builds a versioned Incus VM template from the pinned Ubuntu 26.04 cloud image (serial
`20261016`, `SHA256SUMS` and its signature checked against a pinned keyring and signer) plus the core CLI tier of
`plans/agent-toolkit.md`, from snapshot `20261029T000000Z` (signed `InRelease` checked, exact package revisions and hashes,
only locked debs installed) and four upstream binaries by URL and SHA-256. Nothing is fetched at first boot: 31 updater
units are masked and there are no apt sources. `tools.json` is generated from the definition and lists 42 tools.
`cargo xtask template` builds it; `cargo xtask itest template` boots it in Incus with no network card and checks every tool
offline, the absence of credentials, and that the guest cannot reach the node's SSH over vsock.

**Node-image fix found by this task.** systemd's SSH generator created an `sshd-vsock` listener on VegetableOS nodes, so a
guest with no network card could reach the node's sshd over vsock (invariant 4). The generator is now disabled in `/usr`
(a `/dev/null` symlink) with an `/etc` marker; image checks assert both, and installer scenario S6 asserts an installed
node has no AF_VSOCK listener and no generated SSH socket. #VOBP2T6 gains a precondition: no workspace starts while the
node has any AF_VSOCK listener other than Incus's.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP2T2.round1.opus.txt) | NOT CLEAN (1 blocking, 3 should-fix) | the smoke test probed the founder's workstation address; any cached `.deb` was installed; background updaters enabled; node `sshd` reachable over vsock |
| Opus 2 | [`round2`](VOBP2T2.round2.opus.txt) | NOT CLEAN (2 should-fix) | an S6 check that could never fail; the generator disabled only in `/etc` |
| Opus 3 | [`round3`](VOBP2T2.round3.opus.txt) | NOT CLEAN (1 should-fix) | after the 26.04 rebuild, `tools.json` claimed GNU coreutils while plain commands were uutils |
| Opus 4 | [`round4`](VOBP2T2.round4.opus.txt) | **CLEAN REVIEW** | coreutils inventory accurate for the founder's choice; partition growth proven |

## Final evidence

ProBook dev bench (`lk-db-probook-01`, hostname `db-probook-01`), Docker for all privileged and QEMU work. `cargo-deny`
ran `--offline` against the cached advisory database; it passes here with a fresh one.

- At `9f4a020` (the last node-image change): `cargo xtask image`, `cargo xtask iso` and `cargo xtask itest installer`
  **S1–S12 PASS** including S12b/c/d/e and the S6 vsock checks; a red run showed those checks fail with a real temporary
  vsock listener and a planted generated SSH socket.
- At the final commit: `mise run check` and `mise run deny` pass (209 Rust tests, 10 Python template tests);
  `cargo xtask template` twice with byte-identical `tools.json`; `cargo xtask itest template` passes with 42 tools,
  errno-checked vsock refusal, 31 masked and inactive updaters, and partition-growth assertions. The qcow2 bytes differ
  between builds (filesystem timestamps), which is recorded rather than hidden.
- **Template size:** 1.058 GiB on a 6 GiB virtual disk (722 MiB on 24.04).

## Final verdict

**CLEAN REVIEW** (Opus round 4).

## Follow-ups

- The #VOBP2T6 vsock-listener precondition (in the plan).
- Disk images are not byte-reproducible; only inventories and metadata are.
