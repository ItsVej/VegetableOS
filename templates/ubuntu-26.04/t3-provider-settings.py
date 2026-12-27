#!/usr/bin/python3
"""Register installed VegetableOS agent CLIs without replacing owner settings."""
import json
import os
from pathlib import Path
import secrets
import shutil
import stat
import sys

# Codex is a T3 default, but discovery can select the native binary without
# the broker launcher that reads the current workspace capability.
PROVIDERS = (("codex", "/usr/local/bin/codex"), ("opencode", "/usr/local/bin/opencode"), ("pi", "/usr/local/bin/pi"), ("grok", "/usr/local/bin/grok"), ("antigravity", "/usr/local/bin/agy"), ("muse", "/usr/local/bin/muse"))
MANUAL = {driver: path for driver, path in PROVIDERS if driver in ("codex", "opencode", "antigravity", "muse")}
MAX_BYTES = 1024 * 1024
# Values VegetableOS itself wrote earlier; an owner's own override is never replaced.
SUPERSEDED = {"antigravity": {"/usr/local/bin/agy_acp_server.par"}}


def directory(path):
    """Open every component without following symlinks, including parent dirs."""
    fd = os.open("/", os.O_RDONLY | os.O_DIRECTORY)
    try:
        for part in Path(path).parts[1:]:
            if part in (".", ".."):
                raise ValueError("unsafe directory")
            try:
                os.mkdir(part, 0o700, dir_fd=fd)
            except FileExistsError:
                pass
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=fd)
            os.close(fd)
            fd = child
        return fd
    except BaseException:
        os.close(fd)
        raise


def merge(home, providers=PROVIDERS):
    installed = [driver for driver, executable in providers if shutil.which(executable)]
    if not installed:
        return
    fd = directory(Path(home) / ".t3/userdata")
    temp = None
    try:
        before = None
        try:
            source = os.open("settings.json", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
        except FileNotFoundError:
            settings = {}
        else:
            with os.fdopen(source, "rb") as stream:
                before = os.fstat(stream.fileno())
                if not stat.S_ISREG(before.st_mode) or before.st_uid != os.getuid():
                    raise ValueError("unsafe settings file")
                raw = stream.read(MAX_BYTES + 1)
                if len(raw) > MAX_BYTES:
                    raise ValueError("settings too large")
                settings = json.loads(raw)
        if not isinstance(settings, dict):
            raise ValueError("settings must be an object")
        instances = settings.setdefault("providerInstances", {})
        if not isinstance(instances, dict):
            raise ValueError("provider instances must be an object")
        changed = False
        # T3 otherwise refetches provider compatibility ranges and offers CLI downloads;
        # workspace CLIs are installed and updated natively. An owner choice stays.
        if "enableProviderUpdateChecks" not in settings:
            settings["enableProviderUpdateChecks"] = False
            changed = True
        for driver in installed:
            entry = instances.setdefault(driver, {})
            if not isinstance(entry, dict):
                raise ValueError("provider instance must be an object")
            # An explicit owner opt-out, or an owner entry for another driver under
            # this id, wins on every subsequent start.
            if entry.get("enabled") is False or entry.get("driver", driver) != driver:
                continue
            if entry.get("driver") != driver or entry.get("enabled") is not True:
                entry.update(driver=driver, enabled=True)
                changed = True
            if driver in MANUAL:
                config = entry.setdefault("config", {})
                if not isinstance(config, dict):
                    raise ValueError("provider configuration must be an object")
                # The managed T3 cache otherwise takes precedence over PATH.
                # Preserve an explicit owner binary override.
                if "binaryPath" not in config or config["binaryPath"] in SUPERSEDED.get(driver, ()):
                    config["binaryPath"] = MANUAL[driver]
                    changed = True
        if not changed:
            return
        data = (json.dumps(settings, indent=2, ensure_ascii=True, allow_nan=False) + "\n").encode()
        if len(data) > MAX_BYTES:
            raise ValueError("merged settings too large")
        temp = ".settings-" + secrets.token_hex(16)
        target = os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=fd)
        with os.fdopen(target, "wb") as stream:
            os.fchmod(stream.fileno(), stat.S_IMODE(before.st_mode) & 0o777 if before else 0o600)
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        # Avoid overwriting an observed concurrent owner edit; never follow links.
        try:
            current = os.stat("settings.json", dir_fd=fd, follow_symlinks=False)
        except FileNotFoundError:
            current = None
        fingerprint = lambda st: (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns) if st else None
        if fingerprint(current) != fingerprint(before):
            raise ValueError("settings changed during merge")
        os.replace(temp, "settings.json", src_dir_fd=fd, dst_dir_fd=fd)
        temp = None
        os.fsync(fd)
    finally:
        if temp is not None:
            os.unlink(temp, dir_fd=fd)
        os.close(fd)


if __name__ == "__main__":
    try:
        merge("/home/ubuntu")
    except (OSError, ValueError, RecursionError):
        # Never echo JSON, paths or exceptions: owner data may contain secrets.
        sys.exit("T3 provider settings merge refused; inspect settings.json (invalid JSON, unsafe file or concurrent edit)")
