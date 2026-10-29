# Review record: #VOBP1T6 (bootstrap remediation, round 4)

- **Delivery:** directly on `master`. The commit was kept local until this review passed, then this record was added and pushed.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`
- **Raw output:** [`VOBP1T6.opus.txt`](VOBP1T6.opus.txt)
- **Evidence:** Opus ran `mise run check` at `c3e69cc` and it passed: links ok (32 tracked files), 6 of 6 script tests,
  12 licence expressions, and cargo-deny ok. The probe confirmed parity with the index.

## Verdict: CLEAN REVIEW

Round-4 L1 (true parity with the committed index), L2 (link forms and tests) and both nits are resolved.

## Deferred non-blocking nits (tracked for the Phase 1 gate, now #VOBP1T22; it was #VOBP1T12, then #VOBP1T16 and #VOBP1T21 before later renumbering)

1. A link to the repository root (`.`) is falsely flagged. It fails loud, not silent.
2. An intent-to-add entry (`git add -N`) passes the gate but is not committed. This is niche.
3. Non-ASCII tracked paths would crash the gate (it fails loud). The fix is `ls-files -z`.
4. The gate's resolution logic has no unit test of its own; the parser is tested.
5. Parser edge cases that fail loud: malformed `%` escapes, fence closers with an info string, and fences inside blockquotes.

None of these can make the gate pass when it should fail on today's tree, except nit 2, which needs a manual `git add -N`.
