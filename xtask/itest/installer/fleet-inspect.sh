#!/bin/bash
# Assertions only. All credentials came from the installer, not this drill.
set -euo pipefail
trap 'rc=$?; echo "S12-INSPECT-FAIL line=$LINENO status=$rc"; exit "$rc"' ERR
export SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat
for attempt in $(seq 1 120); do
  if [[ ! -e /var/lib/vegetableos/firstboot.toml && -e /var/lib/vegetableos/firstboot-result ]]; then
    # The transport is removed just before the durable final result rename.
    # Wait for the oneshot to finish so its intent record cannot look final.
    [[ $(systemctl show --property=ActiveState --value vegetableos-firstboot.service) != activating ]] && break
  fi
  sleep 1
done
[[ $(cat /var/lib/vegetableos/firstboot-result) == ok ]]
state=/var/lib/vegetableos/fleet.json
public=/var/lib/vegetableos/hub-identity.pub
private=/var/lib/vegetableos/hub-identity.pkcs8
[[ $(stat -Lc '%a %u:%g' "$state") == '600 0:0' ]]
[[ $(stat -Lc '%a %u:%g' "$public") == '600 0:0' ]]
[[ $(jq -r .fleet_id "$state") == 00000000-0000-4000-8000-000000000019 ]]
[[ $(jq -r .hub_public_key "$state") == "$(cat "$public")" ]]
role=$(cat /etc/vegetableos/role)
if [[ $role == node ]]; then
  # Real non-hub sshd negotiation over loopback: first prove owner-key login,
  # then require that neither password method is offered (no password needed).
  systemctl start sshd.service
  # ssh-keygen transitions to ssh_keygen_t; /run is not a permitted key destination.
  install -d -m 700 /var/roothome/.ssh
  restorecon -RF /var/roothome/.ssh
  ssh-keygen -q -t ed25519 -N '' -f /var/roothome/.ssh/s12-policy-key
  owner=$(cat /etc/vegetableos/owner-user)
  cp "/var/home/$owner/.ssh/authorized_keys" /run/s12-owner-keys-before
  cat /var/roothome/.ssh/s12-policy-key.pub >> "/var/home/$owner/.ssh/authorized_keys"
  args=(-o BatchMode=yes -o ConnectTimeout=3 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null)
  ssh "${args[@]}" -i /var/roothome/.ssh/s12-policy-key "$owner@127.0.0.1" true
  for method in password keyboard-interactive; do
    if ssh "${args[@]}" -vv -o PubkeyAuthentication=no -o PreferredAuthentications="$method" "$owner@127.0.0.1" true >/run/s12-auth.log 2>&1; then exit 1; fi
    grep -q 'Authentications that can continue: publickey' /run/s12-auth.log
    grep -q 'Permission denied (publickey)' /run/s12-auth.log
  done
  cat /run/s12-owner-keys-before > "/var/home/$owner/.ssh/authorized_keys"
  rm -f /var/roothome/.ssh/s12-policy-key /var/roothome/.ssh/s12-policy-key.pub /run/s12-owner-keys-before /run/s12-auth.log
  echo S12-NODE-PASSWORD-SSH-REFUSED
fi
if [[ $role == hub ]]; then
  [[ $(hostname) == veg-fake-t19-hub ]]
  [[ $(stat -Lc '%a %u:%g' "$private") == '600 0:0' ]]
  [[ $(veg-node hub-identity-public) == "$(cat "$public")" ]]
  jq -e '.join == null and .verifier.use_cap == 2 and .verifier.expires_at == 2000000000' "$state" >/dev/null
  [[ ! -e /etc/cloudflared/ACCESS-POLICY-VERIFIED ]]
  [[ $(systemctl is-enabled vegetableos-cloudflared.service) == disabled ]]
  [[ $(systemctl is-active vegetableos-cloudflared.service) == inactive ]]
  [[ $(stat -Lc '%a %u:%g' /etc/cloudflared/00000000-0000-0000-0000-000000000000.json) == '600 0:0' ]]
  wanted=$(systemctl show --property=Wants --value multi-user.target)
  [[ " $wanted " == *" vegetableos-fleet-discovery.service "* ]]
  service=vegetableos-fleet-discovery.service
  for attempt in $(seq 1 30); do
    [[ $(systemctl show --property=SubState --value "$service") == running ]] && break
    sleep 1
  done
  [[ $(systemctl show --property=SubState --value "$service") == running ]]
  pid=$(systemctl show --property=MainPID --value "$service")
  [[ $pid =~ ^[1-9][0-9]*$ && -r /proc/$pid/status ]]
  kill -0 "$pid"
  # Discovery waits in-process for its route. Any startup crash must fail too.
  [[ $(systemctl show --property=NRestarts --value "$service") == 0 ]]
  # Require the SAME process for longer than RestartSec to catch later crashes.
  [[ $(systemctl show --property=RestartUSec --value "$service") == 5s ]]
  echo "S12-HUB-DISCOVERY-INITIAL: PID=$pid SubState=running; waiting 7s > RestartSec=5s"
  sleep 7
  [[ $(systemctl show --property=SubState --value "$service") == running ]]
  [[ $(systemctl show --property=MainPID --value "$service") == "$pid" ]]
  restarts=$(systemctl show --property=NRestarts --value "$service")
  [[ $restarts == 0 && -r /proc/$pid/status ]]
  kill -0 "$pid"
  uid=$(awk '/^Uid:/{print $2; exit}' /proc/"$pid"/status)
  [[ $uid =~ ^[1-9][0-9]*$ ]]
  echo "S12-HUB-DISCOVERY-STABLE: PID=$pid NRestarts=$restarts UID=$uid SubState=running"
  [[ $(stat -Lc '%a %u:%g' /etc/vegetableos/fleet-public.json) == '644 0:0' ]]
  jq -e 'keys == ["fleet_id", "hub_public_key"]' /etc/vegetableos/fleet-public.json >/dev/null
  [[ $(systemctl show --property=DynamicUser --value vegetableos-fleet-discovery.service) == yes ]]
  echo S12-HUB-DISCOVERY-UNPRIVILEGED-PUBLIC-ONLY-PASS
  echo S12-HUB-DISCOVERY-SERVICE-PASS
  echo "S12-HUB-PUBLIC:$(cat "$public")"
  echo S12-HUB-KEY-ROOT-ONLY-MATCHES-PIN
else
  [[ $role == node && $(hostname) == veg-fake-model-* ]]
  [[ ! -e $private && ! -e /etc/cloudflared/config.yml && ! -e /var/lib/vegetableos/adoption.json ]]
  cmp "$public" "$CREDENTIALS_DIRECTORY/owner-key"
  jq -e '.verifier == null and .join.use_cap == 2 and .join.expires_at == 2000000000 and (.join.secret | length) == 64' "$state" >/dev/null
  echo S12-NODE-PIN-ROOT-ONLY-MATCHES-HUB
  echo S12-NODE-WAITS-NO-ADOPTION-OR-HUB
fi
# machine-id and SSH host keys are generated independently on the installed OS.
for attempt in $(seq 1 60); do [[ -e /etc/ssh/ssh_host_ed25519_key.pub ]] && break; sleep 1; done
[[ -s /etc/ssh/ssh_host_ed25519_key.pub ]]
echo "S12-$role-SSH-FINGERPRINT:$(ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | awk '{print $2}')"
echo "S12-$role-MACHINE-ID:$(cat /etc/machine-id)"
journalctl --sync
# No secrets outside the intentional root-only destinations; derived decoded
# tunnel secret and Wi-Fi representations are included, as in S11.
journalctl --no-pager -a -o export >/run/s12-journal.txt
if grep -a -F -l -f "$CREDENTIALS_DIRECTORY/fixture-secrets" /run/s12-journal.txt; then false; else [[ $? = 1 ]]; fi
# The kernel refuses the first open of a composefs file over 2 GiB after a boot: overlayfs
# loads its verity data without O_LARGEFILE. Every later open works, so do the first one here.
find /usr -xdev -type f -size +2G -exec sh -c 'for file; do head -c 1 "$file" >/dev/null 2>&1 || :; done' _ {} +
if grep -r -a -F -l -f "$CREDENTIALS_DIRECTORY/fixture-secrets" /usr /sysroot/composefs; then false; else [[ $? = 1 ]]; fi
find -H /etc /var /root "$(bootctl --print-esp-path)" -xdev -type f \
  ! -path "$state" ! -path "$private" ! -name 00000000-0000-0000-0000-000000000000.json \
  -exec bash -c '
    patterns=$1; shift
    if grep -a -F -l -f "$patterns" "$@"; then exit 1; else rc=$?; fi
    [[ $rc = 1 ]]
  ' _ "$CREDENTIALS_DIRECTORY/fixture-secrets" {} +
echo "S12-$role-SECRET-SCAN-PASS"
# Observe enabled fleet units and catch hub activation.path retrigger failures.
systemctl --failed --no-pager
systemctl status vegetableos-activation.path --no-pager
for unit in vegetableos-adoption.service vegetableos-adoption-config.service vegetableos-adoption-config.timer vegetableos-activation.service vegetableos-activation.path vegetableos-fleet-agent.service; do
  [[ $(systemctl is-enabled "$unit") == enabled ]]
  [[ $(systemctl show -p ActiveState --value "$unit") != failed ]]
done
echo INSTALLER-FLEET-UNITS-PASS
echo "S12-$role-INSPECT-PASS"
systemctl poweroff
