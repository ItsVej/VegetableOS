set -eu
export XDG_RUNTIME_DIR=/run/user/1000
# A host-service restart loses its in-memory flow. Reap that stale guest unit first.
timeout --kill-after=2 10 systemctl --user stop vegetableos-t3-login.service 2>/dev/null || true
timeout --kill-after=2 10 systemctl --user reset-failed vegetableos-t3-login.service 2>/dev/null || true
# All processes, including the installer, live in one cancellable guest cgroup.
exec systemd-run --user --quiet --pipe --wait --collect --unit=vegetableos-t3-login \
  --property=RuntimeMaxSec=600 --property=TimeoutStopSec=2 \
  /bin/bash -ec '
set -a
. /home/ubuntu/.t3/service.env
set +a
# Runtime delivery is host-only: no unpinned installer or guest egress fallback.
export PATH=/home/ubuntu/.t3/runtime/versions/0.1.6:/usr/local/bin:/usr/bin:/bin
[ -x /home/ubuntu/.t3/runtime/versions/0.1.6/t3 ] || { echo "T3 runtime missing" >&2; exit 1; }
case "$1" in
  login) t3 connect login --headless ;;
  up) t3 up --connect --no-lan --yes >/dev/null ;;
  *) exit 2 ;;
esac
'
