if status is-interactive; and set -q SSH_TTY; and test -n "$SSH_TTY"; and not set -q VEG_OVERVIEW_SHOWN; and isatty stdout; and not test -e "$HOME/.hushlogin"
    set -gx VEG_OVERVIEW_SHOWN 1
    /usr/bin/fastfetch --config /usr/share/vegetableos/fastfetch/config.jsonc 2>/dev/null; or true
end
