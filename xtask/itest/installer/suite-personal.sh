#!/bin/bash
set -Eeuo pipefail
cd /work
. /suite/credentials.sh
qp=
cleanup_personal() {
  if [[ -n $qp ]]; then kill "$qp" 2>/dev/null || :; wait "$qp" 2>/dev/null || :; fi
}
trap cleanup_personal EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
ovmf=/usr/share/edk2/ovmf
res() { printf '%-34s %s\n' "$1" "$2" | tee -a results.txt; }
scenario=S9-personalised-hub-rule-install
trap 'rc=$?; res "$scenario" FAIL; exit "$rc"' ERR
# Positive control for the exact range later checked for zeroing. Require the
# full fixture config and both stored secrets in the personalised ISO first
# (the third scan pattern is the tunnel secret's derived decoded form).
python3 - <<'PY' | tee s11-config-present-proof.txt
from pathlib import Path
start, size = map(int, Path('s9-config-extent.txt').read_text().split())
with Path('s9-personal.iso').open('rb') as iso:
    iso.seek(start * 512)
    b = iso.read(size * 512)
patterns = Path('s9-secrets.txt').read_bytes().splitlines()
assert len(b) == size * 512 and Path('s9-config.toml').read_bytes() in b
assert len(patterns) == 3 and all(pattern and pattern in b for pattern in patterns[:2])
print(f'S11-POSITIVE-CONTROL: offset={start*512} size={len(b)} fixture present; 2 stored secret patterns present')
PY
# Fresh private data on BOTH disks, with a GPT and nonzero payload. qemu-img
# compare checks the complete guest-visible byte stream, including holes.
data() {
  truncate -s 80G "$1.raw"
  printf 'label: gpt\n,1G\n,\n' | sfdisk -q "$1.raw"
  dd if=/dev/urandom of="$1.raw" bs=1M count=8 seek=1100 conv=notrunc status=none
  qemu-img convert -O qcow2 "$1.raw" "$1.qcow2"
  rm "$1.raw"
}
data s9-target; data s9-other
cp --sparse=always s9-target.qcow2 s9-before.qcow2
cp --sparse=always s9-other.qcow2 s9-other-before.qcow2
target=(-drive if=none,id=A,format=qcow2,file=s9-target.qcow2 -device ide-hd,drive=A,bus=ide.0,serial=FAKE-T18-TARGET)
other=(-drive if=none,id=B,format=qcow2,file=s9-other.qcow2 -device virtio-blk-pci,drive=B,serial=FAKE-T18-OTHER)
base=(-accel kvm -machine q35 -cpu host -m 6144 -smp 4 -display none -no-reboot -drive if=pflash,format=raw,readonly=on,file="$ovmf/OVMF_CODE.fd")
cp --reflink=auto --sparse=always s9-personal.iso s9-stick.img
# A larger writable USB stick also proves that the GPT backup need not be at
# the physical device's end. No keyboard input or SMBIOS credentials at install.
truncate -s +1G s9-stick.img
cp "$ovmf/OVMF_VARS.fd" s9.vars
timeout --foreground -k 30 1200 qemu-system-x86_64 "${base[@]}" -monitor none -nic none \
  -serial file:s9-install.serial.log -drive if=pflash,format=raw,file=s9.vars \
  -device qemu-xhci -drive if=none,id=U,format=raw,file=s9-stick.img -device usb-storage,drive=U,bootindex=0 \
  "${target[@]}" "${other[@]}"
grep -Fq 'config: unique bus/size/model rule with wipe = true' s9-install.serial.log
grep -q 'installation complete' s9-install.serial.log
grep -q 'VEGCONFIG zeroed and readback verified' s9-install.serial.log
qemu-img compare -q s9-other-before.qcow2 s9-other.qcow2
echo S9-OTHER-DATA-DISK-BYTE-IDENTICAL | tee s9-proofs.txt
if qemu-img compare -q s9-before.qcow2 s9-target.qcow2; then changed=0; else changed=$?; fi
[[ $changed = 1 ]]
echo S9-TARGET-DATA-DISK-REPLACED | tee -a s9-proofs.txt
DRILL_OWNER_KEY=/work/s9-owner.pub DRILL_SECRETS=/work/s9-secrets.txt creds /suite/personal-inspect.sh
# Only SSH to container-loopback forwarding; guest cannot contact the network.
rm -f s9-known-hosts
: > s9-boot.serial.log; : > s9.drill.log; : > s9.ssh.log
timeout --foreground -k 30 600 qemu-system-x86_64 "${base[@]}" -monitor none \
  -nic user,model=virtio-net-pci,restrict=on,hostfwd=tcp:127.0.0.1:2229-:22 \
  -serial file:s9-boot.serial.log -serial file:s9.drill.log -drive if=pflash,format=raw,file=s9.vars \
  "${CREDS[@]}" "${target[@]}" & qp=$!
ready=0
for attempt in $(seq 1 240); do
  if grep -q '^S9-SSH-READY' s9.drill.log; then ready=1; break; fi
  kill -0 "$qp" 2>/dev/null || break
  sleep 1
done
[[ $ready = 1 ]] || { tail -80 s9.drill.log; false; }
sshargs=(-p 2229 -o BatchMode=yes -o ConnectTimeout=3 -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile=/work/s9-known-hosts)
if ssh "${sshargs[@]}" -i s9-owner root@127.0.0.1 true; then echo "FAIL: root SSH accepted"; exit 1; fi
ssh "${sshargs[@]}" -i s9-owner owner@127.0.0.1 'test "$(hostname)" = veg-fake-t18 && echo S9-OWNER-KEY-ACCEPTED' | tee -a s9.ssh.log
for method in password keyboard-interactive; do
  if ssh "${sshargs[@]}" -vv -o PubkeyAuthentication=no -o PreferredAuthentications="$method" owner@127.0.0.1 true >"s9-$method.ssh.log" 2>&1; then false; fi
  grep -q 'Authentications that can continue: publickey' "s9-$method.ssh.log"
  grep -q 'Permission denied (publickey)' "s9-$method.ssh.log"
  echo "S9-$method-REFUSED" | tee -a s9.ssh.log
done
ssh "${sshargs[@]}" -i s9-owner owner@127.0.0.1 'sudo touch /run/s9-ssh-pass'
wait "$qp"; qp=
grep -q '^S9-HUB-ASSERTIONS-PASS' s9.drill.log
grep -q 'firstboot: ok' s9-boot.serial.log
res S9-personalised-hub-rule-install PASS

# S10: all abort boots use the same pristine personal ISO copy. No installed
# boot is needed. Capture the real VGA screen during the visible abort window.
scenario=S10-rule-aborts-without-writes
data s10-a; data s10-b
cp --sparse=always s10-a.qcow2 s10-a-before.qcow2
cp --sparse=always s10-b.qcow2 s10-b-before.qcow2
cp --reflink=auto --sparse=always s9-personal.iso s10-stick.img
read -r start size < s9-config-extent.txt
abort_boot() {
  local name=$1 reason=$2
  cp "$ovmf/OVMF_VARS.fd" "$name.vars"
  rm -f "$name.mon" "$name-screen.ppm"
  : > "$name.serial.log"
  timeout --foreground -k 30 300 qemu-system-x86_64 "${base[@]}" -nic none \
    -monitor unix:/work/"$name.mon",server,nowait -serial file:"$name.serial.log" \
    -drive if=pflash,format=raw,file="$name.vars" \
    -kernel /work/pxe/vmlinuz -initrd /work/pxe/initrd.img \
    -append 'root=live:CDLABEL=VEGOS-LIVE rd.live.image veg.install systemd.wants=veg-install.service console=tty0 console=ttyS0,115200 veg.abort_wait=15' \
    -device qemu-xhci -drive if=none,id=U,format=raw,file=s10-stick.img -device usb-storage,drive=U \
    -drive if=none,id=A,format=qcow2,file=s10-a.qcow2 -device ide-hd,drive=A,bus=ide.0,serial=FAKE-T18-A \
    -drive if=none,id=B,format=qcow2,file=s10-b.qcow2 -device ide-hd,drive=B,bus=ide.1,serial=FAKE-T18-B & qp=$!
  local visible=0
  for attempt in $(seq 1 240); do
    if grep -Fq "$reason" "$name.serial.log"; then visible=1; break; fi
    kill -0 "$qp" 2>/dev/null || break
    sleep 1
  done
  [[ $visible = 1 ]]
  sleep 2
  python3 - "$name" <<'PY'
import socket, sys, time
name = sys.argv[1]
with socket.socket(socket.AF_UNIX) as s:
    s.settimeout(5)
    s.connect(f'/work/{name}.mon')
    s.recv(4096)
    s.sendall(f'screendump /work/{name}-screen.ppm\n'.encode())
    time.sleep(1)
    s.recv(4096)
PY
  wait "$qp"; qp=
  [[ -s $name-screen.ppm ]]
  grep -Fq 'installation aborted:' "$name.serial.log"
  grep -Fq 'Nothing was written.' "$name.serial.log"
  grep -Fq 'What to do: ' "$name.serial.log"
  if grep -q 'Chosen disk\|installation complete' "$name.serial.log"; then false; fi
  qemu-img compare -q s10-a-before.qcow2 s10-a.qcow2
  qemu-img compare -q s10-b-before.qcow2 s10-b.qcow2
  echo "S10-$name: visible abort; both data disks byte-identical" | tee -a s10-proofs.txt
}
: > s10-proofs.txt
abort_boot s10-ambiguous 'found 2 disks where only one may match'
grep -q 'bus/size/model rule' s10-ambiguous.serial.log
grep -q 'invalid vegos.toml syntax or schema' s10-cli.log
[[ ! -e s10-refused.iso ]]
echo 'S10-CLI: missing wipe consent refused; no output ISO' | tee -a s10-proofs.txt
# Bypass CLI validation ONLY here, copying shared veg-common FAT writer bytes.
dd if=s10-no-wipe.fat of=s10-stick.img bs=512 seek="$start" count="$size" conv=notrunc,fsync status=none
abort_boot s10-no-wipe 'invalid vegos.toml syntax or schema'
dd if=s10-usb.fat of=s10-stick.img bs=512 seek="$start" count="$size" conv=notrunc,fsync status=none
abort_boot s10-usb 'disk rules require an internal disk'
res S10-rule-aborts-without-writes PASS

# S11: the VM is off. O_DIRECT reads the host-backed USB file, bypassing the
# host page cache, so this is independent of the installer's own wipe readback.
scenario=S11-config-wiped-no-secret-leaks
python3 - <<'PY' | tee s11-zero-proof.txt
from pathlib import Path
import subprocess
start, size = map(int, Path('s9-config-extent.txt').read_text().split())
assert size * 512 == 16 * 1024 * 1024
b = subprocess.check_output(['dd', 'if=s9-stick.img', 'iflag=direct', 'bs=512', f'skip={start}', f'count={size}', 'status=none'])
assert len(b) == size * 512 and not any(b)
print(f'S11-ZERO-PROOF: O_DIRECT offset={start*512} size={len(b)} nonzero_bytes=0')
PY
for proof in JOURNAL VAR-LOG IMAGE MUTABLE; do grep -q "^S11-$proof-SECRET-SCAN-PASS" s9.drill.log; done
if grep -a -F -l -f s9-secrets.txt /work/*.serial.log /work/*.drill.log /work/*.ssh.log /work/s10-cli.log; then rc=0; else rc=$?; fi
[[ $rc = 1 ]]
echo S11-ALL-SERIAL-LOGS-SECRET-SCAN-PASS | tee s11-log-proof.txt
res S11-config-wiped-no-secret-leaks PASS
