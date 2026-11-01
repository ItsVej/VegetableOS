# Review record: #VOBP4T10 (fix the Phase 4 bench findings)

- **Branch:** `vob/p4/t10-bench-fixes`, stacked on #VOBP4T9 (`vob/p4/t9-t3-access`).
- **Origin:** the Phase 4 gate (run 1, finding H1) found that the hub's panic, thaw, template and approval routes fail
  on the real SELinux image as merged, because the fix sat among the parked `bench:` commits. GPT-6.1 Sol made these
  fixes on the ProBook during bench runs 2 and 3; the parent (Claude Opus) squashed the ones that touch Phase 4 product
  code into this task. Harness-only commits stay in #VOBP5T6.

| Original commit | Fix |
| --- | --- |
| `58f05ad` | the hub returns node control output without passing its pipe descriptors through PID 1 (SELinux cross-domain denial) |
| `715e847` | the tenant control socket is no longer bind-mounted into the broker (SELinux denial); image checks updated |
| `0a95dc6` | tmpfiles creates the private node state the trusted ledger needs |
| `9b8decf`, `19fbe6d` | the image build installs the Perl modules and `make` that vendored OpenSSL needs |
| `2270fc6`, `fc274fa` | the UI image build context includes its Biome ignore files |
| `cc2e300` | the node image ships the T3 Code provisioning script |
| `1a9940b` | T3 access resolves Fedora's `/var/roothome` before reading owner keys |

## Bench evidence

- Bench run 2 passed `IT owner-plane`, `IT guest-mcp`, `IT restore`, `IT egress`, `IT pool`, `IT workspace` and
  `IT containment-1` with the first seven fixes applied (plus harness commits).
- Bench run 3 passed the installer suite S1–S19 with `cc2e300` and `1a9940b` applied (S8 hub init failed without
  `1a9940b`).
- `mise run check` passes on this stack (`db-xps-02`).
- Still owed: the suites on this exact Phase 4 tree, including `IT t3-access`, after the ProBook disk cleanup.
- Nit (accepted): if the hub is killed mid-request, its `.tmp*` result directory stays in `/var/lib/vegetableos`
  (root-only leftover node output); a startup sweep is a follow-up.

## Review rounds

Claude Opus (`claude -p "<OPUS template>" --model opus`), skills `code-review`, `security-review`.

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP4T10.round1.opus.txt) | NOT CLEAN (1 medium in #VOBP4T9's test, 2 nits) | this task's changes clean; the #VOBP4T9 capture control counted the wrong TCP port |
| Opus 2 | [`round2`](VOBP4T10.round2.opus.txt) | **CLEAN REVIEW** (this task and #VOBP4T9) | the control counts SYNs to guest port 22; record updated |

**Final verdict: CLEAN REVIEW** (Opus round 2).
