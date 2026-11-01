#!/usr/bin/env python3
"""Kill test 1 tally (#VOBP4T7). Run from the repository root: python3 scripts/kill-test-1.py <last-task-commit>.

Counts, for every #VOBP task commit up to and including the given commit:
  - lines added plus removed per path (git show --numstat), split into host enablement and other work;
  - task commits whose counted lines are more than half host work;
  - independent per-task review rounds (raw review outputs named after a task under reviews/, plus extra rounds
    named on the command line as TASK=N for reviews whose raw outputs are not committed). Phase-gate, early-signoff
    and containment reviews are not attributed to a task and are not counted.
"""
import collections, re, subprocess, sys

# Host enablement: work that exists only because VegetableOS ships its own bootable host.
HOST = re.compile(
    r"^(image/|\.github/workflows/image\.yml$|xtask/src/(image|iso)|xtask/itest/installer|xtask/src/itest/installer"
    r"|crates/veg-install/|crates/veg-cli/src/iso|crates/veg-common/src/(install_config|media)"
    r"|apps/configurator/|packages/install-config/|deploy/cloudflared/"
    r"|docs/(personalised-install|hub|storage-pool|install))"
)
# Not effort on product or test code: review records and raw review outputs, council research, the plan,
# lockfiles, generated API specs and test fixtures.
EXCLUDE = re.compile(
    r"^(reviews/|research/|plans/|Cargo\.lock$|pnpm-lock\.yaml$|crates/veg-hub/openapi\.json$)|/fixtures/"
)
ROUND = re.compile(r"^reviews/p\d+/(VOBP\d+T\d+)\.(?:[^/]*\.)?(?:opus|fable)\.txt$")


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True, check=True).stdout


def main():
    usage = "usage: kill-test-1.py <last-task-commit | VOBPnTm> [VOBPnTm=extra-rounds ...]"
    if len(sys.argv) < 2 or not all(re.fullmatch(r"VOBP\d+T\d+=\d+", a) for a in sys.argv[2:]):
        sys.exit(usage)
    head, extra = sys.argv[1], dict(a.split("=") for a in sys.argv[2:])
    if re.fullmatch(r"VOBP\d+T\d+", head):
        # Resolve a task ID to its commit by subject, so the tally survives squash merges.
        found = [sha for sha, subject in (l.split("|", 1) for l in git("log", "--format=%h|%s", "HEAD").splitlines())
                 if subject.startswith(f"#{head}: ")]
        if len(found) != 1:
            sys.exit(f"expected exactly one commit with subject #{head}: on HEAD, found {len(found)}")
        head = found[0]
    commits = [l.split("|", 1) for l in git("log", "--reverse", "--format=%h|%s", head).splitlines()]
    tasks = [(sha, re.match(r"#(VOBP\d+T\d+):", s).group(1)) for sha, s in commits if re.match(r"#VOBP\d+T\d+:", s)]
    rounds = collections.Counter()
    for path in git("ls-tree", "-r", "--name-only", head, "reviews").splitlines():
        m = ROUND.match(path)
        if m:
            rounds[m.group(1)] += 1
    unknown = sorted(set(extra) - {task for _, task in tasks})
    if unknown:
        sys.exit("unknown task in extra rounds: " + ", ".join(unknown))
    for task, n in extra.items():
        rounds[task] += int(n)
    total = collections.Counter()
    phase = collections.defaultdict(collections.Counter)
    print("| Task | Commit | Host lines | Other lines | Host-dominant | Review rounds |")
    print("| --- | --- | ---: | ---: | --- | ---: |")
    dominant = 0
    for sha, task in tasks:
        c = collections.Counter()
        for line in git("show", "--numstat", "--no-renames", "--format=", sha).splitlines():
            added, removed, path = line.split("\t", 2)
            if added == "-" or EXCLUDE.search(path):
                continue
            c["host" if HOST.match(path) else "other"] += int(added) + int(removed)
        host_task = c["host"] * 2 > c["host"] + c["other"]
        dominant += host_task
        kind = "host" if host_task else "other"
        total["host"] += c["host"]; total["other"] += c["other"]; total["rounds_" + kind] += rounds[task]
        p = task.split("T")[0]
        phase[p]["host"] += c["host"]; phase[p]["other"] += c["other"]
        print(f"| #{task} | `{sha}` | {c['host']} | {c['other']} | {'yes' if host_task else ''} | {rounds[task]} |")
    print()
    for p, c in phase.items():
        s = c["host"] + c["other"]
        print(f"{p}: host {c['host']}, other {c['other']}, share {c['host'] * 100 / max(s, 1):.1f}%")
    lines = total["host"] + total["other"]
    r = total["rounds_host"] + total["rounds_other"]
    print(f"lines: host {total['host']} of {lines} = {total['host'] * 100 / max(lines, 1):.1f}%")
    print(f"task commits: host-dominant {dominant} of {len(tasks)} = {dominant * 100 / max(len(tasks), 1):.1f}%")
    print(f"review rounds: on host-dominant tasks {total['rounds_host']} of {r} = {total['rounds_host'] * 100 / max(r, 1):.1f}%")


main()
