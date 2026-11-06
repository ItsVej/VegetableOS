#!/bin/bash
# Host packaging hook; never run in the runner image.
set -euo pipefail
cd -- /usr/share/vegetableos/runner
install -d -m 0755 /etc/vegetableos
# Existing owner-pinned policies are never overwritten on an upgrade.
[[ -e /etc/vegetableos/runner-endpoints.json ]] || install -m 0644 github-endpoints.json /etc/vegetableos/runner-endpoints.json
[[ -e /etc/vegetableos/runner-repositories.json ]] || printf '{}\n' > /etc/vegetableos/runner-repositories.json
chmod 0600 /etc/vegetableos/runner-repositories.json
install -d -o root -g root -m 0700 /run/vegetableos/runner-admissions
systemctl daemon-reload
systemctl enable --now veg-garm-runner.service veg-runner-sweep.timer veg-runner-egress@4750.service veg-runner-egress@8444.service
