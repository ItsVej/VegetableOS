#!/bin/sh
# Repair Docker's lost hardlink capabilities without restoring other RPM metadata.
set -eu
export LC_ALL=C
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

verify() {
    rc=0
    rpm -Va --nofiledigest > "$1" 2>&1 || rc=$?
    [ "$rc" -le 1 ]
}

verify "$work/before"
# Use a literal tab: RPM's query formatter does not expand \t.
rpm -qa --qf "$(printf '[%%{FILECAPS}\t%%{FILENAMES}\n]')" > "$work/files"
awk -F '\t' '$1 != "" && $1 != "(none)"' "$work/files" > "$work/caps"
: > "$work/missing"
while IFS="$(printf '\t')" read -r cap file; do
    if [ ! -e "$file" ]; then
        printf '%s\n' "$file" >> "$work/missing"
        continue
    fi
    setcap "$cap" "$file"
done < "$work/caps"
if [ -s "$work/missing" ]; then
    echo 'RPM-CAPS-FAIL: capability-bearing files missing' >&2
    cat "$work/missing" >&2
    exit 1
fi
verify "$work/after"
echo 'RPM-VA-BEFORE (no file digests):'
sha256sum "$work/before"
echo 'RPM-VA-AFTER (no file digests):'
sha256sum "$work/after"
# A capability-only mismatch vanishes entirely; other flags must remain identical.
awk '
    /^[.SM5DLUGT?]{8}P/ {
        $0 = substr($0, 1, 8) "." substr($0, 10)
        if (substr($0, 1, 9) == ".........") next
    }
    { print }
' "$work/before" > "$work/expected"
sort "$work/expected" > "$work/expected.sorted"
sort "$work/after" > "$work/after.sorted"
diff -u "$work/expected.sorted" "$work/after.sorted"
if grep '^.\{8\}P' "$work/after"; then
    echo 'RPM-CAPS-FAIL: capability metadata still differs' >&2
    exit 1
fi
rc=0
diff -u "$work/before" "$work/after" || rc=$?
[ "$rc" -le 1 ]
echo 'RPM-CAPS-ONLY-PASS: no missing capability-bearing files; only P flags disappeared'
