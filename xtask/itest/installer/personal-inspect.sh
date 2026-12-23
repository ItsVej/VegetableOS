#!/bin/bash
# Assertions only: never initialise the hub or inject an authorised SSH key here.
set -euo pipefail
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
for attempt in $(seq 1 120); do
  if [[ ! -e /var/lib/vegetableos/firstboot.toml && -e /var/lib/vegetableos/firstboot-result ]]; then
    # Match the fleet inspector: transport cleanup precedes the final result.
    [[ $(systemctl show --property=ActiveState --value vegetableos-firstboot.service) != activating ]] && break
  fi
  sleep 1
done
[[ $(cat /var/lib/vegetableos/firstboot-result) == ok ]]
[[ ! -e /var/lib/vegetableos/firstboot.toml && ! -e /var/lib/vegetableos/firstboot.pending ]]
[[ $(hostname) == veg-fake-t18 && $(hostnamectl --static) == veg-fake-t18 ]]
[[ $(cat /etc/vegetableos/role) == hub ]]
# firstboot canonicalises keys by stripping comments; compare key material.
awk '{print $1, $2}' "$CREDENTIALS_DIRECTORY/owner-key" > /run/s9-owner.pub
[[ ! -e /var/roothome/.ssh/authorized_keys ]]
cmp /run/s9-owner.pub /var/home/owner/.ssh/authorized_keys
[[ $(stat -Lc '%a %u:%g' /var/home/owner/.ssh/authorized_keys) == "600 $(id -u owner):$(id -g owner)" ]]
[[ $(stat -Lc %a /var/home/owner/.ssh) == 700 ]]
id=00000000-0000-0000-0000-000000000000
for f in /etc/cloudflared/$id.json /etc/cloudflared/config.yml /etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection; do
  [[ $(stat -Lc '%a %u:%g' "$f") == '600 0:0' ]]
  matchpathcon -V "$f"
done
# Check destinations contain exactly the fake patterns, without printing them.
sed -n '1p' "$CREDENTIALS_DIRECTORY/fixture-secrets" > /run/s9-wifi-pattern
sed -n '2p' "$CREDENTIALS_DIRECTORY/fixture-secrets" > /run/s9-tunnel-pattern
grep -Fq -f /run/s9-wifi-pattern /etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection
jq -r .TunnelSecret /etc/cloudflared/$id.json | grep -Fxq -f /run/s9-tunnel-pattern
sed -e '/# BEGIN MCP/,/# END MCP/d' -e '/# BEGIN OWNER/,/# END OWNER/d' -e "s/{{TUNNEL_ID}}/$id/g" -e 's/{{SSH_HOSTNAME}}/fake-t18.example.invalid/g' \
  -e 's/{{ACCESS_TEAM}}/fake-t18-team/g' -e 's/{{ACCESS_AUD}}/0000000000000000000000000000000000000000000000000000000000000000/g' \
  /usr/share/vegetableos/cloudflared-fleet.yml > /run/s9-expected.yml
cmp /run/s9-expected.yml /etc/cloudflared/config.yml
grep -A 7 'originRequest:' /etc/cloudflared/config.yml
cmp /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED
[[ $(systemctl is-enabled vegetableos-cloudflared.service) == enabled ]]
grep -qx 'Access verified; tunnel enabled' /var/lib/vegetableos/tunnel-result
veg-node check-tunnel-credentials "$id"
echo 'S9-TUNNEL-PROOF: verified bytes; enabled'
for attempt in $(seq 1 60); do systemctl is-active --quiet sshd.service && break; sleep 1; done
systemctl is-active --quiet sshd.service
sshd -t
sshd -T > /run/s9-sshd.txt
grep -qix 'passwordauthentication no' /run/s9-sshd.txt
grep -qix 'kbdinteractiveauthentication no' /run/s9-sshd.txt
systemctl start vegetableos-facts.service
jq -e '.node_role == "hub" and .firstboot == "ok" and .tunnel_access == "acknowledged"' /run/vegetableos/facts.json
/usr/libexec/vegetableos-overview-facts tunnel
fastfetch --config /usr/share/vegetableos/fastfetch/config.jsonc --logo none > /run/s9-overview.txt
cat /run/s9-overview.txt
grep -Fq 'tunnel' /run/s9-overview.txt
echo 'S9-FIRSTBOOT-PROOF: veg-fake-t18; hub; firstboot: ok'
echo S9-SSH-READY
for attempt in $(seq 1 120); do [[ -e /run/s9-ssh-pass ]] && break; sleep 1; done
[[ -e /run/s9-ssh-pass ]]
# The immutable deployment is the mounted composefs root. Scan it separately
# from mutable /etc and /var, where firstboot intentionally puts credentials.
findmnt -rn -o TARGET,FSTYPE
bootc status --json | jq -e '.status.booted.composefs != null'
journalctl --sync
journalctl --no-pager -a -o export > /run/s11-journal.txt
scan() {
  local name=$1; shift
  # grep exit 2 is an error, never evidence of absence. Do not hide stderr.
  set +e
  # Scan regular image files, without following dangling package links or
  # symlinks from the immutable image into mutable credential destinations.
  grep -r -a -F -l -f "$CREDENTIALS_DIRECTORY/fixture-secrets" "$@"
  local rc=$?
  set -e
  [[ $rc = 1 ]] || { echo "S11-$name-SECRET-SCAN-FAIL rc=$rc"; exit 1; }
  echo "S11-$name-SECRET-SCAN-PASS"
}
scan JOURNAL /run/s11-journal.txt
scan VAR-LOG /var/log
# The kernel refuses the first open of a composefs file over 2 GiB after a boot: overlayfs
# loads its verity data without O_LARGEFILE. Every later open works, so do the first one here.
find /usr -xdev -type f -size +2G -exec sh -c 'for file; do head -c 1 "$file" >/dev/null 2>&1 || :; done' _ {} +
# /usr is the actual booted immutable image; /sysroot/composefs holds the
# stored image objects and metadata (no mutable firstboot credential files).
scan IMAGE /usr /sysroot/composefs
# Follow only starting-point links (Fedora's /root -> /var/roothome), never
# nested links or other filesystems. Keep scan output outside all scan roots.
# Batch grep calls accept only exit 1; find also fails on traversal/read errors.
esp=$(bootctl --print-esp-path)
[[ -n $esp && -d $esp ]]
find -H /etc /var /root "$esp" -xdev -type f \
  ! -name "$id.json" ! -name vegetableos-wifi.nmconnection \
  -exec bash -c '
    patterns=$1; shift
    if grep -a -F -l -f "$patterns" "$@"; then exit 1; else rc=$?; fi
    [[ $rc = 1 ]]
  ' _ "$CREDENTIALS_DIRECTORY/fixture-secrets" {} + > /run/s11-mutable-scan.txt
echo "S11-MUTABLE-SECRET-SCAN-PASS: /etc /var /root $esp"
cat /run/s11-journal.txt
# Observe enabled fleet units and catch hub activation.path retrigger failures.
systemctl --failed --no-pager
systemctl status vegetableos-activation.path --no-pager
for unit in vegetableos-adoption.service vegetableos-adoption-config.service vegetableos-adoption-config.timer vegetableos-activation.service vegetableos-activation.path vegetableos-fleet-agent.service; do
  [[ $(systemctl is-enabled "$unit") == enabled ]]
  [[ $(systemctl show -p ActiveState --value "$unit") != failed ]]
done
echo INSTALLER-FLEET-UNITS-PASS
echo S9-HUB-ASSERTIONS-PASS
systemctl poweroff
