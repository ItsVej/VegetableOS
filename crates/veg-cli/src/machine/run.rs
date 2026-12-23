//! The service on the PC. It installs VegetableOS once, then keeps its virtual machine running.
//! Each step can be cut off at any moment: the next start continues or repeats it.
use super::{Machine, RUNTIME, State};
use crate::{download::Release, fat, iso};
use base64::Engine;
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use veg_common::media::{locate, read_config};
use zeroize::Zeroizing;

/// The machine stops writing while the PC has less space than this, and continues above the second.
const FULL: u64 = 5 << 30;
const ROOM: u64 = 8 << 30;
/// SSH to the machine, from this PC only. The recovery commands need a way in.
const SSH_PORT: u16 = 4722;
/// How long the machine gets to stop its workspaces. The unit allows a little more.
const STOPPING: Duration = Duration::from_secs(150);

pub(super) fn run() -> Result<(), String> {
    iso::install_interrupt_handler()?;
    let machine = Machine::read()?;
    let result = steps(&machine);
    if iso::check_interrupted().is_err() {
        return Ok(());
    }
    if let Err(Stop::Owner(reason)) = &result {
        State::Failed(reason.clone()).write()?;
        eprintln!("veg: {reason}");
        std::process::exit(2); // The unit does not restart after this one.
    }
    if let Err(Stop::Again(reason)) = &result {
        State::Retrying(reason.clone()).write()?;
        return Err(reason.clone());
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
enum Stop {
    /// Trying again may help.
    Again(String),
    /// Only the owner can help.
    Owner(String),
}
impl From<String> for Stop {
    fn from(reason: String) -> Self {
        Self::Again(reason)
    }
}
fn steps(machine: &Machine) -> Result<(), Stop> {
    if !fenced() {
        return Err(Stop::Again(
            "the rules that keep the virtual machine away from this PC are gone".into(),
        ));
    }
    if !machine.file("disk.raw").exists() {
        download(machine)?;
        install(machine)?;
    }
    guard(machine)
}
/// This program runs as the same user as the virtual machine. While the fence stands, it cannot
/// reach this PC either.
fn fenced() -> bool {
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) else {
        return false;
    };
    listener.local_addr().is_ok_and(|address| {
        TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_err()
    })
}

/// Leave the checked installer behind as `installer.iso`.
fn download(machine: &Machine) -> Result<(), String> {
    let iso = machine.file("installer.iso");
    if iso.exists() {
        return Ok(());
    }
    let mut shown = Instant::now();
    let release = Release::latest()?;
    let size = release.manifest.iso.size;
    State::Downloading { done: 0, size }.write()?;
    let file = release
        .installer(&machine.data, |done| {
            if shown.elapsed() > Duration::from_millis(500) || done == size {
                shown = Instant::now();
                let _ = State::Downloading { done, size }.write();
            }
        })
        .map_err(|e| e.replace("run the same command to continue", "it continues by itself"))?;
    fs::rename(file, iso).map_err(|e| e.to_string())
}

/// Install from the ISO onto a new disk, with no network at all.
fn install(machine: &Machine) -> Result<(), Stop> {
    let file = |name| machine.file(name);
    let text = fs::read_to_string(file("join.toml")).map(Zeroizing::new);
    let text = text.map_err(|_| {
        Stop::Owner("The settings to join your hub are gone. Add this PC again.".into())
    })?;
    State::Installing.write()?;
    personalise(&file("installer.iso"), &text)?;
    let blank = || {
        fs::copy(file("vars-new.fd"), file("vars.fd"))?;
        File::create(file("disk.new"))?.set_len(machine.disk_gib << 30)
    };
    blank().map_err(|e| format!("cannot make the disk: {e}"))?;
    let (iso, disk) = (file("installer.iso"), file("disk.new"));
    let mut vm = Vm::start(
        machine,
        &disk,
        &[
            "-nic",
            "none",
            "-no-reboot",
            "-device",
            "qemu-xhci",
            "-drive",
            &format!("if=none,id=usb,format=raw,file={}", iso.display()),
            "-device",
            "usb-storage,drive=usb,bootindex=0",
        ],
    )?;
    let (mut done, mut looked) = (false, Instant::now());
    let stopped = loop {
        if iso::check_interrupted().is_err() {
            vm.cut_power();
            return Err(Stop::Again("stopped".into()));
        }
        if looked.elapsed() >= Duration::from_secs(5) {
            looked = Instant::now();
            work_on(super::free(&machine.data)?, &State::Installing)?;
        }
        match vm.console.recv_timeout(Duration::from_millis(500)) {
            Ok(line) => {
                if line.contains("veg-install") {
                    println!("{line}");
                }
                done |= line.contains("installation complete");
                if let Some((_, reason)) = line.split_once("What happened: ") {
                    break Some(reason.to_owned());
                }
            }
            // It closes with the machine.
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break None,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    vm.cut_power();
    if !done || stopped.is_some() {
        return Err(Stop::Owner(format!(
            "VegetableOS could not be installed: {}",
            stopped.unwrap_or_else(|| "the installer ended too early".into())
        )));
    }
    // Once the disk has its name, this machine is installed.
    File::open(&disk)
        .and_then(|disk| disk.sync_all())
        .and_then(|()| fs::rename(&disk, file("disk.raw")))
        .and_then(|()| File::open(&machine.data)?.sync_all())
        .map_err(|e| Stop::Again(e.to_string()))
}
/// Put the settings into the installer, which nobody else uses. Doing it again does no harm.
fn personalise(path: &Path, text: &str) -> Result<(), Stop> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    iso::check_installer(&mut file).map_err(Stop::Owner)?;
    let (place, settings) = (locate(&mut file)?, fat::image(text)?);
    file.seek(SeekFrom::Start(place.offset))
        .and_then(|_| file.write_all(&settings))
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    if read_config(&mut file, &place)?.is_none_or(|written| *written != *text) {
        return Err(Stop::Again(
            "the installer did not keep the settings".into(),
        ));
    }
    Ok(())
}

/// Run the installed machine, and watch what it cannot see: the fence and the PC's disk.
fn guard(machine: &Machine) -> Result<(), Stop> {
    let mut state = State::Starting;
    state.write()?;
    // The installer and the secret in its settings have done their work.
    for name in ["join.toml", "installer.iso"] {
        match fs::remove_file(machine.file(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(Stop::Again(format!("cannot remove {name}: {e}")));
            }
            _ => {}
        }
    }
    let mut vm = Vm::start(machine, &machine.file("disk.raw"), &network(machine))?;
    let (mut paused, mut looked) = (false, Instant::now());
    loop {
        if iso::check_interrupted().is_err() {
            vm.freeze(false)?;
            vm.power_off();
            return Ok(());
        }
        if let Ok(line) = vm.console.recv_timeout(Duration::from_millis(500))
            && let Some(heard) = hear(&line)
            // Agents may write to the console: a machine that joined does not start over.
            && (!matches!(state, State::Running(_)) || matches!(heard, State::Running(_)))
        {
            state = heard;
            if !paused {
                state.write()?;
            }
        }
        if vm.ended() {
            return Err(Stop::Again("the virtual machine stopped".into()));
        }
        if looked.elapsed() < Duration::from_secs(5) {
            continue;
        }
        looked = Instant::now();
        if !fenced() {
            // While it is paused, it would first have to run without the fence.
            if paused {
                vm.cut_power();
            } else {
                qmp("set_link", &json!({"name": "lan", "up": false}))?;
                vm.power_off();
            }
            return Err(Stop::Again(
                "something removed the rules that keep the virtual machine away from this PC"
                    .into(),
            ));
        }
        let free = super::free(&machine.data)?;
        if !paused {
            work_on(free, &state)?;
        }
        if !paused && free < FULL {
            vm.freeze(true)?;
            State::Paused.write()?;
            paused = true;
        } else if paused && free > ROOM {
            vm.freeze(false)?;
            state.write()?;
            paused = false;
        }
    }
}
/// QEMU stops a machine whose write does not fit. Once there is room again, let it continue.
fn work_on(free: u64, state: &State) -> Result<(), String> {
    if !full() {
        return Ok(());
    }
    if free <= ROOM {
        return State::Paused.write();
    }
    println!("the disk was full; the machine continues");
    qmp("cont", &json!({}))?;
    state.write()
}
/// Did QEMU stop because a write did not fit? Without an answer, the next look tells.
fn full() -> bool {
    qmp("query-status", &json!({})).is_ok_and(|now| now["status"] == "io-error")
}
/// What the machine says about joining. Agents may control the machine, so nothing else gets through.
fn hear(line: &str) -> Option<State> {
    let (_, said) = line.split_once("vegetableos-join: ")?;
    let mut words = said.split_whitespace();
    match (words.next()?, words.next()) {
        ("waiting", Some(key)) if veg_common::install_config::fleet::valid_hex(key, 32) => {
            Some(State::Waiting(key.into()))
        }
        ("joined", Some(name))
            if veg_common::validation::valid_dns(name, false) && name.len() < 64 =>
        {
            Some(State::Running(name.into()))
        }
        ("expired", None) => Some(State::Expired),
        _ => None,
    }
}

/// Outbound only, through this process. The machine learns its hub's address from its firmware.
fn network(machine: &Machine) -> Vec<String> {
    let hint = format!(
        "d /run/vegetableos 0755 root root -\nf /run/vegetableos/hub-hint 0644 root root - {}\n",
        machine.hub
    );
    // Another program may have this port. Then the machine does without.
    let ssh = if TcpListener::bind((Ipv4Addr::LOCALHOST, SSH_PORT)).is_ok() {
        format!(",hostfwd=tcp:127.0.0.1:{SSH_PORT}-:22")
    } else {
        String::new()
    };
    vec![
        "-netdev".into(),
        format!("user,id=lan,net=198.18.0.0/24,ipv6=off{ssh}"),
        "-device".into(),
        "virtio-net-pci,netdev=lan".into(),
        "-smbios".into(),
        format!(
            "type=11,value=io.systemd.credential.binary:tmpfiles.extra={}",
            base64::engine::general_purpose::STANDARD.encode(hint)
        ),
    ]
}
fn arguments(machine: &Machine, disk: &Path) -> Vec<String> {
    let data = machine.data.display();
    [
        "-accel kvm -machine q35 -cpu host -display none -monitor none -serial stdio".to_owned(),
        "-sandbox on,spawn=deny,elevateprivileges=deny,obsolete=deny".into(),
        "-global ICH9-LPC.noreboot=off".into(),
        "-device virtio-balloon-pci,free-page-reporting=on".into(),
        format!("-m {}G -smp {}", machine.memory_gib, machine.threads),
        format!("-qmp unix:{RUNTIME}/qmp,server=on,wait=off"),
        format!("-drive if=pflash,format=raw,readonly=on,file={data}/code.fd"),
        format!("-drive if=pflash,format=raw,file={data}/vars.fd"),
        format!(
            "-drive if=none,id=root,format=raw,cache=none,discard=unmap,detect-zeroes=unmap,file={}",
            disk.display()
        ),
        format!(
            // Its place keeps the firmware from remembering its own shell as the first choice.
            "-device virtio-blk-pci,drive=root,bootindex=1,serial={}",
            machine.serial
        ),
        "-smbios".into(),
    ]
    .iter()
    .flat_map(|line| line.split(' ').map(ToOwned::to_owned))
    .chain([format!(
        "type=1,product={},uuid={}",
        machine.product, machine.uuid
    )])
    .collect()
}

struct Vm {
    process: Child,
    console: Receiver<String>,
}
impl Vm {
    fn start(
        machine: &Machine,
        disk: &Path,
        more: &[impl AsRef<std::ffi::OsStr>],
    ) -> Result<Self, String> {
        let mut process = Command::new("qemu-system-x86_64")
            .args(arguments(machine, disk))
            .args(more)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run QEMU: {e}"))?;
        let mut output = BufReader::new(process.stdout.take().ok_or("QEMU has no console")?);
        let (send, console) = channel();
        std::thread::spawn(move || {
            let mut line = Vec::new();
            while output
                .by_ref()
                .take(4096)
                .read_until(b'\n', &mut line)
                .is_ok_and(|n| n > 0)
            {
                let text = String::from_utf8_lossy(&line);
                let text = text.chars().filter(|c| !c.is_control()).collect();
                if send.send(text).is_err() {
                    return;
                }
                line.clear();
            }
        });
        Ok(Self { process, console })
    }
    fn ended(&mut self) -> bool {
        !matches!(self.process.try_wait(), Ok(None))
    }
    /// The whole process, not QEMU's own pause: that stops the machine's clock but not its processor's
    /// counter, and then its workspaces stand still afterwards for as long as the pause took.
    fn freeze(&self, pause: bool) -> Result<(), String> {
        use rustix::process::{Pid, Signal, kill_process};
        let signal = if pause { Signal::STOP } else { Signal::CONT };
        kill_process(Pid::from_child(&self.process), signal).map_err(|e| e.to_string())
    }
    /// Press the power button and wait until the workspaces have stopped.
    fn power_off(&mut self) {
        let asked = Instant::now();
        // Stopped at a full disk, it would not notice the button.
        if !full() && qmp("system_powerdown", &json!({})).is_ok() {
            while !self.ended() && asked.elapsed() < STOPPING {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        self.cut_power();
    }
    fn cut_power(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
/// One command for QEMU, and what it returns.
fn qmp(command: &str, arguments: &Value) -> Result<Value, String> {
    let ask = || -> std::io::Result<Value> {
        let mut stream = UnixStream::connect(Path::new(RUNTIME).join("qmp"))?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut replies = BufReader::new(stream.try_clone()?).lines();
        let mut reply = || -> std::io::Result<Value> {
            loop {
                let line = replies.next().ok_or(std::io::ErrorKind::UnexpectedEof)??;
                let value: Value = serde_json::from_str(&line)?;
                if value.get("event").is_none() {
                    return Ok(value);
                }
            }
        };
        reply()?;
        writeln!(stream, "{}", json!({"execute": "qmp_capabilities"}))?;
        reply()?;
        writeln!(
            stream,
            "{}",
            json!({"execute": command, "arguments": arguments})
        )?;
        reply()
    };
    match ask() {
        Ok(mut reply) => match reply.get_mut("return") {
            Some(value) => Ok(value.take()),
            None => Err(format!("QEMU refused {command}: {reply}")),
        },
        Err(e) => Err(format!("QEMU did not answer {command}: {e}")),
    }
}
#[cfg(test)]
mod tests;
