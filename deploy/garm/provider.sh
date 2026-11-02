#!/bin/bash
# GARM external provider protocol: stdin is bootstrap JSON; stdout belongs to Incus.
set -euo pipefail
case "${GARM_COMMAND:-}" in
  CreateInstance|Start)
    # Serialize admission through completed create/start (including booting VMs).
    exec 9>/state/admission.lock
    # Start is not used for ephemeral runners; never restart outside admission.
    [ "$GARM_COMMAND" = CreateInstance ] || exit 1
    request=$(mktemp /run/bootstrap.XXXXXX)
    adapter_pid=
    cleanup() {
      if [ -n "$adapter_pid" ]; then
        kill -TERM "$adapter_pid" 2>/dev/null || true
        wait "$adapter_pid" 2>/dev/null || true
      fi
      rm -f "$request"
    }
    trap cleanup EXIT
    trap 'exit 143' TERM HUP INT
    chmod 600 "$request"
    head -c 65537 > "$request"
    [ "$(wc -c < "$request")" -le 65536 ]
    # Fixed five-minute admission budget, below the required 20-minute GARM
    # RunnerBootstrapTimeout. Include lock/curl waits; never forward after expiry.
    deadline=$((SECONDS + 300))
    while true; do
      remaining=$((deadline - SECONDS))
      [ "$remaining" -gt 0 ] || exit 1
      flock -x -w "$remaining" 9
      remaining=$((deadline - SECONDS))
      [ "$remaining" -gt 0 ] || exit 1
      curl_timeout=$((remaining < 90 ? remaining : 90))
      status=$(curl -q --silent --noproxy '*' --max-time "$curl_timeout" \
        --unix-socket /run/admission/socket -H 'Expect:' \
        --data-binary "@$request" --output /dev/null --write-out '%{http_code}' http://localhost/admit)
      remaining=$((deadline - SECONDS))
      [ "$remaining" -gt 0 ] || exit 1
      case "$status" in
        200) break ;;
        429) flock -u 9; sleep "$((remaining < 5 ? remaining : 5))" ;;
        *) exit 1 ;;
      esac
    done
    # T2 owns this adapter. Never invoke upstream cloud-init bootstrap: it embeds
    # GARM's instance token in the guest. Adapter must satisfy README's contract.
    /opt/veg-garm-runner-provider < "$request" &
    adapter_pid=$!
    wait "$adapter_pid"
    adapter_pid=
    ;;
  DeleteInstance|GetInstance|ListInstances|RemoveAllInstances|Stop)
    exec /opt/veg-garm-runner-provider
    ;;
  *) exit 1 ;;
esac
