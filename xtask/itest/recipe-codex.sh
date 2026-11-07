#!/bin/bash
# Appended to the full egress suite in its fresh disposable node/workspace.
set -euo pipefail
policy="/etc/vegetableos/egress/ubuntu-26.04-$version.json"
# egress.sh restored the production 3.6.1 policy; catalog installation cannot alter it.
[[ $version == 3.6.1 ]]
before=$(sha256sum "$policy")
nft_before=$(nft -s list ruleset | sha256sum)
# Prove this is a catalog install, even when the default template includes Codex.
incus exec ws-alpha -- rm -f /usr/local/bin/codex /usr/local/libexec/codex /usr/local/libexec/codex-code-mode-host
incus exec ws-alpha -- test ! -e /usr/local/bin/codex
incus exec ws-alpha -- test ! -e /usr/local/libexec/codex-code-mode-host
pin=$(cat /run/workspace-input/recipe.sha256)
veg-node recipe-stage /run/workspace-input/recipe-input "$pin" /run/verified-codex
incus file push -r /run/verified-codex ws-alpha/run/
incus exec ws-alpha -- python3 /run/verified-codex/install.py
[[ $(incus exec ws-alpha -- codex --version) == 'codex-cli 0.166.0' ]]
for args in login 'exec -c model_provider=openai'; do
    if out=$(incus exec ws-alpha -- codex $args 2>&1); then
        echo "Codex unexpectedly accepted: $args" >&2
        exit 1
    fi
    [[ $out == *'Workspace Codex uses the host task token and fixed broker provider'* ]]
done
incus exec ws-alpha -- python3 /run/verified-codex/test_codex.py
incus exec ws-alpha -- python3 /run/verified-codex/test_codex.py --binary /usr/local/libexec/codex
[[ $(sha256sum "$policy") == "$before" ]]
[[ $(nft -s list ruleset | sha256sum) == "$nft_before" ]]
veg-node workspace verify alpha
incus exec ws-alpha -- rm -r /run/verified-codex
echo RECIPE-CODEX-SUITE-COMPLETE
