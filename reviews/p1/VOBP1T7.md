# Review record: #VOBP1T7 (PR #1, bootc image)

- **PR:** https://github.com/ItsVej/VegetableOS/pull/1, branch `vob/p1/t7-bootc-image`, commit `655e1ad`
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`
- **Raw output:** [`VOBP1T7.opus.txt`](VOBP1T7.opus.txt)
- **Evidence (ProBook dev bench):** `mise run check` passed. `cargo xtask image` built the image, and
  `bootc container lint --fatal-warnings` reported 14 checks passed with no warnings.

## Verdict: NOT CLEAN

The commit is pushed, so the fixes land in the stacked remediation PR **#VOBP1T8**:

| Finding | Resolution in #VOBP1T8 |
| --- | --- |
| H1: the bootc auto-update timer was probably enabled | Timer and service masked. `image/checks/units.sh` asserts it during the build, and the full enabled set must equal `image/checks/enabled-units.txt` |
| H2: dispatch could publish from any branch | The job runs only for `refs/heads/master` and `refs/tags/v*`. A tag ruleset is the real control (#VOBP7T3) |
| M1: cloudflared repo trust fetched at build time | Repo file and key are committed, and the key fingerprint and sha256 are documented. The repo is limited by `includepkgs=cloudflared` and removed after install |
| L1: no `.dockerignore` | Added. The build context is limited to `image/` |
| L2: xtask depends on the working directory | Docker runs from the workspace root |
| L3: smokescreen pin unverified | Verified as the upstream `master` tip (GitHub compare `identical`) and documented |
| L4: `/run` cleanup ignored errors | Narrowed `find` cleanup that keeps only the build's resolv mount and the container marker |
| L5: thin test | `parse_tag` extracted, with tests for the default tag, a valid tag and rejected forms |

Final verdict: **resolved.** Every finding is fixed in #VOBP1T8, which reached `CLEAN REVIEW` in round 4 ([`VOBP1T8.md`](VOBP1T8.md)).
