#!/bin/sh
# Docker's materialized Fedora base lacks the RPM capabilities on OSTree hardlinks.
# Check actual xattrs as well as RPM metadata before and after rechunking.
set -eu
[ "$(getcap /usr/bin/newuidmap)" = '/usr/bin/newuidmap cap_setuid=ep' ]
[ "$(getcap /usr/bin/newgidmap)" = '/usr/bin/newgidmap cap_setgid=ep' ]
[ "$(getcap /usr/bin/arping)" = '/usr/bin/arping cap_net_raw=p' ]
[ "$(getcap /usr/bin/clockdiff)" = '/usr/bin/clockdiff cap_net_raw=p' ]
# Other flags (e.g. rechunked timestamps) are unrelated. RPM errors must still fail.
rc=0
rpm -Va > /tmp/veg-rpm-caps.txt 2>&1 || rc=$?
[ "$rc" -le 1 ]
if grep '^.\{8\}P' /tmp/veg-rpm-caps.txt; then
    echo 'RPM-CAPS-FAIL: capability metadata differs' >&2
    exit 1
fi
rm /tmp/veg-rpm-caps.txt
echo 'RPM-CAPS-PASS: all installed packages; exact newuidmap newgidmap arping clockdiff values'
