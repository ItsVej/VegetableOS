#!/usr/bin/env python3
"""Entry point inside the bench container; use `cargo xtask itest fleet` from the host."""
import json
import os
import pathlib
import signal
import sys
import time
import traceback

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import ed25519

import drills
from fleet import Fleet, inside
from vm import BenchError, log, wait

WORK = pathlib.Path("/work")
INSTALLED_FROM = WORK / "installed" / "stick.img"  # Every release leaves its stick there.


def prepare():
    """Owner key and stick config, before the host personalises the installer."""
    key = WORK / "base" / "owner-ssh"
    key.parent.mkdir(exist_ok=True)
    if not key.exists():
        # ssh-keygen refuses to run as a user the container does not know.
        private = ed25519.Ed25519PrivateKey.generate()
        key.write_bytes(private.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.OpenSSH,
                                              serialization.NoEncryption()))
        key.chmod(0o600)
        key.with_suffix(".pub").write_bytes(private.public_key().public_bytes(
            serialization.Encoding.OpenSSH, serialization.PublicFormat.OpenSSH) + b" bench\n")
    text = pathlib.Path("/suite/fleet.toml").read_text()
    config = WORK / "fleet.toml"
    config.write_text(text.replace("OWNER_KEY", key.with_suffix(".pub").read_text().strip()))
    config.chmod(0o600)


def create():
    if INSTALLED_FROM.exists() and inside(INSTALLED_FROM) != inside(WORK / "stick.img"):
        raise BenchError("installed/ holds machines from another installer; remove installed/ and base/ first")
    fleet = Fleet(WORK / "installed")
    try:
        fleet.install(WORK / "stick.img")
        fleet.move(WORK / "base")
        fleet.create(WORK / "installed")
        fleet.stop()
        (WORK / "base" / "ready").write_text(time.strftime("%F %T"))
    finally:
        fleet.close()


def settled(vm):
    """No service fails for longer than the timers take to try each one again."""
    since = [time.monotonic()]

    def steady():
        if vm.wait_boot() != "running":
            since[0] = time.monotonic()
        return time.monotonic() - since[0] > 70
    try:  # Resource reports run once per minute, and failed while the hub was away.
        wait("every service", 240, steady, 5)
    except BenchError:
        raise BenchError(f"{vm.name}: {vm.sh('systemctl --failed --no-legend --plain')}")


def drill(name, image=None, target=None):
    work = WORK / "drills" / f"{name}-{image or 'base'}"
    work.mkdir(parents=True, exist_ok=True)
    members = drills.NEW.get(name)  # Machines that have never started, instead of an enrolled fleet.
    new = members is not None
    fleet = Fleet(work, members) if new else Fleet.from_base(WORK / "base", work)
    (work / "result.json").unlink(missing_ok=True)  # An interrupted run must not leave the previous one's result.
    started, record = time.time(), {"drill": name, "image": image or "base", "commit": os.environ.get("COMMIT"),
                                    "started": time.strftime("%FT%TZ", time.gmtime())}
    try:
        # Every other drill tests the image that the machines run.
        fleet.target = target or image if name.startswith("update") else image
        if fleet.target:
            record["digest"] = fleet.files.digest(fleet.target)
        if name.startswith("update") and not image:
            record["from"] = inside(INSTALLED_FROM)[1]
            if fleet.target and record["from"] == fleet.files.manifest(fleet.target)[1]["config"]["digest"]:
                raise BenchError("the machines already run this image; make them from an older installer")
        if not new:
            fleet.start()
            if image:
                fleet.update(image)
        record["measured"] = drills.ALL[name](fleet)
        for vm in fleet.vms:  # A fleet that reports can still have a service that does not work.
            if fleet.target and vm.running() and fleet.hub.running():  # Without the hub, reports fail.
                settled(vm)
        record["result"] = "pass"
    except Exception as error:  # Every failure is a result; keep the disks and say why.
        traceback.print_exc()
        record.update(result="fail", reason=str(error))
    finally:
        fleet.close()
    if fleet.iso:
        record["iso"] = fleet.iso
    record["seconds"] = round(time.time() - started)
    (work / "result.json").write_text(json.dumps(record, indent=2) + "\n")
    if record["result"] == "pass":
        for vm in fleet.vms:
            vm.disk.unlink(missing_ok=True)
    log(f"{name} on {record['image']}: {record['result'].upper()} {json.dumps(record.get('measured') or record.get('reason'))}")
    return record["result"] == "pass"


def keep_open(image=None):
    """A running fleet to look at, until this is stopped. canopy.py serves its Canopy to a browser."""
    work = WORK / "drills" / f"open-{image or 'base'}"
    fleet = Fleet.from_base(WORK / "base", work)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    try:
        fleet.start()
        if image:
            fleet.update(image)
        fleet.allow_owner_api()
        drills.answering(fleet)
        opened = work / "open.json"
        opened.write_text(json.dumps({"directory": str(work)}))
        opened.rename(WORK / "open.json")
        log("the fleet is open; Ctrl-C closes it")
        signal.pause()
    except (KeyboardInterrupt, SystemExit):
        pass
    finally:
        (WORK / "open.json").unlink(missing_ok=True)
        fleet.close()


def main(command, *arguments):
    names = list(arguments)
    if command == "prepare":
        prepare()
    elif command == "create":
        create()
    else:
        options = dict(name[2:].split("=", 1) for name in names if name.startswith("--"))
        if command == "open":
            return keep_open(options.get("image"))
        names = [name for name in names if not name.startswith("--")]
        return 0 if all([drill(name, options.get("image"), options.get("to")) for name in names]) else 1
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(*sys.argv[1:]))
    finally:
        # QEMU needs root in here; the results belong to whoever ran the bench.
        if owner := os.environ.get("OWNER"):
            for path in WORK.rglob("*"):
                os.chown(path, *map(int, owner.split(":")), follow_symlinks=False)
