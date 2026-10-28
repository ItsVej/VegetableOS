# Review record: #VOBP1T13 (SSH overview with the Vej logo, operator kit)

- **Branch:** `vob/p1/t13-ssh-overview`, stacked on #VOBP1T12 (PR #6). The commit was kept local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`); skills: `code-review`, `security-review`, `ui-ux-pro-max`.
- **Implementation:** GPT-6.1 Sol (high reasoning) on the ProBook dev bench, in `~/Projects/_agent-work/vegetableos/VOBP1T13`,
  barred from contacting other hosts (its logs show none). Opus ran locally against the same trees.
- **Logo source:** the Vej "Open Pod" small mark from the owner's Vej repository (`LodeKennes/Vej` at `6e9e3c3`,
  `assets/brand/mark-small.svg`, Apache-2.0), recoloured to the brand's dark-background pod colour `#7CBE8E`.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| 1 | [`VOBP1T13.round1.opus.txt`](VOBP1T13.round1.opus.txt) | NOT CLEAN (medium) | overview repeated in tmux panes and nested shells; red `Disk (/) 100%` for the composefs root; board/machine missing; "last image update" was the build time; plus 10 Lows (digest width, uncoloured keys, hostname, hard-coded version, service hardening, logo legibility and reproducibility, brand licence link) |
| 2 | [`VOBP1T13.round2.opus.txt`](VOBP1T13.round2.opus.txt) | NOT CLEAN (low) | plan Changed list and "Image built" deviation; exact render-tool pins would break builds; failed probes shown as a definite "none" |
| 3 | [`VOBP1T13.round3.opus.txt`](VOBP1T13.round3.opus.txt) | **CLEAN REVIEW** | evidence wording on capabilities (handled below); two optional nits |

Beyond the review, the parent rendered the first real capture and asked for a legible logo (the first render was a
dithered, anti-aliased smear) and consistent key colouring; both landed in round 1's remediation.

## Final evidence

ProBook `lk-db-probook-01` (hostname `db-probook-01`), commit `5d1a357`, whose tree (`4689ce60…`) is identical to the
reviewed commit's. QEMU/KVM in Docker, q35, 4 vCPUs, 6 GiB, UEFI, systemd-boot, composefs. SSH tests used QEMU user
networking inside the container and a test-only key provisioned through the `ssh.authorized_keys.root` systemd
credential; the private key never entered the guest or the checkout.

- `mise run check`, `cargo xtask image` (including `overview.sh` before and after rechunk) and `cargo xtask iso` pass.
- ISO: 2,068,975,616 bytes (#VOBP1T12: 2,031,865,856), sha256 `bec1fe8191d0965b9bbc852472058078b02705873f8a3273beb69e615f2ae4d7`.
  The operator kit alone adds 89,446,959 image bytes (measured on the #VOBP1T12 image with only the kit added).
- Gating: `ssh host true` prints 0 bytes; `ssh host 'echo ok'` prints exactly `6f 6b 0a`; scp round-trips byte-identical;
  interactive bash and fish show the overview once; `~/.hushlogin`, non-TTY sessions, nested `bash`/`fish` and new tmux
  windows stay quiet.
- Overview cost: 15–19 ms per warm render (fastfetch process only, not SSH or shell startup).
- `vegetableos-facts.service`: `systemd-analyze security` exposure 6.7 → 2.6; `/run/vegetableos/facts.json` is 0644,
  allow-listed and non-secret; failed `bootc`/`lvs` probes display `unknown`.
- QEMU suite: S1–S7 PASS at round 1's tree; S6 and S7 (with facts checks) PASS again at the final tree. S1–S5 were not
  rerun after round 2 because no installer path changed (`git diff --stat` in the evidence).
- File capabilities: in the final S6 run `rpm -Va` exited 1 and the capability capture was empty, so this run neither
  confirms nor rules out the #VOBP1T12 capability gap. It stays with #VOBP1T14, unverified here.

Final capture (plain text): [`VOBP1T13-overview.txt`](VOBP1T13-overview.txt).

## Final verdict

**CLEAN REVIEW** (round 3).

## Follow-ups

- **#VOBP1T14:** the file-capability gap (above).
- **#VOBP1T15:** set the node hostname; the overview's title currently shows the default `fedora`.
- **Optional (round 3 nits):** gate the version fallback on `bootc_ok`, so a failed bootc probe does not show Fedora's
  `VERSION_ID` as the VegetableOS version; treat a probe that exits 0 with non-JSON output as failed rather than keeping
  the previous cache.
- **Adoption:** installed nodes record the live ISO path as their bootc image reference, so `bootc upgrade` has no source
  until adoption switches them (documented since #VOBP1T9).
- **Facts freshness:** staged updates appear within 5 minutes (timer); a `.path` unit could make it immediate.
