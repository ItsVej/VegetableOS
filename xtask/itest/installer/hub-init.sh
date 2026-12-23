# Prepended to drill.sh by suite-s8.sh; runs on each of its three boots.
set -euxo pipefail
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
id=11111111-1111-4111-8111-111111111111
team=veg-test
aud=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
key=$CREDENTIALS_DIRECTORY/owner-key
init=(veg-node init --hub --owner-ssh-key "$key" --owner-ssh-key "$key" --tunnel-id "$id" --ssh-hostname ssh.example.invalid --access-team "$team" --access-aud "$aud")
s8_editor() {
  local esp
  esp=$(bootctl --print-esp-path)
  echo "S8-LOADER-$1-BEGIN"
  cat "$esp/loader/loader.conf"
  echo S8-LOADER-END
  grep -qx 'editor no' "$esp/loader/loader.conf"
}
if [[ ! -e /var/lib/veg-hub-drill ]]; then
  # Invalid input and dry-run must not create the role or config.
  if veg-node init --hub --owner-ssh-key "$key" --tunnel-id "$id"; then echo "FAIL: incomplete tunnel accepted"; exit 1; fi
  if runuser -u nobody -- "${init[@]}" --dry-run; then echo "FAIL: nonroot dry-run accepted"; exit 1; fi
  if runuser -u nobody -- "${init[@]}"; then echo "FAIL: nonroot init accepted"; exit 1; fi
  dry_proof() {
    sha256sum /etc/ssh/sshd_config "$(bootctl --print-esp-path)/loader/loader.conf"
    if [[ -e /etc/hostname ]]; then sha256sum /etc/hostname; else echo hostname-absent; fi
  }
  dry_proof > /run/s8-dry-before
  "${init[@]}" --dry-run | tee /run/s8-dry-run.txt
  grep -q 'would write' /run/s8-dry-run.txt
  dry_proof > /run/s8-dry-after
  cmp /run/s8-dry-before /run/s8-dry-after
  if test -e /etc/vegetableos/role; then echo "FAIL: unexpected path /etc/vegetableos/role"; exit 1; fi
  if test -e /etc/cloudflared/config.yml; then echo "FAIL: unexpected path /etc/cloudflared/config.yml"; exit 1; fi
  # Fedora's service environment must not change the daemon's validated config.
  printf 'OPTIONS="-o AuthorizedKeysFile=/var/home/owner/.ssh/other_keys"\n' > /etc/sysconfig/sshd
  "${init[@]}" | tee /run/s8-first-init.txt
  if grep -q 'would write' /run/s8-first-init.txt; then echo 'FAIL: real init printed dry-run plans'; exit 1; fi
  test "$(grep -c '^write /etc/hostname mode' /run/s8-first-init.txt)" = 1
  echo S8-SINGLE-HOSTNAME-WRITE-PASS
  # Generic installs exercise the explicit legacy-hub migration path.
  veg-node owner-user owner
  veg-node owner-user owner
  echo S8-OWNER-MIGRATION-PASS
fi
test "$(hostname)" = veg-hub-01
test "$(hostnamectl --static)" = veg-hub-01
test "$(cat /etc/vegetableos/role)" = hub
test ! -e /var/roothome/.ssh/authorized_keys
test "$(stat -Lc %a /var/home/owner/.ssh/authorized_keys)" = 600
test "$(wc -l < /var/home/owner/.ssh/authorized_keys)" = 2
echo S8-MULTI-KEY-DEDUP-PASS
test "$(stat -Lc %a /var/home/owner/.ssh)" = 700
matchpathcon -V /var/home/owner/.ssh /var/home/owner/.ssh/authorized_keys
sshd -t
systemctl show --property=ExecStart sshd.service
sshd -T | grep -iE '^(passwordauthentication|kbdinteractiveauthentication|permitrootlogin|authenticationmethods|authorizedkeysfile|authorizedkeyscommand|trustedusercakeys|allowusers|disableforwarding|allowtcpforwarding|allowagentforwarding|x11forwarding|permittunnel) ' > /run/s8-sshd.txt
cat /run/s8-sshd.txt
systemctl start vegetableos-facts.service
jq -e '.node_role == "hub" and .esp_editor == "no"' /run/vegetableos/facts.json
# Render the overview's actual fastfetch config, not just its facts source.
fastfetch --config /usr/share/vegetableos/fastfetch/config.jsonc --logo none > /run/s8-overview.txt
cat /run/s8-overview.txt
grep -q hub /run/s8-overview.txt
sed -e '/# BEGIN MCP/,/# END MCP/d' -e '/# BEGIN OWNER/,/# END OWNER/d' -e "s/{{TUNNEL_ID}}/$id/g" -e 's/{{SSH_HOSTNAME}}/ssh.example.invalid/g' -e "s/{{ACCESS_TEAM}}/$team/g" -e "s/{{ACCESS_AUD}}/$aud/g" /usr/share/vegetableos/cloudflared-fleet.yml > /run/s8-expected.yml
cmp /run/s8-expected.yml /etc/cloudflared/config.yml
cat /etc/cloudflared/config.yml
# Exact template comparison above plus explicit Access checks document S8 evidence.
grep -qx '    originRequest:' /etc/cloudflared/config.yml
grep -qx '      access:' /etc/cloudflared/config.yml
grep -qx '        required: true' /etc/cloudflared/config.yml
grep -qx "        teamName: \"$team\"" /etc/cloudflared/config.yml
grep -qx '        audTag:' /etc/cloudflared/config.yml
grep -qx "          - \"$aud\"" /etc/cloudflared/config.yml
echo S8-ORIGIN-ACCESS-CONFIG-PASS
cloudflared --config /etc/cloudflared/config.yml tunnel ingress validate
if test -e "/etc/cloudflared/$id.json"; then echo "FAIL: unexpected path '/etc/cloudflared/$id.json'"; exit 1; fi
if test -e /etc/cloudflared/ACCESS-POLICY-VERIFIED; then echo "FAIL: unexpected path /etc/cloudflared/ACCESS-POLICY-VERIFIED"; exit 1; fi
systemctl start vegetableos-cloudflared.service
systemctl show vegetableos-cloudflared.service -p ActiveState,ConditionResult
if systemctl is-active --quiet vegetableos-cloudflared.service; then echo 'FAIL: tunnel unexpectedly active'; exit 1; fi
echo S8-TUNNEL-INACTIVE-PASS
test "$(systemctl show -p ConditionResult --value vegetableos-cloudflared.service)" = no
# Assert the editor BEFORE rerunning init, so repair cannot conceal a rewrite.
s8_editor "$(cat /var/lib/veg-hub-drill 2>/dev/null || echo start)"
# Contents AND metadata remain unchanged on a second run.
files=(/etc/hostname /etc/vegetableos/role /var/home/owner/.ssh/authorized_keys /etc/ssh/sshd_config.d/00-vegetableos-hub.conf /etc/systemd/system/sshd.service.d/00-vegetableos-hub.conf /etc/cloudflared/config.yml /etc/systemd/system/vegetableos-cloudflared.service "$(bootctl --print-esp-path)/loader/loader.conf")
for path in "${files[@]}"; do
  [[ $path = "$(bootctl --print-esp-path)/loader/loader.conf" ]] && continue
  matchpathcon -V "$path" "$(dirname "$path")"
done
echo S8-WRITTEN-PATH-LABELS-PASS
proof() { sha256sum "${files[@]}"; stat -Lc '%n %a %u:%g %s %y %z %i' "${files[@]}"; }
proof > /run/s8-before.txt
"${init[@]}" | tee /run/s8-rerun.txt
grep -qx 'no changes' /run/s8-rerun.txt
proof > /run/s8-after.txt
cmp /run/s8-before.txt /run/s8-after.txt
cat /run/s8-after.txt
echo S8-IDEMPOTENCY-PASS
# Observe enabled fleet units and catch hub activation.path retrigger failures.
systemctl --failed --no-pager
systemctl status vegetableos-activation.path --no-pager
for unit in vegetableos-adoption.service vegetableos-adoption-config.service vegetableos-adoption-config.timer vegetableos-activation.service vegetableos-activation.path vegetableos-fleet-agent.service; do
  [[ $(systemctl is-enabled "$unit") == enabled ]]
  [[ $(systemctl show -p ActiveState --value "$unit") != failed ]]
done
echo INSTALLER-FLEET-UNITS-PASS
echo S8-HUB-ASSERTIONS-PASS
if [[ ! -e /var/lib/veg-hub-drill ]]; then
  # An old acknowledgement must not cover another owner hostname, even after
  # the previously configured unit was enabled. No tunnel credential is created.
  install -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED
  systemctl enable vegetableos-cloudflared.service
  veg-node init --hub --owner-ssh-key "$key" --tunnel-id "$id" --ssh-hostname other.example.invalid --access-team "$team" --access-aud "$aud"
  test "$(systemctl is-enabled vegetableos-cloudflared.service)" = disabled
  if cmp -s /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED; then echo 'FAIL: stale Access acknowledgement matched changed config'; exit 1; fi
  echo S8-STALE-ACK-REJECTED-PASS
  if systemctl is-active --quiet vegetableos-cloudflared.service; then echo 'FAIL: tunnel unexpectedly active'; exit 1; fi
  echo S8-TUNNEL-INACTIVE-PASS
  "${init[@]}"
  for field in team aud; do
    # These deliberate rapid reconfigurations must not exhaust Fedora's start limit.
    systemctl reset-failed sshd.service
    install -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED
    changed_team=$team; changed_aud=$aud
    if [[ $field = team ]]; then changed_team=other-team; else changed_aud=$(printf '%064d' 0); fi
    veg-node init --hub --owner-ssh-key "$key" --tunnel-id "$id" --ssh-hostname ssh.example.invalid --access-team "$changed_team" --access-aud "$changed_aud"
    if cmp -s /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED; then echo "FAIL: acknowledgement ignored changed $field"; exit 1; fi
    echo "S8-ACCESS-$field-ACK-INVALIDATED-PASS"
    "${init[@]}"
  done
  rm /etc/cloudflared/ACCESS-POLICY-VERIFIED
  # A later systemd override must fail validation and leave SSH stopped.
  printf '[Service]\nExecStart=\nExecStart=/usr/sbin/sshd -D -o AuthorizedKeysFile=/other\n' > /etc/systemd/system/sshd.service.d/99-test-unsafe.conf
  if "${init[@]}"; then echo 'FAIL: init accepted unsafe sshd override'; exit 1; fi
  echo S8-INVALID-OVERRIDE-INIT-REJECTED-PASS
  if systemctl is-active --quiet sshd.service; then echo 'FAIL: sshd active after invalid override'; exit 1; fi
  echo S8-INVALID-OVERRIDE-SSHD-STOPPED-PASS
  rm /etc/systemd/system/sshd.service.d/99-test-unsafe.conf
  "${init[@]}"
  echo S8-SSHD-COMMAND-REFUSAL-PASS
  echo S8-TUNNEL-RECONFIGURATION-PASS
fi
# Host tests real SSH against our installed key after this marker, then creates
# /run/s8-ssh-pass. No private key ever enters the VM. Wait on every boot.
echo S8-SSH-READY
for attempt in $(seq 1 120); do
  [[ ! -e /run/s8-ssh-pass ]] || break
  sleep 1
done
test -f /run/s8-ssh-pass
# The original S7 transaction follows, with separate S8 state and markers.
