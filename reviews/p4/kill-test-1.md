# Kill test 1: host tax (#VOBP4T7)

**Rule** (beta conclusion §7, kill test 1): if host enablement takes more than a third of the effort by week 4,
switch to Ubuntu 24.04 with autoinstall and a `.deb`.

**Tally taken 2026-11-01**, at the plan's week-4 checkpoint (Phase 4, before the owner plane is published), over
the 51 task commits from #VOBP1T1 through #VOBP4T6 on the merged history (including the #VOBP3T12 gate record).

## Result

| Effort proxy | Host enablement | Share |
| --- | ---: | ---: |
| Changed lines (product and test code) | 17,444 of 71,419 | **24.4%** |
| Task commits that are mostly host work | 16 of 51 | **31.4%** |
| Independent review rounds on those tasks | 76 of 200 | **38.0%** |

Two proxies are under one third, one only just. **Review rounds are over it.** By phase, host review rounds were
70% in Phase 1 (67 of 96), 0% in Phase 2 (0 of 32), 19% in Phase 3 (9 of 47) and 0% in Phase 4 (0 of 25): 9 of 104
since Phase 1. Host lines show the same shape: 59% in Phase 1, then 1.5%, 14.5% and 2%.

**Recommendation: continue with the Fedora bootc host.** The host tax was a week-1 cost that has fallen to a few
per cent, and the host has proved itself on real hardware (`veg-hub-01` installed from a personalised stick over
Wi-Fi with SELinux enforcing and no AVC denials, [`reviews/p3/VOBP3T9.md`](../p3/VOBP3T9.md); the ProBook bench
builds and boots the image for every integration suite). Switching would discard the generic and personalised
install media (decisions 34–41), the configurator and image-based rollback, and would still need a `.deb`, a
package repository and autoinstall media, which are new host work. The founder's sign-off must weigh the review-round
proxy, which exceeds the threshold.

## Method

The tally is reproducible on the merged history: `python3 scripts/kill-test-1.py VOBP4T6`. The script finds the
commit whose subject starts with `#VOBP4T6:`, so the command survives squash merges. The commit column below shows
the stacked PR heads at tally time; after merging, the same command resolves each task by subject. Every Opus
round's raw output is committed in its task's review record there, so no extra arguments are needed.

The first tally was taken on the pre-restack chain at `95e9c7b`, before #VOBP3T6 was stacked under Phase 4 and before
the raw outputs were committed (25.0% of lines, 32.7% of task commits, 39.6% of review rounds, with extra-round
arguments). The tag `kill-test-1-tally` on `origin` keeps `95e9c7b` reachable. The re-tally adds #VOBP3T6 and the #VOBP3T12 gate record
and changes each figure by under two points; the conclusion is the same.

- **Lines:** lines added plus removed per path (`git show --numstat`), excluding review records and raw review
  outputs, research, the plan, lockfiles, the generated OpenAPI spec and test fixtures.
- **Host enablement** (the script's `HOST` pattern): work that exists only because VegetableOS ships its own bootable
  host rather than a package on a stock distribution: the bootc image (`image/`), its publish workflow
  (`.github/workflows/image.yml`, `xtask` image and ISO code), the live ISO and installer (`crates/veg-install`, the
  installer suites), personalised and fleet install media (`crates/veg-cli/src/iso`, install config and media, the
  web configurator and its shared package), hub tunnel files in `deploy/cloudflared/`, and their docs. Workspaces,
  Incus, the broker, egress, the publisher, the hub API, the UI, Cloudflare setup and the dev VM count as product
  work, because an Ubuntu `.deb` would need them too.
- **Task commits:** a task is host work when more than half of its counted lines are. Review-record-only tasks
  (#VOBP1T22, #VOBP2T11) are included and classified the same way.
- **Review rounds:** every raw per-task review output under `reviews/` (`VOBP*.opus.txt`, `VOBP*.fable.txt`), plus
  the rounds named on the command line. Phase-gate, early-signoff and containment reviews are not attributed to a
  task and are not counted.
- Renames are counted as an add and a delete (`--no-renames`), so paths are classified correctly.

## Per task

| Task | Commit (stacked head at tally time) | Host lines | Other lines | Host-dominant | Review rounds |
| --- | --- | ---: | ---: | --- | ---: |
| #VOBP1T1 | `e7f3fab` | 0 | 90 |  | 1 |
| #VOBP1T2 | `d73aaee` | 0 | 799 |  | 1 |
| #VOBP1T3 | `a70dde4` | 0 | 138 |  | 1 |
| #VOBP1T4 | `cb7e615` | 0 | 154 |  | 1 |
| #VOBP1T5 | `d9338e9` | 0 | 184 |  | 1 |
| #VOBP1T6 | `e73306d` | 0 | 133 |  | 1 |
| #VOBP1T7 | `6ded273` | 183 | 14 | yes | 1 |
| #VOBP1T8 | `c325ed9` | 257 | 3 | yes | 4 |
| #VOBP1T9 | `0c5a635` | 1310 | 26 | yes | 5 |
| #VOBP1T10 | `a460f72` | 70 | 5 | yes | 12 |
| #VOBP1T11 | `e6a58e9` | 195 | 0 | yes | 4 |
| #VOBP1T12 | `577bcb8` | 404 | 0 | yes | 2 |
| #VOBP1T13 | `5ea9904` | 705 | 0 | yes | 3 |
| #VOBP1T14 | `2b291e3` | 739 | 819 |  | 4 |
| #VOBP1T15 | `8b66311` | 373 | 1200 |  | 2 |
| #VOBP1T16 | `2b84e62` | 2957 | 1177 | yes | 7 |
| #VOBP1T17 | `abf8104` | 2061 | 155 | yes | 5 |
| #VOBP1T18 | `830b530` | 420 | 5 | yes | 3 |
| #VOBP1T19 | `011bcf8` | 3385 | 459 | yes | 14 |
| #VOBP1T20 | `d19ab10` | 474 | 4555 |  | 17 |
| #VOBP1T21 | `4bcdc8b` | 986 | 152 | yes | 5 |
| #VOBP1T22 | `b813d12` | 9 | 6 | yes | 2 |
| #VOBP2T1 | `897d2d6` | 159 | 1044 |  | 2 |
| #VOBP2T2 | `79f9c7a` | 52 | 2378 |  | 4 |
| #VOBP2T3 | `03f6e97` | 0 | 1285 |  | 2 |
| #VOBP2T4 | `9676598` | 0 | 1640 |  | 2 |
| #VOBP2T5 | `2237ad9` | 0 | 3952 |  | 4 |
| #VOBP2T6 | `bcbb225` | 10 | 1327 |  | 2 |
| #VOBP2T7 | `d55c44c` | 0 | 2206 |  | 6 |
| #VOBP2T8 | `0c8fc97` | 51 | 1341 |  | 2 |
| #VOBP2T9 | `621bd33` | 0 | 940 |  | 2 |
| #VOBP2T10 | `a4972dd` | 0 | 1305 |  | 4 |
| #VOBP2T11 | `2e5e1e1` | 0 | 0 |  | 2 |
| #VOBP3T7 | `e7b14bc` | 0 | 726 |  | 2 |
| #VOBP3T8 | `36f0e19` | 1087 | 3 | yes | 3 |
| #VOBP3T9 | `50b22bd` | 355 | 0 | yes | 4 |
| #VOBP3T1 | `32f2425` | 0 | 1581 |  | 4 |
| #VOBP3T2 | `7438b07` | 55 | 3562 |  | 5 |
| #VOBP3T3 | `87ddde1` | 111 | 1312 |  | 7 |
| #VOBP3T4 | `1999f93` | 17 | 2341 |  | 5 |
| #VOBP3T5 | `5403818` | 59 | 2837 |  | 5 |
| #VOBP3T10 | `60a5803` | 698 | 169 | yes | 2 |
| #VOBP3T11 | `58d4c7c` | 4 | 85 |  | 2 |
| #VOBP3T6 | `8ed809c` | 1 | 1459 |  | 4 |
| #VOBP3T12 | `2fbd394` | 0 | 10 |  | 4 |
| #VOBP4T1 | `a5e8a5a` | 56 | 1134 |  | 3 |
| #VOBP4T2 | `df42c2b` | 4 | 2535 |  | 4 |
| #VOBP4T3 | `db2ddd0` | 0 | 2611 |  | 8 |
| #VOBP4T4 | `d082267` | 9 | 3022 |  | 3 |
| #VOBP4T5 | `99241d9` | 61 | 1718 |  | 5 |
| #VOBP4T6 | `490b414` | 127 | 1378 |  | 2 |

## Decision

- [x] **Founder sign-off (2026-11-01): continue with the Fedora bootc host.** Re-confirmed the same day with all
  three proxies in view, including the review-round share above one third (a first sign-off had been given before
  that proxy was reported). The re-confirmation was given at 36.6%; the corrected figure after Opus round 2 removed
  double-counted Phase 4 rounds is 39.6%, still over one third as the founder was told.
  On 2026-11-01 the founder was sent the corrected and re-tallied figures (39.6% on `95e9c7b`, 38.0% on the merged
  history). No switch to Ubuntu 24.04 with autoinstall and a `.deb`.
