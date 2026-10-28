# Owner upgrade and rollback drill

Do this on `veg-xps-01` with physical console access and a known working previous
entry. QEMU evidence is supplemental; the owner must record the hardware drill.
Automatic updates and automatic rollback are disabled. Systemd-boot has no boot
counting here. This console procedure does not add an API approval path; later
remote update operations require the owner's node-verified passkey.

1. **Owner — establish the starting state.** Save `date -u`, `hostname`,
   `lsblk -o NAME,MODEL,SERIAL,SIZE,MOUNTPOINTS`, `bootc status --json`,
   `bootctl status` and the ESP's `loader/loader.conf` in a non-secret drill log.
   Check key-only SSH, role `hub`, service health and the SSD's identity. Keep
   the previous image available and avoid unrelated workload changes.
2. **Owner — choose the approved image.** An installed generic ISO initially
   refers to the ISO's offline OCI path. It is not an upgrade source after the
   USB is removed. First use `bootc switch <APPROVED-REGISTRY/IMAGE:TAG-OR-DIGEST>`
   to set a real, approved image source, then reboot and verify it before this
   drill. Never invent a production image reference. No registry credential
   belongs in a guest or in the drill record.
3. **Owner — stage the upgrade.** Run `bootc upgrade`, inspect `bootc status`
   and `bootc status --json`. Record booted, staged and rollback digests. Confirm
   the expected staged image and check `editor no` in
   `$(bootctl --print-esp-path)/loader/loader.conf` **before rebooting**. Stop
   here on any mismatch. `bootc switch <APPROVED-IMAGE>` is the explicit-source
   alternative; document which command was used. Run `systemctl reboot`.
4. **Owner — verify the new boot.** Record `bootc status --json`,
   `bootctl status`, hostname, role, key SSH/Access SSH and hub health. Confirm
   the staged image became booted, the previous image is available for rollback,
   and the editor remains disabled. Compare the actual image/boot digest rather
   than relying on a version label.
5. **Owner — roll back and reboot.** Run `bootc rollback`, save `bootc status
   --json`, check `editor no` again and run `systemctl reboot`. After boot,
   verify the original image/boot digest, `bootc status --json` has no staged
   deployment, and repeat the hostname, role, disk and SSH health checks. Record
   `loader.conf` and confirm the previous boot entry remains selectable.

OS rollback selects a previous local OS deployment. It is **not a complete disk
snapshot**: persistent `/var`, root's home, application data and deployment-specific
`/etc` state need their own backup/recovery plan. Workspace restore, when available,
can cover only local disk state. Neither OS rollback nor workspace restore undoes
Git pushes, sent messages, external API effects, money spent or leaked secrets.
Handle those separately; never claim an external action was undone by rollback.

If the node does not boot, use the physical console to select the previous entry
in systemd-boot (hold Space during startup to reveal the menu). The installed
editor is disabled, so `e` cannot change kernel arguments. Select an existing
entry and record which one recovered. Do not reinstall or boot the generic
installer casually: it can erase a blank target automatically. If neither entry
works, use deliberate owner-controlled recovery media with the internal CachyOS
disk disconnected/disabled and recover the SSD or its backups. Secure Boot and
protection against a physically present attacker are not provided by `editor no`.

Create `reviews/p1/rollback-drill.md` **after the real owner drill**, with:

- Owner, UTC timestamps, hardware identities and external SSD serial; ISO hash.
- Exact commands, approved image source, booted/staged/rollback image digests and
  composefs boot digests at each stage; no credentials or tokens.
- Before/after `lsblk`, `bootctl status`, `loader.conf`, health and Access SSH checks.
- Full power-cycle and fallback `EFI/BOOT/BOOTX64.EFI` evidence; installed-menu `e`
  refusal; internal disk preservation evidence.
- Failures, recovery actions, observed limitations and a pass/fail verdict.

Until that record exists, the hardware evidence for #VOBP1T15 is pending the owner.
