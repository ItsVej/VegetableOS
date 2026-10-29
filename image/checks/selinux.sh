#!/bin/sh
# The installer must carry bootc's install_exec_t label so systemd enters install_t.
# A later policy rebuild could silently drop file_contexts.local; fail the build instead.
set -eu
for bin in /usr/bin/veg-install /usr/bin/bootc; do
  label=$(matchpathcon -n "$bin")
  case "$label" in
    *:install_exec_t:*) ;;
    *) echo "$bin must be labelled install_exec_t, policy says '$label'"; exit 1 ;;
  esac
done
