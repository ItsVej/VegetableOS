# Review record: #VOBP3T9 (make the node image work on real laptops)

- **Branch:** `vob/p3/t9-real-hardware`, stacked on #VOBP3T8 (`vob/p3/t8-largest-disk`, PR #29). The commit was kept
  local and amended until clean.
- **Reviewer:** Claude Opus (`claude -p "<OPUS template>" --model opus`, per the plan's `OPUS(#VOBP3T9; …)` line);
  skills: `code-review`, `security-review`; focus: package additions, console exposure of non-secret facts, agetty
  escaping, VMD honesty.
- **Implementation:** Claude Opus (the parent), directly, at the founder's request, because the first real install
  had stalled: the founder's `veg-xps-01` (hostname `veg-hub-01`) installed but never reached the LAN.
- **Why:** the first install on real hardware (2026-10-31) exposed three gaps no VM test covered. The image had no Wi-Fi
  stack or firmware, so a personalised Wi-Fi config could never connect. The console showed only a stock Fedora prompt
  with no status. With the firmware in "RAID On" the installer found no internal disk. The founder also asked for a
  "VegetableOS (based on Fedora Linux)" console banner with the SSH overview.

## What it does

- **Wi-Fi:** the image adds NetworkManager's Wi-Fi plugin, `wpa_supplicant`, `wireless-regdb` and Intel, Atheros,
  Realtek, MediaTek and Broadcom Wi-Fi firmware (Fedora's `linux-firmware` leaves these as weak dependencies), and
  `boot.sh` asserts them.
- **Console:** `/etc/issue` reads "VegetableOS (based on Fedora Linux 44)". A sandboxed `vegetableos-console.service`
  (every minute by timer and on NetworkManager changes) renders a reduced overview (`console.jsonc`: no boot-editor
  warning, image/update internals, shell, uptime, memory or disk usage) to `/run/vegetableos/console.issue`, linked
  from `/etc/issue.d/50-vegetableos.issue`, and repaints the prompt only when it changes. Both overviews gain a
  Network section (state, LAN address, Wi-Fi).
- **Units through first boot:** the preset keeps the console units and the snapshots timer enabled through
  `preset-all` (the snapshots timer from #VOBP3T8 had the same gap).
- **RAID-mode storage:** the live initramfs explicitly includes Intel `vmd`, and `boot.sh` checks the installed
  initramfs carries it. When disk selection fails while a non-VMD RAID-class controller is present, the installer tells
  the owner that older Intel RST NVMe remapping is unsupported by Linux and the firmware should use AHCI.

## Rounds

| Round | Raw output | Verdict | Main findings |
| --- | --- | --- | --- |
| Opus 1 | [`round1`](VOBP3T9.round1.opus.txt) | NOT CLEAN (1 high, 4 medium, 4 low) | agetty ignores `/run/issue.d` while `/etc/issue` exists, so the overview would never show; RAID hint too broad and wrong on VMD; console exposed operator-only lines; console units would not survive first-boot `preset-all` |
| Opus 2 | [`round2`](VOBP3T9.round2.opus.txt) | NOT CLEAN (1 medium, 3 low) | the console service re-ran the privileged facts probe every minute; no build check rendered the console view; the prompt cleared every minute |
| Opus 3 | [`round3`](VOBP3T9.round3.opus.txt) | NOT CLEAN (1 high, 4 low) | the console header still printed "Uptime", which the new check forbids, so the build would fail |
| Opus 4 | [`round4`](VOBP3T9.round4.opus.txt) | **CLEAN REVIEW** | none |

After the clean review the build's `bootc container lint` rejected a `/run/agetty.reload` FIFO left by the new check's
generator run; the check's cleanup now removes it (test-only change).

## Final evidence

- `mise run check` and `mise run deny` pass on the workstation.
- On the ProBook dev bench at `d98b982`: `cargo xtask image` passes every image check (Wi-Fi packages, `vmd.ko` in the
  initramfs, the console link and preset lines, `OVERVIEW-CONSOLE-PASS`) and `bootc container lint`; `cargo xtask iso`
  passes. ISO SHA-256 `be7219b4df046b0cb17508a559a898d40f89b7abdb9c1c73bad1568c7a082378`.
- `cargo xtask itest installer` passes all **21** scenarios on that ISO (NVMe probes and `thunderbolt_attached: false`
  recorded as in #VOBP3T8).
- **Real hardware, `veg-xps-01` (Dell XPS, hostname `veg-hub-01`), installed from that ISO with the largest-internal-SSD
  target:**
  - `firstboot: ok`; Wi-Fi associated (`Rechthoek`, Wi-Fi 6, 5 GHz); LAN `192.168.1.145`; the gateway, internet, DNS
    and HTTP reachable; owner SSH works.
  - The console shows the banner and the reduced overview (State, LAN address, Wi-Fi, Node role, `firstboot: ok`, VM
    pool).
  - `vegetableos-console.{service,timer}`, `vegetableos-snapshots.timer` and `vegetableos-facts.timer` are enabled and
    active after first boot.
  - SELinux enforcing; `ausearch -m avc -ts boot` finds no AVC denials.
  - Storage: Intel 300-series SATA controller (`8086:a353`, Coffee Lake) in AHCI with a Samsung PM981a NVMe. This
    generation's "RAID On" is RST NVMe remapping, which Linux cannot read, matching the installer hint.
  - The Thunderbolt bus shows only the host (`domain0`, `0-0`), and the largest-internal-SSD target chose the NVMe.

## Final verdict

**CLEAN REVIEW** (Opus round 4), with the build, installer and real-hardware evidence above.

## Follow-ups

- The hub's bootc image reference is the live medium (`/run/initramfs/live/veg/image:veg`); point it at a published
  image before the first `bootc upgrade` (the release workflow).
- Opus round 3's optional L2: test backslash doubling through the generator itself.
