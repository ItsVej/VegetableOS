# Review record: #VOBP1T10 (CachyOS kernel evaluation; Fedora's kernel kept)

- **Branch:** `vob/p1/t10-kernel-eval` (first `vob/p1/t10-cachyos-kernel`), stacked on #VOBP1T9 (PR #3). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`.
- **Implementation:** GPT-6.1 Sol (initial), Claude Opus (remediation and revert).

## Outcome

The task began as "switch nodes to the CachyOS server kernel" (decision 29). The kernel was built, pinned
(COPR key, exact version, RPM header digests), installed and benchmarked against Fedora's kernel. On the
evidence below, the founder **reverted to Fedora's kernel** on 2026-10-27. What ships is the cloudflared pin
repair, the decision and plan records, and the agent toolkit spec. Rounds 1–10 reviewed the CachyOS version;
rounds 11 onwards review the revert.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| 1 | [`VOBP1T10.round1.opus.txt`](VOBP1T10.round1.opus.txt) | NOT CLEAN | M1 tenant MCP tool count; M2 toolkit reasons contradicted invariants 2 and 4; M3 kernel pinned by key and version but not content; L1–L8 |
| 2 | [`VOBP1T10.round2.opus.txt`](VOBP1T10.round2.opus.txt) | NOT CLEAN (low) | tenant `metrics` had no data source and no workspace scope; two nits |
| 3 | [`VOBP1T10.round3.opus.txt`](VOBP1T10.round3.opus.txt) | NOT CLEAN (nit) | #VOBP4T5 Changed list and diagram missed the node-agent metrics path |
| 4 | [`VOBP1T10.round4.opus.txt`](VOBP1T10.round4.opus.txt) | CLEAN REVIEW | none (CachyOS tip `05035eb`) |
| 5 | [`VOBP1T10.round5.opus.txt`](VOBP1T10.round5.opus.txt) | NOT CLEAN (minor) | cloudflared repair: stale README intro; unsigned RPM left in a shipped layer; provenance conditions unstated |
| 6 | [`VOBP1T10.round6.opus.txt`](VOBP1T10.round6.opus.txt) | CLEAN REVIEW | none (CachyOS tip `240f3cb`) |
| 7 | [`VOBP1T10.round7.opus.txt`](VOBP1T10.round7.opus.txt) | NOT CLEAN (docs) | scheduler fix: T15 measured the wrong workload (agents run in Ubuntu VMs); host rationale; no runtime or merged-config check |
| 8 | [`VOBP1T10.round8.opus.txt`](VOBP1T10.round8.opus.txt) | NOT CLEAN (low) | T15 needed a workspace VM that phase 1 lacks; slashed sysctl keys; README and hostname wording |
| 9 | [`VOBP1T10.round9.opus.txt`](VOBP1T10.round9.opus.txt) | NOT CLEAN (nit) | sysctl file comment not updated for the T15/#VOBP2T6 split |
| 10 | [`VOBP1T10.round10.opus.txt`](VOBP1T10.round10.opus.txt) | CLEAN REVIEW | none (CachyOS tip `a39c35e`; superseded by the revert) |
| 11 | [`VOBP1T10.round11.opus.txt`](VOBP1T10.round11.opus.txt) | NOT CLEAN (low) | revert complete; stale #VOBP1T12 gate reference in the #VOBP1T6 record; #VOBP1T14 PR block missed its added scope; ratio and loop commands; commit message named decisions 30–33 only |
| 12 | [`VOBP1T10.round12.opus.txt`](VOBP1T10.round12.opus.txt) | **CLEAN REVIEW** | none |

## Defects found by verification itself, not by review

**cloudflared pin.** Rebuilding the image at the round-4 tip failed: #VOBP1T8's pin `cloudflared-2026.10.4-1`
no longer resolved. pkg.cloudflare.com lists only the latest build (2026.10.5, released 2026-10-27) under one
filename, and earlier builds had passed only from Docker's layer cache. The image now installs the GitHub
release RPM pinned by SHA-256 from a separate build stage, with its provenance checked against Cloudflare's
signed RPM (`image/README.md`, Pinned trust). Rounds 5 and 6 reviewed that repair.

**CachyOS performance.** The kernel benchmark found CachyOS's small-file loop about 2.6–2.7x slower than
Fedora's, which led to the revert.

## CachyOS evaluation (installed images in QEMU/KVM on the ProBook, 4 vCPUs, 6 GiB)

Fedora 7.2.12-200.fc44 (the #VOBP1T9 image) against CachyOS 7.3.0-4.cachyserver1.fc44. Benchmarks ran in a
one-shot systemd unit injected through SMBIOS credentials (no login, network or credentials), writing to a
getty-free serial port.

| Measure | Fedora | CachyOS |
| --- | ---: | ---: |
| Boot, power-on to `login:` (same-session, 3 runs) | 11.8–12.2 s | 11.8–12.2 s |
| `openssl speed` AES-256-GCM, 16 KiB blocks | 4.19–4.23 GB/s | 4.24–4.26 GB/s |
| `openssl speed` SHA-256, 16 KiB blocks | 499–511 MB/s | 514–518 MB/s |
| 512 MiB `dd` with `fdatasync` | 3.4 s | 3.2 s |

Bisection of the process-start cost (10,000 or 5,000 iterations):

| Step | Fedora | CachyOS |
| --- | ---: | ---: |
| fork only (10,000 subshells) | 2.77 s | 2.85 s |
| exec `/usr/bin/true` (10,000), `sched_poc_selector=1` (CachyOS default) | 5.5 s | 13.3 s |
| same, pinned to one CPU | 4.7 s | 4.5 s |
| same, `sched_poc_selector=0` | — | 5.96–6.0 s |
| `head -c 4096 /dev/urandom` (5,000), selector 0, settled, median of 3 | 4.4 s | 10.9 s |
| 2,500-file loop (`mkdir -p` plus `head -c 4096 /dev/urandom > file` each), selector 0, settled, median of 3 | 5.25 s | 14.2 s |
| `mkdir -p` (5,000), selector 0, during boot | 5.5 s | 13.6 s |
| `dd bs=4096 count=1` from `/dev/urandom` (5,000), selector 0, during boot | 4.5 s | 11.8 s |

- The selector caused about 15x more TLB-shootdown IPIs; disabling it brought trivial execs to near parity.
- Ruled out for the remaining 2.5x on real programs: block I/O, composefs (also slow with `ld.so`, libc and
  the binary on ext4), SELinux mode, global THP mode, multi-size THP (same settings on both; all off did not
  help), locale and the entropy source (`/dev/zero` was as slow as `/dev/urandom`).
- Not separated: kernel version (7.3 against 7.2) from CachyOS patches and configuration (HZ 300, non-dynamic
  PREEMPT, generic CPU target). Measured with CachyOS as a guest, not as the bare-metal host it would be.
- The founder chose to revert rather than investigate further or gate the kernel behind later measurements.

## Final evidence

ProBook `lk-db-probook-01` (hostname `db-probook-01`), commit `be6ae71` applied as `5c0b681`. The reviewed tip
`f524a78` differs from it only in `plans/beta-phased-plan.md`, `reviews/p1/*` and the commit message, so no
image input changed.

- `mise run check` passes (also locally at the final commit).
- `cargo xtask image` passes the unit and SELinux checks and `bootc container lint --fatal-warnings`.
  - Kernel: `kernel-core-7.2.12-200.fc44.x86_64`, one module directory.
  - cloudflared `2026.10.5-1`, and no history layer contains the RPM.
  - Only Fedora repositories are configured, and no VegetableOS sysctl file ships.
  - Image size 4,023,765,024 bytes.
- ISO: 2,646,777,856 bytes (the CachyOS build was 3,204,145,152), sha256
  `ebbc50dce25ada84d823532a18d26189ed4c4f4e4865c45918e1c945cb978378`.
- QEMU suite S1–S6: all PASS; the installed system boots `7.2.12-200.fc44.x86_64`.

## Final verdict

**CLEAN REVIEW** (round 12).

Follow-up, not blocking: `apps/apps/ui` typos at five places in `plans/beta-phased-plan.md` predate this PR
(round 4 note).
