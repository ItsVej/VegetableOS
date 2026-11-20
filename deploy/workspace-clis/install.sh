#!/bin/bash
# Runs in the workspace as ubuntu. Each vendor's own installer owns its install
# location and later updates; this only runs it once, when the CLI is missing.
set -euo pipefail
name=$1
export SHELL=/bin/sh CODEX_NON_INTERACTIVE=1 MUSE_NO_MODIFY_PATH=1 VOLTA_HOME="$HOME/.volta"
# veg-node starts this under env -i. Workspaces reach the internet only through the
# host proxy, so take just its settings from /etc/environment.
if [[ -r /etc/environment ]]; then
    while IFS='=' read -r key value; do
        case $key in
        http_proxy | https_proxy | no_proxy | HTTP_PROXY | HTTPS_PROXY | NO_PROXY)
            value=${value#\"}
            export "$key=${value%\"}"
            ;;
        esac
    done </etc/environment
fi
# Install directories already on PATH: installers then leave shell rc files
# alone, so the root wrappers in /usr/local/bin stay the commands people run.
export PATH="$HOME/.local/bin:$HOME/.grok/bin:$HOME/.opencode/bin:$HOME/.volta/bin:/usr/local/bin:/usr/bin:/bin"
# Ubuntu's login profile prepends ~/.local/bin after /etc/profile.d is read.
# Keep broker launchers first while leaving native installations user-writable.
profile_line='export PATH="/usr/local/bin:$PATH" # VegetableOS broker launchers'
if ! grep -qxF "$profile_line" "$HOME/.profile" 2>/dev/null; then
    printf '\n%s\n' "$profile_line" >> "$HOME/.profile"
fi
# run_installer URL INTERPRETER [INSTALLER ARGS...]
run_installer() {
    local script shell=$2
    script=$(mktemp)
    trap 'rm -f "$script"' RETURN
    curl -fsSL --connect-timeout 10 --max-time 120 -o "$script" "$1"
    shift 2
    "$shell" "$script" "$@" </dev/null
}
case $name in
claude) bin=$HOME/.local/bin/claude ;;
codex) bin=$HOME/.local/bin/codex ;;
grok) bin=$HOME/.grok/bin/grok ;;
agy) bin=$HOME/.local/bin/agy ;;
muse) bin=$HOME/.local/bin/muse ;;
opencode) bin=$HOME/.opencode/bin/opencode ;;
pi) bin=$HOME/.volta/bin/pi ;;
*) exit 2 ;;
esac
[[ $name == pi && -x $HOME/.local/bin/pi ]] && exit 0
[[ -x $bin ]] && exit 0
case $name in
claude) run_installer https://claude.ai/install.sh bash ;;
codex) run_installer https://chatgpt.com/codex/install.sh sh ;;
grok) run_installer https://x.ai/cli/install.sh bash ;;
agy) run_installer https://antigravity.google/cli/install.sh bash ;;
muse) run_installer https://dev.meta.ai/install.sh bash ;;
opencode) run_installer https://opencode.ai/install bash --no-modify-path ;;
pi) npm install --global @earendil-works/pi-coding-agent ;;
esac
[[ -x $bin ]]
