#!/bin/sh
# Runs in the built host image, never signs in or starts the adapter.
set -eu
root=${VEG_IMAGE_ROOT:-}
unit=$root/usr/share/containers/systemd/cliproxyapi.container
config=$root/usr/share/vegetableos/cliproxyapi/config.json
[ -x "$root"/usr/libexec/cli-proxy-api ]
[ -x "$root"/usr/libexec/vegetableos-cliproxyapi-check ]
[ -x "$root"/usr/sbin/veg-model-login ]
[ -f "$unit" ]
[ -s "$root/usr/share/vegetableos/cliproxyapi/base.oci.tar" ]
broker=$root/usr/lib/systemd/system/veg-broker.service
# PrivatePIDs was added in 257; check the built image, not the build host.
systemctl --version | awk 'NR == 1 { ok = ($1 == "systemd" && $2+0 >= 257) } END { exit !ok }'
# Evaluate accumulated/reset directives, rather than matching one spelling/line.
# The temporary parent hides future OAuth/config files, even after broker start.
awk '
  /\\$/ { unsupported=1 }
  { sub(/^[ \t]+/, ""); sub(/[ \t]+$/, ""); sub(/[ \t]*=[ \t]*/, "=") }
  /^\[/ { service = ($0 == "[Service]") }
  service && /^[A-Za-z]+=/ {
    key = substr($0, 1, index($0, "=")-1)
    value = substr($0, index($0, "=")+1)
    if (key == "PrivatePIDs") private_pids = value
    if (value == "") settings[key] = ""
    else settings[key] = settings[key] " " value
  }
  END {
    n = split(settings["TemporaryFileSystem"], entries, " ")
    for (i=1; i<=n; i++) {
      if (entries[i] == "") continue
      if (entries[i] == "/var/lib/vegetableos:ro") hidden=1
      else if (entries[i] != "/etc/vegetableos:ro") exit 1
    }
    n = split(settings["BindReadOnlyPaths"], entries, " ")
    for (i=1; i<=n; i++) {
      p=entries[i]
      if (p == "") continue
      if (p == "/var/lib/vegetableos/cliproxyapi/broker-key" || p == "-/var/lib/vegetableos/cliproxyapi/broker-key") keybound=1
      else if (p != "/var/lib/vegetableos/snapshots" && p != "/etc/vegetableos/broker/config.json" && p != "-/etc/vegetableos/egress/workspaces/network") exit 1
    }
    state = settings["StateDirectory"]
    gsub(/^[ \t]+|[ \t]+$/, "", state)
    if (private_pids != "yes" || unsupported || state != "vegetableos/broker" || !hidden || !keybound || settings["BindPaths"] != "" ||
        settings["ReadWritePaths"] != "" || settings["RootDirectory"] != "" ||
        settings["RootImage"] != "") exit 1
  }
' "$broker"
for path in /var/lib/vegetableos/cliproxyapi /var/lib/vegetableos/cliproxyapi/auth; do
  awk -v path="$path" '
    $1 == "d" && $2 == path && $3 == "0700" && $4 == "root" && $5 == "root" { found=1 }
    END { exit !found }
  ' "$root/usr/lib/tmpfiles.d/vegetableos.conf"
done
grep -qx 'Pull=never' "$unit"
grep -qx 'StandardError=journal' "$unit"
grep -qx 'StartLimitBurst=3' "$unit"
grep -qx 'UMask=0077' "$unit"
# Match the immutable executable bind mount to container-readable SELinux policy.
case "$(matchpathcon -n /usr/libexec/cli-proxy-api)" in
  *:container_ro_file_t:*) ;; *) exit 1 ;;
esac
if grep -q '^\[Install\]' "$unit"; then exit 1; fi
if grep -q '^WantedBy=' "$unit"; then exit 1; fi
grep -qx 'Network=host' "$unit"
# Error logs must never reach the token store: a read-only WRITABLE_PATH and no tmpfs.
grep -qx 'Environment=WRITABLE_PATH=/tmp' "$unit"
grep -qx 'ReadOnly=true' "$unit"
grep -Eq '^PodmanArgs=.* --read-only-tmpfs=false( |$)' "$unit"
grep -qx 'ConditionPathExists=/var/lib/vegetableos/cliproxyapi/ready' "$unit"
jq -e '.server.host == "127.0.0.1" and .server.port == 8317 and
  .management["secret-key"] == "" and .management["disable-control-panel"] == true and
  .oauth["auth-dir"] == "/var/lib/vegetableos/cliproxyapi/auth" and
  .["api-keys"] == {}' "$config" >/dev/null
[ ! -e "$root"/var/lib/vegetableos/cliproxyapi/ready ]
[ ! -e "$root"/var/lib/vegetableos/cliproxyapi/auth ]
state=$(systemctl is-enabled cliproxyapi.service 2>/dev/null || true)
case "$state" in ''|not-found|static|generated|disabled) ;; *) exit 1 ;; esac
if systemctl list-dependencies --plain multi-user.target | grep -q cliproxyapi; then exit 1; fi
printf '%s\n' 'CLIPROXYAPI-IMAGE-CHECK: loopback, management off, no credentials, opt-in only'

# Restore only a previously approved route after reboot.
route=$root/usr/lib/systemd/system/vegetableos-model-route.service
for setting in 'Description=Restore the owner-approved ChatGPT model route' 'ConditionPathExists=/etc/vegetableos/broker/config.json' 'ConditionPathExists=/var/lib/vegetableos/cliproxyapi/ready' 'ConditionPathExists=!/var/lib/vegetableos/panic.json' 'Requires=vegetableos-incus-boot.service' 'ExecCondition=/usr/bin/jq -e ".route == \"subscription\" and .upstream == \"http://127.0.0.1:8317\"" /etc/vegetableos/broker/config.json' 'Wants=network-online.target' 'After=network-online.target vegetableos-incus-boot.service' 'Before=vegetableos-update-apply.service vegetableos-update-health.service vegetableos-hub.service' 'Type=oneshot' 'User=root' 'ExecCondition=/usr/libexec/vegetableos-cliproxyapi-check' 'ExecStart=/usr/bin/systemctl start cliproxyapi.service' 'ExecStart=/usr/bin/systemctl start veg-broker.service' 'RemainAfterExit=yes' 'UMask=0077' 'WantedBy=multi-user.target'; do
  grep -qxF "$setting" "$route" || exit 1
done
