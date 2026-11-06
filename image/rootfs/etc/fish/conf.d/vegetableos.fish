if not status is-interactive
    return
end
set -gx STARSHIP_CONFIG /etc/vegetableos/starship.toml
set -gx ATUIN_CONFIG_DIR /etc/atuin
set -gx ATUIN_AUTO_SYNC false
set -gx ATUIN_UPDATE_CHECK false
set -gx BAT_THEME ansi
set -gx PAGER 'less -R'
set -gx MANPAGER 'bat --plain --language man'
starship init fish | source
zoxide init fish | source
fzf --fish | source
atuin init fish --disable-up-arrow | source
alias ls 'eza --color=auto --group-directories-first'
alias ll 'eza -l --color=auto --group-directories-first'
alias la 'eza -la --color=auto --group-directories-first'
alias tree 'eza --tree --color=auto'
