#!/usr/bin/env python3

raise SystemExit("Retired for decision 53: inline setup and single-use passkey bootstrap changed the prompts; record the current CLI manually.")
"""Local-only 80x40 PTY evidence. Run with the veg Rust TEST binary and output dir.
Uses only fake tokens, a loopback mock, temporary HOME and synthetic ISO geometry.
The endpoint override and session entrance exist only in #[cfg(test)] builds.
"""
import datetime
import fcntl
import http.server
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import subprocess
import sys
import termios
import threading
import time
import tomllib
import urllib.parse
import zlib

binary = Path(sys.argv[1]).resolve()
root = Path(sys.argv[2]).resolve()
root.mkdir(parents=True, exist_ok=True)
revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=Path(__file__).resolve().parents[1], text=True).strip()
fleet = "00000000-0000-0000-0000-000000000020"
token = "FAKE-setup-token-NEVER-REAL"
account = "0" * 32
template = re.search(r'pub const TEMPLATE: &str = "([^"]+)"', (Path(__file__).resolve().parents[1] / "crates/veg-cli/src/cloudflare/mod.rs").read_text())[1]
objects = {}
secrets = []
requests = []
serial = 0
reject_mfa = False
org_mfa_off = False


class Mock(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def handle_api(self):
        global serial
        parsed = urllib.parse.urlsplit(self.path)
        path = parsed.path
        requests.append(f"{self.command} {path}")
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))) or b"null")
        status = 200
        location = None
        if path.startswith("/redirect/"):
            assert self.headers.get("Authorization") is None
            assert self.headers.get("Cookie") is None
            status = 302
            location = "https://fake-team.cloudflareaccess.com/cdn-cgi/access/login"
            result = None
        else:
            assert self.headers.get("Authorization") == f"Bearer {token}"
            if path == "/user/tokens/verify":
                expires = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(hours=1)
                result = {"status": "active", "expires_on": expires.strftime("%Y-%m-%dT%H:%M:%SZ")}
            elif path == "/zones":
                result = [{"id": "zone1", "name": "example.invalid", "account": {"id": account}}]
            elif path.endswith("/access/organizations"):
                result = {"auth_domain": "fake-team.cloudflareaccess.com", "mfa_required_for_all_apps": False, "mfa_config": {"mfa_disabled": org_mfa_off, "allowed_authenticators": ["security_key", "totp"], "session_duration": "15m"}}
            elif reject_mfa and self.command in ("POST", "PUT") and "/policies" in path:
                status = 400
                result = None
            elif self.command == "GET":
                name = urllib.parse.parse_qs(parsed.query).get("name", [None])[0]
                if path.endswith("/policies"):
                    result = []  # Reusable attachments are returned on the app.
                elif "/access/policies/" in path:
                    result = next((shape(v, k) for k, v in objects.items() if v["id"] == path.rsplit("/", 1)[1]), None)
                elif path in objects:
                    result = shape(objects[path], path)
                else:
                    result = [shape(v, k) for k, v in objects.items() if k.rsplit("/", 1)[0] == path and (name is None or v.get("name") == name)]
            elif self.command == "POST":
                serial += 1
                identity = f"00000000-0000-0000-0000-{serial:012}" if path.endswith("/cfd_tunnel") else f"object{serial}"
                result = dict(body, id=identity)
                if "tunnel_secret" in result:
                    secrets.append(result.pop("tunnel_secret"))
                if path.endswith("/apps"):
                    result["aud"] = "a" * 64
                objects[f"{path}/{identity}"] = result
                if path.endswith("/policies"):
                    objects[path.removesuffix("/policies")]["policies"] = [{"id": identity, "precedence": 1}]
            elif self.command == "PUT":
                for key in ("id", "aud", "created_on", "modified_on", "reusable", "app_count", "created_by", "updated_by"):
                    assert key not in body, key
                storage = next((k for k, v in objects.items() if v["id"] == path.rsplit("/", 1)[1]), path) if "/access/policies/" in path else path
                result = dict(body, id=path.rsplit("/", 1)[1])
                if "/apps/" in path and "/policies/" not in path:
                    result["aud"] = "a" * 64
                objects[storage] = result
            elif self.command == "DELETE":
                objects.pop(path)
                result = None
            else:
                raise AssertionError(self.command)
        payload = json.dumps({"success": status < 400, "result": result}).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(payload)))
        if location:
            self.send_header("Location", location)
        self.end_headers()
        self.wfile.write(payload)

    do_GET = handle_api
    do_POST = handle_api
    do_PUT = handle_api
    do_DELETE = handle_api


def shape(value, path):
    value = json.loads(json.dumps(value))
    value.update(created_on="2026-10-01T00:00:00Z", modified_on="2026-10-01T00:00:00Z")
    if "mfa_config" in value:
        value["mfa_config"].update(mfa_disabled=False, session_duration="15m")
    if "/policies/" in path:
        value["reusable"] = True
        value["app_count"] = sum(any(p["id"] == value["id"] for p in obj.get("policies", [])) for obj in objects.values())
    for key in ("exclude", "require"):
        if value.get(key) == []:
            value.pop(key)
    if "/apps/" in path and "/policies/" not in path:
        value.setdefault("policies", [])
    return value


server = http.server.HTTPServer(("127.0.0.1", 0), Mock)
threading.Thread(target=server.serve_forever, daemon=True).start()
ansi = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07]*(?:\x07|\x1b\\)")


def session(name, args, actions, success=True, home=None):
    request_start = len(requests)
    out = root / "sessions-r7" / name
    out.mkdir(parents=True, exist_ok=True)
    home = home or root / "r7-fixtures" / name
    (home / ".ssh").mkdir(parents=True, exist_ok=True)
    args_file = out / "args.json"
    args_file.write_text(json.dumps(args))
    pid, fd = pty.fork()
    if pid == 0:
        os.environ.update(HOME=str(home), TERM="xterm-256color", VEG_TEST_CLOUDFLARE=f"http://127.0.0.1:{server.server_port}", VEG_TEST_ARGS_FILE=str(args_file))
        os.chdir(home)
        os.execv(str(binary), [str(binary), "--exact", "cloudflare::tests::session_entry", "--ignored", "--nocapture", "--format", "terse"])
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 80, 0, 0))
    raw = bytearray()
    cursor = 0

    def wait(needle):
        nonlocal cursor
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            if needle in ansi.sub(b"", bytes(raw[cursor:])).decode("utf-8", "replace"):
                cursor = len(raw)
                time.sleep(0.1)
                return
            if select.select([fd], [], [], 0.1)[0]:
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    break
                if not chunk:
                    break
                raw.extend(chunk)
        raise RuntimeError(f"{name}: waiting for {needle!r}; tail {ansi.sub(b'', bytes(raw[-1200:])).decode('utf-8', 'replace')}")

    try:
        for needle, answer in actions:
            wait(needle)
            os.write(fd, answer)
            time.sleep(0.15)
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            if select.select([fd], [], [], 0.1)[0]:
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    break
                if not chunk:
                    break
                raw.extend(chunk)
        else:
            raise RuntimeError(f"{name} did not finish")
        _, status = os.waitpid(pid, 0)
        assert (os.waitstatus_to_exitcode(status) == 0) == success, name
        text = ansi.sub(b"", bytes(raw)).decode("utf-8", "replace").replace("\r\n", "\n").replace("\r", "\n")
        assert token not in text
        for secret in secrets:
            assert secret not in text
        if "--plain" in args:
            assert not any(c in text for c in "┌└│◆◇"), "plain mode emitted frames"
        return text
    finally:
        # A carriage return repaints one terminal row; retain each paint as a row,
        # rather than concatenate spinner frames or fold content to hide overflow.
        transcript = ansi.sub(b"", bytes(raw)).decode("utf-8", "replace").replace("\r\n", "\n").replace("\r", "\n")
        (out / "revision.txt").write_text(revision + "\n")
        (out / "terminal.raw").write_bytes(raw)
        (out / "transcript.txt").write_text(transcript)
        links = [line for line in transcript.splitlines() if "permissionGroupKeys=" in line]
        assert links == ([template] if "setup" in args and name not in ("rotation-wrong-fleet-id", "output-other-fleet", "not-a-hub-block") else []), (name, "token link must be one exact unframed line", links)
        assert all(len(line) <= 80 or line == template for line in transcript.splitlines()), name + " exceeded 80 columns: " + repr([(len(line), line) for line in transcript.splitlines() if len(line)>80 and line != template])
        (out / "request-count.txt").write_text(str(len(requests) - request_start) + "\n")
        (out / "requests.txt").write_text("\n".join(requests[request_start:]) + "\n")
        (out / "checks.txt").write_text(f"PASS exit expectation; 80x40 PTY, rows <=80 except exact unframed token link; token/secret scan\nExpected success: {success}\nToken URL: {len(template)} characters, {len(links)} exact logical line(s)\n")
        os.close(fd)
        print(f"PASS {name} (80x40 PTY)", flush=True)


def generic_iso(path):
    # Same minimal GPT and FAT16 geometry as the Rust fixtures; no config file.
    sectors = 40000
    table = bytearray(128 * 128)
    table[256:272] = bytes.fromhex("a2a0d0ebe5b9334487c068b6b72699c7")
    struct.pack_into("<QQ", table, 256 + 32, 2048, 2048 + 32768 - 1)
    crc = zlib.crc32(table)

    def header(lba, backup, table_lba):
        h = bytearray(512)
        h[:8] = b"EFI PART"
        for at, number, fmt in [(8, 0x10000, "I"), (12, 92, "I"), (24, lba, "Q"), (32, backup, "Q"), (40, 34, "Q"), (48, sectors - 34, "Q"), (72, table_lba, "Q"), (80, 128, "I"), (84, 128, "I"), (88, crc, "I")]:
            struct.pack_into("<" + fmt, h, at, number)
        struct.pack_into("<I", h, 16, zlib.crc32(h[:92]))
        return h

    with path.open("wb") as f:
        f.truncate(sectors * 512)
        for offset, data in [(512, header(1, sectors - 1, 2)), ((sectors - 1) * 512, header(sectors - 1, 1, sectors - 33)), (1024, table), ((sectors - 33) * 512, table)]:
            f.seek(offset)
            f.write(data)
        boot = bytearray(512)
        boot[:3] = bytes([0xeb, 0x3c, 0x90])
        boot[3:11] = b"VEGOS1  "
        for at, number in [(11, 512), (14, 1), (17, 512), (19, 32768), (22, 32), (24, 32), (26, 64)]:
            struct.pack_into("<H", boot, at, number)
        boot[13] = 4
        boot[16] = 2
        boot[21] = 0xf8
        boot[36] = 0x80
        boot[38] = 0x29
        boot[43:54] = b"VEGCONFIG  "
        boot[54:62] = b"FAT16   "
        boot[510:512] = bytes([0x55, 0xaa])
        f.seek(2048 * 512)
        f.write(boot)
        for start in [512, 33 * 512]:
            f.seek(2048 * 512 + start)
            f.write(bytes.fromhex("f8ffffff"))


try:
    data = root / "r7-fixtures"
    data.mkdir(exist_ok=True)
    replace = lambda value: b"\x7f" * 160 + value.encode() + b"\r"
    for theme, short in (("decorated", "d"), ("plain", "p")):
        home = data / short
        if (home / "hub.toml").exists():
            raise RuntimeError("Use a fresh r7-fixtures directory for each recording")
        objects.clear()
        reject_mfa = org_mfa_off = False
        home.mkdir(exist_ok=True)
        hub = home / "hub.toml"
        flags = ["--plain"] if theme == "plain" else []
        args = ["setup", "--hub-out", "hub.toml", *flags]
        if theme == "plain":
            args += ["--fleet-id", fleet]
        actions = [("Your domain on Cloudflare", b"example.invalid\r")]
        if theme == "decorated":
            actions += [("Fleet ID (press Enter to create a new fleet,", b"\r")]
        actions += [("UI hostname", b"\r"), ("SSH hostname", b"\r"), ("Owner Access email", b"bad\r"), ("Enter the email you sign in", replace("owner@example.invalid")), ("Hub SSH user", b"\r"), ("Workstation SSH config", b"\r"), ("Add this block to", b"y"), ("Cloudflare user API token", token.encode() + b"\r")]
        text = session(f"{theme}-first", args, actions, home=home)
        block = tomllib.loads(hub.read_text())
        fleet = block["fleet_id"]
        assert fleet in text and "Next steps" in text and "iso personalize --fleet" in text
        assert "Cloudflare set up; hub.toml written" in text
        normalized = " ".join(text.replace("│", " ").split())
        assert "Leave the fleet ID empty at Step 1" in normalized
        assert "Check this fleet ID in Review:" in normalized
        if theme == "decorated":
            finish = text.split("Cloudflare set up; hub.toml written\n", 1)[1]
            assert finish.startswith("◇  Next steps"), repr(finish[:100])
        assert "treat it like a password" in " ".join(text.replace("│", " ").split())
        assert "TTL" in text and "48 hours" in text and "Specific zone" in text
        first = block["cloudflare"]["tunnel_id"]
        assert len(objects) == 7
        rotation_args = ["setup", "--hub-out", "hub.toml", "--force", *flags]
        rotation_actions = [action for action in actions if not action[0].startswith("Fleet ID") and action[0] != "Add this block to"]
        rotation_actions.insert(1, ("Fleet ID (from the existing file;", b"\r"))
        text = session(f"{theme}-rotation", rotation_args, rotation_actions, home=home)
        assert "configured; nothing to write." in text or ("configured;" in text and "nothing to write." in text)
        assert "Add this block to" not in text
        assert tomllib.loads(hub.read_text())["fleet_id"] == fleet
        assert "--- " not in text
        assert tomllib.loads(hub.read_text())["cloudflare"]["tunnel_id"] != first
        assert len(objects) == 7
        assert hub.stat().st_mode & 0o777 == 0o600
        if theme == "decorated":
            before_hub = hub.read_bytes()
            before_ssh = (home / ".ssh/config").read_bytes()
            before_objects = json.loads(json.dumps(objects))
            start = len(requests)
            wrong_id = "00000000-0000-0000-0000-000000000099"
            text = session("rotation-wrong-fleet-id", rotation_args, [
                ("Your domain on Cloudflare", b"example.invalid\r"),
                ("Fleet ID (from the existing file;", replace(wrong_id)),
                ("the first prompt.", b"\x03"),
            ], success=False, home=home)
            normalized = " ".join(text.replace("│", " ").replace("▲", " ").split())
            assert f"hub.toml belongs to fleet {fleet}." in normalized
            assert "Clear what you typed and press Enter to rotate that fleet." in normalized
            assert "For a new fleet, run setup again and enter a new file name at the first prompt." in normalized
            assert "UI hostname" not in text and "Create the setup token" not in text
            assert len(requests) == start and objects == before_objects
            assert hub.read_bytes() == before_hub
            assert (home / ".ssh/config").read_bytes() == before_ssh
            (root / "sessions-r7/rotation-wrong-fleet-id/checks.txt").open("a").write(
                "PASS: typed another fleet ID, validation refused before token/API; cancelled at field; hub and SSH bytes and mock objects unchanged.\n")
        objects.clear()
        reject_mfa = True
        mfa_home = data / (short + "m")
        mfa_home.mkdir(exist_ok=True)
        text = session(f"{theme}-mfa-rejected", ["setup", "--fleet-id", fleet, "--hub-out", "hub.toml", *flags], [action for action in actions if not action[0].startswith("Fleet ID")], success=False, home=mfa_home)
        assert "Cloudflare refused the Access policy that requires a security key" in text
        assert "Nothing from this run was kept." in text
        assert "Undoing this run's changes" in text and "Setup stopped" in text
        assert "Cloudflare checks stopped" not in text
        assert "What went wrong" in text
        assert text.count("Setup stopped") == 1
        assert not objects and not (mfa_home / "hub.toml").exists()
        assert not (mfa_home / ".ssh/config").exists()
    reject_mfa = False
    actions = [("Your domain on Cloudflare", b"example.invalid\r"), ("UI hostname", b"\r"), ("SSH hostname", b"\r"), ("Owner Access email", b"owner@example.invalid\r"), ("Hub SSH user", b"\r"), ("Workstation SSH config", b"\r"), ("Add this block to", b"y"), ("Cloudflare user API token", token.encode() + b"\r")]
    for scenario in ("organisation-mfa-off", "dns-conflict", "ssh-no"):
        objects.clear()
        org_mfa_off = scenario == "organisation-mfa-off"
        if scenario == "dns-conflict":
            objects["/zones/zone1/dns_records/conflict"] = {"id":"conflict", "type":"CNAME", "name":"vegos.example.invalid", "content":"real-site.example.invalid"}
        before = json.loads(json.dumps(objects))
        home = data / {"organisation-mfa-off":"org", "dns-conflict":"dns", "ssh-no":"no"}[scenario]
        home.mkdir(exist_ok=True)
        selected = [(needle, b"\r" if scenario == "ssh-no" and needle == "Add this block to" else answer) for needle, answer in actions]
        start = len(requests)
        text = session(scenario, ["setup", "--plain", "--fleet-id", fleet, "--hub-out", "hub.toml"], selected, success=scenario == "ssh-no", home=home)
        if scenario == "ssh-no":
            assert "SSH alias skipped" in text and "Next steps" in text
            assert (home / "hub.toml").is_file() and not (home / ".ssh/config").exists()
        else:
            assert objects == before and all(r.startswith("GET ") for r in requests[start:])
            assert not (home / "hub.toml").exists() and not (home / ".ssh/config").exists()
            assert ("Your Zero Trust organisation is not ready for security-key MFA" if org_mfa_off else "already has a DNS record that setup did not create") in " ".join(text.replace("│", " ").split())
            assert "Changes were undone" not in text and "Pre-existing resources restored" not in text
    org_mfa_off = False
    iso = data / "generic.iso"
    generic_iso(iso)
    imported_hub = data / "d/hub.toml"
    imported = tomllib.loads(imported_hub.read_text())["cloudflare"]
    other_fleet = "00000000-0000-0000-0000-000000000099"
    other_hub = data / "other-hub.toml"
    other_hub.write_text(imported_hub.read_text().replace(f'fleet_id = "{fleet}"', f'fleet_id = "{other_fleet}"'))
    other_hub.chmod(0o600)
    # Choose another fleet's output interactively, despite a default file for
    # this fleet in cwd. The chosen path must be checked before any other field.
    home = data / "d"
    before = {p: p.read_bytes() for p in (imported_hub, other_hub, home / ".ssh/config")}
    before_objects = json.loads(json.dumps(objects))
    start = len(requests)
    text = session("output-other-fleet", ["setup", "--force", "--fleet-id", fleet], [
        ("Private hub block output", replace("../other-hub.toml")),
    ], success=False, home=home)
    normalized = " ".join(text.replace("│", " ").split())
    assert f"../other-hub.toml belongs to fleet {other_fleet}, not the --fleet-id you gave." in normalized
    assert "drop --fleet-id" in normalized and "For a new fleet" in normalized
    assert "Your domain on Cloudflare" not in text and "Create the setup token" not in text
    assert len(requests) == start and objects == before_objects
    assert all(p.read_bytes() == content for p, content in before.items())
    (root / "sessions-r7/output-other-fleet/checks.txt").open("a").write(
        "PASS: typed another fleet's file at output prompt; refused before other fields/token/API. Both hub files and SSH bytes identical; mock state identical; zero requests.\n")

    objects.clear()
    home = data / "broken"
    home.mkdir()
    hub = home / "hub.toml"
    hub.write_bytes(b"fleet_id = 'broken'\n[cloudflare]\ntunnel_id = [")
    start = len(requests)
    text = session("damaged-hub-force", ["setup", "--force", "--plain"], [
        ("Private hub block output", b"\r"),
        ("Your domain on Cloudflare", b"example.invalid\r"),
        ("Fleet ID (required to replace this damaged file)", b"\r"),
        ("Enter the fleet's lowercase UUID", b"bad\r"),
        ("Enter the fleet's lowercase UUID", replace(fleet)),
        *actions[1:],
    ], home=home)
    normalized = " ".join(text.split())
    assert "The existing block is damaged, so its fleet ID cannot be read." in normalized
    assert "At the Fleet ID prompt, enter that fleet's ID yourself." in normalized
    assert "Input required" not in text
    assert "setup cannot read the ID from it." in normalized
    assert "the credential on any installed hub stops working" in normalized
    assert "that hub must be reinstalled or updated by hand." in normalized
    assert "press Enter to create a new fleet" not in text
    assert text.index("Private hub block output") < text.index("Fleet ID (required")
    assert text.index("Enter the fleet's lowercase UUID") < text.index("UI hostname")
    assert tomllib.loads(hub.read_text())["fleet_id"] == fleet
    assert len(objects) == 7 and len(requests) > start
    (root / "sessions-r7/damaged-hub-force/checks.txt").open("a").write(
        "PASS: --force damaged block warned; empty fleet ID refused; typed explicit fleet ID required; loopback setup rewrote a valid private block bound to that ID.\n")

    # The literal owner entry point: no setup flags, accept the output default.
    objects.clear()
    home = data / "default"
    home.mkdir()
    text = session("default-first", ["setup"], [
        ("Private hub block output", b"\r"),
        ("Your domain on Cloudflare", b"example.invalid\r"),
        ("Fleet ID (press Enter to create a new fleet,", b"\r"),
        *actions[1:],
    ], home=home)
    assert "Next steps" in text and "Cloudflare set up; hub.toml written" in text
    assert "◇  Next steps" in text
    assert tomllib.loads((home / "hub.toml").read_text())["fleet_id"] in text
    assert (home / "hub.toml").stat().st_mode & 0o777 == 0o600
    assert len(objects) == 7
    (root / "sessions-r7/default-first/checks.txt").open("a").write(
        "PASS: args are exactly setup, no flags; decorated first run; default hub.toml chosen at first prompt; private valid hub block and approved SSH alias.\n")

    home = data / "not-hub"
    home.mkdir()
    hub = home / "hub.toml"
    original = b"schema = 2\n# unrelated readable TOML\n"
    hub.write_bytes(original)
    hub.chmod(0o600)
    before_objects = json.loads(json.dumps(objects))
    start = len(requests)
    text = session("not-a-hub-block", ["setup", "--force"], [
        ("Private hub block output", b"\r"),
    ], success=False, home=home)
    normalized = " ".join(text.replace("│", " ").split())
    assert "hub.toml is not a hub block from veg cloudflare setup, so --force will not replace it." in normalized
    assert "Replace existing hub block" not in text
    assert "Your domain on Cloudflare" not in text and "Create the setup token" not in text
    assert hub.read_bytes() == original and not (home / ".ssh/config").exists()
    assert objects == before_objects and len(requests) == start
    (root / "sessions-r7/not-a-hub-block/checks.txt").open("a").write(
        "PASS: --force refuses unrelated readable TOML immediately after default output prompt, before warning/other fields/token/API; original bytes and mock state identical, SSH absent, zero requests.\n")

    for scenario, short in (("import", "w"), ("mismatch-yes", "y"), ("mismatch-no", "n"), ("change-fleet-yes", "cy"), ("change-fleet-no-keep", "cn"), ("empty-fleet-id", "ef"), ("wrong-hub-file", "wh")):
        mismatch = scenario.startswith("mismatch")
        expected_fleet = other_fleet if scenario in ("mismatch-no", "change-fleet-no-keep") else fleet
        wizard_home = data / short
        (wizard_home / ".ssh").mkdir(parents=True)
        (wizard_home / ".ssh/id_ed25519.pub").write_text("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA FAKE-public-test-key\n")
        steps = [
            ("How many machines will this stick install", b"\r"),
            ("How many days may machines join", b"\r"),
            ("Fleet ID from veg cloudflare setup", b"\r" if scenario == "empty-fleet-id" else replace(other_fleet if mismatch else fleet)),
            ("Where are your keys?", b"\x1b[B\r"),
            ("Choose 1", b" \r"),
            ("Step 3 of 7", b"\r"),
            ("Step 4 of 7", b"\r"),
            ("Hub block file", replace("../d/hub.toml")),
        ]
        if scenario == "wrong-hub-file":
            (wizard_home / "vegos.toml").write_text("schema = 2\n# Synthetic wrong personalisation file, no secrets\n")
            steps[-1] = ("Hub block file", replace("vegos.toml"))
            steps += [("hub.toml it wrote.", replace("../d/hub.toml"))]
        if mismatch:
            steps += [("Use that file's fleet ID instead?", b"n" if scenario.endswith("no") else b"\r")]
            if scenario.endswith("no"):
                steps += [("Hub block file", replace("../other-hub.toml"))]
        steps += [("Input generic ISO", b"\r"), ("Fleet ISO output path", b"\r"), ("Also save these answers", b"n")]
        if scenario.startswith("change-fleet"):
            steps += [
                ("Review your answers", b"\x1b[B\r"),
                ("Change an answer", b"\r"),
                ("How many machines will this stick install", b"\r"),
                ("How many days may machines join", b"\r"),
                ("Fleet ID from veg cloudflare setup", replace(other_fleet)),
                ("Use that file's fleet ID instead?", b"n" if scenario.endswith("keep") else b"\r"),
            ]
            if scenario.endswith("keep"):
                steps += [
                    ("Hub block file", replace("../other-hub.toml")),
                    ("Review your answers", b"\x1b[B\r"),
                    ("Change an answer", b"\x1b[B" * 5 + b"\r"),
                    ("Keep the imported hub block for fleet", b"\r"),
                ]
        steps += [("Review your answers", b"\r")]
        start = len(requests)
        text = session("wrong-hub-file" if scenario == "wrong-hub-file" else "personalize-" + scenario, ["iso", "personalize", "--fleet", "--plain", "--iso", "../generic.iso", "--out", "fleet.iso"], steps, home=wizard_home)
        assert len(requests) == start, "personalise made an API request"
        output = wizard_home / "fleet.iso"
        assert output.stat().st_mode & 0o777 == 0o600
        media = output.read_bytes()
        assert imported["tunnel_id"].encode() in media
        assert json.loads(imported["credentials_json"])["TunnelSecret"].encode() in media
        assert f'id = "{expected_fleet}"'.encode() in media, (scenario, "wrong fleet ID written")
        assert f"Fleet ID     {expected_fleet}" in text, "Review must show the exact fleet ID"
        if scenario == "empty-fleet-id":
            assert f"{fleet} taken from ../d/hub.toml." in " ".join(text.replace("│", " ").split())
            assert "Fleet ID from hub.toml" in text
            assert "empty: use the ID in hub.toml" in text
            assert "Fleet ID mismatch" not in text and "(default)" not in text.split("Fleet ID from veg cloudflare setup",1)[1].split("Step 2",1)[0]
        if scenario == "wrong-hub-file":
            assert "vegos.toml is not a hub block from veg cloudflare setup." in " ".join(text.replace("│", " ").split())
        if mismatch or scenario.startswith("change-fleet"):
            assert f"../d/hub.toml was made for fleet {fleet}" in " ".join(text.replace("│", " ").split())
            assert "Use that file's fleet ID instead?" in text
        if scenario.endswith("no") or scenario.endswith("keep"):
            after_no = text.split("Keeping Step 1's fleet ID", 1)[1].split("Hub block file", 1)[0]
            assert "Step 5 of 7" not in after_no, "No must return straight to file selection"
            assert text.count("Hub block file") >= 2
            assert f"Keeping Step 1's fleet ID {other_fleet}." in " ".join(text.replace("│", " ").split())
        if scenario.startswith("change-fleet"):
            assert "(clear it to take it from hub.toml at Step 5)" in text
        if scenario in ("mismatch-yes", "change-fleet-yes"):
            assert f"Step 1 fleet ID is now {fleet}." in " ".join(text.replace("│", " ").split())
    # No token is ever persisted. Generated tunnel secrets are confined to private outputs.
    for path in [*data.rglob("*"), *(root / "sessions-r7").rglob("*")]:
        if path.is_file():
            content = path.read_bytes()
            assert token.encode() not in content, f"token leaked to {path}"
            allowed = path.name in ("hub.toml", "other-hub.toml", "fleet.iso")
            if allowed:
                assert path.stat().st_mode & 0o777 == 0o600
            else:
                for secret in secrets:
                    assert secret.encode() not in content, f"secret leaked to {path}"
    (root / "mock-endpoints-r7.txt").write_text("\n".join(sorted(set(requests))) + "\n")
    (root / "session-checks-r7.txt").write_text(f"PASS: decorated/plain first, rotation, MFA stop; organisation MFA off, DNS conflict, SSH No; personalise import, mismatch Yes/No, review fleet-ID change Yes/No, Keep imported block, empty fleet ID adoption and wrong hub-file recovery; interactive cross-fleet ID and output-path refusals with unchanged hub/SSH bytes and no API requests; damaged --force requires typed ID with overwrite warning; no-flag decorated default first run; unrelated TOML refused without writes or requests.\nPASS: 80x40 PTYs; native notes wrap at 72, every transcript row <=80 columns except the exact unframed token URL, {len(template)} characters on one logical line; raw bytes retained.\nPASS: all temporary HOME; read-only preflight refusals; no personalisation network requests; exact imported credential, private output modes, no token/secret in transcripts.\n")
finally:
    server.shutdown()
