set -eu
export XDG_RUNTIME_DIR=/run/user/1000
# A host-service restart loses its in-memory flow. Reap that stale guest unit first.
timeout --kill-after=2 10 systemctl --user stop vegetableos-t3-login.service 2>/dev/null || true
timeout --kill-after=2 10 systemctl --user reset-failed vegetableos-t3-login.service 2>/dev/null || true
# All processes, including the installer, live in one cancellable guest cgroup.
exec systemd-run --user --quiet --pipe --wait --collect --unit=vegetableos-t3-login \
  --property=RuntimeMaxSec=600 --property=TimeoutStopSec=2 \
  --property=StandardError=null /bin/bash -ec '
set -a
. /home/ubuntu/.t3/service.env
set +a
# Prefer the already verified T63 runtime, when delivered by ssh-config --write.
if [ -x /home/ubuntu/.t3/runtime/versions/0.1.6/t3 ] && [ "$(cat /home/ubuntu/.t3/runtime/versions/0.1.6/.install-complete 2>/dev/null)" = 0.1.6 ]; then
  export PATH=/home/ubuntu/.t3/runtime/versions/0.1.6:$PATH
else
  export PATH=/usr/local/bin:/usr/bin:/bin
fi
export PATH=$PATH:/home/ubuntu/.local/bin:/home/ubuntu/.t3/bin
if ! command -v t3 >/dev/null; then
  file=$(mktemp)
  trap '\''rm -f "$file"'\'' EXIT
  curl --fail --silent --show-error --max-time 120 https://t3.codes/install.sh -o "$file"
  sh "$file" >/dev/null 2>&1
fi
case "$1" in
  login) t3 connect login --headless ;;
  up) t3 up --connect --no-lan --yes >/dev/null 2>&1 ;;
  *) exit 2 ;;
esac
'
