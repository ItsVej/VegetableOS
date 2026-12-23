//! The owner's half of `veg machine`: it asks the hub and the owner, and lets the PC do the rest.
use super::{USAGE, pc};
use crate::{
    download::{Release, gigabytes},
    iso::add::{invitation, settings},
    owner::{SshTransport, SystemSshTransport},
    workspace::{classify_ssh_error, default_ssh_config, hub_alias},
};
use std::{
    fs::File,
    io::{IsTerminal, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use veg_common::install_config::{Blank, Network, SMALL_ROOT_GIB, Storage, Target};

/// The PC runs this copy until its own is in place. Then the whole folder goes.
const FOLDER: &str = r#""$HOME/.veg-machine""#;
const COPY: &str = r#""$HOME/.veg-machine/veg""#;
const INSTALLER: &str = r#" --installer "$HOME/.veg-machine/veg".iso"#;
const PROGRAM: &str = "/usr/local/bin/vegetableos-machine";
const PLATFORM: &str = "x86_64-unknown-linux-musl";
/// Our own exit status, for a PC that cannot do this at all.
const UNSUITABLE: i32 = 12;

/// The PC, over one SSH connection, or this computer itself.
struct Pc {
    name: Option<String>,
    connection: tempfile::TempDir,
}
impl Pc {
    fn new(name: Option<&str>) -> Result<Self, String> {
        // It becomes an argument of ssh and part of a remote command.
        let plain = |c: char| c.is_ascii_alphanumeric() || "-_.@".contains(c);
        if name.is_some_and(|name| {
            name.is_empty() || name.starts_with('-') || !name.chars().all(plain)
        }) {
            return Err("Use the name that you type after ssh to reach that PC.".into());
        }
        if name.is_none() && !cfg!(target_os = "linux") {
            return Err("Say which PC: veg machine add <its ssh name>".into());
        }
        Ok(Self {
            name: name.map(Into::into),
            connection: tempfile::Builder::new()
                .prefix("veg")
                .tempdir()
                .map_err(|e| e.to_string())?,
        })
    }
    fn called(&self) -> &str {
        self.name.as_deref().unwrap_or("this computer")
    }
    fn ssh(&self) -> Command {
        let mut path = std::ffi::OsString::from("ControlPath=");
        path.push(self.connection.path().join("ssh"));
        let mut ssh = Command::new("ssh");
        ssh.args(["-o", "ForwardAgent=no", "-o", "ConnectTimeout=10"]);
        ssh.arg("-o").arg(path);
        ssh
    }
    /// A small script without quotes of its own, because the login shell there can be any.
    fn command(&self, script: &str, terminal: bool) -> Command {
        let Some(name) = &self.name else {
            let mut shell = Command::new("sh");
            shell.args(["-c", script]);
            return shell;
        };
        debug_assert!(!script.contains(['\'', '\\']));
        let mut ssh = self.ssh();
        ssh.args(["-o", "ControlMaster=auto", "-o", "ControlPersist=60"]);
        if terminal && std::io::stdin().is_terminal() {
            ssh.arg("-t");
        }
        ssh.args(["--", name, &format!("sh -c '{script}'")]);
        ssh
    }
    fn run(&self, script: &str, input: Option<Stdio>, terminal: bool) -> Result<i32, String> {
        let mut command = self.command(script, terminal);
        // Otherwise ssh takes what the owner types for the next question.
        if !terminal {
            command.stdin(input.unwrap_or_else(Stdio::null));
        }
        let status = command
            .status()
            .map_err(|e| format!("cannot run ssh: {e}"))?;
        if self.name.is_some() && status.code() == Some(255) {
            return Err(format!(
                "{} does not answer. Wake it and run the same command.",
                self.called()
            ));
        }
        // The PC has said what is wrong.
        status.code().ok_or_else(|| "interrupted".into())
    }
    /// `veg machine here …`, which knows this PC by the name that the owner uses.
    fn here(&self, program: &str, words: &str) -> String {
        let name = self.name.as_ref().map(|name| format!(" --as {name}"));
        format!("{program} machine here {words}{}", name.unwrap_or_default())
    }
}
impl Drop for Pc {
    fn drop(&mut self) {
        if let Some(name) = &self.name {
            let _ = self.ssh().args(["-O", "exit", "--", name]).output();
        }
    }
}
/// The rest of a script as root. Someone who is root may not have sudo.
fn root(command: &str) -> String {
    format!(r#"s=sudo; [ "$(id -u)" != 0 ] || s=; $s {command}"#)
}
struct Hub {
    config: PathBuf,
    alias: String,
    address: Ipv4Addr,
}
impl Hub {
    fn find(transport: &impl SshTransport) -> Result<Self, String> {
        let none = "This computer has no connection to your hub. Run this on the computer where you set up the hub.";
        let config = default_ssh_config(None)?;
        let text = std::fs::read_to_string(&config).map_err(|_| none)?;
        let alias = hub_alias(&text).map_err(|_| none)?.to_owned();
        transport.preflight(&config, &alias)?;
        let output = transport.execute(&config, &alias, &["ip -4 -j route get 1.1.1.1"], None)?;
        if !output.status.success() {
            return Err(classify_ssh_error(
                output.status,
                &output.stderr,
                "find your hub's address",
            ));
        }
        let address = address(&output.stdout).ok_or("Your hub has no network address.")?;
        Ok(Self {
            config,
            alias,
            address,
        })
    }
}
fn address(route: &[u8]) -> Option<Ipv4Addr> {
    let route: serde_json::Value = serde_json::from_slice(route).ok()?;
    route[0]["prefsrc"].as_str()?.parse().ok()
}

/// This program, if it runs on any Linux PC. Otherwise the signed one from the release.
fn program(pc: &Pc) -> Result<File, String> {
    let open = |path: &Path| File::open(path).map_err(|e| e.to_string());
    if pc.name.is_none() || cfg!(all(target_arch = "x86_64", target_env = "musl")) {
        return open(&std::env::current_exe().map_err(|e| e.to_string())?);
    }
    let release = Release::latest()?;
    let program = release
        .program(PLATFORM)
        .ok_or("This release has no veg for a Linux PC.")?;
    let file = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    release.fetch(program, file.path())?;
    open(file.path())
}

/// The exit status. If it is not zero, the PC has already said why.
pub(super) fn add(args: &[&str]) -> Result<i32, String> {
    let (mut name, mut memory, mut args) = (None, String::new(), args.iter());
    while let Some(arg) = args.next() {
        match *arg {
            "--memory" if memory.is_empty() => {
                let size: u64 = args.next().and_then(|n| n.parse().ok()).ok_or(USAGE)?;
                memory = format!(" --memory {size}");
            }
            arg if !arg.starts_with('-') && name.is_none() => name = Some(arg),
            _ => return Err(USAGE.into()),
        }
    }
    let source = match std::env::var("VEG_RELEASE_SOURCE") {
        // The PC cannot reach a folder on this computer, so it gets the installer from here.
        Ok(_) if Release::latest()?.here().is_some() => String::new(),
        Ok(source)
            if source
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/:.-_~%".contains(c)) =>
        {
            format!(" --source {source}")
        }
        Ok(_) => return Err("VEG_RELEASE_SOURCE has characters that veg cannot pass on.".into()),
        Err(_) => String::new(),
    };
    let pc = Pc::new(name)?;
    let hub = Hub::find(&SystemSshTransport)?;
    let sent = pc.run(
        &format!(
            r#"[ "$(uname -sm)" = "Linux x86_64" ] || exit {UNSUITABLE}; umask 077; mkdir -p "$HOME/.veg-machine" && cat >{COPY}.new && chmod 700 {COPY}.new && mv {COPY}.new {COPY}"#
        ),
        Some(program(&pc)?.into()),
        false,
    )?;
    match sent {
        0 => {}
        UNSUITABLE => {
            return Err(format!(
                "veg can use a PC with Linux and an Intel or AMD processor. {} is something else. Nothing was changed.",
                pc.called()
            ));
        }
        _ => {
            return Err(format!(
                "Cannot copy veg to {}. Nothing was changed.",
                pc.called()
            ));
        }
    }
    let result = join(&pc, &hub, &memory, &source);
    let _ = pc.run(&format!("rm -rf {FOLDER}"), None, false);
    let code = result?;
    if code != 0 {
        return Ok(code);
    }
    println!();
    pc.run(&pc.here(PROGRAM, "follow"), None, true)
}
/// Look, ask, invite and set up. Until the owner agrees, nothing changes anywhere.
fn join(pc: &Pc, hub: &Hub, memory: &str, source: &str) -> Result<i32, String> {
    let options = format!("--hub {}{memory}{source}", hub.address);
    let code = pc.run(&pc.here(COPY, &format!("check {options}")), None, false)?;
    let (mut settings_file, mut after) = (String::new(), "");
    match code {
        pc::UNCHANGED => return Ok(0),
        pc::CHANGED => {}
        pc::RESTARTS => {
            if !agreed()? {
                println!("Nothing was changed.");
                return Ok(1);
            }
        }
        pc::READY => {
            if !agreed()? {
                println!("Nothing was changed.");
                return Ok(1);
            }
            let release = Release::latest().map_err(|e| format!("{e}\nNothing was changed."))?;
            let mut installer = "";
            if let Some(iso) = release.given()? {
                send(pc, &iso, release.manifest.iso.size)?;
                installer = INSTALLER;
            }
            println!(
                "Asking your hub to let it in. Canopy goes away for a moment; workspaces keep running."
            );
            let stick = invitation(&SystemSshTransport, &hub.config, &hub.alias).map_err(|e| {
                format!("{e}\nNothing was changed. If Canopy has an update for your hub, install it first.")
            })?;
            let small = Storage {
                version: 1,
                root_gib: SMALL_ROOT_GIB,
            };
            let text = settings(
                stick,
                Target::Blank(Blank::Blank),
                Network::default(),
                Some(small),
            )?;
            // Through a file, because sudo may want the terminal for a password.
            let mut child = pc
                .command(&format!("umask 077; cat >{COPY}.toml"), false)
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            let written = child
                .stdin
                .take()
                .map(|mut input| input.write_all(text.as_bytes()));
            if !child.wait().is_ok_and(|s| s.success()) || !matches!(written, Some(Ok(()))) {
                return Err(format!("Cannot send the settings to {}.", pc.called()));
            }
            settings_file = format!(" --settings {COPY}.toml{installer}");
            after = r#"; code=$?; rm -f "$HOME/.veg-machine/veg.toml"; exit $code"#;
        }
        code => return Ok(code),
    }
    let setup = pc.here(COPY, &format!("setup {options}{settings_file}"));
    pc.run(&format!("{}{after}", root(&setup)), None, true)
}
fn keep_whole(size: u64) -> String {
    format!(
        r#"trap "" INT HUP TERM; umask 077; cat >{COPY}.iso; [ "$(stat -c %s {COPY}.iso)" = {size} ] || {{ rm -rf {FOLDER}; exit 1; }}"#
    )
}
/// Copy the installer to the PC, which then needs no download. The PC removes an incomplete copy
/// itself, because this command may be gone by then.
fn send(pc: &Pc, iso: &Path, size: u64) -> Result<(), String> {
    use std::io::Read;
    let failed = || {
        format!(
            "Cannot copy the installer to {}. Check the connection, and that your home folder there has {} of free space. Then run the same command.",
            pc.called(),
            gigabytes(size)
        )
    };
    let mut file = File::open(iso).map_err(|e| e.to_string())?;
    let mut child = pc
        .command(&keep_whole(size), false)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut there = child.stdin.take().ok_or("no connection")?;
    let (mut block, mut done, line) = (vec![0; 1 << 20], 0, std::io::stdout().is_terminal());
    let mut shown = std::time::Instant::now();
    let what = format!("Copying VegetableOS to {}", pc.called());
    if !line {
        println!("{what}: {}", gigabytes(size));
    }
    loop {
        let n = file.read(&mut block).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if there.write_all(&block[..n]).is_err() {
            break; // Its exit status says so too.
        }
        done += n as u64;
        if line && (done == size || shown.elapsed().as_millis() > 500) {
            shown = std::time::Instant::now();
            print!("\r{what}: {} of {}  ", gigabytes(done), gigabytes(size));
            let _ = std::io::stdout().flush();
        }
    }
    drop(there);
    if line {
        println!();
    }
    if child.wait().is_ok_and(|s| s.success()) && done == size {
        Ok(())
    } else {
        Err(failed())
    }
}
fn agreed() -> Result<bool, String> {
    let answer = ask("\nContinue? (Y/n) ")?;
    Ok(answer
        .as_deref()
        .is_some_and(|a| matches!(a.to_lowercase().as_str(), "" | "y" | "yes")))
}
/// The answer, or nothing when there is nobody to answer.
fn ask(question: &str) -> Result<Option<String>, String> {
    print!("{question}");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut answer = String::new();
    let read = std::io::stdin()
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    Ok((read > 0).then(|| answer.trim().to_owned()))
}

/// `status` and `remove` need nothing but the PC.
pub(super) fn later(verb: &str, name: Option<&str>) -> Result<i32, String> {
    let pc = Pc::new(name)?;
    let there = pc.run(
        &format!("[ -x {PROGRAM} ] || exit {UNSUITABLE}"),
        None,
        false,
    )?;
    if there == UNSUITABLE {
        return Err(format!("VegetableOS is not set up on {}.", pc.called()));
    }
    let command = pc.here(PROGRAM, verb);
    if verb == "status" {
        return pc.run(&command, None, false);
    }
    println!(
        "This erases VegetableOS on {} and every workspace on it. Push work you want to keep first.\nThe PC's own system and your files stay.",
        pc.called()
    );
    if ask("Type REMOVE to continue: ")?.as_deref() != Some("REMOVE") {
        return Err("Nothing was changed.".into());
    }
    let _ = pc.run(&format!("rm -rf {FOLDER}"), None, false); // Left there if the connection broke.
    pc.run(&root(&command), None, true)
}
#[cfg(test)]
mod tests;
