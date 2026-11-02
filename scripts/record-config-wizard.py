#!/usr/bin/env python3

raise SystemExit("Retired for decision 53: inline setup and single-use passkey bootstrap changed the prompts; record the current CLI manually.")
"""Record the real cliclack flow through a PTY, using only a loopback fixture.
Usage: python3 scripts/record-config-wizard.py TEST_BINARY GENERIC_ISO OUTPUT_DIR [hub|node|plain|env-plain|cancel|interrupt|quit-default|quit-save|derived]
Set NO_COLOR=1 for a recording that also asserts no SGR colour escapes.
The special entry point exists only in the Rust test binary, never in veg.
"""
import fcntl
import http.server
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import sys
import termios
import threading
import time

binary, iso, output = map(lambda s: Path(s).resolve(), sys.argv[1:4])
mode = sys.argv[4] if len(sys.argv) > 4 else "hub"
node = mode == "node"
quit_mode = mode in ("cancel", "quit-default", "quit-save")
save_initially = mode not in ("quit-default", "quit-save")
derived = mode == "derived"
plain_mode = mode in ("plain", "env-plain")
requests = []
output.mkdir(parents=True, exist_ok=True)
key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA FAKE-fixture-owner"


class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        assert self.path == "/fake-owner.keys", self.path
        requests.append(self.path)
        body = (key + "\n").encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


server = http.server.HTTPServer(("127.0.0.1", 0), Fixture)
threading.Thread(target=server.serve_forever, daemon=True).start()
credentials = output / "FAKE-hub.toml"
credentials.write_text("fleet_id = '00000000-0000-0000-0000-000000000020'\n[cloudflare]\ntunnel_id = '00000000-0000-0000-0000-000000000000'\ncredentials_json = '" + json.dumps({"AccountTag": "0" * 32, "TunnelID": "00000000-0000-0000-0000-000000000000", "TunnelSecret": "A" * 43 + "="}) + "'\nssh_hostname = 'ssh.example.com'\naccess_team = 'fake-team'\naccess_aud = '" + "0" * 64 + "'\n")
os.chmod(credentials, 0o600)
fixture_home = output / "home"
(fixture_home / ".ssh").mkdir(parents=True, exist_ok=True)
(fixture_home / ".ssh/id_ed25519.pub").write_text(key + "\n")
pid, fd = pty.fork()
if pid == 0:
    os.environ["TERM"] = "xterm-256color"
    os.chdir(output)
    if node:
        os.environ["HOME"] = str(fixture_home)
    if mode == "plain":
        os.environ["VEG_TEST_PLAIN_FLAG"] = "1"
    if mode == "env-plain":
        os.environ["VEG_PLAIN"] = "1"
    os.environ["VEG_TEST_GITHUB"] = f"http://127.0.0.1:{server.server_port}"
    os.execv(str(binary), [str(binary), "--exact", "iso::wizard::tests::recording_driver", "--ignored", "--nocapture"])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 28, 80, 0, 0))
raw = bytearray()
cursor = 0
ansi = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07]*(?:\x07|\x1b\\)")


def wait_for(needle, timeout=120):
    global cursor
    if plain_mode:
        needle = needle.replace("–", "-").replace("—", "-").replace("·", "-").replace("…", "...")
    if os.environ.get("VEG_RECORD_TRACE"):
        print(f"PTY waiting: {needle}", flush=True)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        plain = ansi.sub(b"", bytes(raw[cursor:])).decode("utf-8", "replace")
        if needle in plain:
            cursor = len(raw)
            time.sleep(0.08)
            return
        ready, _, _ = select.select([fd], [], [], 0.2)
        if ready:
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                break
            if not chunk:
                break
            raw.extend(chunk)
    raise RuntimeError(f"Timed out waiting for {needle!r}; tail: {ansi.sub(b'', bytes(raw[-1800:])).decode('utf-8', 'replace')}")


def send(needle, answer):
    wait_for(needle)
    os.write(fd, answer)
    time.sleep(0.12)


def replace(value):
    return b"\x7f" * 110 + value.encode() + b"\r"


try:
    send("Step 1 of 7", b"\x1b[B\r" if node else b"\r")
    wait_for("Machine hostname")
    os.write(fd, replace("Bad_Name")[:-1])
    time.sleep(0.25)
    while select.select([fd], [], [], 0.1)[0]:
        raw.extend(os.read(fd, 65536))
    assert b"Use lowercase DNS labels" not in raw, "validated before Enter"
    os.write(fd, b"\r")
    wait_for("Use lowercase DNS labels")
    os.write(fd, replace("veg-fixture-node" if node else "veg-fixture-hub"))
    if node:
        send("Where are your keys?", b"\x1b[B\r")
        send("Choose 1–8 owner keys", b" \r")
        send("Step 3 of 7", b"\x1b[B\r")
        send("Exact target disk serial", b"FAKE-SERIAL-NODE\r")
        send("Type ERASE to erase the disk with serial FAKE-SERIAL-NODE", b"\r")
        send("Step 3 of 7", b"\x1b[B\r")
        send("Exact target disk serial", b"FAKE-SERIAL-NODE\r")
        send("Type ERASE to erase the disk with serial FAKE-SERIAL-NODE", b"ERASE\r")
        send("Step 4 of 7", b"\r")
        send("Hub hostname or IP", b"192.0.2.1:443\r")
        send("Single-use pairing secret", b"FAKE-NODE-PAIRING-SECRET\r")
    else:
        send("Where are your keys?", b"\r")
        send("GitHub username", b"fake-owner\r")
        send("Choose 1–8 owner keys", b" \r")
        send("Step 3 of 7", b"\x1b[B\x1b[B\r")
        send("Target disk bus", b"\r")
        send("Smallest matching disk", b"\r")
        send("Largest matching disk", b"\r")
        send("Exact disk model", b"FAKE-INTERNAL-DISK\r")
        send("Type ERASE", b"\r")
        send("Step 3 of 7", b"\x1b[B\x1b[B\r")
        send("Target disk bus", b"\r")
        send("Smallest matching disk", b"\r")
        send("Largest matching disk", b"\r")
        send("Exact disk model", b"FAKE-INTERNAL-DISK\r")
        send("Type ERASE", b"ERASE\r")
        send("Step 4 of 7", b"\x1b[B\r")
        send("Wi-Fi network name", b"FAKE-NETWORK\r")
        send("Wi-Fi passphrase", b"FAKE-WIFI-PASSWORD\r")
        send("Confirm Wi-Fi passphrase", b"FAKE-WIFI-PASSWORD\r")
        send("Configure Cloudflare now?", b"y")
        send("Hub block file", replace(str(credentials)))
    send("Input generic ISO", replace(str(iso)))
    send("Personal ISO output path", b"\r" if derived else replace(str(output / "wizard-personal.iso")))
    send("Also save these answers", b"y" if save_initially else b"n")
    if save_initially:
        send("Save config path", replace(str(output / "vegos.toml")))
    send("Review your answers", b"\x1b[B\r")
    send("Which answer would you like to change?", b"\x1b[B\r")
    wait_for("Machine hostname")
    expected_hostname = "veg-fixture-node" if node else "veg-fixture-hub"
    assert f"{expected_hostname} (default)" in ansi.sub(b"", bytes(raw[-1500:])).decode(), "hostname default was reset"
    # Enter preserves the current hostname, rather than resetting to the role default.
    os.write(fd, b"\r")
    send("Review your answers", b"\x1b[B\r")
    send("Which answer would you like to change?", b"\x1b[B\r")
    send("Machine hostname", replace("veg-fixture-node-edited" if node else "veg-fixture-hub-edited"))
    if derived:
        send("Personal ISO output path", b"\r")
    send("Review your answers", b"\x1b[B\r")
    send("Which answer would you like to change?", b"\x1b[B" * 6 + b"\r")
    send("Input generic ISO", b"\r")
    send("Personal ISO output path", b"\r")
    send("Also save these answers", b"\r")
    if save_initially:
        send("Save config path", b"\r")
    send("Review your answers", b"\x1b[B\x1b[B\r" if quit_mode else b"\r")
    if mode in ("quit-default", "quit-save"):
        send("Also save these answers", b"\r" if mode == "quit-default" else b"y")
        if mode == "quit-save":
            send("Save config path", replace(str(output / "vegos.toml")))
        wait_for("Setup cancelled. No partial ISO was kept.")
    elif mode == "cancel":
        wait_for("Your answers are in")
    elif mode == "interrupt":
        wait_for("Writing the personal ISO and verifying it")
        os.write(fd, b"\x03")
        wait_for("Your answers are in")
    else:
        wait_for("Personal installer ready", 240)
    # Drain test runner's exit status too.
    while select.select([fd], [], [], 0.3)[0]:
        try:
            chunk = os.read(fd, 65536)
        except OSError:
            break
        if not chunk:
            break
        raw.extend(chunk)
    _, status = os.waitpid(pid, 0)
    assert os.waitstatus_to_exitcode(status) == (101 if mode == "interrupt" else 0), status
    plain = ansi.sub(b"", raw).decode("utf-8", "replace").replace("\r", "")
    for required in ["Step 1 of 7", "Step 2 of 7", "Step 3 of 7", "Step 4 of 7", "Step 5 of 7", "Step 6 of 7", "Step 7 of 7", "Use lowercase DNS labels", "SHA256:", "(hidden)"] + (["Setup cancelled. No partial ISO was kept."] if quit_mode or mode == "interrupt" else ["Personal installer ready"]) + ([] if node else ["will be erased"]):
        assert required in plain, required
    assert plain.count("Which answer would you like to change?") >= 1
    review = plain[plain.rfind("Step 7 of 7"):]
    review = review[:review.index("Review your answers")]
    assert all(len(line) <= 80 for line in review.splitlines()), "review exceeds 80 columns"
    assert "Ed25519 SHA256:kmYcvdi2GkPeWxB6XLjrZB8JHsy2Hm8luHMFp9GMvqk" in review
    assert "characters" in plain and "bytes" not in plain
    assert len(requests) == (0 if node else 1), requests
    final_hostname = "veg-fixture-node-edited" if node else "veg-fixture-hub-edited"
    if mode != "quit-default":
        assert f'hostname = "{final_hostname}"' in (output / "vegos.toml").read_text(), "changed answer was not saved"
    else:
        assert not (output / "vegos.toml").exists(), "Quit default saved secrets"
    assert "Create this personal installer?" not in plain
    assert "FAKE-fixture-owner" in review, "review lost the full comment"
    picker_rows = [line for line in plain.splitlines() if "> [" in line]
    assert picker_rows and all(len(line) <= 80 for line in picker_rows), picker_rows
    assert "Leave empty to choose another target." in plain
    if mode == "cancel":
        tail = plain[plain.rfind("Review your answers"):]
        assert "Also save these answers" not in tail and "Save config path" not in tail
    if mode == "interrupt":
        assert "Writing cancelled" in plain and "Writing failed" not in plain
    if derived:
        assert (output / "veg-fixture-hub-edited-personal.iso").is_file()
        assert not (output / "veg-fixture-hub-personal.iso").exists()
    if mode in ("quit-default", "quit-save"):
        assert "It holds the same secrets." in plain[plain.rfind("Review your answers"):]

    if quit_mode or mode == "interrupt":
        assert not (output / "wizard-personal.iso").exists()
        assert (output / "vegos.toml").is_file() == (mode != "quit-default")
        assert not list(output.glob(".tmp*"))
    else:
        assert "Next steps" in plain and "Boot veg-fixture-" in plain
        if not derived:
            assert (output / "wizard-personal.iso").is_file(), "Files reset the selected output path"
    assert "coming next" not in plain and "Type WIPE" not in plain
    if node:
        assert "id_ed25519.pub  SHA256:" in plain
        assert "Ed25519, comment FAKE-fixture-owner" in plain
        assert "FAKE-SERIAL-NODE" in plain
        assert "> [ ]" in plain and "> [x]" in plain
        assert "Public key files (space" not in plain
    if plain_mode:
        assert plain.count("Fetching public keys from GitHub") == 1
        assert plain.count("Writing the personal ISO and verifying it") == 1
        assert plain.count("Personal ISO written and verified") == 1
        if mode == "plain":
            assert "Recording CLI: veg iso personalize --plain" in plain
        assert not any(c in plain for c in "┌└│─╮╯◆◇▲◻◼●○▪"), "plain theme contains framing glyphs"
    lines = plain.splitlines()
    assert "│   (default)" not in plain
    for previous, following in zip(lines, lines[1:]):
        if "(default)" in previous and following.startswith("└"):
            assert following.strip() == "└", "false live-validation error beside a default"
    assert "FAKE-WIFI-PASSWORD" not in plain
    assert "A" * 43 + "=" not in plain
    assert "FAKE-NODE-PAIRING-SECRET" not in plain
    if plain_mode or os.environ.get("NO_COLOR") is not None:
        assert not re.search(rb"\x1b\[[0-9;]*m", raw), "NO_COLOR still emitted SGR colours"
    print(f"Wizard recording PASS: {output}")
finally:
    (output / "wizard.raw.ansi").write_bytes(raw)
    (output / "wizard.txt").write_text(ansi.sub(b"", raw).decode("utf-8", "replace").replace("\r", ""))
    server.shutdown()
    os.close(fd)
