//! Guest terminals carried by the enrolled node's outbound TLS connection.
use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    pty,
    termios::{Winsize, tcsetwinsize},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{unix::ffi::OsStrExt, unix::process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use veg_common::{identity, validation};

const CHUNK: usize = 4096;
const INPUT_BUFFER: usize = 65536;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    session: String,
    name: String,
    windows: bool,
    start: bool,
    host_key: Option<String>,
    input: String,
    cols: u16,
    rows: u16,
}

impl Request {
    fn valid(&self) -> bool {
        veg_common::install_config::fleet::valid_hex(&self.session, 24)
            && crate::workspace::validate_name(&self.name).is_ok()
            && (1..=512).contains(&self.cols)
            && (1..=256).contains(&self.rows)
            && self.input.len() <= CHUNK * 2
            && identity::unhex(&self.input).is_ok()
    }
}

struct Terminal {
    master: File,
    child: Child,
    size: (u16, u16),
    input: Vec<u8>,
}

impl Terminal {
    fn spawn(mut command: Command, size: (u16, u16)) -> io::Result<Self> {
        let master = File::from(pty::openpt(
            pty::OpenptFlags::RDWR | pty::OpenptFlags::NOCTTY | pty::OpenptFlags::CLOEXEC,
        )?);
        pty::grantpt(&master)?;
        pty::unlockpt(&master)?;
        let path = pty::ptsname(&master, Vec::new())?;
        let slave = File::from(rustix::fs::open(
            Path::new(std::ffi::OsStr::from_bytes(path.as_bytes())),
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )?);
        tcsetwinsize(&master, winsize(size))?;
        fcntl_setfl(&master, fcntl_getfl(&master)? | OFlags::NONBLOCK)?;
        let child = command
            .process_group(0)
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave))
            .spawn()?;
        Ok(Self {
            master,
            child,
            size,
            input: Vec::new(),
        })
    }

    fn output(&mut self) -> io::Result<String> {
        let mut data = [0; CHUNK];
        match self.master.read(&mut data) {
            Ok(n) => Ok(identity::hex(&data[..n])),
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    || e.raw_os_error() == Some(rustix::io::Errno::IO.raw_os_error()) =>
            {
                Ok(String::new())
            }
            Err(e) => Err(e),
        }
    }

    fn update(&mut self, request: &Request) -> Result<(), &'static str> {
        let size = (request.cols, request.rows);
        if self.size != size {
            tcsetwinsize(&self.master, winsize(size)).map_err(|_| "terminal resize unavailable")?;
            if let Ok(pid) = i32::try_from(self.child.id())
                && let Some(pid) = rustix::process::Pid::from_raw(pid)
            {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::WINCH);
            }
            self.size = size;
        }
        let input = identity::unhex(&request.input)?;
        if self.input.len() + input.len() > INPUT_BUFFER {
            return Err("terminal input buffer exceeded");
        }
        self.input.extend_from_slice(&input);
        if !self.input.is_empty() {
            match self.master.write(&self.input) {
                Ok(written) => self.input.drain(..written).for_each(drop),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => (),
                Err(_) => return Err("terminal input unavailable"),
            }
        }
        Ok(())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn winsize((cols, rows): (u16, u16)) -> Winsize {
    Winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

struct Session {
    id: String,
    name: String,
    windows: bool,
    uuid: String,
    terminal: Terminal,
    last_checked: Instant,
}

pub(crate) fn instance(name: &str, windows: bool) -> Result<(Value, Option<String>), String> {
    crate::workspace::validate_name(name)?;
    crate::panic::allow_operations().map_err(|_| "frozen")?;
    running_instance(name, windows)
}

/// The caller must authorize operations and validate the name before checking the VM.
pub(crate) fn running_instance(
    name: &str,
    windows: bool,
) -> Result<(Value, Option<String>), String> {
    let (vm, address) = if windows {
        let address =
            crate::windows_workspace::reserved_address(name)?.ok_or("no workspace address")?;
        let vm = crate::incus::api("GET", &format!("/instances/{name}"), None, false)?
            .ok_or("workspace missing")?;
        crate::windows_workspace::validate(&vm, name, Some(&address))?;
        if vm["expanded_devices"]["eth0"]["ipv4.address"] != address {
            return Err("workspace network unavailable".into());
        }
        (vm, Some(address))
    } else {
        (crate::workspace::checked_instance(name)?, None)
    };
    if vm["status_code"] != 103 {
        return Err("workspace not running".into());
    }
    Ok((vm, address))
}

fn ubuntu(name: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/incus");
    crate::workspace::incus_environment(cmd.env_clear().env("TERM", "xterm-256color"));
    cmd.args([
        "exec",
        "--force-local",
        "--project",
        "default",
        &format!("ws-{name}"),
        "--mode=interactive",
        "--cwd=/workspace",
        "--",
        // Resolve the guest account's supplementary groups before running a shell.
        "/usr/sbin/runuser",
        "-u",
        "ubuntu",
        "--",
        "/bin/bash",
        "-l",
    ]);
    cmd
}

/// OpenSSH as `veg` with the node's browser key, ending at the destination so the
/// caller appends the remote command. `tty` requests the interactive terminal.
fn windows(
    vm: &Value,
    address: &str,
    key: &str,
    tty: bool,
) -> Result<(Command, tempfile::NamedTempFile), String> {
    let key = validation::public_key(key)
        .ok()
        .filter(|key| key.starts_with("ssh-ed25519 "))
        .ok_or("missing Windows host key")?;
    let ip: std::net::Ipv4Addr = address.parse().map_err(|_| "invalid workspace IPv4")?;
    let identity = crate::windows_context::shell_identity(vm)?;
    let mut hosts = tempfile::NamedTempFile::new_in(crate::workspace::runtime_directory()?)
        .map_err(|e| e.to_string())?;
    writeln!(hosts, "workspace {}", key.trim_end()).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("/usr/bin/ssh");
    cmd.env_clear()
        .env("TERM", "xterm-256color")
        .args([
            "-F",
            "/dev/null",
            if tty { "-tt" } else { "-T" },
            "-e",
            "none",
            "-a",
            "-x",
            "-oBatchMode=yes",
            "-oStrictHostKeyChecking=yes",
            "-oHostKeyAlias=workspace",
            "-oGlobalKnownHostsFile=/dev/null",
            "-oUpdateHostKeys=no",
            "-oCheckHostIP=no",
            "-oHostKeyAlgorithms=ssh-ed25519",
            "-oClearAllForwardings=yes",
            "-oIdentitiesOnly=yes",
            "-oConnectTimeout=5",
            "-oServerAliveInterval=10",
            "-oServerAliveCountMax=2",
        ])
        .arg(format!("-oUserKnownHostsFile={}", hosts.path().display()))
        .arg("-i")
        .arg(identity)
        .arg(format!("veg@{ip}"));
    Ok((cmd, hosts))
}

/// A non-interactive SSH session to a running Windows workspace, verified against
/// the host key the node pinned. The caller holds the workspace lock and keeps the
/// returned known-hosts file until OpenSSH exits.
pub(crate) fn windows_command(name: &str) -> Result<(Command, tempfile::NamedTempFile), String> {
    let (vm, address) = instance(name, true).map_err(|error| match reason(&error) {
        "stopped" => "workspace must be Running".to_owned(),
        "frozen" => "node panic active; passkey thaw required".to_owned(),
        _ => error,
    })?;
    let address = address.ok_or("no workspace address")?;
    let key = crate::windows_context::shell_host_key(&vm, None)
        .map_err(|_| "Windows SSH is not ready")?;
    windows(&vm, &address, &key, false)
}

// Keep the known-hosts file open until OpenSSH exits. It holds only the verified public key.
struct Active {
    session: Session,
    _hosts: Option<tempfile::NamedTempFile>,
}

impl Active {
    fn start(request: &Request) -> Result<Self, &'static str> {
        let _lock =
            crate::workspace::operation_lock_within(Duration::from_secs(2)).map_err(|_| "busy")?;
        let (vm, address) = instance(&request.name, request.windows).map_err(|e| reason(&e))?;
        let uuid = vm["config"]["volatile.uuid"]
            .as_str()
            .ok_or("unavailable")?
            .to_owned();
        let (command, hosts) = if let Some(address) = address {
            let key = crate::windows_context::shell_host_key(&vm, request.host_key.as_deref())
                .map_err(|_| "windows_ssh_setup")?;
            let (mut command, hosts) =
                windows(&vm, &address, &key, true).map_err(|_| "windows_ssh")?;
            command.args(["powershell.exe", "-NoLogo"]);
            (command, Some(hosts))
        } else {
            (ubuntu(&request.name), None)
        };
        let terminal =
            Terminal::spawn(command, (request.cols, request.rows)).map_err(|_| "unavailable")?;
        Ok(Self {
            session: Session {
                id: request.session.clone(),
                name: request.name.clone(),
                windows: request.windows,
                uuid,
                terminal,
                last_checked: Instant::now(),
            },
            _hosts: hosts,
        })
    }

    fn authorise(&mut self) -> Result<(), &'static str> {
        crate::panic::allow_operations().map_err(|_| "frozen")?;
        let session = &mut self.session;
        if session.last_checked.elapsed() >= Duration::from_secs(1) {
            let (vm, _) = instance(&session.name, session.windows).map_err(|e| reason(&e))?;
            if vm["config"]["volatile.uuid"] != session.uuid {
                return Err("unavailable");
            }
            session.last_checked = Instant::now();
        }
        Ok(())
    }

    fn report(&mut self) -> Value {
        if let Err(error) = self.authorise() {
            return closed(&self.session.id, error);
        }
        let term = &mut self.session.terminal;
        let Ok(output) = term.output() else {
            return closed(&self.session.id, "unavailable");
        };
        if output.is_empty() {
            match term.child.try_wait() {
                Ok(Some(status)) => {
                    let reason = if status.code() == Some(255) && self.session.windows {
                        "windows_ssh"
                    } else {
                        ""
                    };
                    return closed(&self.session.id, reason);
                }
                Err(_) => return closed(&self.session.id, "unavailable"),
                Ok(None) => (),
            }
        }
        json!({"session": self.session.id, "state": "open", "output": output})
    }
}

fn reason(error: &str) -> &'static str {
    match error {
        "frozen" => "frozen",
        "workspace not running" => "stopped",
        _ => "unavailable",
    }
}

fn closed(id: &str, reason: &str) -> Value {
    json!({"session":id,"state":"closed","reason":reason})
}

pub(crate) fn serve() {
    let mut active: Option<Active> = None;
    let mut pending = None;
    loop {
        let report = pending
            .take()
            .unwrap_or_else(|| active.as_mut().map_or_else(|| json!({}), Active::report));
        if report["state"] == "closed" {
            active = None;
        }
        let response = crate::telemetry::send("shell", &report);
        let request = response
            .ok()
            .and_then(|value| serde_json::from_value::<Request>(value).ok())
            .filter(Request::valid);
        match request {
            Some(request) => {
                if let Some(current) = active
                    .as_mut()
                    .filter(|active| active.session.id == request.session)
                {
                    if current.session.name != request.name
                        || current.session.windows != request.windows
                        || current.authorise().is_err()
                        || current.session.terminal.update(&request).is_err()
                    {
                        pending = Some(closed(&request.session, "unavailable"));
                        active = None;
                    }
                } else {
                    active = None;
                    if request.start {
                        match Active::start(&request) {
                            Ok(new) => active = Some(new),
                            Err(reason) => pending = Some(closed(&request.session, reason)),
                        }
                    } else {
                        pending = Some(closed(&request.session, "unavailable"));
                    }
                }
            }
            None => active = None,
        }
        std::thread::sleep(if active.is_some() || pending.is_some() {
            Duration::from_millis(120)
        } else {
            Duration::from_secs(2)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_preserves_interactive_bytes() {
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "stty -echo; IFS= read -r value; printf 'received:%s' \"$value\"",
        ]);
        let mut terminal = Terminal::spawn(command, (80, 24)).unwrap();
        let request = Request {
            session: "ab".repeat(24),
            name: "demo".into(),
            windows: false,
            start: true,
            host_key: None,
            input: identity::hex(b"hello\n"),
            cols: 80,
            rows: 24,
        };
        assert!(request.valid());
        terminal.update(&request).unwrap();
        let mut got = String::new();
        for _ in 0..100 {
            got.push_str(&terminal.output().unwrap());
            if got.contains(&identity::hex(b"received:hello")) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("terminal did not return its guest output: {got}");
    }
}
