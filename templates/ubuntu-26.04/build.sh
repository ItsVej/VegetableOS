#!/bin/bash
# Trusted image assembly, only inside a disposable privileged Docker namespace.
set -euo pipefail
[[ -f /.dockerenv && /work != / && -f /definition/downloads.json ]]
cd /work
loop=''
cleanup() {
    umount root/dev root/proc root/sys 2>/dev/null || :
    umount root 2>/dev/null || :
    [[ -z $loop ]] || losetup -d "$loop"
    rm -f root.raw
    chown -R "$OWNER" /work
}
trap cleanup EXIT
# Recheck all inputs inside the offline container before interpreting them.
python3 - <<'PY'
import hashlib,json,pathlib
import sys
sys.path.insert(0, '/definition')
from build import verify_hello_world
verify_hello_world(json.load(open('/definition/template.json')), pathlib.Path('/definition'))
for a in json.load(open('/definition/downloads.json'))['artifacts']:
 with open('/work/cache/'+a['name'],'rb') as f:
  assert hashlib.file_digest(f,'sha256').hexdigest()==a['sha256'], a['name']
PY
PYTHONPATH=/definition python3 - <<'BRAVE'
import json
from pathlib import Path
from brave import verify
verify(Path('/work/cache'), json.load(open('/definition/downloads.json')))
BRAVE
mkdir -p keyring
cd keyring
python3 - <<'KEYRING'
from pathlib import Path
with open('/work/cache/ubuntu-keyring.deb', 'rb') as stream:
    assert stream.read(8) == b'!<arch>\n'
    while header := stream.read(60):
        assert len(header) == 60 and header[58:] == b'`\n'
        size = int(header[48:58])
        data = stream.read(size)
        if size % 2:
            stream.read(1)
        if header[:16].rstrip(b' /') == b'data.tar.zst':
            Path('data.tar.zst').write_bytes(data)
            break
    else:
        raise ValueError('missing keyring payload')
KEYRING
# Fedora tar understands Ubuntu's zstd-compressed deb payload.
tar xf data.tar.zst ./usr/share/keyrings/ubuntu-cloudimage-keyring.gpg
gpgv --status-fd 1 --keyring /work/keyring/usr/share/keyrings/ubuntu-cloudimage-keyring.gpg /work/cache/SHA256SUMS.gpg /work/cache/SHA256SUMS > /work/signature.log
fingerprint=$(python3 -c 'import json;print(json.load(open("/definition/downloads.json"))["cloud_signer"])')
PYTHONPATH=/definition python3 - "$fingerprint" <<'SIGNER'
import sys
from pathlib import Path
from build import verify_cloud_signature
verify_cloud_signature(Path('/work/signature.log').read_text(), sys.argv[1])
SIGNER
expected=$(awk '$2 == "*ubuntu-26.04-server-cloudimg-amd64.img" {print $1}' /work/cache/SHA256SUMS)
[[ ${#expected} == 64 ]]
echo "$expected  /work/cache/ubuntu.img" | sha256sum -c -
cd /work
qemu-img convert -O raw cache/ubuntu.img root.raw
# The 26.04 cloud disk needs room for the CLI and language tiers. Its root
# partition is last on disk; grow only that partition, preserving firmware/UUIDs.
sfdisk --json root.raw > partitions-before.json
qemu-img resize -f raw root.raw 12G
sfdisk --relocate gpt-bak-std root.raw
printf ',+\n' | sfdisk --no-reread -N 1 root.raw
sfdisk --json root.raw > partitions-after.json
PYTHONPATH=/definition python3 - <<'PARTITIONS'
import json
from build import verify_root_growth
before = json.load(open('partitions-before.json'))
after = json.load(open('partitions-after.json'))
for label, table in [('BEFORE', before), ('AFTER', after)]:
    print(f'TEMPLATE-PARTITIONS-{label} ' + json.dumps(table), flush=True)
verify_root_growth(before, after)
print('TEMPLATE-PARTITIONS PASS: only partition 1 size grew; root ends last; disk and partition identities preserved', flush=True)
PARTITIONS
# Bound the loop to the partition, excluding the backup GPT during ext4 growth.
read -r offset length < <(sfdisk --json root.raw | python3 -c 'import json,sys; d=json.load(sys.stdin)["partitiontable"]; p=d["partitions"][0]; assert p["name"] == "cloudimg-rootfs"; print(p["start"]*d["sectorsize"],p["size"]*d["sectorsize"])')
loop=$(losetup --find --show --offset "$offset" --sizelimit "$length" root.raw)
rc=0
e2fsck -pf "$loop" || rc=$?
[[ $rc -le 1 ]]
resize2fs "$loop"
mkdir -p root
mount "$loop" root
mount -t proc proc root/proc
mount -t sysfs sysfs root/sys
mount --bind /dev root/dev
# Never start package services or generate host keys during offline installation.
printf '#!/bin/sh\nexit 101\n' > root/usr/sbin/policy-rc.d
chmod 755 root/usr/sbin/policy-rc.d
PYTHONPATH=/definition python3 - <<'PY'
import json
from pathlib import Path
from build import install_debs
install_debs(Path('/work/cache'), Path('/work/root'), json.load(open('/definition/downloads.json')))
PY
python3 /definition/install.py /work/root
mkdir -p root/usr/local/libexec
python3 - <<'CODEX'
import sys
from pathlib import Path
sys.path.insert(0, '/definition')
from runtimes import executable
import tarfile
executable(Path('/work/cache/codex-0.166.0-linux-x64.tgz'), 'codex', Path('/work/root/usr/local/libexec/codex'))
# Preserve every supplied licence/notice without installing unused voice libraries.
with tarfile.open('/work/cache/codex-0.166.0-linux-x64.tgz') as archive:
    for member in archive:
        name = Path(member.name)
        if member.isfile() and any(word in part.lower() for part in name.parts for word in ('license', 'licence', 'notice', 'copyright')):
            assert not name.is_absolute() and '..' not in name.parts
            dest = Path('/work/root/usr/share/doc/vegetableos/codex/npm') / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(archive.extractfile(member).read())
CODEX
install -D -m 644 /definition/assets/codex.NOTICE root/usr/share/doc/vegetableos/codex/NOTICE
install -D -m 644 /definition/assets/codex.LICENSE root/usr/share/doc/vegetableos/codex/LICENSE
install -D -m 644 /definition/codex.toml root/etc/vegetableos/codex.toml
install -D -m 755 /definition/codex-launch.py root/usr/local/bin/codex
python3 /definition/test_codex.py --binary /work/root/usr/local/libexec/codex
# All refresh paths stay disabled, even if the guest later gains proxy egress.
# Discover the complete installed family as well as masking known absent units.
updater_pattern=$(cat /definition/updater-pattern.txt)
chroot root systemctl list-unit-files --no-legend --no-pager > units.txt
mapfile -t updaters < <(awk -v pattern="$updater_pattern" '$1 ~ pattern {print $1}' units.txt)
[[ ${#updaters[@]} -gt 0 ]]
chroot root systemctl mask "${updaters[@]}" apt-daily.timer apt-daily-upgrade.timer motd-news.timer fwupd-refresh.timer
rm -f root/etc/apt/sources.list root/etc/apt/sources.list.d/*.list root/etc/apt/sources.list.d/*.sources
chroot root dpkg-query -W > packages.txt
chroot root systemctl list-unit-files --no-legend --no-pager > units.txt
awk -v pattern="$updater_pattern" '$1 ~ pattern {if ($2 != "masked") exit 1; print "UPDATER-MASKED " $1}' units.txt
# No package indexes, build inputs, SSH daemon, keys, account login or cloud agent credentials.
chroot root systemctl disable ssh.service ssh.socket 2>/dev/null || :
chroot root systemctl mask ssh.service ssh.socket
mkdir -p root/etc/systemd/system-generators
ln -s /dev/null root/etc/systemd/system-generators/systemd-ssh-generator
rm -f root/etc/ssh/ssh_host_* root/root/.bash_history root/var/lib/systemd/random-seed root/etc/ssl/private/*
rm -rf root/opt/template-debs root/var/lib/cloud/* root/var/log/* root/var/cache/apt/archives/* root/var/lib/apt/lists/* root/var/lib/ubuntu-advantage/private/*
rm -f root/usr/sbin/policy-rc.d root/etc/machine-id root/var/lib/dbus/machine-id
: > root/etc/machine-id
# Cloud-init never generates SSH host keys, and makes no metadata network probes.
cat > root/etc/cloud/cloud.cfg.d/99-vegetableos.cfg <<'CFG'
datasource_list: [None]
ssh_genkeytypes: []
ssh_deletekeys: true
disable_root: true
apt:
  preserve_sources_list: true
package_update: false
package_upgrade: false
CFG
mkdir -p root/etc/atuin
printf 'auto_sync = false\nupdate_check = false\n' > root/etc/atuin/config.toml
# Atuin normally uses XDG_CONFIG_HOME; put the same explicit opt-out in the workspace account.
chroot root useradd --create-home --no-log-init --shell /usr/bin/fish ubuntu
mkdir -p root/home/ubuntu/.config/atuin
cp root/etc/atuin/config.toml root/home/ubuntu/.config/atuin/config.toml
mkdir -p root/root/.config/atuin root/etc/skel/.config/atuin
cp root/etc/atuin/config.toml root/root/.config/atuin/config.toml
cp root/etc/atuin/config.toml root/etc/skel/.config/atuin/config.toml
chroot root chown -R ubuntu:ubuntu /home/ubuntu/.config
python3 /definition/runtimes.py /work/root
python3 /definition/infrastructure.py /work/root
python3 /definition/browser_media.py /work/root
# The host attaches only a custom block volume; formatting/mounting stays here.
install -D -m 755 /definition/workspace-volume.sh root/usr/local/libexec/veg-workspace-volume
install -D -m 644 /definition/veg-workspace-volume.service root/etc/systemd/system/veg-workspace-volume.service
# The unmounted path must never silently accept agent data on the root disk.
install -d -m 0555 -o root -g root root/workspace
mkdir -p 'root/etc/systemd/system/dev-disk-by\x2did-virtio\x2dincus_workspace.device.d'
printf '[Unit]\nJobRunningTimeoutSec=10s\n' > 'root/etc/systemd/system/dev-disk-by\x2did-virtio\x2dincus_workspace.device.d/timeout.conf'
chroot root systemctl enable veg-workspace-volume.service
(cd /work && sha256sum -c veg-guest.sha256)
install -m 755 /work/veg-guest root/usr/local/bin/veg-guest
install -D -m 644 /work/veg-guest-provenance.json root/usr/share/vegetableos/veg-guest-provenance.json
chroot root /usr/local/bin/veg-guest --version
chroot root btrfs --version
python3 - <<'BASE_PACKAGES'
import json, subprocess
base = next(a for a in json.load(open('/definition/downloads.json'))['artifacts'] if a['name'] == 'ubuntu.img')
for package, expected in base.get('packages', {}).items():
    actual = subprocess.check_output(['chroot', 'root', 'dpkg-query', '-W', '-f=${Version}', package], text=True)
    assert actual == expected, (package, actual, expected)
BASE_PACKAGES
mkdir -p root/usr/share/vegetableos
cp /definition/tools.json /definition/updater-pattern.txt /definition/THIRD_PARTY_NOTICES.md root/usr/share/vegetableos/
python3 /definition/agents-md.py /work/root /toolkit.md
chroot root chown -R ubuntu:ubuntu /home/ubuntu/.codex /home/ubuntu/.config/opencode /home/ubuntu/.mcp.json
umount root/dev root/proc root/sys
umount root
losetup -d "$loop"; loop=''
version=$(python3 -c 'import json;print(json.load(open("/definition/template.json"))["version"])')
epoch=$(python3 -c 'import json;print(json.load(open("/definition/template.json"))["source_date_epoch"])')
qemu-img convert -c -O qcow2 root.raw "ubuntu-26.04-$version.qcow2.partial"
mv "ubuntu-26.04-$version.qcow2.partial" "ubuntu-26.04-$version.qcow2"
mkdir -p metadata
cat > metadata/metadata.yaml <<META
architecture: x86_64
creation_date: $epoch
properties:
  os: Ubuntu
  release: resolute
  variant: vegetableos-toolkit
  version: "$version"
  description: "VegetableOS Ubuntu 26.04 agent toolkit $version"
META
tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner -C metadata -cJf "ubuntu-26.04-$version.metadata.tar.xz" metadata.yaml
