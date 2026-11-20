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
antigravity)
    # T3's Antigravity driver needs Google's ACP runtime, at the version T3
    # 0.1.6 pins, with its harness beside the launcher's real path.
    dir=$HOME/.local/share/vegetableos/antigravity-acp
    legacy=/usr/local/libexec/antigravity-1.4.1
    mkdir -p "$dir"
    cat >"$dir/.launch.py.$$"
    chmod 755 "$dir/.launch.py.$$"
    mv -f "$dir/.launch.py.$$" "$dir/launch.py"
    [[ -x $dir/server.par && -x $dir/localharness_external ]] && exit 0
    if [[ -x $legacy/server.par && -x $legacy/localharness_external ]]; then
        # Reuse the earlier node-delivered runtime instead of downloading again.
        ln -sfn "$legacy/server.par" "$dir/server.par"
        ln -sfn "$legacy/localharness_external" "$dir/localharness_external"
        exit 0
    fi
    zip="$dir/.runtime.zip"
    trap 'rm -f "$zip"' EXIT
    curl -fsSL --connect-timeout 10 --max-time 900 -o "$zip" \
        https://dl.google.com/agy-extensions/releases/linux/agy-acp-server-1.4.1-linux-x86_64.zip
    echo "2e37012ceb2a5c7fc7309b6e6596234fb637ee3c62a5199f65d4cbe777871384  $zip" | sha256sum -c --quiet
    for member in agy_acp_server.par:server.par localharness_external:localharness_external; do
        unzip -qp "$zip" "${member%%:*}" >"$dir/.${member#*:}"
        chmod 755 "$dir/.${member#*:}"
        mv -f "$dir/.${member#*:}" "$dir/${member#*:}"
    done
    exit 0
    ;;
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
