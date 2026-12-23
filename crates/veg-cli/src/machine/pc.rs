//! The PC's own half of `veg machine`: look, set up, follow and remove. The facts are here, so the
//! words about them are too. `veg machine add` on the owner's computer only passes them on.
use super::{CONFIG, Machine, RUNTIME, State, free};
use std::{
    fs::{self, File},
    io::{IsTerminal, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    os::unix::fs::{MetadataExt, PermissionsExt, chown},
    path::Path,
    process::Command,
    time::Duration,
};
use veg_common::{
    PC_DISK,
    install_config::{SMALL_ROOT_GIB, Storage, fleet::FleetConfig},
};
use zeroize::Zeroizing;

const PROGRAM: &str = "/usr/local/bin/vegetableos-machine";
const SERVICE: &str = "vegetableos-machine.service";
const UNIT: &str = "/etc/systemd/system/vegetableos-machine.service";
const USER: &str = "vegetableos-machine";
/// Where its folder can go. The one with more space wins, or else the last.
const PLACES: [(&str, &str); 2] = [
    ("/home", "/home/vegetableos-machine"),
    ("/var/lib", "/var/lib/vegetableos-machine"),
];
/// Firmware without Secure Boot, and the empty settings that belong to it.
const FIRMWARE: [(&str, &str); 3] = [
    (
        "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
        "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
    ),
    (
        "/usr/share/OVMF/OVMF_CODE_4M.fd",
        "/usr/share/OVMF/OVMF_VARS_4M.fd",
    ),
    (
        "/usr/share/edk2/ovmf/OVMF_CODE.fd",
        "/usr/share/edk2/ovmf/OVMF_VARS.fd",
    ),
];

/// What `check` tells the owner's computer, as its exit status.
pub(super) const READY: i32 = 0;
pub(super) const CHANGED: i32 = 10;
pub(super) const UNCHANGED: i32 = 11;
/// As changed, but a machine at work has to restart for it.
pub(super) const RESTARTS: i32 = 13;

/// What the owner's computer passes along.
#[derive(Default)]
struct Asked<'a> {
    name: Option<&'a str>,
    hub: Option<Ipv4Addr>,
    memory: Option<u64>,
    settings: Option<&'a Path>,
    /// The checked installer, when the owner's computer has sent it along.
    installer: Option<&'a Path>,
    source: Option<&'a str>,
}
impl<'a> Asked<'a> {
    fn parse(args: &[&'a str]) -> Result<Self, String> {
        let mut asked = Self::default();
        for pair in args.chunks(2) {
            let [flag, value] = pair else {
                return Err(super::USAGE.into());
            };
            let value = *value;
            match *flag {
                "--as" => asked.name = Some(value),
                "--hub" => asked.hub = value.parse().ok(),
                "--memory" => asked.memory = value.parse().ok(),
                "--settings" => asked.settings = Some(Path::new(value)),
                "--installer" => asked.installer = Some(Path::new(value)),
                "--source" => asked.source = Some(value),
                _ => return Err(super::USAGE.into()),
            }
        }
        Ok(asked)
    }
    fn hub(&self) -> Result<Ipv4Addr, String> {
        self.hub.ok_or_else(|| super::USAGE.into())
    }
    /// What the owner calls this PC, and how they name it in a command.
    fn pc(&self) -> String {
        self.name.map_or_else(host, Into::into)
    }
    fn command(&self, verb: &str) -> String {
        let name = self.name.map(|n| format!(" {n}")).unwrap_or_default();
        format!("veg machine {verb}{name}")
    }
}
fn host() -> String {
    let name = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    name.trim().to_owned()
}

pub(super) fn run(verb: &str, args: &[&str]) -> Result<(), String> {
    let asked = Asked::parse(args)?;
    match verb {
        "check" => std::process::exit(check(&asked)?),
        "setup" => setup(&asked),
        "follow" => follow(&asked),
        "status" => status(&asked),
        "remove" => remove(),
        _ => Err(super::USAGE.into()),
    }
}

/// Which command installs packages on a family of systems, and what QEMU and its firmware are called.
struct Family {
    id: &'static str,
    install: &'static [&'static str],
    qemu: &'static str,
    firmware: &'static str,
}
/// Nothing here upgrades the system or removes a package.
const FAMILIES: [Family; 3] = [
    Family {
        id: "arch",
        install: &["pacman", "-S", "--needed", "--noconfirm"],
        qemu: "qemu-system-x86",
        firmware: "edk2-ovmf",
    },
    Family {
        id: "debian",
        #[rustfmt::skip]
        install: &["apt-get", "install", "-y", "--no-install-recommends", "--no-remove"],
        qemu: "qemu-system-x86",
        firmware: "ovmf",
    },
    Family {
        id: "fedora",
        install: &["dnf", "install", "-y", "--setopt=install_weak_deps=False"],
        qemu: "qemu-system-x86-core",
        firmware: "edk2-ovmf",
    },
];
struct System {
    name: String,
    family: Option<&'static Family>,
}
impl System {
    fn parse(release: &str) -> Self {
        let field = |key: &str| {
            let value = release.lines().find_map(|line| line.strip_prefix(key));
            value.unwrap_or_default().trim_matches('"')
        };
        // The name ends up in an argument of QEMU, where a comma separates.
        let plain = |c: &char| c.is_ascii_alphanumeric() || " .-_".contains(*c);
        let name = field("NAME=").trim_end_matches("Linux");
        let name: String = name
            .trim_end_matches("GNU/")
            .chars()
            .filter(plain)
            .collect();
        let ids = [field("ID="), field("ID_LIKE=")].join(" ");
        Self {
            name: match name.trim() {
                "" => "Linux".into(),
                name => name.into(),
            },
            family: ids
                .split_whitespace()
                .find_map(|id| FAMILIES.iter().find(|family| family.id == id)),
        }
    }
    /// The packages that this PC lacks. An unknown system has no names for them.
    fn missing(&self) -> Result<Vec<&'static str>, String> {
        let family = self.family;
        [
            (installed("qemu-system-x86_64"), family.map(|f| f.qemu)),
            (firmware().is_some(), family.map(|f| f.firmware)),
            (installed("nft"), family.map(|_| "nftables")),
            (installed("curl"), family.map(|_| "curl")),
        ]
        .into_iter()
        .filter(|(here, _)| !here)
        .map(|(_, package)| {
            package.ok_or_else(|| "veg can install QEMU on Arch, Debian, Ubuntu and Fedora. On this PC, install QEMU, OVMF, nftables and curl yourself and run the same command.".into())
        })
        .collect()
    }
}
fn installed(name: &str) -> bool {
    ["/usr/bin", "/usr/sbin", "/bin", "/sbin"]
        .iter()
        .any(|folder| Path::new(folder).join(name).exists())
}
fn firmware() -> Option<(&'static str, &'static str)> {
    FIRMWARE
        .into_iter()
        .find(|(code, vars)| Path::new(code).exists() && Path::new(vars).exists())
}

/// What this PC can spare, in GiB and threads.
#[derive(Debug, PartialEq)]
struct Share {
    memory: u64,
    threads: u64,
    /// For workspaces, beside `OS_USE`.
    pool: u64,
}
/// The amount of memory that the owner chose, if this PC can give it.
fn allowed(chosen: u64, memory: u64) -> Result<u64, String> {
    if chosen < 4 || chosen + 2 > memory {
        return Err(format!(
            "Choose between 4 and {} GB of memory; this PC has {memory} GB.",
            memory.saturating_sub(2)
        ));
    }
    Ok(chosen)
}
fn memory() -> u64 {
    let information = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    information
        .lines()
        .find_map(|line| {
            line.strip_prefix("MemTotal:")?
                .trim()
                .strip_suffix(" kB")?
                .parse()
                .ok()
        })
        .map_or(0, |kib: u64| kib.div_ceil(1 << 20))
}
impl Share {
    /// Half of the memory and the threads. Of the disk half of what is free, or what the smallest
    /// machine needs, and always 5 GB less than there is.
    fn of(memory: u64, threads: u64, free: u64, chosen: Option<u64>) -> Result<Self, String> {
        let given = match chosen {
            Some(chosen) => allowed(chosen, memory)?,
            // Graphics take up to 2 of the 16 GB that a laptop is sold with.
            None if memory < 14 => {
                return Err(format!(
                    "Programs on this PC can use {memory} GB of memory. VegetableOS needs a PC with 16 GB."
                ));
            }
            None => memory / 2,
        };
        let disk = free.saturating_sub(5).min((free / 2).max(SMALLEST));
        let Some(pool) = disk
            .checked_sub(OS_USE)
            .filter(|pool| *pool >= SMALLEST_POOL)
        else {
            let need = OS_USE + SMALLEST_POOL + 5;
            return Err(format!(
                "VegetableOS needs {need} GB of free space. This PC has {free} GB. Free {} GB and run the same command.",
                need - free
            ));
        };
        Ok(Self {
            memory: given,
            threads: (threads / 2).max(2),
            pool,
        })
    }
    /// What is left of the pool for the owner's first workspace: LVM keeps 2 GB for its own records
    /// and a reserve of 15%, and the workspace's Ubuntu starts at 10 GB.
    const fn work(&self) -> u64 {
        (self.pool - 2) * 85 / 100 - 10
    }
}
/// What the OS uses of its own partition in practice, after updates.
const OS_USE: u64 = 22;
/// With less, a workspace has no useful amount of space.
const SMALLEST_POOL: u64 = 32;
const SMALLEST: u64 = 57;

/// Everything that decides whether this PC can join. Looking changes nothing.
struct Pc {
    system: System,
    missing: Vec<&'static str>,
    share: Share,
    memory: u64,
    threads: u64,
    free: u64,
    place: (&'static str, &'static str),
}
fn look(asked: &Asked) -> Result<Pc, String> {
    let (pc, hub) = (asked.pc(), asked.hub()?);
    let here = |path: &str| Path::new(path).exists();
    if here("/usr/bin/veg-node") {
        return Err(format!("{pc} already runs VegetableOS itself."));
    }
    if Machine::read().is_err() {
        let taken = [PROGRAM, UNIT, PLACES[0].1, PLACES[1].1];
        if let Some(path) = taken.into_iter().find(|path| here(path)) {
            return Err(format!("{path} exists already, and veg did not make it."));
        }
        if account().is_some() {
            return Err(format!(
                "A user {USER} exists already, and veg did not make it."
            ));
        }
    }
    let system = System::parse(&fs::read_to_string("/etc/os-release").unwrap_or_default());
    if !here("/run/systemd/system") {
        return Err(format!("{pc} does not use systemd, which veg needs."));
    }
    let missing = system.missing()?;
    if !here("/dev/kvm") {
        return Err(format!(
            "Virtualisation is off on {pc}. Restart it, open the firmware setup (often F2 or Del) and turn on Intel VT-x or AMD SVM."
        ));
    }
    nested(&pc)?;
    network(&pc, hub)?;
    let memory = memory();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    // A second try gets back what the first one took.
    let old = Machine::read().ok();
    let place = PLACES
        .into_iter()
        .filter(|(folder, data)| {
            here(folder) && old.as_ref().is_none_or(|old| old.data == Path::new(data))
        })
        .max_by_key(|(folder, _)| free(Path::new(folder)).unwrap_or(0) >> 30)
        .ok_or("no place for the disk")?;
    // And the installer that waits in the home folder moves over, or goes.
    let sent = asked.installer.map_or(0, |iso| waiting(iso, place.0));
    let free = (free(Path::new(place.0))? + old.as_ref().map_or(0, used) + sent) >> 30;
    let before = old.map(|old| old.memory_gib);
    let chosen = asked
        .memory
        .or(before.filter(|size| allowed(*size, memory).is_ok()));
    Ok(Pc {
        share: Share::of(memory, threads, free, chosen)?,
        system,
        missing,
        memory,
        threads,
        free,
        place,
    })
}
/// The size of a file, if it takes space from this folder. Parts of one btrfs look like different
/// disks, except for their size.
fn waiting(file: &Path, folder: &str) -> u64 {
    let size = |path: &Path| rustix::fs::statvfs(path).ok().map(|space| space.f_blocks);
    if size(file) == size(Path::new(folder)) {
        fs::metadata(file).map_or(0, |file| file.len())
    } else {
        0
    }
}
/// Workspaces are virtual machines too, inside this one.
fn nested(pc: &str) -> Result<(), String> {
    for module in ["kvm_intel", "kvm_amd"] {
        let setting = format!("/sys/module/{module}/parameters/nested");
        if fs::read_to_string(setting).is_ok_and(|on| !matches!(on.trim(), "Y" | "1")) {
            return Err(format!(
                "Linux on {pc} does not let a virtual machine run its own. Run there: echo 'options {module} nested=1' | sudo tee /etc/modprobe.d/kvm-nested.conf\nRestart it, and try again."
            ));
        }
    }
    Ok(())
}
fn network(pc: &str, hub: Ipv4Addr) -> Result<(), String> {
    for target in [Ipv4Addr::new(1, 1, 1, 1), hub] {
        let link = Command::new("ip")
            .args(["-4", "route", "get", &target.to_string()])
            .output()
            .map(|output| link(&String::from_utf8_lossy(&output.stdout)))
            .map_err(|e| format!("cannot run ip: {e}"))?;
        let Some(link) = link else {
            return Err(format!("{pc} has no network connection."));
        };
        if !["en", "eth", "wl", "ww", "usb"]
            .iter()
            .any(|kind| link.starts_with(kind))
        {
            return Err(format!(
                "{pc} uses the network through {link}. It needs its own Wi-Fi or cable. If {link} is a VPN, turn it off while you add this PC."
            ));
        }
    }
    let reached = |port| {
        TcpStream::connect_timeout(&SocketAddr::from((hub, port)), Duration::from_secs(4)).is_ok()
    };
    if !reached(443) || !reached(9443) {
        return Err(format!(
            "{pc} cannot reach your hub at {hub}. Connect it to the same network."
        ));
    }
    Ok(())
}
fn link(route: &str) -> Option<String> {
    let mut words = route.split_whitespace().skip_while(|word| *word != "dev");
    words.nth(1).map(Into::into)
}

/// Does `add` start from the beginning? Not once the machine is there, or still on its way.
fn unfinished(machine: &Machine) -> bool {
    State::read() == Some(State::Expired)
        || !machine.file("disk.raw").exists() && !machine.file("join.toml").exists()
}
fn check(asked: &Asked) -> Result<i32, String> {
    let pc = asked.pc();
    if let Ok(machine) = Machine::read()
        && !unfinished(&machine)
    {
        if let Some(chosen) = asked.memory {
            allowed(chosen, memory()).map_err(|e| format!("{e}\nNothing was changed."))?;
        }
        println!("VegetableOS is already set up on {pc}.");
        let program = std::env::current_exe().and_then(fs::read).ok();
        let same = machine.hub == asked.hub()?
            && asked
                .memory
                .is_none_or(|memory| memory == machine.memory_gib)
            && program.is_some_and(|new| fs::read(PROGRAM).is_ok_and(|now| now == new))
            && fs::read_to_string(UNIT).is_ok_and(|now| now == unit(&machine, asked.source));
        let state = State::read();
        return Ok(match (active(), state) {
            (true, Some(State::Running(_) | State::Paused | State::Starting)) if !same => {
                println!("It has to restart for this change, and so do the workspaces on it.");
                RESTARTS
            }
            (true, state) if same && !matches!(state, Some(State::Failed(_))) => UNCHANGED,
            _ => CHANGED,
        });
    }
    let found = look(asked).map_err(|e| format!("{e}\nNothing was changed."))?;
    print!("{}", found.summary(&pc, &asked.command("remove")));
    Ok(READY)
}
impl Pc {
    fn summary(&self, pc: &str, undo: &str) -> String {
        let (share, system) = (&self.share, &self.system.name);
        let packages = match self.missing.join(" ") {
            packages if packages.is_empty() => "nothing more".into(),
            packages => packages,
        };
        format!(
            "
{pc} can join your garden.
VegetableOS runs in a virtual machine on it. {system}, your files and your programs stay as they are.

  Memory      up to {} of {} GB
  Processor   {} of {} threads; your own programs go first
  Disk        up to {} GB in {}, about {} GB of it for your work. {} GB is free now.
              It pauses when less than 5 GB is left.
  Installs    {packages}
  Download    about 7 GB, deleted afterwards
  Undo        {undo}

Agents cannot see your files or reach programs on this PC. They can use your network, as on your other machines.
",
            share.memory,
            self.memory,
            share.threads,
            self.threads,
            share.pool + OS_USE,
            self.place.0,
            share.work(),
            self.free
        )
    }
}

/// Turned on, also while it waits to try again.
fn active() -> bool {
    Command::new("systemctl")
        .args(["is-active", SERVICE])
        .output()
        .is_ok_and(|output| matches!(output.stdout.trim_ascii(), b"active" | b"activating"))
}
fn account() -> Option<(u32, u32)> {
    let users = fs::read_to_string("/etc/passwd").ok()?;
    let line = users
        .lines()
        .find_map(|l| l.strip_prefix("vegetableos-machine:"))?;
    let mut ids = line.split(':').skip(1);
    Some((ids.next()?.parse().ok()?, ids.next()?.parse().ok()?))
}
/// Run a program quietly, and show its last words if it fails.
fn must(command: &[&str], failed: &str) -> Result<(), String> {
    let output = Command::new(command[0])
        .args(&command[1..])
        .env("DEBIAN_FRONTEND", "noninteractive")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", command[0]))?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let last: Vec<_> = text.trim().lines().rev().take(5).collect();
    eprintln!("{}", last.into_iter().rev().collect::<Vec<_>>().join("\n"));
    Err(failed.into())
}
/// Replace a file at once, so that no half of it is ever used.
fn place(path: &str, content: &[u8], mode: u32) -> Result<(), String> {
    let new = format!("{path}.new");
    let write = || {
        let mut file = File::create(&new)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(&new, path)
    };
    write().map_err(|e| format!("cannot write {path}: {e}"))
}
fn save(machine: &Machine) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(machine).map_err(|e| e.to_string())?;
    place(CONFIG, &text, 0o644)
}

fn setup(asked: &Asked) -> Result<(), String> {
    if !rustix::process::geteuid().is_root() {
        return Err("setting up needs root".into());
    }
    let before = Machine::read().ok();
    if let Some(settings) = asked.settings {
        let text = fs::read_to_string(settings).map(Zeroizing::new);
        let _ = fs::remove_file(settings);
        begin(asked, before, &text.map_err(|e| e.to_string())?)?;
    } else {
        // The hub moved, the owner wants another size, or something stopped. Workspaces stay.
        let mut machine = before.ok_or("this PC is not set up")?;
        machine.hub = asked.hub()?;
        if let Some(chosen) = asked.memory {
            machine.memory_gib = allowed(chosen, memory())?;
        }
        save(&machine)?;
        service(&machine, asked.source)?;
    }
    let _ = fs::remove_file(Path::new(RUNTIME).join("state"));
    must(
        &["systemctl", "enable", "--quiet", SERVICE],
        "cannot start it with this PC",
    )?;
    must(
        &["systemctl", "restart", SERVICE],
        "cannot start the service",
    )
}
/// The settings come first, so that `remove` knows about everything that follows.
fn begin(asked: &Asked, before: Option<Machine>, settings: &str) -> Result<(), String> {
    let fleet = FleetConfig::parse(settings)?;
    let Pc {
        system,
        missing,
        share,
        place: (_, data),
        ..
    } = look(asked)?;
    let random = veg_common::identity::random_hex(22)?;
    // As in `ssh owner@laptop`.
    let pc = asked.pc();
    let name = pc
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c));
    let mut machine = Machine {
        product: format!(
            "{} (inside {})",
            name.take(40).collect::<String>(),
            system.name
        ),
        memory_gib: share.memory,
        threads: share.threads,
        disk_gib: Storage::threshold(SMALL_ROOT_GIB, share.pool),
        uuid: format!(
            "{}-{}-4{}-a{}-{}",
            &random[..8],
            &random[8..12],
            &random[12..15],
            &random[15..18],
            &random[18..30]
        ),
        serial: format!("{PC_DISK}{}", &random[30..42]),
        hub: asked.hub()?,
        data: data.into(),
        canopy: fleet.fleet.owner_passkey.map(|pin| pin.origin),
        packages: before.map(|machine| machine.packages).unwrap_or_default(),
    };
    save(&machine)?;
    if let Some(family) = system.family.filter(|_| !missing.is_empty()) {
        let (tool, names) = (family.install[0], missing.join(" "));
        println!("Installing {names}");
        if family.id == "debian" {
            let _ = must(&["apt-get", "update"], "");
        }
        must(
            &[family.install, &missing].concat(),
            &format!(
                "{tool} could not install {names}. Update this PC first, then run the same command."
            ),
        )?;
        machine
            .packages
            .extend(missing.iter().map(ToString::to_string));
        machine.packages.sort();
        machine.packages.dedup();
        save(&machine)?;
    }
    folder(&machine, settings, asked.installer)?;
    service(&machine, asked.source)
}
fn unit(machine: &Machine, source: Option<&str>) -> String {
    let data = machine.data.to_string_lossy();
    let mut unit = include_str!("vegetableos-machine.service").replace("DATA", &data);
    if let Some(source) = source {
        unit = unit.replace(
            "UMask=0077\n",
            &format!(
                "UMask=0077\nEnvironment=VEG_RELEASE_SOURCE={}\n",
                source.replace('%', "%%")
            ),
        );
    }
    unit
}
/// This program and its unit, in place of those of an earlier release.
fn service(machine: &Machine, source: Option<&str>) -> Result<(), String> {
    let program = std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| e.to_string())?;
    place(PROGRAM, &program, 0o755)?;
    place(UNIT, unit(machine, source).as_bytes(), 0o644)?;
    let data = machine.data.to_str().ok_or("invalid folder")?;
    if installed("restorecon") {
        must(
            &["restorecon", "-R", PROGRAM, UNIT, data],
            "cannot label the files for SELinux",
        )?;
    }
    must(
        &["systemctl", "daemon-reload"],
        "systemd did not accept the service",
    )
}
/// The service's own folder. Others may see that it is there, and how much it holds.
fn folder(machine: &Machine, settings: &str, installer: Option<&Path>) -> Result<(), String> {
    let data = &machine.data;
    if account().is_none() {
        let home = data.to_str().ok_or("invalid folder")?;
        must(
            &[
                "useradd",
                "--system",
                "--user-group",
                "--no-create-home",
                "--home-dir",
                home,
                "--shell",
                "/bin/false",
                USER,
            ],
            "cannot make a user for the virtual machine",
        )?;
    }
    let (user, group) = account().ok_or("the new user is missing")?;
    let make = || -> std::io::Result<()> {
        // Always a new folder: root must not write where the service could have left a link.
        stop();
        erase(data)?;
        // A disk image and copy-on-write do not go together, and snapshots would keep it.
        let btrfs = Command::new("btrfs")
            .args(["subvolume", "create"])
            .arg(data)
            .output();
        if !btrfs.is_ok_and(|output| output.status.success()) {
            fs::create_dir(data)?;
        }
        let _ = Command::new("chattr").arg("+C").arg(data).output();
        let (code, vars) = firmware().ok_or_else(|| std::io::Error::other("OVMF is missing"))?;
        fs::copy(code, machine.file("code.fd"))?;
        fs::copy(vars, machine.file("vars-new.fd"))?;
        if let Some(from) = installer {
            let iso = machine.file("installer.iso");
            // Without a second copy of gigabytes, where that is possible.
            fs::rename(from, &iso).or_else(|_| fs::copy(from, &iso).map(drop))?;
            File::open(&iso)?.sync_all()?;
            fs::set_permissions(&iso, fs::Permissions::from_mode(0o600))?;
            chown(&iso, Some(user), Some(group))?;
        }
        // Last: with these settings the service continues on its own.
        let mut join = tempfile::NamedTempFile::new_in(data)?;
        join.write_all(settings.as_bytes())?;
        chown(join.path(), Some(user), Some(group))?;
        join.persist(machine.file("join.toml"))?;
        fs::set_permissions(data, fs::Permissions::from_mode(0o711))?;
        chown(data, Some(user), Some(group))
    };
    make().map_err(|e| format!("cannot fill {}: {e}", data.display()))
}
/// At once. Whoever calls this erases the machine's disk next.
fn stop() {
    for arguments in [
        ["kill", "--signal=KILL", SERVICE],
        ["stop", "--quiet", SERVICE],
    ] {
        let _ = Command::new("systemctl").args(arguments).output();
    }
}
fn erase(path: &Path) -> std::io::Result<()> {
    let erased = match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) => Err(e),
    };
    erased.or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(e)
        }
    })
}

/// Show what the service does until the machine is in the garden. Leaving changes nothing.
fn follow(asked: &Asked) -> Result<(), String> {
    let (machine, line) = (Machine::read()?, std::io::stdout().is_terminal());
    println!(
        "You can close this at any time. It continues on {}.",
        asked.pc()
    );
    let (mut last, mut waited, mut drawn) = (None, false, false);
    loop {
        let state = State::read();
        if state.is_none() && Machine::read().is_err() {
            return Err("VegetableOS was removed from this PC.".into());
        }
        let before = last.replace(state.clone());
        if before.as_ref() == Some(&state) {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if let Some(State::Downloading { done, size }) = &state {
            let text = format!(
                "Downloading VegetableOS: {} of {}",
                gigabytes(*done),
                gigabytes(*size)
            );
            if line {
                print!("\r{text}  ");
                let _ = std::io::stdout().flush();
                drawn = true;
            } else if !matches!(before, Some(Some(State::Downloading { .. }))) {
                println!("{text}");
            }
            continue;
        }
        if std::mem::take(&mut drawn) {
            println!();
        }
        match &state {
            Some(State::Running(name)) if waited => {
                println!(
                    "\n{} joined. It starts with this PC, and sleeps when this PC sleeps.",
                    capital(name)
                );
                return Ok(());
            }
            Some(State::Running(_) | State::Paused) => return status(asked),
            Some(State::Failed(_) | State::Expired) => {
                return Err(describe(&machine, asked, state.as_ref()));
            }
            Some(State::Waiting(_)) => {
                waited = true;
                println!(
                    "\nAlmost done. {}",
                    describe(&machine, asked, state.as_ref())
                );
            }
            _ => println!("{}", describe(&machine, asked, state.as_ref())),
        }
    }
}
fn describe(machine: &Machine, asked: &Asked, state: Option<&State>) -> String {
    let folder = machine.data.parent().unwrap_or(Path::new("/")).display();
    match state {
        None | Some(State::Starting) => "Starting. This usually takes a minute or two.".into(),
        Some(State::Downloading { done, size }) => format!(
            "Downloading VegetableOS: {} of {}",
            gigabytes(*done),
            gigabytes(*size)
        ),
        Some(State::Installing) => "Installing. This usually takes less than 10 minutes.".into(),
        Some(State::Waiting(key)) => match &machine.canopy {
            Some(canopy) => format!(
                "Approve it in Canopy, on this computer or your phone:\n{canopy}/machines#join={key}\nThe link holds no secret."
            ),
            None => format!("Approve it in Canopy, under Machines. Its fingerprint is:\n{key}"),
        },
        Some(State::Running(name)) => format!(
            "{} is running. {} GB of memory, {} threads, {} GB of disk used, {} GB free in {folder}.",
            capital(name),
            machine.memory_gib,
            machine.threads,
            used(machine) >> 30,
            free(&machine.data).unwrap_or(0) >> 30
        ),
        Some(State::Paused) => format!(
            "Paused: only {} GB is free in {folder}. Free some space; it continues by itself at 8 GB. Nothing was lost.",
            free(&machine.data).unwrap_or(0) >> 30
        ),
        Some(State::Retrying(reason)) => format!("{}\nIt tries again by itself.", capital(reason)),
        Some(State::Failed(reason)) => format!(
            "{}\nTo try again: {}",
            capital(reason),
            asked.command("add")
        ),
        Some(State::Expired) => format!(
            "The time to join is over. Start again: {}",
            asked.command("add")
        ),
    }
}
fn status(asked: &Asked) -> Result<(), String> {
    let machine =
        Machine::read().map_err(|_| format!("VegetableOS is not set up on {}.", asked.pc()))?;
    let state = State::read();
    if !active() && !matches!(state, Some(State::Failed(_))) {
        if unfinished(&machine) {
            return Err(format!(
                "Setting it up did not finish. Run: {}",
                asked.command("add")
            ));
        }
        println!("Turned off. Turn it on: sudo systemctl start vegetableos-machine");
        return Ok(());
    }
    println!("{}", describe(&machine, asked, state.as_ref()));
    if matches!(state, Some(State::Running(_))) {
        println!("Turn it off for now: sudo systemctl stop vegetableos-machine");
    }
    Ok(())
}
/// What the files really take. The disk has holes.
fn used(machine: &Machine) -> u64 {
    ["disk.raw", "disk.new", "installer.iso"]
        .iter()
        .filter_map(|name| fs::metadata(machine.file(name)).ok())
        .map(|file| file.blocks() * 512)
        .sum()
}
#[allow(clippy::cast_precision_loss)] // One decimal of a gigabyte.
fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}
fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// Take away what `begin` made, and nothing else. The settings go last, so that it can be repeated.
fn remove() -> Result<(), String> {
    let machine = Machine::read().map_err(|_| "VegetableOS is not set up on this PC.")?;
    let state = State::read();
    if !PLACES
        .iter()
        .any(|(_, data)| machine.data == Path::new(data))
    {
        return Err(format!("{CONFIG} was changed, so nothing was removed."));
    }
    let _ = Command::new("systemctl")
        .args(["disable", "--quiet", SERVICE])
        .output();
    stop();
    let failed = |path: &Path, e: &std::io::Error| format!("cannot remove {}: {e}", path.display());
    for path in [&machine.data, Path::new(RUNTIME), Path::new(UNIT)] {
        erase(path).map_err(|e| failed(path, &e))?;
    }
    must(
        &["systemctl", "daemon-reload"],
        "systemd still knows the service",
    )?;
    let _ = Command::new("systemctl")
        .args(["reset-failed", SERVICE])
        .output();
    let _ = Command::new("nft")
        .args(["delete", "table", "inet", "vegetableos_machine"])
        .output();
    if account().is_some() {
        must(
            &["userdel", USER],
            "cannot remove the user vegetableos-machine",
        )?;
    }
    for path in [UNIT, PROGRAM, CONFIG] {
        for path in [&format!("{path}.new"), path] {
            let path = Path::new(path);
            erase(path).map_err(|e| failed(path, &e))?;
        }
    }
    let name = match &state {
        Some(State::Running(name)) => capital(name),
        _ => "it".into(),
    };
    println!(
        "\nGone. If {name} is still in Canopy, remove it there too{}",
        machine
            .canopy
            .map_or_else(|| ".".into(), |canopy| format!(": {canopy}/machines"))
    );
    if !machine.packages.is_empty() {
        println!(
            "These packages were added for it and are still installed: {}",
            machine.packages.join(" ")
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests;
