"""A disposable fleet: one hub and its members, installed and enrolled the way an owner would."""
import hashlib
import http.client
import json
import os
import pathlib
import shlex
import shutil
import subprocess

from owner import Owner
from vm import VM, BenchError, Files, install, lan_up, log, run, wait

FILES = ("passkey.pem", "access.pem", "release.pem", "owner-ssh", "owner-ssh.pub")


def inside(installer):
    """The digest of the image in an ISO or on a stick, and that of its configuration. The ISO packs the
    same layers smaller, so only the second is the same for the image itself."""
    def read(name):
        return json.loads(run("bsdtar", "-xOf", str(installer), f"veg/image/{name}", stdout=subprocess.PIPE).stdout)
    digest = read("index.json")["manifests"][0]["digest"]
    return digest, read(f"blobs/{digest.replace(':', '/')}")["config"]["digest"]


class OwnerConnection(http.client.HTTPConnection):
    def __init__(self, vm, timeout):
        super().__init__("127.0.0.1", 9080, timeout=timeout)
        self.vm = vm

    def connect(self):
        self.sock = self.vm.channel.dial(b"o")
        self.sock.settimeout(self.timeout)


class Fleet:
    def __init__(self, directory, members=2):
        self.move(directory, members)
        self.dhcp = lan_up()
        self.files = Files("/work/files", "/work/images")
        self.running = "base"  # The image the machines were given before the drill.
        self.unplugged = 0  # Members whose cable is out on purpose.
        self.target = None  # The image that update drills offer.
        self.iso = None  # SHA-256 of the installer that a drill used.

    def move(self, directory, members=2):
        """Keep the LAN, but use machines whose disks live in another directory."""
        for vm in getattr(self, "vms", []):
            vm.channel.close()
        self.dir = pathlib.Path(directory)
        self.dir.mkdir(parents=True, exist_ok=True)
        self.hub = VM("hub", 0, self.dir)
        self.members = [VM(f"node{n}", n, self.dir) for n in range(1, members + 1)]
        self.vms = [self.hub, *self.members]
        self.cookie = None

    @classmethod
    def from_base(cls, base, directory, members=2):
        """A throwaway copy of an enrolled fleet: overlays on read-only base disks."""
        fleet = cls(directory, members)
        fleet.copy_disks(base)
        for name in FILES:
            shutil.copy(pathlib.Path(base) / name, fleet.dir / name)
        fleet.owner = Owner(fleet.dir)
        return fleet

    def copy_disks(self, source):
        for vm in self.vms:
            vm.disk.unlink(missing_ok=True)
            # Windows changes data while it is being written. A btrfs checksum of that is wrong, so do without.
            run("qemu-img", "create", "-q", "-f", "qcow2", "-o", "nocow=on", "-F", "qcow2",
                "-b", str(pathlib.Path(source) / vm.disk.name), str(vm.disk))
            shutil.copy(pathlib.Path(source) / vm.vars.name, vm.vars)

    def start(self, extra=(), enrolled=True):
        """Boot everything. Members still waiting for approval never settle, so only the hub does then."""
        for vm in self.vms:
            vm.start(extra)
        for vm in self.vms:
            if enrolled or vm is self.hub:
                log(f"{vm.name}: {vm.wait_boot()}")
            else:
                vm.wait_shell()

    def update(self, image, vms=None, first="true", enrolled=True):
        """Install an image from the bench registry with bootc and reboot into it, once `first` has worked."""
        self.running = image
        vms = vms or self.vms
        for vm in vms:
            vm.sh(f"curl -fsS --retry 60 --retry-delay 1 --retry-all-errors -o /dev/null {self.files.url}/v2/", 120)
            vm.sh(f"""printf '[[registry]]\\nlocation = "{self.files.address}"\\ninsecure = true\\n' >/etc/containers/registries.conf.d/bench.conf
bootc switch --transport registry {self.files.address}/{image}:candidate""", 900)
        for vm in vms:
            self.reboot(vm, first, settle=enrolled or vm is self.hub)
        if any(version != self.files.digest(image) for name, version in self.versions().items()
               if name in [vm.name for vm in vms]):
            raise BenchError(f"the fleet does not run {image}: {self.versions()}")

    def release(self, image, tag):
        """Offer an image to every machine as a signed release, where an owner would put one."""
        manifest, signature = self.owner.sign_release(tag, self.files.digest(image))
        for vm in self.vms:
            vm.sh(f"""set -e
printf '[[registry]]\\nprefix = "ghcr.io/itsvej/vegetableos"\\nlocation = "{self.files.address}/{image}"\\ninsecure = true\\n' >/etc/containers/registries.conf.d/bench.conf
install -d -m 755 /var/lib/bench-release
printf %s {shlex.quote(manifest)} >/var/lib/bench-release/manifest.json
printf %s {signature} >/var/lib/bench-release/manifest.json.sig
echo /var/lib/bench-release >/etc/vegetableos/update-source""")

    def trust_bench_releases(self):
        """Until its next restart, each machine trusts the bench's release key in place of the first pinned one.

        The rest of the program stays exactly as installed. The new version boots with its own
        unmodified program, and that one runs the health check.
        """
        pinned = f'"public_key": "{self.owner.release_public}"'
        for vm in self.vms:
            vm.sh(f"""set -e
findmnt -n /usr/bin/veg-node >/dev/null && exit 0
LC_ALL=C sed '0,/"public_key": "[0-9a-f]\\{{64\\}}"/s//{pinned}/' /usr/bin/veg-node >/run/veg-node-bench
grep -qaF {shlex.quote(pinned)} /run/veg-node-bench
chmod 755 /run/veg-node-bench; chcon --reference=/usr/bin/veg-node /run/veg-node-bench
mount --bind /run/veg-node-bench /usr/bin/veg-node
systemctl restart vegetableos-fleet-agent.service""", 120)

    def approve_update(self, new=None, vms=None):
        """The owner reviews the update in Canopy and signs it with the passkey, for machines without it."""
        self.sign_in()
        nodes = [vm.sh("jq -r .node_id /var/lib/vegetableos/tls/local.json").strip()
                 for vm in vms or self.vms if self.versions()[vm.name] != new]
        offered = [row["node"] for row in self.request("GET", "/owner/updates")]
        if not set(nodes) <= set(offered):
            raise BenchError(f"Canopy offers updates for {offered}")
        pending = self.request("POST", "/owner/updates", {"nodes": nodes}, 120)
        self.approve(pending)
        log("update approved with the passkey")

    def approve(self, pending):
        self.request("POST", "/owner/approvals", {
            "operation": pending["operation"], "assertion": self.owner.approve(pending["digest"])}, 120)

    def owner_computer(self):
        """The `veg` command as the owner has it, with their SSH key. The LAN stands in for the tunnel."""
        home = pathlib.Path("/root/.ssh")
        home.mkdir(mode=0o700, exist_ok=True)
        key = home / "key"
        shutil.copy(self.dir / "owner-ssh", key)
        key.chmod(0o600)
        user = self.hub.sh("cat /etc/vegetableos/owner-user 2>/dev/null || echo root").strip()
        options = f"  User {user}\n  StrictHostKeyChecking no\n  UserKnownHostsFile /dev/null\n  LogLevel ERROR\n"
        (home / "config").write_text(
            # Like the setup wizard, name the key for the hub only.
            f"Host veg-hub-00000000-0000-4000-8000-000000000019\n  HostName {self.hub.ip}\n  IdentityFile {key}\n"
            f"Host *\n{options}")

        def veg(*arguments, code=None):
            result = subprocess.run(
                [f"/work/files/veg-{self.running}", *arguments], input=code and code + "\n", text=True,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900, env={**os.environ, "HOME": "/root"})
            if result.returncode:
                raise BenchError(f"veg {' '.join(arguments)}: {result.stdout}")
            return result.stdout
        return veg

    def versions(self):
        return {vm.name: vm.sh("bootc status --json | jq -r .status.booted.image.imageDigest", 20).strip()
                for vm in self.vms}

    def update_states(self):
        return {vm.name: json.loads(vm.sh("cat /var/lib/vegetableos/update.json", 20)).get("state") for vm in self.vms}

    def reboot(self, vm, first="true", settle=True):
        before = vm.boot_id()
        if vm is self.hub:
            self.cookie = None  # It returns as the release hub; see allow_owner_api().
        vm.sh(f"systemd-run -q --on-active=1 sh -c {shlex.quote(first + ' && systemctl reboot')}", 10)
        wait(f"{vm.name} to reboot", 300, lambda: vm.boot_id() != before)
        log(f"{vm.name}: {vm.wait_boot() if settle else 'started'}, running {vm.sh('. /etc/os-release; bootc status --json | jq -r .status.booted.image.version').strip()}")

    def stop(self):
        for vm in self.vms:
            if vm.running():
                try:
                    vm.shutdown()
                except (OSError, BenchError):
                    vm.cut_power()

    def close(self):
        for vm in self.vms:
            vm.cut_power()
            vm.channel.close()
        self.files.close()
        self.dhcp.terminate()
        self.dhcp.wait()
        for link in ["br0", *(f"tap{vm.index}" for vm in self.vms)]:
            subprocess.run(["ip", "link", "del", link], stderr=subprocess.DEVNULL)

    def installer(self):
        """The ISO of the running image, and how a machine installed from it names that image."""
        path = f"/work/isos/{self.running}.iso"
        with open(path, "rb") as iso:
            self.iso = hashlib.file_digest(iso, "sha256").hexdigest()

        digest, packed = inside(path)
        if packed != self.files.manifest(self.running)[1]["config"]["digest"]:
            raise BenchError(f"{self.running}.iso holds another image; export it again with its --iso")
        return path, digest

    # Enrolment

    def install(self, stick):
        """Install every machine from one USB stick. These disks have never booted."""
        used = self.dir / "stick.img"
        if not used.exists():
            shutil.copy(stick, used)  # The hub claims the stick; keep the original for another fleet.
        stick = used
        for vm in self.vms:
            install(vm, stick)

    def create(self, installed, image=None):
        """Boot the installed machines for the first time and enrol them."""
        self.owner = Owner(self.dir)
        self.copy_disks(installed)
        self.start(enrolled=False)
        if image:
            self.update(image, enrolled=False)
        self.register_passkey()
        if self.members:
            self.allow_owner_api()
            self.enrol()
            self.forbid_owner_api()
        wait("every machine to report", 240, self.all_fresh, 3)
        log("fleet is enrolled and every machine reports")

    def register_passkey(self):
        hub = self.hub
        options = json.loads(hub.sh(
            "veg-node approve register-start vegos.example.com https://vegos.example.com --first-node"))
        hub.sh(f"umask 077; printf %s {shlex.quote(json.dumps(self.owner.register(options)))} >/run/bench-passkey.json; "
               "veg-node approve register-finish /run/bench-passkey.json; rm /run/bench-passkey.json")
        hub.sh(f"umask 077; printf %s {shlex.quote(json.dumps(self.owner.access_config()))} "
               ">/etc/vegetableos/owner-access.json; systemctl restart vegetableos-adoption-config.service")

    def allow_owner_api(self):
        """Release hubs only accept Cloudflare's own Access keys, and nothing here can reach Cloudflare.

        Run the same hub source built with debug assertions, whose key source is a loopback fixture that
        refuses to start outside QEMU. Every other check stays in place. Faults run on the release hub
        unless a drill needs the owner API while the fault is active.
        """
        serve = ("import http.server,sys\n"
                 "class H(http.server.BaseHTTPRequestHandler):\n"
                 " def do_GET(s):\n"
                 "  d=open('/run/bench-jwks','rb').read();s.send_response(200);s.send_header('Cache-Control','max-age=300');s.end_headers();s.wfile.write(d)\n"
                 " def log_message(s,*a): pass\n"
                 "http.server.HTTPServer(('127.0.0.1',19090),H).serve_forever()\n")
        self.hub.sh(f"""set -e
# Already done in this boot, and a running program cannot be replaced.
findmnt -n /usr/bin/veg-hub >/dev/null && exit 0
curl -fsS --retry 5 -o /run/veg-hub-drill {self.files.url}/veg-hub-drill-{self.running}
chmod 755 /run/veg-hub-drill; chcon --reference=/usr/bin/veg-hub /run/veg-hub-drill
printf %s {shlex.quote(json.dumps(self.owner.jwks()))} >/run/bench-jwks
printf %s {shlex.quote(serve)} >/run/bench-jwks.py
systemctl is-active -q bench-jwks || systemd-run -q --unit=bench-jwks /usr/bin/python3 /run/bench-jwks.py
# A hub that finds no keys asks again only after a minute.
curl -fsS --retry 30 --retry-delay 1 --retry-all-errors -o /dev/null http://127.0.0.1:19090/
install -d -m 755 /run/vegetableos; install -m 600 /dev/null /run/vegetableos/owner-test-jwks
mount --bind /run/veg-hub-drill /usr/bin/veg-hub
systemctl restart vegetableos-hub.service""", 120)
        self.cookie = None
        for _ in range(12 if self.running == "base" else 1):  # See answering() in drills.py.
            try:
                wait("the owner API", 60, lambda: self.sign_in())
                return
            except BenchError as error:
                failure = error
                if self.running == "base":
                    log("the installed hub hangs; restarting it by hand")
                    self.hub.sh("systemctl restart vegetableos-hub.service", 120)
        raise failure

    def forbid_owner_api(self):
        # Not while it runs. Its socket would start it again, and so would the timer that checks its setup.
        starts = "vegetableos-adoption-config.timer vegetableos-adoption.socket"
        self.hub.sh(f"systemctl stop {starts} vegetableos-adoption-config.service vegetableos-hub.service bench-jwks; "
                    "umount /usr/bin/veg-hub || { pgrep -af ^/usr/bin/veg-hub; exit 1; }; "
                    f"rm /run/vegetableos/owner-test-jwks; systemctl start {starts} vegetableos-hub.service", 120)
        self.cookie = None

    def request(self, method, path, body=None, timeout=60):
        """Call the owner listener as cloudflared would, with an Access token attached."""
        headers = {"cf-access-jwt-assertion": self.owner.access_token(), "content-type": "application/json"}
        if self.cookie:
            headers["cookie"] = self.cookie
        connection = OwnerConnection(self.hub, timeout)
        try:
            connection.request(method, path, None if body is None else json.dumps(body), headers)
            response = connection.getresponse()
            data = response.read()
        finally:
            connection.close()
        if response.status >= 300:
            raise BenchError(f"{method} {path}: HTTP {response.status} {data[:300]!r}")
        if cookie := response.getheader("set-cookie"):
            self.cookie = cookie.split(";")[0]
        return json.loads(data) if data else None

    def sign_in(self):
        options = self.request("POST", "/auth/start")
        self.request("POST", "/auth/finish",
                     {"id": options["id"], "assertion": self.owner.sign(options["publicKey"]["challenge"])})
        return self.request("GET", "/owner/status")

    def waiting(self):
        """Machines that proved the join secret and wait for the owner."""
        machines = self.request("GET", "/owner/adoption")
        machines = machines.get("machines", machines) if isinstance(machines, dict) else machines
        return [m for m in machines if m["state"] == "Awaiting approval"]

    def adopt(self, names):
        """The owner approves machines by fingerprint."""
        batch = self.request("POST", "/owner/adoption/prepare", {"machines": names})
        result = self.request("POST", "/owner/adoption/deliver", {
            "id": bytes(batch["operation"]["id"]).hex(), "codes": {},
            "assertion": self.owner.approve(batch["digest"])})
        log(f"approved with the passkey: {[r['status'] for r in result['results'].values()]}")

    def enrol(self, vms=None):
        vms = vms or self.members

        def everyone():
            ready = self.waiting()
            return ready if len(ready) == len(vms) else None
        machines, waited = wait("members to ask to join", 420, everyone, 3)
        log(f"{len(machines)} members asked to join after {waited:.0f}s")
        self.adopt({m["fingerprint"]: f"node-{i}" for i, m in enumerate(machines, vms[0].index)})

    # What the hub knows

    def report_ages(self):
        """Seconds since the hub last stored a report from each machine."""
        return json.loads(self.hub.python(
            "import sqlite3,json,time\n"
            "db=sqlite3.connect('file:/var/lib/vegetableos-hub/monitoring.sqlite?mode=ro',uri=True,timeout=10)\n"
            "print(json.dumps({n:time.time()-t for n,t in db.execute('select node,last_seen from nodes')}))",
            30, user="veg-hub"))

    def all_fresh(self, age=90):
        ages = self.report_ages()
        fresh = [node for node, seconds in ages.items() if seconds < age]
        return ages if len(ages) == len(self.vms) and len(fresh) >= len(self.vms) - self.unplugged else None

    def plug_members(self, up):
        for vm in self.members:
            vm.link(up)
        self.unplugged = 0 if up else len(self.members)


