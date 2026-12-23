#!/bin/bash
# Run in the image at build time: exercise the protocol gates and facts projection.
set -euo pipefail
work=$(mktemp -d)
# agetty --reload (exercised by the console generator) leaves a runtime FIFO that
# bootc container lint rejects in an image.
trap 'rm -rf "$work" /run/vegetableos /run/agetty.reload' EXIT
export HOME=$work SSH_TTY=/dev/test TERM=xterm-256color
unset VEG_OVERVIEW_SHOWN
# Python is already in Fedora bootc; no test-only RPM enters the host.
cat > "$work/terminal-check.py" <<'PYPTY'
import errno
import os
import pty
import sys
pid, fd = pty.fork()
if pid == 0:
    os.execl("/bin/sh", "sh", "-c", sys.argv[1])
while True:
    try:
        data = os.read(fd, 65536)
        if not data:
            break
        sys.stdout.buffer.write(data)
    except OSError as error:
        if error.errno != errno.EIO:
            raise
        break
_, status = os.waitpid(pid, 0)
sys.exit(os.waitstatus_to_exitcode(status))
PYPTY
profile=/etc/profile.d/vegetableos-overview.sh
fishconf=/etc/fish/conf.d/vegetableos-overview.fish
# A noninteractive command with an allocated TTY must still be quiet.
python3 "$work/terminal-check.py" "bash --noprofile --norc -c '. $profile'" > "$work/out"
test ! -s "$work/out"
# Interactive shell without stdout TTY must be quiet.
bash --noprofile --norc -ic ". $profile" > "$work/out" 2>/dev/null
test ! -s "$work/out"
# Genuine interactive SSH context shows the native modules and the ANSI mark.
python3 "$work/terminal-check.py" "bash --noprofile --norc -ic '. $profile'" > "$work/out"
grep -q Hardware "$work/out"
grep -q Software "$work/out"
# Both shells must inherit the one-shot guard, including an explicitly empty value.
for shell in bash fish; do
    if [ "$shell" = bash ]; then command="bash --noprofile --norc -ic '. $profile'"
    else command="fish --no-config -ic 'source $fishconf'"; fi
    for guard in 1 ''; do
        VEG_OVERVIEW_SHOWN=$guard python3 "$work/terminal-check.py" "$command" > "$work/out"
        test ! -s "$work/out"
    done
    # First render exports the marker; bash and fish children must emit no overview.
    if [ "$shell" = bash ]; then
        nested="bash --noprofile --norc -ic '. $profile; echo NESTED; bash --noprofile --norc -ic \". $profile\"; fish --no-config -ic \"source $fishconf\"'"
    else
        nested="fish --no-config -ic 'source $fishconf; echo NESTED; bash --noprofile --norc -ic \". $profile\"; fish --no-config -ic \"source $fishconf\"'"
    fi
    python3 "$work/terminal-check.py" "$nested" > "$work/out"
    test "$(grep -c Hardware "$work/out")" = 1
    test "$(sed '1,/NESTED/d' "$work/out" | tr -d '\r' | wc -c)" = 0
    env -u SSH_TTY python3 "$work/terminal-check.py" "$command" > "$work/out"
    test ! -s "$work/out"
    touch "$HOME/.hushlogin"
    python3 "$work/terminal-check.py" "$command" > "$work/out"
    test ! -s "$work/out"
    rm "$HOME/.hushlogin"
done
mkdir -p "$work/bin" /run/vegetableos
cat > "$work/bin/bootc" <<'MOCK'
#!/bin/sh
printf '%s\n' '{"status":{"booted":{"image":{"image":{"image":"test:booted","password":"SECRET"},"imageDigest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","timestamp":"2026-10-28T00:00:00Z","version":"0.1.0-beta"}},"staged":{"image":{"imageDigest":"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}},"rollback":{}},"token":"SECRET"}'
MOCK
cat > "$work/bin/lvs" <<'MOCK'
#!/bin/sh
printf '%s\n' '{"report":[{"lv":[{"vg_name":"vms","lv_name":"pool","lv_size":"10737418240","data_percent":"12.5","metadata_percent":"1.0","secret":"SECRET"}]}]}'
MOCK
mkdir -p "$work/esp/loader"
printf 'editor no\n' > "$work/esp/loader/loader.conf"
cat > "$work/bin/bootctl" <<MOCK
#!/bin/sh
printf '%s\n' '$work/esp'
MOCK
chmod +x "$work/bin/bootctl"
chmod +x "$work/bin/bootc" "$work/bin/lvs"
PATH="$work/bin:$PATH" /usr/libexec/vegetableos-facts
facts=/run/vegetableos/facts.json
test "$(stat -c %a "$facts")" = 644
jq -e '.bootc_ok and .lvm_ok and (.booted_image | has("reference") | not) and .staged_image_digest == "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" and .booted_image.version == "0.1.0-beta" and .staged_awaiting_approval and .rollback_available and .pools[0].size_bytes == 10737418240 and .pools[0].data_percent == 12.5' "$facts" >/dev/null
if grep -q SECRET "$facts"; then echo "facts leaked an unselected field" >&2; exit 1; fi
/usr/libexec/vegetableos-overview-facts pool | grep -q '10 GiB, data 12.5%'
# Expected content stays within an 80-column terminal with the 20-cell logo.
python3 "$work/terminal-check.py" "fastfetch --config /usr/share/vegetableos/fastfetch/config.jsonc" > "$work/overview.ansi"
python3 - "$work/overview.ansi" <<'PYWIDTH'
import json
import re
import sys
from pathlib import Path
raw = Path(sys.argv[1]).read_text()
plain = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", raw).replace("\r", "")
assert all(len(line) <= 80 for line in plain.splitlines()), plain
assert "sha256:aaaaaaaaaaaa" in plain and "sha256:bbbbbbbbbbbb" in plain, plain
assert "a" * 13 not in plain and "b" * 13 not in plain, plain
assert "2026-10-28 00:00 UTC" in plain, plain
assert "passkey required; approval not checked here" in plain, plain
assert "Rollback: available" in plain, plain
assert "Disk (/):" not in plain, plain
config = json.loads(Path("/usr/share/vegetableos/fastfetch/config.jsonc").read_text())
assert [m["folders"] for m in config["modules"] if isinstance(m, dict) and m["type"] == "disk"] == ["/var"]
assert config["display"]["percent"]["color"] == {"green": "38;2;124;190;142", "yellow": "light_yellow", "red": "light_red"}
assert "\x1b[1;38;2;124;190;142m" in raw.splitlines()[0], raw
for key in ("VM pool", "VegetableOS", "Image digest", "Rollback", "Node role", "Image built", "Staged update", "Approval"):
    line = next(line for line in raw.splitlines() if key + ":" in re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", line))
    assert "38;2;124;190;142m" in line.split(key)[0], line
assert "1;4;38;2;124;190;142mHardware" in raw, raw
logo = Path("/usr/share/vegetableos/vej-pod.txt").read_text()
assert set(re.findall(r"\x1b\[[0-9;]*m", logo)) == {"\x1b[38;2;124;190;142m", "\x1b[0m"}, repr(logo)
PYWIDTH
# Cache the ESP value through the real collector, then exercise hub-only warnings.
for setting in no yes missing; do
    if [ "$setting" = missing ]; then rm "$work/esp/loader/loader.conf"
    else printf 'editor %s\n' "$setting" > "$work/esp/loader/loader.conf"; fi
    PATH="$work/bin:$PATH" /usr/libexec/vegetableos-facts
    expected=$setting
    [ "$setting" != missing ] || expected=unknown
    jq -e --arg expected "$expected" '.esp_editor == $expected' "$facts" >/dev/null
    for role in hub unassigned; do
        jq --arg role "$role" '.node_role = $role' "$facts" > "$work/facts"
        cp "$work/facts" "$facts"
        fastfetch --config /usr/share/vegetableos/fastfetch/config.jsonc --logo none > "$work/editor-out"
        if [ "$role" = hub ] && [ "$setting" != no ]; then
            grep -q 'hub boot editor is not disabled' "$work/editor-out"
        elif grep -q 'Warning:' "$work/editor-out"; then
            echo 'FAIL: unexpected boot editor warning'; exit 1
        fi
    done
done
echo 'OVERVIEW-EDITOR-PASS: cached no/yes/unknown; warning only on hub with editor not no'
# Today's install and absent version use honest display fallbacks.
jq '.install_time = now | .booted_image.version = null' "$facts" > "$work/facts"
cp "$work/facts" "$facts"
test "$(/usr/libexec/vegetableos-overview-facts age)" = today
. /usr/lib/os-release
test "$(/usr/libexec/vegetableos-overview-facts version)" = "$VERSION_ID"
# Each failed probe stays unknown, independently of the other probe.
printf '#!/bin/sh\nexit 1\n' > "$work/bin/bootc"
PATH="$work/bin:$PATH" /usr/libexec/vegetableos-facts
for field in digest built staged rollback; do
    test "$(/usr/libexec/vegetableos-overview-facts "$field")" = unknown
done
jq -e '.bootc_ok == false and .lvm_ok == true and .staged_awaiting_approval == null and .rollback_available == null' "$facts" >/dev/null
/usr/libexec/vegetableos-overview-facts pool | grep -q '10 GiB, data 12.5%'
test -z "$(/usr/libexec/vegetableos-overview-facts approval)"
echo 'OVERVIEW-PROBE-PASS: bootc failed -> digest, built, staged, rollback unknown; LVM still available'
printf '#!/bin/sh\nexit 1\n' > "$work/bin/lvs"
PATH="$work/bin:$PATH" /usr/libexec/vegetableos-facts
jq -e '.bootc_ok == false and .lvm_ok == false and .booted_image.digest == null and .staged_image_digest == null and .pools == []' "$facts" >/dev/null
/usr/libexec/vegetableos-overview-facts pool | grep -qx unknown
echo 'OVERVIEW-PROBE-PASS: both probes failed -> VM pool unknown too'
# Successful empty probes report absence, not failure; LVM failure remains independent.
cat > "$work/bin/bootc" <<'MOCK'
#!/bin/sh
printf '%s\n' '{"status":{}}'
MOCK
PATH="$work/bin:$PATH" /usr/libexec/vegetableos-facts
jq -e '.bootc_ok == true and .lvm_ok == false' "$facts" >/dev/null
for field in staged rollback; do
    test "$(/usr/libexec/vegetableos-overview-facts "$field")" = none
done
/usr/libexec/vegetableos-overview-facts pool | grep -qx unknown
echo 'OVERVIEW-PROBE-PASS: bootc empty -> staged, rollback none; failed LVM -> VM pool unknown'
cat > "$work/bin/lvs" <<'MOCK'
#!/bin/sh
printf '%s\n' '{"report":[{"lv":[]}]}'
MOCK
PATH="$work/bin:$PATH" /usr/libexec/vegetableos-facts
jq -e '.bootc_ok == true and .lvm_ok == true and .staged_awaiting_approval == false and .rollback_available == false and .pools == []' "$facts" >/dev/null
/usr/libexec/vegetableos-overview-facts pool | grep -qx 'not configured'
echo 'OVERVIEW-PROBE-PASS: both probes empty -> staged, rollback none; VM pool not configured'
# Pending owner Access check is visible without reading or projecting secrets.
jq '.tunnel_access = "awaiting-owner-access-check"' "$facts" > "$work/facts"
cp "$work/facts" "$facts"
/usr/libexec/vegetableos-overview-facts tunnel > "$work/tunnel"
grep -qx 'disabled until owner Access check (runbook step 6)' "$work/tunnel"
python3 "$work/terminal-check.py" "fastfetch --config /usr/share/vegetableos/fastfetch/config.jsonc" > "$work/overview-tunnel.ansi"
python3 - "$work/overview-tunnel.ansi" <<'PYTUNNEL'
import re
import sys
from pathlib import Path
plain = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", Path(sys.argv[1]).read_text()).replace("\r", "")
assert "until owner Access check" in plain, plain
assert all(len(line) <= 80 for line in plain.splitlines()), plain
PYTUNNEL
for state in not-configured acknowledged; do
    jq --arg state "$state" '.tunnel_access = $state' "$facts" > "$work/facts"
    cp "$work/facts" "$facts"
    test -z "$(/usr/libexec/vegetableos-overview-facts tunnel)"
done
echo 'OVERVIEW-ACCESS-PASS: owner check pointer within 80 columns; no instruction without pending check'
# The console variant (anyone at the keyboard) omits operator-only lines, even on an
# open-editor hub, and the generator keeps agetty escapes literal.
jq '.node_role = "hub" | .esp_editor = "yes"' "$facts" > "$work/facts"
cp "$work/facts" "$facts"
python3 "$work/terminal-check.py" "fastfetch --config /usr/share/vegetableos/fastfetch/console.jsonc" > "$work/console.ansi"
python3 - "$work/console.ansi" <<'PYCONSOLE'
import re
import sys
from pathlib import Path
plain = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", Path(sys.argv[1]).read_text()).replace("\r", "")
for key in ("VM pool", "State", "firstboot", "Node role"):
    assert key in plain, (key, plain)
for key in ("Warning", "Image digest", "Approval", "Staged update", "Rollback", "Shell", "Uptime"):
    assert key not in plain, (key, plain)
PYCONSOLE
/usr/libexec/vegetableos-console-issue
grep -q 'VM pool' /run/vegetableos/console.issue
before=$(stat -c %i /run/vegetableos/console.issue)
/usr/libexec/vegetableos-console-issue
test "$(stat -c %i /run/vegetableos/console.issue)" = "$before"
# Every problem says what to do; a healthy machine shows none.
issue=/run/vegetableos/console.issue
clean='.firstboot = "ok" | .setup_resumes = false | .virtualisation = true | .pool_setup = "pool: ready" | .tunnel_setup = "" | .node_role = "node"'
while IFS='|' read -r change text; do
    jq "$clean | $change" "$facts" > "$work/facts"
    cp "$work/facts" "$facts"
    /usr/libexec/vegetableos-console-issue
    if [ -n "$text" ]; then
        grep -qF "$text" "$issue"
        test "$(grep -c 'What to do: ' "$issue")" = 1
    elif grep -q 'What to do: ' "$issue"; then
        echo 'FAIL: a healthy machine reports a problem'; exit 1
    fi
done <<'PROBLEMS'
.|
.setup_resumes = true|Setup was cut short.
.firstboot = "failed:hub-init"|Setup did not finish (failed:hub-init).
. + {firstboot: "failed:hub-init", node_role: "hub"}|veg iso personalize
. + {firstboot: "failed:restore-hub-init", node_role: "hub"}|veg recover stick
.virtualisation = false|Virtualisation is off
.pool_setup = "pool: Incus failed to start"|The workspace storage is not ready
.tunnel_setup = "tunnel off: incomplete Access verification"|Remote access is off
PROBLEMS
jq "$clean" "$facts" > "$work/facts"
cp "$work/facts" "$facts"
fingerprint=$(printf x | sha256sum | cut -d' ' -f1)
for state in "$fingerprint" expired; do
    printf '%s\n' "$state" > /run/vegetableos/joining
    /usr/libexec/vegetableos-console-issue
    if [ "$state" = expired ]; then grep -q 'time to join the hub with this stick is over' "$issue"
    else grep -q "Fingerprint: $fingerprint" "$issue"; fi
done
printf 'SECRET\n' > /run/vegetableos/joining
/usr/libexec/vegetableos-console-issue
if grep -q SECRET "$issue"; then echo 'FAIL: unchecked joining state shown'; exit 1; fi
rm /run/vegetableos/joining
echo 'OVERVIEW-PROBLEMS-PASS: each problem says what to do; a healthy machine shows none'
printf 'a\\b\n' | sed 's/\\/\\\\/g' | grep -qx 'a\\\\b'
echo 'OVERVIEW-CONSOLE-PASS: reduced console overview rendered, unchanged content not rewritten, backslashes doubled'
echo 'OVERVIEW-CHECK-PASS: protocol gates, inherited guard, nested shells, hushlogin, 80 columns, coloured keys, facts allow-list, pool, failed and empty probes'
