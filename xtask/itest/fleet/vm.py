"""Machines and LAN for the fleet bench. Runs inside the bench container only."""
import base64
import functools
import hashlib
import io
import json
import os
import pathlib
import queue
import re
import shutil
import socket
import subprocess
import tarfile
import threading
import time

OVMF = pathlib.Path("/usr/share/edk2/ovmf")
LAN = "10.77.0"
PUSH_SERVICE = "updates.push.services.mozilla.com"


class BenchError(Exception):
    pass


def log(message):
    print(f"[{time.strftime('%H:%M:%S')}] {message}", flush=True)


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def lan_up():
    """One switch with DHCP. No route leaves the container."""
    pathlib.Path("/run/bench").mkdir(exist_ok=True)
    run("ip", "link", "add", "br0", "type", "bridge", "mcast_snooping", "0")
    run("ip", "addr", "add", f"{LAN}.1/24", "dev", "br0")
    run("ip", "link", "set", "br0", "up")
    return subprocess.Popen(
        ["dnsmasq", "--keep-in-foreground", "--user=root", "--interface=br0", "--bind-interfaces",
         "--no-resolv", "--no-hosts", f"--address=/{PUSH_SERVICE}/{LAN}.1", f"--address=/pool.ntp.org/{LAN}.1",
         f"--dhcp-range={LAN}.50,{LAN}.99,12h",
         "--dhcp-leasefile=/run/bench/leases", "--log-facility=/run/bench/dnsmasq.log",
         *[f"--dhcp-host=52:54:00:77:00:{n:02x},{LAN}.{n}" for n in range(10, 20)]])


def credential(name, text):
    data = base64.b64encode(text.encode()).decode()
    return ["-smbios", f"type=11,value=io.systemd.credential.binary:{name}={data}"]


# The hypervisor hands each guest one extra service (guest.py) as a systemd credential. The installed
# image is unchanged, and the bench can still look inside when the network is broken.
SERVICE = """[Unit]
Description=Bench channel
[Service]
LoadCredential=script:bench.script
ExecStart=/usr/bin/python3 %d/script
Restart=always
RestartSec=1
OOMScoreAdjust=-1000
Environment=SYSTEMD_COLORS=0 SYSTEMD_PAGER=cat HOME=/root
"""


GUEST = (pathlib.Path(__file__).parent / "guest.py").read_text()  # Long drills outlive checkouts.


def bench_credentials(port):
    script = GUEST.replace("PORT = 0", f"PORT = {port}", 1)
    return [
        *credential("systemd.extra-unit.bench.service", SERVICE),
        *credential("systemd.unit-dropin.multi-user.target~bench", "[Unit]\nWants=bench.service\n"),
        *credential("bench.script", script),
    ]


class Channel:
    """Connections that a machine opened and that wait for something to do. Others, such as canopy.py,
    borrow one through a Unix socket."""

    def __init__(self, path):
        self.waiting = queue.LifoQueue()
        listener = socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM)
        listener.bind((socket.VMADDR_CID_ANY, socket.VMADDR_PORT_ANY))
        listener.listen(128)
        self.port = listener.getsockname()[1]
        path.unlink(missing_ok=True)
        borrowers = socket.socket(socket.AF_UNIX)
        borrowers.bind(str(path))
        borrowers.listen(128)
        self.listeners = [listener, borrowers]
        self.accept(listener, self.waiting.put)
        self.accept(borrowers, lambda peer: threading.Thread(target=self.lend, args=(peer,), daemon=True).start())

    @staticmethod
    def accept(listener, handle):
        def loop():
            while True:
                try:
                    handle(listener.accept()[0])
                except OSError:
                    return
        threading.Thread(target=loop, daemon=True).start()

    def forget(self):
        """The machine lost power, so nobody is at the other end any more."""
        while not self.waiting.empty():
            self.waiting.get_nowait().close()

    def dial(self, kind, timeout=10):
        deadline = time.monotonic() + timeout
        while (left := deadline - time.monotonic()) > 0:
            try:
                peer = self.waiting.get(timeout=left)
            except queue.Empty:
                break
            try:
                peer.settimeout(min(left, 5))
                peer.sendall(kind)
                if peer.recv(1) == kind:
                    return peer
            except OSError:
                pass  # From before a restart.
            peer.close()
        raise TimeoutError("the machine does not answer")

    def lend(self, borrower):
        with borrower:
            try:
                with self.dial(borrower.recv(1)) as peer:
                    peer.settimeout(None)
                    threading.Thread(target=pump, args=(borrower, peer), daemon=True).start()
                    pump(peer, borrower)
            except OSError:
                pass

    def close(self):
        for listener in self.listeners:
            listener.close()


def pump(source, target):
    """Copy one direction of a connection, and pass on its end."""
    try:
        while data := source.recv(65536):
            target.sendall(data)
        target.shutdown(socket.SHUT_WR)
    except OSError:
        for end in (source, target):
            try:
                end.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


class VM:
    def __init__(self, name, index, directory, memory=6144, cpus=4):
        self.name, self.index, self.dir = name, index, pathlib.Path(directory)
        self.memory, self.cpus = memory, cpus
        self.hint = None  # The hub's address, for a machine inside a PC that hears no announcements.
        self.ip = f"{LAN}.{10 + index}"
        # vsock addresses are shared by the whole host, so derive them from this container's identity.
        seed = int.from_bytes(os.urandom(3), "big")
        self.cid = 0x10000000 + (seed << 4) + index
        self.disk, self.vars = self.dir / f"{name}.qcow2", self.dir / f"{name}.vars"
        self.qmp_path = f"/run/bench/{name}.qmp"
        self.channel = Channel(self.dir / f"{name}.sock")
        self.process = None

    # Power

    def command(self, extra=(), network=True, credentials=True):
        tap = f"tap{self.index}"
        args = [
            "qemu-system-x86_64", "-name", self.name, "-accel", "kvm", "-machine", "q35", "-cpu", "host",
            "-m", str(self.memory), "-smp", str(self.cpus), "-display", "none", "-monitor", "none",
            "-qmp", f"unix:{self.qmp_path},server=on,wait=off",
            "-serial", f"file:{self.dir}/{self.name}.serial.log",
            "-smbios", f"type=1,product=BENCH-{self.name},uuid=00000000-0000-4000-8000-0000000077{self.index:02x}",
            "-drive", f"if=pflash,format=raw,readonly=on,file={OVMF}/OVMF_CODE.fd",
            "-drive", f"if=pflash,format=raw,file={self.vars}",
            "-drive", f"if=none,id=root,format=qcow2,cache=none,discard=unmap,file={self.disk}",
            "-device", f"virtio-blk-pci,drive=root,serial=BENCH-{self.name.upper()}",
        ]
        if network and self.hint:
            args += ["-netdev", "user,id=lan,net=198.18.0.0/24,ipv6=off", "-device", "virtio-net-pci,netdev=lan",
                     *credential("tmpfiles.extra", "d /run/vegetableos 0755 root root -\n"
                                 f"f /run/vegetableos/hub-hint 0644 root root - {self.hint}\n")]
        elif network:
            args += ["-netdev", f"tap,id=lan,ifname={tap},script=no,downscript=no",
                     "-device", f"virtio-net-pci,netdev=lan,mac=52:54:00:77:00:{10 + self.index:02x}"]
        else:
            args += ["-nic", "none"]
        if credentials:
            args += ["-device", f"vhost-vsock-pci,guest-cid={self.cid}", *bench_credentials(self.channel.port)]
        return [*args, *extra]

    def start(self, extra=(), **kwargs):
        if self.running():
            raise BenchError(f"{self.name} is already running")
        tap = f"tap{self.index}"
        if kwargs.get("network", True) and not self.hint and not pathlib.Path(f"/sys/class/net/{tap}").exists():
            run("ip", "tuntap", "add", tap, "mode", "tap")
            run("ip", "link", "set", tap, "master", "br0", "up")
        self.channel.forget()
        self.process = subprocess.Popen(self.command(extra, **kwargs),
                                        stderr=open(self.dir / f"{self.name}.qemu.log", "a"))
        return self

    def running(self):
        return self.process is not None and self.process.poll() is None

    def cut_power(self):
        """Pull the plug: unflushed guest writes are gone."""
        if self.running():
            self.process.kill()
        if self.process:
            self.process.wait()

    def shutdown(self, timeout=120):
        if not self.running():
            return
        self.qmp("system_powerdown")
        try:
            self.process.wait(timeout)
        except subprocess.TimeoutExpired:
            log(f"{self.name} ignored the power button; cutting power")
            self.cut_power()

    def qmp(self, command, **arguments):
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(15)
            s.connect(self.qmp_path)
            stream = s.makefile("rw")
            stream.readline()
            for request in ({"execute": "qmp_capabilities"}, {"execute": command, "arguments": arguments}):
                stream.write(json.dumps(request) + "\n")
                stream.flush()
                while True:
                    reply = json.loads(stream.readline())
                    if "event" not in reply:
                        break
            if "error" in reply:
                raise BenchError(f"{self.name} QMP {command}: {reply['error']['desc']}")
            return reply["return"]

    # Root shell

    def sh(self, script, timeout=60, check=True):
        with self.channel.dial(b"s", min(timeout, 10)) as s:
            s.settimeout(timeout)
            s.sendall(script.encode())
            s.shutdown(socket.SHUT_WR)
            data = b""
            while chunk := s.recv(65536):
                data += chunk
        text, marker, code = data.decode(errors="replace").rpartition("\n#rc=")
        if not marker:
            raise BenchError(f"{self.name}: shell closed early: {data[-300:]!r}")
        if check and code != "0":
            raise BenchError(f"{self.name}: exit {code}: {text[-1500:]}")
        return text if check else (int(code), text)

    def wait_shell(self, timeout=300):
        return wait(f"{self.name} to boot", timeout, lambda: self.sh("true", 5) is not None)

    def wait_boot(self, timeout=420):
        """Wait until every boot job has settled; report how it settled."""
        self.wait_shell(timeout)
        return self.sh(f"timeout {timeout} systemctl is-system-running --wait || :", timeout + 10).strip()

    def boot_id(self):
        return self.sh("cat /proc/sys/kernel/random/boot_id", 10).strip()

    def python(self, code, timeout=60, user=None):
        prefix = f"runuser -u {user} -- " if user else ""
        return self.sh(f"cd / && {prefix}python3 - <<'BENCH_PY'\n{code}\nBENCH_PY", timeout)

    # Network

    def link(self, up):
        self.qmp("set_link", name="lan", up=up)

    def netem(self, *settings):
        """Shape traffic toward this machine, for example netem('loss', '20%', 'delay', '80ms')."""
        run("tc", "qdisc", "replace", "dev", f"tap{self.index}", "root", "netem", *settings)

    def netem_clear(self):
        subprocess.run(["tc", "qdisc", "del", "dev", f"tap{self.index}", "root"], stderr=subprocess.DEVNULL)


def wait(what, timeout, check, every=1.0):
    """Poll until check() is truthy; return (value, seconds waited)."""
    started, last = time.monotonic(), None
    while time.monotonic() - started < timeout:
        try:
            if value := check():
                return value, time.monotonic() - started
        except (OSError, BenchError, ValueError) as error:
            last = error
        time.sleep(every)
    raise BenchError(f"gave up after {timeout:.0f}s waiting for {what}" + (f": {last}" if last else ""))


def install(vm, stick):
    """Install from the USB stick with the real live installer, then power off."""
    log_path = vm.dir / f"{vm.name}.install.log"
    if log_path.exists():
        return log(f"{vm.name} is already installed")
    log(f"installing {vm.name}")
    run("qemu-img", "create", "-q", "-f", "qcow2", str(vm.disk), "200G")
    shutil.copy(OVMF / "OVMF_VARS.fd", vm.vars)
    vm.start(["-no-reboot", "-device", "qemu-xhci", "-drive", f"if=none,id=U,format=raw,file={stick}",
              "-device", "usb-storage,drive=U,bootindex=0"], network=False, credentials=False)
    try:
        vm.process.wait(1800)
    except subprocess.TimeoutExpired:
        vm.cut_power()
        raise BenchError(f"{vm.name}: installation did not finish in 30 minutes") from None
    serial = (vm.dir / f"{vm.name}.serial.log").read_text(errors="replace")
    if "installation complete" not in serial:
        raise BenchError(f"{vm.name}: installation failed; see {vm.name}.serial.log")
    (vm.dir / f"{vm.name}.serial.log").rename(log_path)


class PushService:
    """Stands in for a browser push service. It cannot decrypt anything, so it records who called."""

    def __init__(self):
        self.calls = []
        server = socket.create_server((f"{LAN}.1", 443))

        def serve():
            while True:
                peer, address = server.accept()
                with peer:
                    peer.settimeout(5)
                    try:
                        hello = peer.recv(4096)
                    except OSError:
                        continue
                    if PUSH_SERVICE.encode() in hello:
                        self.calls.append((time.monotonic(), address[0]))
        threading.Thread(target=serve, daemon=True).start()


@functools.cache
def _push_service():
    return PushService()


def push_service():
    """One for all drills of a run, because it keeps its address. Each drill starts without calls."""
    _push_service().calls.clear()
    return _push_service()


class Files:
    """What the LAN can download: bench binaries at /, and OCI layouts as a read-only registry at /v2/."""

    def __init__(self, binaries, images, port=8000):
        import http.server
        binaries, images = pathlib.Path(binaries), pathlib.Path(images)

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_HEAD(self):
                self.do_GET()

            def do_GET(self):
                name = re.sub(r"[^a-z0-9-]", "", self.path)
                path, kind, digest = binaries / (name or "none"), "application/octet-stream", None
                if self.path == "/v2/":
                    path = pathlib.Path("/dev/null")
                elif match := re.fullmatch(r"/v2/([a-z0-9.-]+)/(manifests|blobs)/([a-z0-9.:-]+)", self.path):
                    name, what, reference = match.groups()
                    if ":" not in reference:
                        reference = json.loads((images / name / "index.json").read_text())["manifests"][0]["digest"]
                    digest = reference
                    path = images / name / "blobs" / reference.replace(":", "/")
                    if what == "manifests" and path.is_file():
                        kind = json.loads(path.read_text()).get("mediaType", "application/vnd.oci.image.manifest.v1+json")
                if not (path.is_file() or path.name == "null"):
                    return self.send_error(404)
                self.send_response(200)
                self.send_header("Content-Type", kind)
                self.send_header("Content-Length", str(path.stat().st_size))
                if digest:
                    self.send_header("Docker-Content-Digest", digest)
                self.end_headers()
                if self.command == "GET":
                    with path.open("rb") as source:
                        shutil.copyfileobj(source, self.wfile, 1 << 20)

        self.images = images
        self.server = http.server.ThreadingHTTPServer((f"{LAN}.1", port), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.address = f"{LAN}.1:{port}"
        self.url = f"http://{self.address}"

    def close(self):
        self.server.shutdown()
        self.server.server_close()

    def manifest(self, image):
        """The digest and content of an image's single manifest."""
        blob = self.images / image / "blobs"
        reference = json.loads((self.images / image / "index.json").read_text())["manifests"][0]["digest"]
        manifest = json.loads((blob / reference.replace(":", "/")).read_text())
        if "manifests" in manifest:  # Docker saves an index around it.
            reference = next(m["digest"] for m in manifest["manifests"] if m["platform"]["os"] == "linux")
            manifest = json.loads((blob / reference.replace(":", "/")).read_text())
        return reference, manifest

    def digest(self, image):
        return self.manifest(image)[0]

    def derive(self, image, name, files):
        """The same image with some files replaced, as one more layer."""
        layout = self.images / name
        shutil.rmtree(layout, ignore_errors=True)
        shutil.copytree(self.images / image, layout, copy_function=os.link)

        def add(data):
            digest = hashlib.sha256(data).hexdigest()
            (layout / "blobs/sha256" / digest).write_bytes(data)
            return {"digest": f"sha256:{digest}", "size": len(data)}
        layer = io.BytesIO()
        with tarfile.open(fileobj=layer, mode="w") as tar:
            for path, text in files.items():
                entry = tarfile.TarInfo(path)
                data = text if isinstance(text, bytes) else text.encode()
                entry.size, entry.mode, entry.mtime = len(data), 0o755, int(time.time())
                tar.addfile(entry, io.BytesIO(data))
        _, manifest = self.manifest(image)
        config = json.loads((layout / "blobs" / manifest["config"]["digest"].replace(":", "/")).read_text())
        blob = add(layer.getvalue())
        config["rootfs"]["diff_ids"].append(blob["digest"])
        config.setdefault("history", []).append({"created_by": f"bench {name}"})
        config["created"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        manifest["layers"].append({"mediaType": "application/vnd.oci.image.layer.v1.tar", **blob})
        manifest["config"].update(add(json.dumps(config).encode()))
        new = {"mediaType": manifest.get("mediaType", "application/vnd.oci.image.manifest.v1+json"),
               "platform": {"os": "linux", "architecture": "amd64"}, **add(json.dumps(manifest).encode())}
        (layout / "index.json").unlink()
        (layout / "index.json").write_text(json.dumps({"schemaVersion": 2, "manifests": [new]}))
        return name
