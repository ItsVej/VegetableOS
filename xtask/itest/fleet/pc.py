"""A PC with its own Linux, which runs VegetableOS in a virtual machine of its own."""
import os
import pathlib
import re
import shlex
import shutil
import socket
import struct
import subprocess
import threading
import time

from vm import LAN, OVMF, VM, BenchError, log, run, wait

INTERNET = "203.0.113.1"  # An address that the workspace rules count as the Internet.
RELEASE = pathlib.Path("/srv/release")
GIVEN = pathlib.Path("/srv/given")  # The same release as a folder that somebody was given.
# What else runs on the PC: programs on each kind of address, and a Kubernetes service that only turns
# into a container's address after the output hook.
KUBERNETES = """
iptables -t nat -A OUTPUT -d 10.43.0.1 -p tcp --dport 443 -j DNAT --to-destination 10.42.0.2:6443
iptables -t nat -A PREROUTING -d 10.43.0.1 -p tcp --dport 443 -j DNAT --to-destination 10.42.0.2:6443
iptables -t nat -A POSTROUTING -d 10.42.0.0/24 -j MASQUERADE
"""
OTHER_WORK = """set -e
cd /usr/share/doc
systemd-run -q --unit=loopback python3 -m http.server 9001 --bind 127.0.0.1
systemd-run -q --unit=lan python3 -m http.server 9002 --bind 0.0.0.0
ip link add cni0 type bridge; ip addr add 10.42.0.1/24 dev cni0; ip link set cni0 up
ip netns add pod; ip link add pod0 type veth peer name eth0 netns pod; ip link set pod0 master cni0 up
ip -n pod addr add 10.42.0.2/24 dev eth0; ip -n pod link set eth0 up; ip -n pod route add default via 10.42.0.1
systemd-run -q --unit=pod ip netns exec pod python3 -m http.server 6443
sysctl -qw net.ipv4.ip_forward=1
""" + KUBERNETES


class Pc(VM):
    """Power, cable and `outside` are the PC's. `sh` is a root shell in the VegetableOS inside it."""

    def __init__(self, index, directory):
        super().__init__("pc", index, directory, memory=12288, cpus=8)
        self.login = None

    def command(self, extra=(), **kwargs):
        args = super().command(extra, **kwargs)
        return [*args, "-kernel", "/pc.kernel", "-initrd", "/pc.initrd", "-append",
                "root=/dev/vda rw rootflags=discard console=ttyS0", "-drive",
                f"if=virtio,format=raw,readonly=on,file={self.dir}/release.raw"]

    def make(self, key):
        """Its disk, with the owner's key on it."""
        keys = pathlib.Path("/pc/home/owner/.ssh/authorized_keys")
        keys.write_text(key)
        shutil.chown(keys, *(pathlib.Path("/pc/home/owner").stat()[4:6]))
        raw = self.dir / "pc.raw"
        run("truncate", "-s", "62G", str(raw))  # About the smallest that veg accepts.
        run("mkfs.ext4", "-q", "-m", "0", "-d", "/pc", str(raw))
        run("qemu-img", "convert", "-O", "qcow2", str(raw), str(self.disk))
        raw.unlink()
        shutil.copy(OVMF / "OVMF_VARS.fd", self.vars)

    def outside(self, script, timeout=60, check=True):
        return super().sh(script, timeout, check)

    def fill(self):
        """Take all space. Something else may write at that moment, so what was free can be too much."""
        self.outside("for try in 1 2 3 4 5; do fallocate -l $(df --output=avail -B1 /var/lib | tail -1) /var/lib/full && break; done", check=False)

    def start(self, *args, **kwargs):
        super().start(*args, **kwargs)
        wait("the PC to start", 300, lambda: self.outside("systemctl is-system-running --wait", 60, False)[1].strip() == "running")
        self.outside(OTHER_WORK)
        # Until its owner reaches all of it, it proves nothing that a workspace does not.
        everything = {"loopback", "the PC", "container", "service", "PC's ssh", "LAN", "internet"}
        wait("the PC's own programs to answer", 60, lambda: self.reaches(
            lambda script: self.outside(f"runuser -u owner -- bash -c {shlex.quote(script)}")) == everything)
        return self

    def sh(self, script, timeout=60, check=True):
        """Through the PC, the way an owner would repair it."""
        if not self.login:
            raise BenchError("the machine in the PC has not joined")
        try:
            result = subprocess.run(
                ["ssh", "-J", "pc", "-p", "4722", f"{self.login}@127.0.0.1", "sudo", "-n", "bash", "-s"],
                input=script, text=True, errors="replace", timeout=timeout, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        except subprocess.TimeoutExpired as error:
            raise TimeoutError(f"the machine in the PC did not answer in {timeout}s") from error
        if result.returncode == 255:
            raise OSError(result.stderr[-300:])
        if check and result.returncode:
            raise BenchError(f"in the PC: exit {result.returncode}: {(result.stdout + result.stderr)[-1500:]}")
        return result.stdout if check else (result.returncode, result.stdout)

    def service(self):
        return self.outside("cat /run/vegetableos-machine/state 2>/dev/null || :").strip()

    def sleep(self, seconds):
        """Its lid closes and opens again. Returns how long it really slept."""
        # Only its power button wakes it, and must not turn it off as well.
        self.outside("systemd-run -q systemd-inhibit --what=handle-power-key "
                     "sh -c 'sleep 1; echo freeze > /sys/power/state; sleep 10'")
        time.sleep(seconds)
        self.qmp("system_powerdown")

        def awake():
            slept = re.findall(r"([\d.]+)\] PM: suspend (entry|exit)", self.outside("dmesg"))[-2:]
            return [what for _, what in slept] == ["entry", "exit"] and float(slept[1][0]) - float(slept[0][0])
        slept, _ = wait("the PC to wake up", 60, awake)
        if slept < seconds - 10:
            raise BenchError(f"the PC slept only {slept:.0f}s")
        return slept

    def reaches(self, shell):
        """Which addresses a shell gets an answer from, of all that matter."""
        targets = {"loopback": "127.0.0.1:9001", "the PC": f"{self.ip}:9002", "container": "10.42.0.2:6443",
                   "service": "10.43.0.1:443", "gateway": "198.18.0.2:9001", "PC's ssh": f"{self.ip}:22",
                   "LAN": f"{LAN}.1:8080", "internet": f"{INTERNET}:8080"}
        script = " ".join(f"(timeout 5 bash -c '</dev/tcp/{t.replace(':', '/')}' 2>/dev/null && echo \"{n}\") &" for n, t in targets.items())
        return set(shell(script + " wait").split("\n")) - {""}


def surroundings():
    """The LAN's other computers, the Internet and its clock."""
    run("ip", "addr", "add", f"{INTERNET}/32", "dev", "br0")
    for address in (f"{LAN}.1", INTERNET):
        listener = socket.create_server((address, 8080))
        threading.Thread(target=lambda s=listener: [s.accept()[0].close() for _ in iter(int, 1)], daemon=True).start()
    clock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    clock.bind(("0.0.0.0", 123))

    def serve():
        while True:
            question, peer = clock.recvfrom(512)
            now = struct.pack("!Q", int((time.time() + 2208988800) * 2**32))
            clock.sendto(struct.pack("!BBbbII4s", 0x24, 2, 6, -20, 0, 0, b"\x7f\x7f\x01\x01") + now + question[40:48] + now + now, peer)
    threading.Thread(target=serve, daemon=True).start()


def publish(fleet, pc, image):
    """The release as an owner downloads it: the real installer and `veg`, signed with the bench's key."""
    shutil.rmtree(RELEASE, ignore_errors=True)
    RELEASE.mkdir(parents=True)
    iso = pathlib.Path(f"/work/isos/{image}.iso")
    run("split", "-b", "1G", "-d", "-a", "1", str(iso), str(RELEASE / "vegetableos-live.iso.part"))
    veg = pathlib.Path(f"/work/files/veg-{image}").read_bytes()
    pinned = re.search(rb'"public_key": "([0-9a-f]{64})"', veg)[1]
    veg = veg.replace(pinned, fleet.owner.release_public.encode())
    (RELEASE / "veg-x86_64-unknown-linux-musl").write_bytes(veg)
    (RELEASE / "veg-x86_64-unknown-linux-musl").chmod(0o755)
    manifest, signature = fleet.owner.sign_release("v0.1.0-beta.99", fleet.files.digest(image), iso, veg)
    (RELEASE / "manifest.json").write_text(manifest)
    (RELEASE / "manifest.json.sig").write_text(signature)
    shutil.rmtree(GIVEN, ignore_errors=True)
    GIVEN.mkdir()
    # The bench's own `veg` needs this system's libraries, so it gives the PC the program from the release.
    for name in ("manifest.json", "manifest.json.sig", "veg-x86_64-unknown-linux-musl"):
        shutil.copy(RELEASE / name, GIVEN)
    shutil.copy(RELEASE / "veg-x86_64-unknown-linux-musl", GIVEN / "veg")
    (GIVEN / "vegetableos-live.iso").symlink_to(iso)
    disk = pc.dir / "release.raw"
    run("truncate", "-s", "10G", str(disk))
    run("mkfs.ext4", "-q", "-d", str(RELEASE), str(disk))
    for part in RELEASE.glob("vegetableos-live.iso.*"):  # Only the PC downloads it.
        part.unlink()


def owner_computer(fleet, pc):
    """`veg machine` as the owner types it, with the release that `publish` made."""
    fleet.owner_computer()  # Writes the SSH configuration.
    config = pathlib.Path("/root/.ssh/config")
    config.write_text(f"Host pc\n  HostName {pc.ip}\n  User owner\nHost pc 127.0.0.1\n  IdentityFile /root/.ssh/key\n{config.read_text()}")

    def veg(*arguments, answer="", until=None, code=0, folder=False):
        """With `folder`, `veg` lies in a folder with its release, and nothing is downloaded."""
        program, source = RELEASE / "veg-x86_64-unknown-linux-musl", {"VEG_RELEASE_SOURCE": str(RELEASE)}
        if folder:
            program, source = GIVEN / "veg", {}
        command = subprocess.Popen(
            [str(program), "machine", *arguments], text=True, stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env={**os.environ, "HOME": "/root", **source})
        command.stdin.write(answer)
        command.stdin.close()
        text = ""
        for line in command.stdout:
            print(f"    {line}", end="", flush=True)
            text += line
            if until and until in line:
                command.kill()  # The owner closes the terminal.
                return text
        if command.wait() != code or until:
            raise BenchError(f"veg machine {shlex.join(arguments)}: exit {command.returncode}")
        return text
    log("on the owner's computer:")
    return veg
