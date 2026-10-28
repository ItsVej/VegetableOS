creds() {
  local unit drop script
  unit=$(printf '[Unit]\nDescription=Offline boot drill\nAfter=local-fs.target\nOnFailure=poweroff.target\n[Service]\nType=oneshot\nLoadCredential=script:drill.script\nExecStart=/usr/bin/bash %%d/script\nStandardOutput=tty\nStandardError=tty\nTTYPath=/dev/ttyS1\nTimeoutStartSec=1200\n' | base64 -w0)
  drop=$(printf '[Unit]\nWants=drill.service\n' | base64 -w0)
  if [ "${DRILL_SIMPLE:-0}" = 1 ]; then
    unit=$(echo "$unit" | base64 -d | sed 's/Type=oneshot/Type=simple/' | base64 -w0)
  fi
  if [[ -n ${DRILL_OWNER_KEY:-} ]]; then
    unit=$(echo "$unit" | base64 -d | sed '/LoadCredential=script/a LoadCredential=owner-key:hub.owner-key' | base64 -w0)
  fi
  if [[ -n ${DRILL_SECRETS:-} ]]; then
    unit=$(echo "$unit" | base64 -d | sed '/LoadCredential=script/a LoadCredential=fixture-secrets:drill.fixture-secrets' | base64 -w0)
  fi
  script=$(base64 -w0 "$1")
  CREDS=(-smbios "type=11,value=io.systemd.credential.binary:systemd.extra-unit.drill.service=$unit"
    -smbios "type=11,value=io.systemd.credential.binary:systemd.unit-dropin.multi-user.target~drill=$drop"
    -smbios "type=11,value=io.systemd.credential.binary:drill.script=$script")
  if [[ -n ${DRILL_OWNER_KEY:-} ]]; then
    CREDS+=(-smbios "type=11,value=io.systemd.credential.binary:hub.owner-key=$(base64 -w0 "$DRILL_OWNER_KEY")")
  fi
  if [[ -n ${DRILL_SECRETS:-} ]]; then
    CREDS+=(-smbios "type=11,value=io.systemd.credential.binary:drill.fixture-secrets=$(base64 -w0 "$DRILL_SECRETS")")
  fi
}
