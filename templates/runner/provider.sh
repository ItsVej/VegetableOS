#!/bin/bash
# Standalone container client: only bash and curl from the pinned offline base.
set -euo pipefail
for value in "${GARM_COMMAND:-}" "${GARM_CONTROLLER_ID:-}" "${GARM_POOL_ID:-}" "${GARM_INSTANCE_ID:-}"; do
  [[ "$value" =~ ^[a-zA-Z0-9_.:-]*$ ]] || exit 1
done
# Tokens stay in stdin, never curl argv or diagnostics. Host errors are generic.
exec curl -q --silent --fail --noproxy '*' --max-time 300 \
  --unix-socket /run/runner-controller/socket \
  -H "X-Command: ${GARM_COMMAND:-}" -H "X-Controller: ${GARM_CONTROLLER_ID:-}" \
  -H "X-Pool: ${GARM_POOL_ID:-}" -H "X-Instance: ${GARM_INSTANCE_ID:-}" \
  -H 'Expect:' --data-binary @- http://localhost/provider
