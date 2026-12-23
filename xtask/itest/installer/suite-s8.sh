#!/bin/bash
set -euo pipefail
cd /work
. /suite/credentials.sh
# Ephemeral test-only key, generated inside this container, never in the repo,
# never installed via ssh.authorized_keys.root (which could hide init defects).
keydir=$(mktemp -d /run/veg-s8.XXXXXX)
cleanup_s8() { if [[ -n ${qp:-} ]]; then kill "$qp" 2>/dev/null || :; wait "$qp" 2>/dev/null || :; fi; rm -rf "$keydir"; }
trap cleanup_s8 EXIT
ssh-keygen -q -t ed25519 -N '' -f "$keydir/owner"
ssh-keygen -q -t ed25519 -N '' -f "$keydir/owner-second"
cat "$keydir/owner.pub" "$keydir/owner-second.pub" > "$keydir/owners.pub"
cat /suite/hub-init.sh > "$keydir/drill.sh"
sed 's@/var/lib/veg-boot-drill@/var/lib/veg-hub-drill@g; s/S7-/S8-/g; /^  bootc switch /a\  s8_editor switched-before-reboot
/^  bootc rollback$/a\  s8_editor rollback-before-reboot
' /suite/drill.sh >> "$keydir/drill.sh"
DRILL_OWNER_KEY="$keydir/owners.pub" creds "$keydir/drill.sh"
cp s6.vars s8.vars
# Clear stale readiness markers before spawning QEMU (which opens logs later).
: > s8.drill.log
: > s8.serial.log
: > s8.ssh.log
# Restrict user networking: only the container's loopback-forwarded SSH port is
# reachable; guest cannot contact the LAN/Internet. No Docker port publication.
timeout --foreground 1500 qemu-system-x86_64 -accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -monitor none \
  -nic user,model=virtio-net-pci,restrict=on,hostfwd=tcp:127.0.0.1:2228-:22 \
  -serial file:s8.serial.log -serial file:s8.drill.log \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/ovmf/OVMF_CODE.fd -drive if=pflash,format=raw,file=s8.vars \
  -drive if=none,id=A,format=qcow2,file=s8a.qcow2 -device virtio-blk-pci,drive=A,serial=TARGET-A \
  -drive if=none,id=B,format=raw,readonly=on,file=image-b.ext4 -device virtio-blk-pci,drive=B,serial=IMGB \
  "${CREDS[@]}" & qp=$!
sshargs=(-p 2228 -o BatchMode=yes -o ConnectTimeout=3 -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile="$keydir/known_hosts")
for boot in 1 2 3; do
  ready=0
  for attempt in $(seq 1 300); do
    if [[ $(grep -c '^S8-SSH-READY' s8.drill.log 2>/dev/null || :) -ge $boot ]]; then ready=1; break; fi
    kill -0 "$qp" 2>/dev/null || break
    sleep 2
  done
  [[ $ready = 1 ]] || { tail -80 s8.drill.log; exit 1; }
  if ssh "${sshargs[@]}" -i "$keydir/owner" root@127.0.0.1 true; then echo "FAIL: root SSH accepted"; exit 1; fi
  ssh "${sshargs[@]}" -i "$keydir/owner" owner@127.0.0.1 'test "$(hostname)" = veg-hub-01 && echo S8-OWNER-KEY-PASS' | tee -a s8.ssh.log
  ssh "${sshargs[@]}" -i "$keydir/owner-second" owner@127.0.0.1 'echo S8-SECOND-OWNER-KEY-PASS' | tee -a s8.ssh.log
  # Offer no key, explicitly request each disabled method, and check the server
  # advertises only publickey; no password, token, or real secret is supplied.
  for method in password keyboard-interactive; do
    if ssh "${sshargs[@]}" -vv -o PubkeyAuthentication=no -o PreferredAuthentications="$method" owner@127.0.0.1 true >"$keydir/$method.log" 2>&1; then echo "FAIL: disabled SSH authentication unexpectedly succeeded"; exit 1; fi
    grep -q 'Authentications that can continue: publickey' "$keydir/$method.log"
    grep -q 'Permission denied (publickey)' "$keydir/$method.log"
    echo "S8-$method-REFUSED boot=$boot" | tee -a s8.ssh.log
  done
  # A different key must not authenticate, nor may any non-root user.
  ssh-keygen -q -t ed25519 -N '' -f "$keydir/other-$boot"
  if ssh "${sshargs[@]}" -i "$keydir/other-$boot" owner@127.0.0.1 true; then echo "FAIL: disabled SSH authentication unexpectedly succeeded"; exit 1; fi
  if ssh "${sshargs[@]}" -i "$keydir/owner" nobody@127.0.0.1 true; then echo "FAIL: disabled SSH authentication unexpectedly succeeded"; exit 1; fi
  echo "S8-OTHER-KEY-AND-USER-REFUSED boot=$boot" | tee -a s8.ssh.log
  # OpenSSH 10.6 turns an address away for a while after it asked for users it does not let in.
  sleep 30
  ssh "${sshargs[@]}" -i "$keydir/owner" owner@127.0.0.1 'test "$SHELL" = /usr/bin/fish; and test (id -u) -ne 0; and sudo -n touch /run/s8-ssh-pass; and echo S8-FISH-SUDO-PASS' | tee -a s8.ssh.log
done
wait "$qp"; qp=
python3 /suite/validate-s7.py s8
[[ $(grep -c '^S8-HUB-ASSERTIONS-PASS' s8.drill.log) = 3 ]]
[[ $(grep -c '^S8-IDEMPOTENCY-PASS' s8.drill.log) = 3 ]]
printf '%-34s %s\n' S8-hub-init PASS | tee -a results.txt
