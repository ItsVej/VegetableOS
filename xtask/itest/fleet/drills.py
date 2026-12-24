"""Faults a real fleet meets. Each drill breaks something, then only watches."""
import json
import os
import pathlib
import pty
import random
import re
import select
import shlex
import shutil
import socket
import subprocess
import threading
import time
import types
from concurrent.futures import ThreadPoolExecutor
from unittest import mock

import owner
from owner import Owner
from vm import VM, BenchError, install, log, push_service, wait

ALL = {}
INSTALLED = pathlib.Path("/work/installed")
NEW = {}  # Drills that enrol their own fleet, and its number of members.


def drill(function):
    ALL[function.__name__.replace("_", "-")] = function
    return function


class Workspace:
    """A real workspace on the first member, or another one, made from Canopy, with something writing in it."""

    def __init__(self, fleet, vm=None, old=False):
        fleet.allow_owner_api()
        answering(fleet, time.monotonic())
        self.vm = vm or fleet.members[0]
        node = self.vm.sh("jq -r .node_id /var/lib/vegetableos/tls/local.json").strip()
        path = f"/owner/nodes/{node}/workspaces"
        # A machine that has just started still unpacks the template, and says so.
        self.ask(fleet, "incus list ws-carrot -f csv -c n", lambda: wait(
            "the machine to be ready for a workspace", 600, lambda: fleet.request("POST", path, {
                "name": "carrot", "vcpu": 2, "memory_gib": 2, "size_gib": 10, "t3_connect": False}, 880), 10))
        self.ask(fleet, "incus list ws-carrot status=running -f csv -c n",
                 lambda: fleet.request("POST", f"{path}/carrot/start", None, 880))
        fleet.forbid_owner_api()
        # Releases without fix/workspace-disk-first start services before their disk is there.
        again = "Restart=always\\nRestartSec=5\\n" if old or fleet.running == "base" else ""
        self.sh(f"printf '[Service]\\n{again}ExecStart=/workspace/worker\\n[Install]\\nWantedBy=multi-user.target\\n' "
                ">/etc/systemd/system/work.service; "
                "printf '#!/bin/sh\\nwhile sleep 1; do date +%%s >>/workspace/work; sync /workspace/work; done\\n' "
                ">/workspace/worker; chmod +x /workspace/worker; systemctl enable -q --now work.service")
        self.boot, self.seen = self.boot_id(), []
        self.intact()
        log("a workspace is at work")

    def ask(self, fleet, done, request):
        for attempt in range(6):
            try:
                return request()
            except (BenchError, OSError):
                if fleet.running != "base" or attempt == 5:
                    raise
                log("the installed hub hangs; restarting it by hand")  # See answering().
                fleet.hub.sh("systemctl restart vegetableos-hub.service", 120)
                answering(fleet, time.monotonic())
                if "ws-carrot" in self.vm.sh(done):
                    return None

    def sh(self, script, timeout=30):
        return self.vm.sh(f"incus exec ws-carrot -- sh -c {shlex.quote(script)}", timeout)

    def boot_id(self):
        return self.sh("cat /proc/sys/kernel/random/boot_id").strip()

    def needs_closing(self):
        """Ends as a database does: it needs a few seconds, then writes that it closed properly."""
        self.sh("mkdir -p /etc/systemd/system/work.service.d; printf '[Service]\nExecStop=/bin/sh -c "
                "\"sleep 5; cat /proc/sys/kernel/random/boot_id >>/workspace/closed; sync\"\n' "
                ">/etc/systemd/system/work.service.d/close.conf; systemctl daemon-reload")

    def closed(self):
        """The starts of this workspace that ended properly."""
        return self.sh("cat /workspace/closed 2>/dev/null || true").split()

    def intact(self, restarted=False):
        """It runs and works on, by itself, and everything that was written is still there."""
        def lines():
            written = self.sh("cat /workspace/work").split("\n")
            # What it wrote before a restart does not show that it works again.
            found.append(len(written))
            return written if len(written) > found[0] + 5 or written[:len(before)] != before else None
        before, found = self.seen, []
        after, _ = wait("the workspace to work on", 420, lines, 5)
        if not all(re.fullmatch(r"\d{10}", line) for line in after[:-1]) or after[:len(before)] != before:
            raise BenchError("the workspace lost or damaged work")
        if not restarted and self.boot_id() != self.boot:
            raise BenchError("the workspace restarted")
        self.boot, self.seen = self.boot_id(), after[:-1]
        return True


def hub_pid(fleet):
    return fleet.hub.sh("systemctl show -p MainPID --value vegetableos-hub.service").strip()


@drill
def hub_hang(fleet):
    """The hub process stops making progress but stays alive, as on 1 December."""
    wait("a healthy fleet", 240, fleet.all_fresh, 3)
    before = hub_pid(fleet)
    fleet.hub.sh(f"kill -STOP {before}")
    log(f"hub process {before} is frozen")
    started = time.monotonic()
    wait("the hub to be replaced", 120, lambda: hub_pid(fleet) not in ("0", before))
    replaced = time.monotonic() - started
    since = time.monotonic()
    wait("every machine to report to the new hub", 180, lambda: reporting_since(fleet, since), 2)
    total = time.monotonic() - started
    if replaced > 120:
        raise BenchError(f"hub took {replaced:.0f}s to recover")
    return {"hub_replaced_seconds": round(replaced), "all_reporting_seconds": round(total)}


@drill
def flaky_wifi(fleet):
    """Wi-Fi loses the announcements that members find the hub with. Ordinary traffic still gets through."""
    wait("a healthy fleet", 240, fleet.all_fresh, 3)
    for vm in fleet.members:
        vm.sh("nft 'add table inet drill; add chain inet drill lost { type filter hook input priority -300; }; "
              "add rule inet drill lost udp dport 5353 drop'")
    log("members hear no announcements any more")
    slowest = 0
    for _ in range(4):
        moment = time.monotonic()
        _, waited = wait("another report from every machine", 150, lambda: reporting_since(fleet, moment), 3)
        slowest = max(slowest, waited)
    for vm in fleet.members:  # The relay that agents reach their models with asks the same way.
        if fleet.hub.ip not in vm.sh("timeout 5 veg-node model-hub-addresses"):
            raise BenchError(f"{vm.name} would not find the hub's models")
        vm.sh("nft delete table inet drill")
    return {"slowest_report_seconds": round(slowest)}


def reporting_since(fleet, moment):
    """Every machine has reported to the hub since a moment of time.monotonic()."""
    return fleet.all_fresh(time.monotonic() - moment)


@drill
def certificates(fleet):
    """Members keep working long after the 90-day certificate they joined with."""
    def boot_after(days):
        fleet.stop()
        clock = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(time.time() + days * 86400))
        fleet.start(["-rtc", f"base={clock}"])
        log(f"it is now {fleet.members[0].sh('date -u +%F').strip()}")
        return time.monotonic()
    def certificate(vm):
        return vm.python("import json,hashlib\n"
                         "t=json.load(open('/var/lib/vegetableos/tls/local.json'))\n"
                         "print(hashlib.sha256(bytes(t['client'])).hexdigest())").strip()
    before = [certificate(vm) for vm in fleet.members]
    moment = boot_after(65)
    wait("every machine to report on day 65", 300, lambda: reporting_since(fleet, moment), 3)
    # The first attempt waits 15 minutes, in case an update is about to be rolled back.
    _, waited = wait("members to renew", 20 * 60,
                     lambda: all(certificate(vm) != old for vm, old in zip(fleet.members, before)), 10)
    log(f"both members renewed after {waited:.0f}s")
    moment = boot_after(95)
    wait("every machine to report on day 95", 300, lambda: reporting_since(fleet, moment), 3)
    return {"renewed_after_seconds": round(waited), "reporting_on_day": 95}


@drill
def power_cuts(fleet):
    """Pull the plug on random machines, sometimes during boot, always while they write."""
    rounds, worst = 12, 0
    dice = random.Random(1201)
    work = Workspace(fleet)
    for number in range(1, rounds + 1):
        victims = dice.sample(fleet.vms, dice.randint(1, len(fleet.vms)))
        for vm in victims:
            vm.sh("mkdir -p /var/tmp/bench; (while :; do date +%s.%N >>/var/tmp/bench/log; "
                  "sync -d /var/tmp/bench/log; done) >/dev/null 2>&1 &", check=False)
        time.sleep(dice.uniform(1, 20))
        for vm in victims:
            vm.cut_power()
            vm.start()
            if dice.random() < 0.4:
                time.sleep(dice.uniform(2, 25))
                vm.cut_power()
                vm.start()
        moment = time.monotonic()
        _, waited = wait("every machine to report again", 420, lambda: reporting_since(fleet, moment), 3)
        worst = max(worst, waited)
        log(f"round {number}/{rounds}: {', '.join(v.name for v in victims)} back in {waited:.0f}s")
        work.intact(restarted=work.vm in victims)
    log("now in the middle of a snapshot of the workspace")
    # The first half of the pair exists, the second half and the end of the record do not.
    work.vm.sh(r"""echo 1 >/proc/sys/kernel/sysrq
count() { lvs --noheadings -o lv_name veg-workspaces | grep -c carrot; }
before=$(count)
export -f count; export before
nohup bash -c 'until [ "$(count)" -gt "$before" ]; do :; done; echo b >/proc/sysrq-trigger' >/dev/null 2>&1 &
# A snapshot skips its turn while the workspace is busy with something else.
nohup sh -c 'while :; do systemctl start vegetableos-snapshots.service; sleep 5; done' >/dev/null 2>&1 &""", check=False)
    before = work.boot
    wait("the machine to lose power during the snapshot", 180, lambda: work.boot_id() != before, 3)
    work.intact(restarted=True)
    if work.vm.sh("journalctl -b --no-pager -g 'unfinished snapshot removed'", check=False)[0]:
        raise BenchError("the power did not fail in the middle of the snapshot, so nothing was tested")
    work.vm.sh("systemctl start vegetableos-snapshots.service", 180)
    return {"rounds": rounds, "slowest_recovery_seconds": round(worst)}


@drill
def hub_lost(fleet):
    """The hub machine dies for good. The owner's phone must hear about it within ten minutes."""
    service = push_service()
    fleet.allow_owner_api()
    fleet.request("POST", "/owner/push", fleet.owner.phone())
    fleet.forbid_owner_api()
    log("phone registered; waiting for members to collect their messages")
    time.sleep(90)
    members = [vm.ip for vm in fleet.members]

    def told():
        return any(address in members for _, address in service.calls)
    if told():
        raise BenchError("a member raised the alarm while the hub still worked")
    fleet.hub.cut_power()
    started = time.monotonic()
    _, waited = wait("a member to call the push service", 600, told)
    log(f"{service.calls[-1][1]} called the push service after {waited:.0f}s")
    return {"alerted_after_seconds": round(time.monotonic() - started)}


def asks_a_model(fleet, vm):
    """The machine reaches a model through its hub. The provider is a file server on the hub's loopback."""
    fleet.hub.sh("""umask 077; mkdir -p /run/bench-model/v1; echo '{"data":[]}' >/run/bench-model/v1/models
touch /var/lib/vegetableos/cliproxyapi/ready; printf %064d 0 >/var/lib/vegetableos/cliproxyapi/broker-key
echo '{"route":"subscription","upstream":"http://127.0.0.1:8317"}' >/etc/vegetableos/broker/config.json
systemd-run -q --unit=bench-model python3 -m http.server 8317 --bind 127.0.0.1 --directory /run/bench-model""")
    request = "curl -sS -o /dev/null -w '%{http_code}' -m 20 http://127.0.0.1:8318/v1/models"
    wait("the hub to answer a model request", 120, lambda: vm.sh(request, 30) == "200", 5)
    # With an account but no broker, the hub would count as frozen.
    fleet.hub.sh("systemctl stop bench-model; cd /var/lib/vegetableos/cliproxyapi; "
                 "rm ready broker-key /etc/vegetableos/broker/config.json")
    log(f"{vm.name} got an answer to a model request")


@drill
def behind_nat(fleet):
    """A machine inside a PC hears no announcements, and nothing can reach it. It must do all that others do."""
    vm = fleet.members[0]
    vm.hint = fleet.hub.ip
    fleet.create(INSTALLED, fleet.target)
    moment = time.monotonic()
    fleet.reboot(vm)
    wait("the machine to report after a restart", 240, lambda: reporting_since(fleet, moment), 3)
    asks_a_model(fleet, vm)
    work = Workspace(fleet)
    measured = arrives(fleet, {"usr/share/bench-next": "next"})
    work.intact(restarted=True)
    return measured


NEW["behind-nat"] = 1


@drill
def pc(fleet):
    """A PC joins with one command, keeps its own Linux to itself, and is as it was after another one."""
    from pc import KUBERNETES, Pc, owner_computer, publish, surroundings
    measured, computer = {}, Pc(1, fleet.dir)
    fleet.create(INSTALLED, fleet.target)
    fleet.installer()  # The one that the PC downloads.
    fleet.allow_owner_api()
    phone = push_service()
    fleet.request("POST", "/owner/push", fleet.owner.phone())
    for name in ("owner-ssh", "owner-ssh.pub"):  # The installed machines know this key.
        shutil.copy(INSTALLED.parent / "base" / name, fleet.dir)
    computer.make((fleet.dir / "owner-ssh.pub").read_text())
    publish(fleet, computer, fleet.target)
    surroundings()
    computer.start()
    veg = owner_computer(fleet, computer)
    before = computer.outside(SNAPSHOT)

    # Whatever stops the owner or the PC halfway, the same command finishes it.
    if "Nothing was changed" not in veg("add", "pc", "--memory", "6", answer="n\n", code=1) or computer.outside(SNAPSHOT) != before:
        raise BenchError("looking at the PC changed it")
    started = time.monotonic()
    veg("add", "pc", "--memory", "6", answer="\n", until="Downloading")
    wait("the installation", 900, lambda: "installing" in computer.service())
    computer.fill()
    wait("the installation to pause at a full disk", 120, lambda: "paused" in computer.service())
    computer.outside("rm /var/lib/full")
    wait("the installation to continue", 60, lambda: "installing" in computer.service())
    time.sleep(20)
    computer.cut_power()
    computer.start()
    link = re.search(r"https://vegos.example.com/machines#join=([0-9a-f]{64})\n", veg("add", "pc", until="#join="))
    measured["ready_for_approval_seconds"] = round(time.monotonic() - started)
    fleet.sign_in()  # The invitation restarted the hub.
    row, = fleet.waiting()
    if row["fingerprint"] != link[1] or row["address"]:
        raise BenchError(f"the link does not lead to {row}")
    fleet.adopt({link[1]: "radish"})
    if not re.search("Radish (joined|is running)", veg("add", "pc")):  # It may see it happen, or come later.
        raise BenchError("the command does not say that the machine joined")
    computer.login = fleet.hub.sh("cat /etc/vegetableos/owner-user 2>/dev/null || echo root").strip()
    fleet.vms.append(computer)
    fleet.members.append(computer)
    wait("the machine in the PC to report", 300, fleet.all_fresh, 3)
    asks_a_model(fleet, computer)
    work = Workspace(fleet)

    def fenced():
        for name, shell in (("the machine", computer.sh), ("a workspace", work.sh)):
            if (reached := computer.reaches(shell)) != {"LAN", "internet"}:
                raise BenchError(f"{name} reaches {reached}")
    fenced()
    seen = computer.outside("nsenter -t $(pgrep -f 'machine run$') -m -- setpriv --reuid=vegetableos-machine --regid=vegetableos-machine --clear-groups cat /home/owner/private 2>&1", check=False)
    if seen[0] == 0:
        raise BenchError("the service can read the owner's files")
    log("only the LAN and the internet answer the machine and its workspace")

    # What a workspace deletes, the PC gets back when Ubuntu trims its disk, which it does weekly.
    def used():
        return round(int(computer.outside("du -B1 /var/lib/vegetableos-machine/disk.raw").split()[0]) / 2**30, 1)
    sizes = [used()]
    for step in ("head -c 5G /dev/urandom >/workspace/big; sync", "rm /workspace/big; sync; fstrim /"):
        work.sh(step, 1200)
        time.sleep(30)
        sizes.append(used())
    measured["disk_gib_before_full_deleted"] = sizes
    if not sizes[2] < sizes[0] + 1 < sizes[1]:
        raise BenchError(f"deleted work still takes space on the PC: {sizes}")

    # Something on the PC throws away every firewall rule.
    boot, moment = computer.boot_id(), time.monotonic()
    computer.outside("nft flush ruleset")
    _, waited = wait("the machine to notice", 60, lambda: not computer.outside("ss -Hltn sport = :4722").strip()
                     or "vegetableos_machine" in computer.outside("nft list tables"), 0.5)
    measured["fence_noticed_seconds"] = round(waited)
    wait("the machine to come back behind its fence", 600, lambda: computer.boot_id() != boot, 3)
    computer.outside(KUBERNETES)
    work.intact(restarted=True)
    fenced()

    for off in (lambda: computer.outside("systemctl poweroff", check=False), computer.cut_power):
        boot = computer.boot_id()
        off()
        wait("the PC to turn off", 240, lambda: not computer.running())
        moment = time.monotonic()
        computer.start()
        wait("the machine to come back with the PC", 600, lambda: computer.boot_id() != boot and reporting_since(fleet, moment), 3)
        work.intact(restarted=True)
        log("the PC restarted, and its workspace works on")

    # The PC sleeps for a while.
    # Nothing here corrects a workspace that starts some seconds late: Ubuntu wants an authenticated time.
    offsets = lambda: [float(shell("date +%s.%N")) - time.time() for shell in (computer.sh, work.sh)]
    at_first = offsets()
    if max(map(abs, at_first)) > 30:
        raise BenchError(f"the clocks were wrong before the PC slept: {at_first}")
    on_time = lambda: all(abs(now - then) < 3 for now, then in zip(offsets(), at_first))
    calls = len(phone.calls)
    slept = computer.sleep(6 * 60)
    moment = time.monotonic()
    _, waited = wait("its workspace to work on at the right time", 60, on_time)
    log(f"the PC slept {slept:.0f}s, and its workspace answered {waited:.0f}s later")
    measured["after_sleep_seconds"] = round(waited)
    wait("the machine to report", 300, lambda: reporting_since(fleet, moment), 3)
    if len(phone.calls) != calls:
        raise BenchError("a sleeping PC woke its owner")

    space = "$(($(df --output=avail -B1 /var/lib | tail -1) - 4600000000))"
    computer.outside(f"fallocate -l {space} /var/lib/full")
    wait("the machine to pause", 60, lambda: "paused" in computer.service())
    veg("status", "pc")
    time.sleep(3 * 60)
    computer.outside("rm /var/lib/full")
    # Not after another three minutes: a clock that jumped would hold the workspace for that long.
    _, waited = wait("its workspace to work on at the right time", 60, on_time)
    measured["after_full_seconds"] = round(waited)
    if "running" not in computer.service():
        raise BenchError("the PC still calls its machine paused")
    work.intact()

    # The disk fills up at once, while a workspace writes: QEMU stops before the service can look.
    work.sh("systemd-run -q --unit=writer sh -c 'head -c 6G /dev/urandom >/workspace/big; sync'")
    time.sleep(5)
    computer.fill()
    time.sleep(20)
    if "paused" not in computer.service():
        raise BenchError("the machine wrote on without any space")
    computer.outside("rm /var/lib/full")
    wait("the machine to work on after a full disk", 120, lambda: "running" in computer.service() and
         "the disk was full; the machine continues" in computer.outside("journalctl -b -u vegetableos-machine -o cat"))
    wait("the workspace to finish its writing", 600, lambda: "inactive" in work.sh("systemctl is-active writer || :"), 5)
    work.sh("rm /workspace/big; sync; fstrim /", 1200)
    work.intact()

    # Another size, and the program that belongs to it. Too much is refused, and work is not cut off unasked.
    veg("add", "pc", "--memory", "11", code=1)
    veg("add", "pc", "--memory", "7", answer="n\n", code=1)
    work.intact()
    computer.outside("echo '# old' >>/etc/systemd/system/vegetableos-machine.service")
    boot = computer.boot_id()
    veg("add", "pc", "--memory", "7", answer="\n")
    wait("the machine to come back in its new size", 600, lambda: computer.boot_id() != boot, 3)
    if "# old" in computer.outside("cat /etc/systemd/system/vegetableos-machine.service"):
        raise BenchError("adding the PC again kept the old service")
    work.intact(restarted=True)

    measured.update(arrives(fleet, {"usr/share/bench-next": "next"}))
    work.intact(restarted=True)
    measured.update(returns(fleet, computer, {"usr/lib/systemd/systemd": "#!/bin/sh\nexit 1\n"}, 45))
    work.intact(restarted=True)

    # The hub got another address since the PC joined.
    computer.outside("sed -i s/10.77.0.10/10.77.0.40/ /etc/vegetableos-machine.json; systemctl restart vegetableos-machine", 240)
    veg("add", "pc", answer="\n")
    if fleet.hub.ip not in computer.outside("cat /etc/vegetableos-machine.json"):
        raise BenchError("the command did not pass on the hub's address")
    moment = time.monotonic()
    wait("the machine to report", 300, lambda: reporting_since(fleet, moment), 3)

    veg("remove", "pc", answer="REMOVE\n")
    if (after := computer.outside(SNAPSHOT)) != before:
        raise BenchError(f"the PC is not as it was: {after}\nBefore: {before}")
    fleet.vms.remove(computer)
    fleet.members.remove(computer)

    # Again, by an owner who was given a folder with `veg` and its release. The PC downloads nothing.
    computer.outside("umount /srv/release")
    started = time.monotonic()
    link = re.search(r"#join=([0-9a-f]{64})\n", veg("add", "pc", "--memory", "6", answer="\n", until="#join=", folder=True))
    measured["from_a_folder_seconds"] = round(time.monotonic() - started)
    fleet.sign_in()
    fleet.adopt({link[1]: "turnip"})
    if not re.search("Turnip (joined|is running)", veg("add", "pc", folder=True)):
        raise BenchError("the command does not say that the machine joined")
    if computer.outside("ls -A /home/owner | grep veg-machine || :").strip():
        raise BenchError("the copied installer is still in the owner's home folder")
    veg("remove", "pc", answer="REMOVE\n", folder=True)
    if (after := computer.outside(SNAPSHOT)) != before:
        raise BenchError(f"the PC is not as it was: {after}\nBefore: {before}")
    computer.cut_power()
    computer.disk.unlink()
    return measured


NEW["pc"] = 0
# What must be the same on the PC after the machine is gone.
SNAPSHOT = """cd /; ls -d /etc/* /usr/local/* /usr/local/bin/* /var/lib/* /home/* /etc/systemd/system/* 2>/dev/null
cat /etc/passwd /etc/group /etc/shadow /etc/subuid /etc/subgid; sha256sum /home/owner/private; ls -A /home/owner /home/owner/.cache 2>/dev/null
nft list tables; ps -eo user,comm | grep -c '^vegetab'; systemctl list-units --all --plain --no-legend 'vegetable*'"""


def answering(fleet, moment=None):
    """Wait for a fleet that works. beta.23 and older can hang on any hub start; owners must
    restart those by hand, so the drill does too, and says so."""
    for attempt in range(12):
        try:
            wait("every machine to report", 150,
                 lambda: reporting_since(fleet, moment) if moment else fleet.all_fresh(), 3)
            if fleet.cookie:  # A restarted hub has forgotten the session.
                fleet.sign_in()
            return
        except BenchError:
            if fleet.running != "base" or attempt == 11:
                raise
            log("the installed hub hangs; restarting it by hand before the update")
            fleet.hub.sh("systemctl restart vegetableos-hub.service", 120)
            moment = time.monotonic()


def updated(fleet, files):
    """The owner approves a signed release from Canopy. Returns its digest."""
    if not fleet.target:
        raise BenchError("say which image to update to: --to=<name>, or --image=<name> for both")
    answering(fleet)
    name = fleet.files.derive(fleet.target, fleet.dir.name, files)
    fleet.release(name, f"v0.2.0-bench.{int(time.time())}")
    fleet.trust_bench_releases()
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())  # Those restarted every machine's agent, and the hub.
    fleet.approve_update()
    return fleet.files.digest(name)


@drill
def update(fleet):
    """An approved release reaches every machine, one at a time, and stays. Workspaces start again."""
    answering(fleet)
    work = Workspace(fleet)
    measured = arrives(fleet, {"usr/share/bench-next": "next"}, work=work)
    work.intact(restarted=True)
    return measured


@drill
def update_hub_first(fleet):
    """From a release whose hub hangs: the owner updates the hub over SSH once, then the others from Canopy.
    A version that cannot work goes back by itself first, to the old release and its older system."""
    fleet.hub.shutdown()
    fleet.hub.memory = 8704  # A hub keeps 5 GiB for itself.
    fleet.hub.start()
    fleet.hub.wait_boot()
    # A hub starts workspaces once the owner turned models on, which needs a real subscription.
    # A member has the same broker from the start. As with a real subscription, the model route
    # starts it, and late: the hub's workspaces have to wait for it.
    config = fleet.members[0].sh("cat /etc/vegetableos/broker/config.json")
    fleet.hub.sh(f"""umask 077; printf %s {shlex.quote(config)} >/etc/vegetableos/broker/config.json
mkdir -p /etc/systemd/system/vegetableos-model-route.service.d
cat >/etc/systemd/system/vegetableos-model-route.service.d/bench.conf <<'EOF'
[Unit]
ConditionPathExists=
[Service]
ExecCondition=
ExecStart=
ExecStart=/usr/bin/sleep 90
ExecStart=/usr/bin/systemctl start veg-broker.service
EOF
systemctl daemon-reload; systemctl start vegetableos-model-route.service""", 180)
    # One machine is quiet enough for the old hub to stay up while its own workspace is made.
    fleet.plug_members(False)
    own = Workspace(fleet, fleet.hub, old=True)
    own.needs_closing()
    before = own.boot
    fleet.plug_members(True)
    fleet.update(fleet.target, [fleet.hub], first="incus admin shutdown --force")  # As in docs/updates.md.
    own.intact(restarted=True)  # From here on, a hub that hangs is a failure.
    if own.closed() != [before]:
        raise BenchError("the update cut the hub's workspace off")
    first = first_to_update(fleet)
    work = Workspace(fleet, first, old=True)
    old = fleet.versions()[first.name]

    def offer(image, vms):
        fleet.release(image, f"v0.2.0-bench.{int(time.time())}")
        fleet.trust_bench_releases()
        fleet.allow_owner_api()
        answering(fleet, time.monotonic())
        fleet.approve_update(fleet.files.digest(fleet.target), vms)
    broken = fleet.files.derive(fleet.target, fleet.dir.name, {"usr/bin/veg-broker": "#!/bin/sh\nexit 1\n"})
    offer(broken, [first])
    returned = went_back(fleet, first, old, fleet.files.digest(broken), 25)
    work.intact(restarted=True)
    log(f"{first.name} went back to {old}")
    new, started = fleet.files.digest(fleet.target), time.monotonic()
    offer(fleet.target, None)
    wait("the others to run and keep the new version", 45 * 60, lambda: set(fleet.versions().values()) == {new}
         and {fleet_state(vm) for vm in fleet.members} == {"healthy"}, 10)
    seconds = time.monotonic() - started
    work.intact(restarted=True)
    moment = time.monotonic()
    wait("every machine to report", 300, lambda: reporting_since(fleet, moment), 3)
    return {"returned_after_seconds": round(returned), "others_updated_seconds": round(seconds)}


class WindowsWorkspace:
    """A Windows workspace on a member, from the owner's private image, with something writing in it."""

    def __init__(self, fleet, vm, old):
        self.fleet, self.vm, self.old = fleet, vm, old
        vm.shutdown()
        vm.memory = 10240
        vm.start()
        vm.wait_boot()
        log("importing the Windows image")
        vm.sh(f"curl -fsS -o /var/tmp/windows.tar.zst {fleet.files.url}/windows-11 && "
              "incus image import /var/tmp/windows.tar.zst --alias windows-11-pro -q; rm /var/tmp/windows.tar.zst", 3600)
        fleet.allow_owner_api()
        answering(fleet, time.monotonic())
        self.path = f"/owner/nodes/{node_id(vm)}/workspaces"
        fleet.request("POST", self.path, {"name": "desk", "template": "windows-11-pro", "vcpu": 2, "memory_gib": 4,
                                          "size_gib": 1, "windows_license_reviewed": True}, 880)
        # The image already runs one command while Windows sets itself up; this adds another.
        # All else is the owner's way.
        disk, windows = "/dev/veg-workspaces/virtual-machines_win--desk.block", "/var/tmp/windows"
        answers = f"{windows}/Windows/Panther/unattend.xml"
        text = vm.sh(f"mkdir -p {windows}; lvchange -ay -K {disk} && losetup -fP {disk} && sleep 1 && "
                     f"mount.ntfs-3g $(losetup -j {disk} -O name -n)p3 {windows} && cat {answers}", 120)
        end = "</RunSynchronous>"
        if text.count(end) != 1:
            raise BenchError(f"the Windows image runs no command of its own: {text}")
        text = text.replace(end, '<RunSynchronousCommand wcm:action="add"><Order>2</Order><Path>powershell.exe '
                            f'-NoProfile -ExecutionPolicy Bypass -File C:\\work.ps1</Path></RunSynchronousCommand>{end}')
        work = pathlib.Path(__file__).with_name("windows-work.ps1").read_text()
        vm.sh(f"printf %s {shlex.quote(text)} >{answers} && printf %s {shlex.quote(work)} >{windows}/work.ps1 && "
              f"umount {windows} && losetup -d $(losetup -j {disk} -O name -n) && lvchange -an {disk}", 120)
        fleet.request("POST", f"{self.path}/win-desk/start?kind=windows", None, 880)
        log("Windows sets itself up")
        wait("Windows to finish its setup", 2400, lambda: "SETUP_COMPLETE:" in self.console() and vm.sh(
            "systemctl is-active vegetableos-windows-setup@win-desk || true").strip() == "inactive", 10)
        began = time.monotonic()
        wait("Windows to shut down", 900, self.stopped, 10)
        log(f"Windows shut down in {time.monotonic() - began:.0f}s")
        fleet.request("POST", f"{self.path}/win-desk/start?kind=windows", None, 880)
        self.seen, self.started = {"lines": 0}, None
        self.intact()
        fleet.forbid_owner_api()
        log("a Windows workspace is at work")

    def stopped(self):
        """Press Stop. Old releases give Windows a minute, and it needs more just after its setup: press again."""
        try:
            self.fleet.request("POST", f"{self.path}/win-desk/stop?kind=windows", None, 880)
        except BenchError as refused:
            if not self.old:
                raise RuntimeError(f"Stop: {refused}") from refused  # Which wait() does not try again.
            log(f"Stop: {refused}")
        return self.vm.sh("incus list win-desk -f csv -c s").strip() == "STOPPED"

    def console(self):
        return self.vm.sh("incus console win-desk --show-log 2>/dev/null || true")

    def reports(self):
        return re.findall(r"VEG_DRILL (\{.*?\})", self.console())

    def note(self):
        """What it has written by now has to be there later."""
        self.seen = json.loads(self.reports()[-1])

    def intact(self, timeout=600):
        """It started again, was shut down properly before that, and has everything that it wrote."""
        def told():
            started = json.loads(self.vm.sh("incus query /1.0/instances/win-desk"))
            if started["status"] != "Running" or started["last_used_at"] == self.started:
                return None
            report = self.reports()
            return (json.loads(report[-1]), started["last_used_at"]) if report else None
        (now, self.started), _ = wait("the Windows workspace to work on", timeout, told, 5)
        log(f"Windows: {now}")
        if not now["intact"] or now["lines"] <= self.seen["lines"]:
            raise BenchError(f"the Windows workspace lost or damaged work: {now} after {self.seen}")
        if now["cut"]:
            raise BenchError("Windows was cut off instead of shut down")
        self.seen = now


@drill
def update_windows(fleet):
    """The owner updates the hub over SSH, then the others from Canopy. A Windows workspace works on after it,
    and after an ordinary restart of its machine."""
    if not pathlib.Path("/work/files/windows-11").exists():
        raise BenchError("put an exported private Windows image at files/windows-11; see docs/dev-bench.md")
    old = fleet.running == "base"
    fleet.update(fleet.target, [fleet.hub])  # First, because the old hub hangs over and over.
    work = WindowsWorkspace(fleet, fleet.members[0], old)
    fleet.release(fleet.target, f"v0.2.0-bench.{int(time.time())}")
    fleet.trust_bench_releases()
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())
    work.note()
    new, started = fleet.files.digest(fleet.target), time.monotonic()
    fleet.approve_update(new)
    wait("the others to run and keep the new version", 45 * 60, lambda: set(fleet.versions().values()) == {new}
         and {fleet_state(vm) for vm in fleet.members} == {"healthy"}, 10)
    seconds = time.monotonic() - started
    work.intact()
    time.sleep(60)
    work.note()
    fleet.reboot(work.vm)
    work.intact()
    return {"others_updated_seconds": round(seconds)}


@drill
def update_bad_network(fleet):
    """One member downloads the release over a slow connection that also drops out."""
    vm = fleet.members[0]
    answering(fleet)
    vm.netem("rate", "800kbit")

    def drop():
        wait("the member to download", 45 * 60, lambda: vm.sh("pgrep -f '[b]ootc switch'", check=False)[0] == 0, 5)
        time.sleep(180)
        vm.link(False)
        time.sleep(150)
        vm.link(True)
    # Over a quarter of an hour at this speed.
    return arrives(fleet, {"usr/share/bench-next": os.urandom(50 << 20).hex()}, drop)


def arrives(fleet, files, meanwhile=lambda: None, work=None):
    started = time.monotonic()
    new = updated(fleet, files)
    meanwhile()
    return arrived(fleet, new, started, work)


def arrived(fleet, new, started, work=None):
    def finished():
        versions = fleet.versions()
        if fleet.running == "base" and versions[fleet.hub.name] != new and min(fleet.report_ages().values()) > 300:
            log("the installed hub hangs during its last update; restarting it by hand and approving again")
            fleet.hub.sh("systemctl restart vegetableos-hub.service", 120)
            answering(fleet, time.monotonic())
            fleet.approve_update(new)
        return set(versions.values()) == {new} and set(fleet.update_states().values()) == {"healthy"}
    wait("every machine to run and keep the new version", 90 * 60 if fleet.running == "base" else 45 * 60, finished, 10)
    seconds = time.monotonic() - started
    if work:
        work.intact(restarted=True)
    for vm in fleet.vms:  # Kept means that another restart changes nothing.
        fleet.reboot(vm)
    if set(fleet.versions().values()) != {new}:
        raise BenchError(f"a restart changed the version: {fleet.versions()}")
    moment = time.monotonic()
    wait("every machine to report", 300, lambda: reporting_since(fleet, moment), 3)
    return {"fleet_updated_seconds": round(seconds)}


def returns(fleet, vm, files, minutes, again=False, work=None):
    """One machine gets a version that cannot work and must come back by itself."""
    old = fleet.versions()[vm.name]
    new = updated(fleet, files)
    seconds = went_back(fleet, vm, old, new, minutes)
    if again:  # The owner may think that it was bad luck. The machine still has that version.
        fleet.trust_bench_releases()
        answering(fleet, time.monotonic())
        fleet.approve_update()
        went_back(fleet, vm, old, new, minutes)
    if work and fleet.running != fleet.target:  # Older releases forget the workspaces they had yet to start.
        work.intact(restarted=True)
    fleet.reboot(vm)
    if fleet.versions()[vm.name] != old:
        raise BenchError(f"{vm.name} tried the failed version again after a restart")
    if work:
        work.intact(restarted=True)
    moment = time.monotonic()
    wait("every machine to report", 300, lambda: reporting_since(fleet, moment), 3)
    return {"returned_after_seconds": round(seconds)}


def went_back(fleet, vm, old, new, minutes):
    wait(f"{vm.name} to start the update", 30 * 60, lambda: fleet_state(vm) in ("restarting", "rollback_requested"), 2)
    started = time.monotonic()
    wait(f"{vm.name} to return to the version that worked", minutes * 60, lambda: fleet_state(vm) == "rolled_back", 5)
    seconds = time.monotonic() - started
    if fleet.versions()[vm.name] != old:
        raise BenchError(f"{vm.name} runs {fleet.versions()[vm.name]}, not {old} (the update was {new})")
    return seconds


def fleet_state(vm):
    return vm.sh("jq -r .state /var/lib/vegetableos/update.json", 10).strip()


def first_to_update(fleet):
    return min(fleet.members, key=lambda vm: vm.sh("jq -r .node_id /var/lib/vegetableos/tls/local.json").strip())


@drill
def update_broken_member(fleet):
    """The new version boots, but its workspaces cannot reach a model. Work survives there and back,
    and the repaired release then reaches every machine."""
    first = first_to_update(fleet)
    answering(fleet)
    work = Workspace(fleet, first)
    measured = returns(fleet, first, {"usr/bin/veg-broker": "#!/bin/sh\nexit 1\n"}, 25, work=work)
    # The others had already downloaded it. A restart must not activate it.
    spared = [vm for vm in fleet.vms if vm is not first]
    if [fleet_state(vm) for vm in spared] != ["stage_undone"] * len(spared):
        raise BenchError(f"the failed version still waits for a restart: {fleet.update_states()}")
    old = fleet.versions()
    fleet.reboot(fleet.hub)
    if fleet.versions() != old:
        raise BenchError(f"a restart activated the failed version: {fleet.versions()}")
    return {**measured, **arrives(fleet, {"usr/share/bench-next": "next"}, work=work)}


@drill
def update_retried(fleet):
    """A good version goes back because the hub was away. Approved again it stays, with the settings of today."""
    first = first_to_update(fleet)
    old, started = fleet.versions()[first.name], time.monotonic()
    new = updated(fleet, {"usr/share/bench-next": "next"})
    wait(f"{first.name} to start the update", 30 * 60, lambda: fleet_state(first) == "restarting", 2)
    # A timer would start the hub again.
    units = "vegetableos-adoption-config.timer vegetableos-adoption.socket vegetableos-hub.service"
    fleet.hub.sh(f"systemctl stop {units} vegetableos-adoption-config.service", 120)
    went_back(fleet, first, old, new, 25)
    first.sh("echo today >/etc/bench-settings; sync")
    fleet.hub.sh(f"systemctl start {units}", 120)
    fleet.trust_bench_releases()
    answering(fleet, time.monotonic())
    fleet.approve_update(new)
    measured = arrived(fleet, new, started)
    if first.sh("cat /etc/bench-settings", check=False)[1].strip() != "today":
        raise BenchError(f"{first.name} lost a setting that changed after the first try")
    return measured


@drill
def update_broken_hub(fleet):
    """The new version boots, but its hub does not run."""
    return returns(fleet, fleet.hub, {"usr/bin/veg-hub": "#!/bin/sh\nexit 1\n"}, 25)


@drill
def update_broken_boot(fleet):
    """The new version's kernel panics on every start. The first machine to get it must recover alone."""
    first = first_to_update(fleet)
    measured = returns(fleet, first, {"usr/lib/systemd/systemd": "#!/bin/sh\nexit 1\n"}, 25, again=True)
    panics = (fleet.dir / f"{first.name}.serial.log").read_text(errors="replace").count("Kernel panic - not syncing")
    if panics != 2:
        raise BenchError(f"the new version should have started twice, not {panics} times")
    return measured


def cut_first_boot(vm):
    """Pull the plug ever later in a new machine's setup, until setup is done first. Returns the cuts."""
    cuts, resumed = 0, False

    def console():
        text = (vm.dir / f"{vm.name}.serial.log").read_text(errors="replace")
        return re.sub(r"\x1b\[[0-9;]*m", "", text)

    def finished():
        if failed := re.search(r"firstboot: (failed\S*)", console()):
            raise BenchError(f"setup did not survive {cuts} power cuts: {failed[1]}")
        return "firstboot: ok" in console()

    def start():
        # QEMU empties it only a moment later.
        (vm.dir / f"{vm.name}.serial.log").unlink(missing_ok=True)
        vm.start()
    for delay in (0.3, 1.5, 3, 5, 7, 9):
        start()
        wait("setup to start", 240, lambda: "Starting vegetableos-firstboot" in console() or finished(), 0.05)
        time.sleep(delay)
        resumed = resumed or "setup was cut short" in console()
        if finished():
            break
        vm.cut_power()
        cuts += 1
    else:
        start()
        wait("setup to finish", 300, finished)
        resumed = resumed or "setup was cut short" in console()
    if not resumed:
        raise BenchError(f"none of {cuts} power cuts hit the setup")
    log(f"setup finished after {cuts} power cuts")
    return cuts


def runs(fleet, vm, digest):
    if (booted := fleet.versions()[vm.name]) != digest:
        raise BenchError(f"{vm.name} runs {booted}, but its installer holds {digest}")


@drill
def hub_rebuilt(fleet):
    """The hub's disk is gone. A member's copy and the owner's code make a blank machine the same hub,
    even when the power fails while it sets itself up."""
    iso, installed = fleet.installer()
    answering(fleet)
    work = Workspace(fleet)
    owner = fleet.owner_computer()

    def copied(asked):
        """Every member keeps a copy that is newer than this."""
        wait("every member to keep a new recovery copy", 600, lambda: all(
            int(vm.sh("stat -c %Y /var/lib/vegetableos/recovery-copy", 10)) >= asked for vm in fleet.members), 5)
    code = re.search(r"recovery code: (\S+)", owner("recover", "code"))[1]
    # By the hub's own clock, because another one can be a second ahead.
    given = int(fleet.hub.sh("stat -c %Y /etc/vegetableos/recovery-key"))
    members = {node_id(vm) for vm in fleet.members}

    def locked_again():
        """The hub sees a new code within a minute. Until then members still fetch a copy for the old one."""
        kept = fleet.request("GET", "/owner/recovery")
        return (kept["saved_at"] or 0) >= given and members <= set(kept["held_by"])
    fleet.allow_owner_api()
    wait("every member to keep a copy that the new code opens", 600, locked_again, 5)
    fleet.forbid_owner_api()
    running = [vm.boot_id() for vm in fleet.members]
    fleet.hub.cut_power()
    started = time.monotonic()
    stick = fleet.dir / "recover.img"
    stick.unlink(missing_ok=True)
    log(owner("recover", "stick", "--from", fleet.members[0].ip, "--iso", iso, "--out", str(stick), code=code))
    (fleet.dir / "hub.install.log").unlink(missing_ok=True)
    install(fleet.hub, stick)
    stick.unlink()
    cuts = cut_first_boot(fleet.hub)
    moment = time.monotonic()
    wait("every machine to report to the rebuilt hub", 900, lambda: reporting_since(fleet, moment), 3)
    seconds = time.monotonic() - started
    fleet.allow_owner_api()  # The same passkey signs in,
    answering(fleet, time.monotonic())
    node = fleet.hub.sh("cat /etc/hostname").strip()
    fleet.request("POST", f"/owner/nodes/{node}/panic")
    pending = fleet.request("POST", f"/owner/nodes/{node}/thaw")
    fleet.approve(pending)  # and the new disk accepts what it approves.
    if [vm.boot_id() for vm in fleet.members] != running:
        raise BenchError("a member restarted; workspaces must keep running without the hub")
    work.intact()
    copied(time.time() - seconds)  # The new hub can be lost as well.
    runs(fleet, fleet.hub, installed)
    return {"hub_back_after_seconds": round(seconds), "power_cuts_during_setup": cuts}


def node_id(vm):
    return vm.sh("jq -r .node_id /var/lib/vegetableos/tls/local.json").strip()


def shown_as(fleet, node):
    """What Canopy says about a machine; None when it is not listed."""
    return next((row["state"] for row in fleet.request("GET", "/owner/nodes") if row["node"] == node), None)


def refused(what, action):
    try:
        action()
    except BenchError as error:
        log(f"{what}: refused, as it should be ({str(error)[:120]})")
        return
    raise BenchError(f"{what} was accepted")


def sql(vm, database, query):
    return json.loads(vm.python(
        "import sqlite3,json\n"
        f"db=sqlite3.connect('file:{database}?mode=ro',uri=True,timeout=10)\n"
        f"print(json.dumps(db.execute({query!r}).fetchall()))"))


def consumed(vm):
    """The IDs of the approvals that this machine already used."""
    return {row[0] for row in sql(vm, "/var/lib/vegetableos/authorization/owner.sqlite3", "select hex(id) from consumed")}


def freeze_and_thaw(fleet, node, meanwhile=lambda: None):
    """The machine itself checks the passkey before it resumes."""
    # After a hub restart, a machine is offline until it connects again.
    wait("the machine to take the order", 90, lambda: [fleet.request("POST", f"/owner/nodes/{node}/panic")], 3)
    meanwhile()
    fleet.approve(fleet.request("POST", f"/owner/nodes/{node}/thaw"))


@drill
def passkey_used(fleet):
    """An approval with a passkey that counts its uses, as security keys do. The hub must simply run on."""
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())
    before = hub_pid(fleet)
    freeze_and_thaw(fleet, node_id(fleet.hub))
    time.sleep(150)  # A timer compares the hub's setup every minute.
    if hub_pid(fleet) != before:
        raise BenchError("the hub restarted because the passkey was used")
    fleet.request("GET", "/owner/status")  # Still signed in.
    return {"hub_restarts": 0}


@drill
def quick_answers(fleet):
    """Starting a new workspace takes a member minutes. Canopy's questions must not wait for that."""
    answering(fleet)
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())
    vm = fleet.members[0]
    path = f"/owner/nodes/{node_id(vm)}"

    wait("the machine to be ready for a workspace", 600, lambda: fleet.request("POST", f"{path}/workspaces", {
        "name": "carrot", "vcpu": 2, "memory_gib": 2, "size_gib": 10, "t3_connect": False}, 600), 10)
    seconds = []
    with ThreadPoolExecutor(1) as pool:
        starting = pool.submit(fleet.request, "POST", f"{path}/workspaces/carrot/start", None, 600)
        while not starting.done():
            asked = time.monotonic()
            fleet.request("GET", f"{path}/start-work", None, 120)
            seconds.append(time.monotonic() - asked)
            time.sleep(3)
        starting.result()
    log(f"{len(seconds)} answers, the slowest after {max(seconds):.1f}s")
    if len(seconds) < 3 or max(seconds) > 10:
        raise BenchError(f"{len(seconds)} answers while it worked, the slowest after {max(seconds):.0f}s")
    return {"answers": len(seconds), "median_seconds": round(sorted(seconds)[len(seconds) // 2], 1),
            "slowest_seconds": round(max(seconds), 1)}


@drill
def slow_disk(fleet):
    """A spare PC with an old hard disk. Everything takes longer there; nothing may give up halfway."""
    vm = fleet.members[0]
    # Minutes of work on such a disk. It must be done before the owner asks for a workspace.
    wait("the workspace template to be unpacked", 300,
         lambda: "images_" in vm.sh("lvs --noheadings -o lv_name veg-workspaces"), 10)
    if vm.sh("incus list -f csv -c n 2>/dev/null").strip():  # Its first use greets on stderr.
        raise BenchError("the template unpacker is still there")
    # What a worn 2.5-inch disk reaches: 100 MB/s, and 250 reads and writes a second.
    vm.qmp("block_set_io_throttle", device="root", bps=100_000_000, bps_rd=0, bps_wr=0, iops=250, iops_rd=0, iops_wr=0)
    started = time.monotonic()
    try:
        work = Workspace(fleet)
        seconds = time.monotonic() - started
        if refused := vm.sh("journalctl -b --no-pager -o cat | grep 'veg-node: refused' || :").strip():
            raise BenchError(f"it took more than one try: {refused}")
        fleet.reboot(vm)
        work.intact(restarted=True)
    except (BenchError, OSError):
        log(vm.sh("journalctl --no-pager -p info -u 'vegetableos-*' | grep -E 'veg-node|workspace' | tail -40", check=False)[1])
        raise
    return {"workspace_ready_after_seconds": round(seconds)}


@drill
def workspace_crash(fleet):
    """The kernel inside a workspace crashes. The workspace restarts by itself and works on."""
    work = Workspace(fleet)
    crashed = time.monotonic()
    work.sh("systemd-run --on-active=2 sh -c 'echo 1 >/proc/sys/kernel/sysrq; echo c >/proc/sysrq-trigger'")
    wait("the workspace to restart", 300, lambda: work.boot_id() != work.boot, 5)
    work.intact(restarted=True)
    if work.sh("cat /proc/sys/kernel/panic").strip() != "10":
        raise BenchError("a second crash would stop the workspace for good")
    return {"works_again_after_seconds": round(time.monotonic() - crashed)}


@drill
def workspace_killed(fleet):
    """The machine kills the process of a virtual machine, as Linux does when memory runs out. The
    workspace starts again by itself, but not when it was being turned off or the machine is frosted,
    and not forever. Then the owner hears of it."""
    work = Workspace(fleet)
    work.needs_closing()
    path = f"/owner/nodes/{node_id(work.vm)}"
    fleet.allow_owner_api()
    kill = "pkill -9 -f '^/[^ ]*qemu-system-x86_64.*ws-carrot'"

    def settled():
        """It answers before its return has ended, and a death in that time counts as the same one."""
        wait("the return to end", 300, lambda: work.vm.sh(
            "systemctl show -P ActiveState vegetableos-workspace-return@ws-carrot.service").strip() in ("inactive", "failed"), 2)

    def dies_and_returns():
        killed, before = time.monotonic(), work.boot_id()
        work.vm.sh(kill)
        wait("the workspace to restart", 300, lambda: work.boot_id() != before, 5)
        took = round(time.monotonic() - killed)
        work.intact(restarted=True)
        settled()
        return took

    def stays_off(why):
        time.sleep(45)
        if state := work.vm.sh("incus list status=running -f csv -c n").strip():
            raise BenchError(f"{state} runs again after {why}")

    def off_alert():
        return [a["workspace"] for a in fleet.request("GET", f"{path}/metrics")["active_alerts"] if a["rule"] == "workspace_off"]

    def start():
        fleet.request("POST", f"{path}/workspaces/carrot/start", None, 880)
        work.intact(restarted=True)
    measured = {"works_again_after_seconds": dies_and_returns()}

    # It dies while it shuts down for its owner, which takes it five seconds.
    stopping = threading.Thread(target=lambda: fleet.request("POST", f"{path}/workspaces/carrot/stop", None, 300))
    stopping.start()
    time.sleep(3)
    work.vm.sh(kill)
    stopping.join()
    stays_off("it was turned off")
    start()

    freeze_and_thaw(fleet, node_id(work.vm), lambda: (work.vm.sh(kill), stays_off("a frost")))
    wait("the workspace to return after the thaw", 300, work.boot_id, 5)
    work.intact(restarted=True)
    settled()
    if off_alert():
        raise BenchError("an alert for a workspace that the owner or Frost turned off")

    dies_and_returns()
    dies_and_returns()  # Its third return within the hour, since the owner last started it.
    work.vm.sh(kill)
    stays_off("it kept dying")
    _, waited = wait("Canopy to say that it stays off", 180, lambda: off_alert() == ["ws-carrot"], 3)
    measured["told_after_seconds"] = round(waited) + 45
    start()
    wait("Canopy to take that back", 180, lambda: not off_alert(), 3)
    fleet.request("POST", f"{path}/workspaces/carrot/stop", None, 300)
    time.sleep(150)  # Two reports.
    if off_alert():
        raise BenchError("an alert for a workspace that its owner turned off later")
    # Giving up counts as a failed service. That was the point, so it is no surprise at the end.
    work.vm.sh("systemctl is-failed -q vegetableos-workspace-return@ws-carrot && systemctl reset-failed vegetableos-workspace-return@ws-carrot")
    return measured


@drill
def hung_workspace(fleet):
    """The kernel inside a workspace hangs for good. The owner hears of it, and can turn it off from Canopy.
    A workspace that only has nothing to do raises no alarm in that time. Takes an hour and a half."""
    work, idle = Workspace(fleet), Workspace(fleet, fleet.members[1])
    idle.sh("systemctl disable -q --now work.service")
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())
    node, other = node_id(work.vm), node_id(idle.vm)

    def stuck(node):
        alerts = fleet.request("GET", f"/owner/nodes/{node}/metrics")["active_alerts"]
        return [a["workspace"] for a in alerts if a["rule"] == "stuck_vm"]

    def ever_stuck(node):
        alerts = fleet.request("GET", f"/owner/nodes/{node}/metrics")["alerts"]
        return any(a["rule"] == "stuck_vm" for a in alerts)

    # Without a restart after a crash, a crash is a hang: the processors stop, and Incus says Running.
    work.sh("systemd-run --on-active=2 sh -c 'echo 0 >/proc/sys/kernel/panic; "
            "echo 1 >/proc/sys/kernel/sysrq; echo c >/proc/sysrq-trigger'")
    log("the kernel inside ws-carrot hangs")
    _, told = wait("the alert", 5400, lambda: stuck(node), 30)
    if stuck(node) != ["ws-carrot"]:
        raise BenchError(f"stuck: {stuck(node)}")
    log(f"told after {told:.0f}s")
    path = f"/owner/nodes/{node}/workspaces/carrot"
    try:
        fleet.request("POST", f"{path}/stop", None, 880)
    except BenchError as error:
        if "is still running" not in str(error):
            raise
    else:
        raise BenchError("a hung kernel shut down when it was asked to")
    began = time.monotonic()
    fleet.request("POST", f"{path}/stop?force=true", None, 60)
    cut = time.monotonic() - began
    fleet.request("POST", f"{path}/start", None, 880)
    work.intact(restarted=True)
    wait("the alert to end", 600, lambda: not stuck(node), 10)
    if ever_stuck(other) or idle.boot_id() != idle.boot:
        raise BenchError("the idle workspace did not stay as it was")
    return {"told_after_seconds": round(told), "turned_off_after_seconds": round(cut)}


@drill
def clean_restart(fleet):
    """The machine restarts. Programs in its workspace may finish first, but not when it is frosted."""
    work = Workspace(fleet)
    vm, node = work.vm, node_id(work.vm)
    work.needs_closing()
    # An open terminal must not use up the time that the workspace has.
    vm.sh("systemd-run -q incus exec ws-carrot -- sleep 3600")
    began = time.monotonic()
    fleet.reboot(vm)
    took = time.monotonic() - began
    first = work.boot
    work.intact(restarted=True)
    if work.closed() != [first]:
        raise BenchError("the restart cut the workspace off")
    second = work.boot
    fleet.allow_owner_api()
    wait("the machine to freeze", 90, lambda: [fleet.request("POST", f"/owner/nodes/{node}/panic")], 3)
    vm.sh("sync")
    fleet.reboot(vm)
    if state := vm.sh("incus list status=running -f csv -c n").strip():
        raise BenchError(f"{state} runs on a frosted machine")
    wait("the machine to thaw", 120, lambda: fleet.approve(
        fleet.request("POST", f"/owner/nodes/{node}/thaw")) or [True], 5)
    fleet.request("POST", f"/owner/nodes/{node}/workspaces/carrot/start", None, 880)
    work.intact(restarted=True)
    if second in work.closed():
        raise BenchError("frost let go of the workspace while the machine restarted")
    return {"machine_restart_seconds": round(took)}


@drill
def lost_passkey(fleet):
    """The owner lost the passkey while one member is off. Their SSH key makes a new one."""
    work = Workspace(fleet)
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())
    here, away = fleet.members
    nodes = [node_id(vm) for vm in (here, away)]
    for node in (node_id(fleet.hub), *nodes):
        freeze_and_thaw(fleet, node)
    used = {vm.name: consumed(vm) for vm in fleet.vms}
    away.shutdown()
    fleet.owner_computer()  # Writes the SSH settings.
    veg = [f"/work/files/veg-{fleet.running}", "owner", "recover"]
    settings = {"text": True, "stdout": subprocess.PIPE, "stderr": subprocess.STDOUT,
                "env": {**os.environ, "HOME": "/root"}}
    command = subprocess.Popen(veg, **settings)
    said = ""
    while "Waiting for your new passkey" not in said:
        line = command.stdout.readline()
        if not line:
            raise BenchError(f"veg owner recover stopped: {said}")
        said += line
    code = next(c for c in (re.sub(r"[^0-9a-f]", "", l) if re.fullmatch(r"[\s0-9a-f-]+", l) else ""
                            for l in said.splitlines()) if len(c) == 32)
    home = fleet.dir / "new-owner"
    home.mkdir(exist_ok=True)
    for name in ("access.pem", "release.pem"):
        shutil.copy(fleet.dir / name, home / name)
    old, new = fleet.owner, Owner(home)
    wait("the setup page", 90, lambda: up(fleet))
    refused("a wrong code", lambda: fleet.request("POST", "/auth/bootstrap", {"action": "start", "code": "0" * 32}))
    options = fleet.request("POST", "/auth/bootstrap", {"action": "start", "code": code})
    fleet.request("POST", "/auth/bootstrap", {"action": "finish", "credential": new.register(options)})
    said += command.communicate(timeout=300)[0]
    log(said)
    if command.returncode == 0 or "still trusts the lost passkey" not in said:
        raise BenchError("the command must name the machine that was off")
    fleet.cookie = None
    refused("signing in with the lost passkey", fleet.sign_in)
    fleet.owner = new
    fleet.sign_in()
    freeze_and_thaw(fleet, nodes[0])
    away.start()
    away.wait_boot()
    wait("the last machine to be told", 300, lambda: finished(veg, settings), 10)
    answering(fleet, time.monotonic())
    freeze_and_thaw(fleet, nodes[1])
    fleet.owner = old
    fleet.request("POST", f"/owner/nodes/{nodes[1]}/panic")
    pending = fleet.request("POST", f"/owner/nodes/{nodes[1]}/thaw")
    refused("an approval by the lost passkey", lambda: fleet.approve(pending))
    fleet.owner = new
    fleet.approve(fleet.request("POST", f"/owner/nodes/{nodes[1]}/thaw"))
    for vm in fleet.vms:
        if not used[vm.name] or used[vm.name] - consumed(vm):
            raise BenchError(f"{vm.name} forgot approvals that were already used")
    fleet.hub.sh("test -s /var/lib/vegetableos/authorization/break-glass.jsonl")
    work.intact()
    return {"machines": len(fleet.vms)}


def up(fleet):
    try:
        return fleet.request("GET", "/auth/status") is not None
    except (OSError, BenchError):
        return False


def finished(veg, settings):
    done = subprocess.run([*veg, "--finish"], timeout=300, **settings)
    log(done.stdout)
    return done.returncode == 0 and "Done." in done.stdout


@drill
def machine_removed(fleet):
    """One member is removed while it is on, one while it is off. Only the passkey brings one back."""
    work = Workspace(fleet)
    service = push_service()
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())
    fleet.request("POST", "/owner/push", fleet.owner.phone())
    on, off = fleet.members
    nodes = {vm.name: node_id(vm) for vm in fleet.members}
    time.sleep(90)  # Members collect the messages that they send when the hub is silent.
    running = on.boot_id()
    off.shutdown()
    for vm in (off, on):
        fleet.approve(fleet.request("POST", f"/owner/nodes/{nodes[vm.name]}/remove"))
    known = sql(fleet.hub, "/var/lib/vegetableos-hub/adoption.sqlite",
                "select (select count(*) from machines),(select count(*) from adopted),(select count(*) from addresses)")
    if known != [[0, 0, 0]]:
        raise BenchError(f"the hub still knows {known}")
    if shown_as(fleet, nodes[off.name]):
        raise BenchError("Canopy still lists the machine that is off")
    off.start()
    off.wait_boot()
    for vm in fleet.members:
        wait(f"{vm.name} to ask", 180, lambda: shown_as(fleet, nodes[vm.name]) == "Wants to come back", 5)
    stays_out(fleet, nodes.values(), ("Wants to come back", None))
    if [address for _, address in service.calls if address in (on.ip, off.ip)]:
        raise BenchError("a removed machine told the owner's phone that the hub is down")
    if on.boot_id() != running:
        raise BenchError("removing a machine restarted it")
    work.intact()  # The owner's work is still theirs.
    fleet.approve(fleet.request("POST", f"/owner/nodes/{nodes[on.name]}/return"))
    _, waited = wait("the approved machine", 180, lambda: shown_as(fleet, nodes[on.name]) == "Ready", 3)
    if shown_as(fleet, nodes[off.name]) != "Wants to come back":
        raise BenchError("approving one machine let the other in")
    fleet.approve(fleet.request("POST", f"/owner/nodes/{nodes[off.name]}/return"))
    wait("the other machine, once approved", 180, lambda: shown_as(fleet, nodes[off.name]) == "Ready", 3)
    work.intact()
    return {"back_after_seconds": round(waited)}


def stays_out(fleet, nodes, allowed):
    """Long enough for a restart of the agent, a renewal and the alarm about a silent hub."""
    fleet.members[0].sh("systemctl restart vegetableos-fleet-agent.service")
    until = time.monotonic() + 600
    while time.monotonic() < until:
        for node in nodes:
            if (state := shown_as(fleet, node)) not in allowed:
                raise BenchError(f"{node} came back by itself: {state}")
        time.sleep(15)


@drill
def machine_returns(fleet):
    """Every certificate expired while the machines were off. The passkey brings them back, not a reinstall."""
    work = Workspace(fleet)
    fleet.allow_owner_api()
    answering(fleet, time.monotonic())
    nodes = {vm.name: node_id(vm) for vm in fleet.members}
    used = {vm.name: consumed(vm) for vm in fleet.members}
    issued = {vm.name: vm.sh("sha256sum </var/lib/vegetableos/tls/local.json") for vm in fleet.members}
    fleet.stop()
    later = 95 * 86400
    clock = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(time.time() + later))
    fleet.start(["-rtc", f"base={clock}"])
    # For Cloudflare Access, whose tokens the hub checks against its own clock.
    with mock.patch.object(owner, "time", types.SimpleNamespace(time=lambda: time.time() + later)):
        fleet.allow_owner_api()
        for vm in fleet.members:
            wait(f"{vm.name} to ask", 300, lambda: shown_as(fleet, nodes[vm.name]) == "Wants to come back", 5)
            if vm.sh("sha256sum </var/lib/vegetableos/tls/local.json") != issued[vm.name]:
                raise BenchError(f"{vm.name} got a certificate without approval")
        slowest = 0
        for vm in fleet.members:
            fleet.approve(fleet.request("POST", f"/owner/nodes/{nodes[vm.name]}/return"))
            _, waited = wait(f"{vm.name} to return", 180, lambda: shown_as(fleet, nodes[vm.name]) == "Ready", 3)
            slowest = max(slowest, waited)
            wait("its SSH relay", 60, lambda: vm.sh("systemctl is-active vegetableos-peer-ssh.service", 10, False)[0] == 0)
            if node_id(vm) != nodes[vm.name] or used[vm.name] - consumed(vm):
                raise BenchError(f"{vm.name} is not the machine it was")
            freeze_and_thaw(fleet, nodes[vm.name])
        work.intact(restarted=True)
        fleet.reboot(fleet.members[0])
        wait("it to report after a restart", 300, lambda: shown_as(fleet, nodes[fleet.members[0].name]) == "Ready", 3)
        work.intact(restarted=True)
    return {"back_after_seconds": round(slowest)}


@drill
def pc_added(fleet):
    """Long after the first install, the owner makes a stick with `veg iso add` and one more PC joins."""
    iso, installed = fleet.installer()
    answering(fleet)
    work = Workspace(fleet)
    fleet.owner_computer()
    stick = fleet.dir / "add.img"
    stick.unlink(missing_ok=True)
    # The owner accepts every suggestion: only an empty drive, the cable, and this file.
    log(accept_suggestions([f"/work/files/veg-{fleet.running}", "iso", "add", "--plain",
                            "--iso", iso, "--out", str(stick)]))
    vm = VM("node3", 3, fleet.dir)
    (fleet.dir / "node3.install.log").unlink(missing_ok=True)
    install(vm, stick)
    stick.unlink()
    vm.start()
    vm.wait_shell()
    fleet.allow_owner_api()
    started = time.monotonic()
    fleet.enrol([vm])
    fleet.members.append(vm)
    fleet.vms.append(vm)
    wait("the new machine to report", 300, fleet.all_fresh, 3)
    seconds = time.monotonic() - started
    runs(fleet, vm, installed)
    freeze_and_thaw(fleet, node_id(vm))  # It knows the owner's passkey.
    work.intact()
    Workspace(fleet, vm)
    return {"joined_after_seconds": round(seconds)}


def accept_suggestions(command):
    """Run a guided command in a terminal and press Enter whenever it waits."""
    primary, secondary = pty.openpty()
    process = subprocess.Popen(command, stdin=secondary, stdout=secondary, stderr=secondary,
                               env={**os.environ, "HOME": "/root", "TERM": "xterm"}, start_new_session=True)
    os.close(secondary)
    said, deadline = b"", time.monotonic() + 900
    while time.monotonic() < deadline:
        if select.select([primary], [], [], 3)[0]:
            try:
                said += os.read(primary, 65536)
            except OSError:  # It ended and closed the terminal.
                break
        elif process.poll() is None:
            os.write(primary, b"\r")
    else:
        process.kill()
    os.close(primary)
    text = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", said.decode(errors="replace"))
    if process.wait(30):
        raise BenchError(f"{' '.join(command)}: {text[-2000:]}")
    return text


# What must not grow while nobody looks: memory, files and threads of the long-running services, and disks.
SAMPLE = """import json,os,subprocess
out={}
for unit in ('vegetableos-hub','vegetableos-fleet-agent'):
    pid=subprocess.run(['systemctl','show','-p','MainPID','--value',unit+'.service'],capture_output=True,text=True).stdout.strip()
    if pid in ('','0'): continue
    status=dict(l.split(':',1) for l in open(f'/proc/{pid}/status'))
    out[unit]={'pid':int(pid),'rss_kib':int(status['VmRSS'].split()[0]),'threads':int(status['Threads']),
               'files':len(os.listdir(f'/proc/{pid}/fd'))}
var=os.statvfs('/var')
out['var_used_mib']=(var.f_blocks-var.f_bfree)*var.f_frsize>>20
out['state_kib']=int(subprocess.run(['du','-sk','--total','/var/lib/vegetableos','/var/lib/vegetableos-hub'],
                                    capture_output=True,text=True).stdout.split()[-2])
out['failed']=subprocess.run(['systemctl','--failed','--no-legend','--plain'],capture_output=True,text=True).stdout.split('\\n')[:-1]
print(json.dumps(out))"""
# Gentle faults leave every process running, so that a slow leak can show.
GENTLE = ["cable", "wifi", "canopy", "nothing"]
ROUGH = ["hub-hang", "hub-crash", "agent-crash", "power", "reboot", "disk-full", *GENTLE[:2]]


def inject(fleet, dice, what):
    """One fault, over when this returns."""
    vm = dice.choice(fleet.vms)
    if what == "cable":
        vm.link(False)
        time.sleep(dice.uniform(5, 600))
        vm.link(True)
    elif what == "wifi":
        vm.netem("loss", f"{dice.randint(5, 35)}%", "25%", "delay", f"{dice.randint(20, 300)}ms", "80ms")
        time.sleep(dice.uniform(60, 900))
        vm.netem_clear()
    elif what == "hub-hang":
        fleet.hub.sh(f"kill -STOP {hub_pid(fleet)}")
    elif what == "hub-crash":
        fleet.hub.sh(f"kill -KILL {hub_pid(fleet)}")
    elif what == "agent-crash":
        vm.sh("systemctl kill -s KILL vegetableos-fleet-agent.service")
    elif what == "power":
        for victim in dice.sample(fleet.vms, dice.randint(1, len(fleet.vms))):
            victim.cut_power()
            time.sleep(dice.choice([0, 0, 30]))
            victim.start()
            vm = victim
    elif what == "reboot":
        fleet.reboot(vm)
    elif what == "disk-full":
        vm.sh("fallocate -l $(( $(df --output=avail -B1 /var | tail -1) - 20971520 )) /var/tmp/bench-full", 60)
        time.sleep(dice.uniform(60, 300))
        vm.sh("rm -f /var/tmp/bench-full", 60)
    return vm.name


PAGES = [f"/owner/{page}" for page in
         ("status", "approvals", "nodes", "metrics", "updates", "recovery", "push", "models")]


def visit(fleet):
    """An owner opens Canopy: sign in and load what its screens load, all at once."""
    if fleet.hub.sh("mountpoint -q /usr/bin/veg-hub", check=False)[0]:  # A reboot removed it.
        fleet.allow_owner_api()
    fleet.sign_in()
    with ThreadPoolExecutor(10) as pool:
        list(pool.map(lambda page: fleet.request("GET", page), PAGES * 5))
    return "hub"


@drill
def busy_hub(fleet):
    """Forty tabs reload without pause for ten minutes, while strangers hold connections to the members' port."""
    fleet.allow_owner_api()
    answering(fleet)
    before, sample = hub_pid(fleet), json.loads(fleet.hub.python(SAMPLE))["vegetableos-hub"]
    took, until = [], time.monotonic() + 600

    def tab(first):
        turn = first
        while time.monotonic() < until:
            asked = time.monotonic()
            fleet.request("GET", PAGES[turn % len(PAGES)])
            took.append(time.monotonic() - asked)
            turn += 1
    with ThreadPoolExecutor(40) as pool:
        tabs = [pool.submit(tab, n) for n in range(40)]
        while time.monotonic() < until:
            # Silent for longer than the hub's patience, and fewer than it can hold.
            strangers = [socket.create_connection((fleet.hub.ip, 9443), 10) for _ in range(40)]
            time.sleep(15)
            for stranger in strangers:
                stranger.close()
            if not fleet.all_fresh(150):
                raise BenchError(f"a machine fell silent: {fleet.report_ages()}")
        for one in tabs:
            one.result()
    if hub_pid(fleet) != before:
        raise BenchError("the hub restarted under load")
    after, took = json.loads(fleet.hub.python(SAMPLE))["vegetableos-hub"], sorted(took)
    slow = took[len(took) * 99 // 100]
    if slow > 2:
        raise BenchError(f"one page in a hundred took {slow:.1f}s")
    if after["rss_kib"] - sample["rss_kib"] > 64 * 1024 or after["files"] > sample["files"] + 60:
        raise BenchError(f"the hub grew: {sample} -> {after}")
    return {"requests": len(took), "median_ms": round(took[len(took) // 2] * 1000), "p99_ms": round(slow * 1000),
            "grown_mib": (after["rss_kib"] - sample["rss_kib"]) // 1024}


@drill
def soak(fleet):
    """Days of faults without anyone stepping in: eight hours of bad network, then four of everything."""
    hours = float(os.environ.get("SOAK_HOURS", "72"))
    dice = random.Random(int(os.environ.get("SOAK_SEED", "72")))
    answering(fleet)
    work = Workspace(fleet)
    started, faults, slowest, quiet = time.monotonic(), {}, 0, []
    record = (fleet.dir / "soak.jsonl").open("a", buffering=1)
    while (hour := (time.monotonic() - started) / 3600) < hours:
        gentle = hour % 12 < 8
        what = dice.choice(GENTLE if gentle else ROUGH)
        started_before = work.vm.boot_id()
        name = visit(fleet) if what == "canopy" else inject(fleet, dice, what)
        moment = time.monotonic()
        _, waited = wait(f"every machine to report after {what} on {name}", 420,
                         lambda: reporting_since(fleet, moment), 2)
        work.intact(restarted=work.vm.boot_id() != started_before)
        faults[what] = faults.get(what, 0) + 1
        slowest = max(slowest, waited)

        def healthy():
            samples = {vm.name: json.loads(vm.python(SAMPLE)) for vm in fleet.vms}
            failed.update({name: sample["failed"] for name, sample in samples.items()})
            return None if any(failed.values()) else samples
        failed = {}
        try:  # A timer's job that failed during the fault runs again within minutes.
            samples, _ = wait("every service to work", 300, healthy, 10)
        except BenchError:
            raise BenchError(f"services failed after {what}: {failed}")
        record.write(json.dumps({"hour": round(hour, 2), "fault": what, "machine": name, "seconds": round(waited),
                                 "samples": samples}) + "\n")
        quiet.append((hour, samples))
        time.sleep(dice.uniform(60, 600))
    return {"hours": round(hour, 1), "faults": faults, "slowest_recovery_seconds": round(slowest), **leaks(quiet)}


def leaks(samples):
    """Growth per day of each service while the same process ran, and of every disk."""
    runs, worst = {}, {"rss_kib": 0, "files": 0, "threads": 0}
    for hour, machines in samples:
        for name, sample in machines.items():
            for unit in ("vegetableos-hub", "vegetableos-fleet-agent"):
                if unit in sample:
                    runs.setdefault((name, unit, sample[unit]["pid"]), []).append((hour, sample[unit]))
    for (name, unit, _), points in runs.items():
        points = [p for p in points if p[0] >= points[0][0] + 1]  # Caches fill in the first hour.
        if len(points) < 6 or points[-1][0] - points[0][0] < 3:
            continue
        third = len(points) // 3
        for key, limit in (("rss_kib", 32 * 1024), ("files", 40), ("threads", 20)):
            median = [sorted(p[1][key] for p in part)[third // 2] for part in (points[:third], points[-third:])]
            grown = median[1] - median[0]
            worst[key] = max(worst[key], grown)
            if grown > limit:
                raise BenchError(f"{unit} on {name} leaks {key}: {median[0]} -> {median[1]}")
    watched = {(name, unit) for (name, unit, _), points in runs.items()
               if len(points) >= 6 and points[-1][0] - points[0][0] >= 4}
    expected = {("hub", "vegetableos-hub"), *((name, "vegetableos-fleet-agent") for name in samples[0][1])}
    if missing := expected - watched:
        raise BenchError(f"never ran for four hours, so a leak would not show: {sorted(missing)}")
    disks = {}
    for name in samples[0][1]:
        first, last = samples[len(samples) // 4], samples[-1]
        days = max(last[0] - first[0], 1) / 24
        disks[name] = round((last[1][name]["var_used_mib"] - first[1][name]["var_used_mib"]) / days)
        if disks[name] > 250:
            raise BenchError(f"/var on {name} grows {disks[name]} MiB a day")
    return {"largest_growth": worst, "var_growth_mib_per_day": disks}
