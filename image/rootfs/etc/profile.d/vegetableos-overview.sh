# Only interactive SSH shells with terminal output. Never affect command protocols.
case $- in
    *i*)
        if [ -n "${SSH_TTY:-}" ] && [ "${VEG_OVERVIEW_SHOWN+x}" != x ] && [ -t 1 ] && [ ! -e "$HOME/.hushlogin" ]; then
            export VEG_OVERVIEW_SHOWN=1
            /usr/bin/fastfetch --config /usr/share/vegetableos/fastfetch/config.jsonc 2>/dev/null || :
        fi
        ;;
esac
