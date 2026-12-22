//! The live service installs to one selected disk and reserves its workspace tail.

use std::{
    fs,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::RecvTimeoutError,
    },
    time::Duration,
};

use veg_common::install_config::{Storage, fleet::MediaConfig};
use veg_install::{
    Device, Snapshot, boot_device, firstboot, parse_cmdline, select, select_fleet, select_target,
};
mod media;
mod release;
mod storage;

/// OCI image *directory* layout on the read-only ISO. bootc reads blobs in place; an
/// `oci-archive` would first be untarred into the live system's RAM-backed /var/tmp.
const LAYOUT: &str = "/run/initramfs/live/veg/image";
const LAYOUT_REF: &str = "/run/initramfs/live/veg/image:veg";
const LSBLK_COLUMNS: &str =
    "NAME,TYPE,SIZE,SERIAL,FSTYPE,PTTYPE,MOUNTPOINTS,TRAN,MODEL,MAJ:MIN,RO,ROTA,RM,HOTPLUG";
/// Seconds an abort diagnostic stays on screen before power-off (owner must read the serials).
const DEFAULT_ABORT_WAIT: u64 = 600;

/// Set immediately before bootc runs: from then on the disk may have been modified.
static WRITE_STARTED: AtomicBool = AtomicBool::new(false);
/// Set once a disk was selected.
static SELECTED: AtomicBool = AtomicBool::new(false);
/// Set just before selection runs; together with `SELECTED` it scopes the advice on choosing a disk.
static SELECTING: AtomicBool = AtomicBool::new(false);
/// Only a confirmed live installer (booted with `veg.install`) writes to the screen, waits
/// and powers off. A bare invocation on a dev host never does.
static LIVE: AtomicBool = AtomicBool::new(false);
static HUB_CLAIMED: AtomicBool = AtomicBool::new(false);
/// How the owner makes a new stick of the kind that this PC started from; unset for a generic one.
static NEW_STICK: Mutex<Option<&str>> = Mutex::new(None);

/// A run is live only without `--dry-run` *and* when the kernel cmdline carries `veg.install`.
fn is_live(args: &[String], cmdline: &str) -> bool {
    !args.iter().any(|a| a == "--dry-run")
        && cmdline.split_ascii_whitespace().any(|a| a == "veg.install")
}

/// stderr reaches the journal and `/dev/console` (the *last* `console=`, i.e. the serial
/// port). The screen is `tty0`, so write there too or a physical monitor shows nothing.
fn log(message: &str) {
    eprintln!("VegetableOS: {message}");
    if !LIVE.load(Ordering::SeqCst) {
        return;
    }
    if let Ok(mut screen) = OpenOptions::new().write(true).open("/dev/tty0") {
        let _ = writeln!(screen, "VegetableOS: {message}");
    }
}

fn execute(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|e| format!("{command:?}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed: {status}"))
    }
}

/// bootc reports to the serial port only, so the screen says that the work goes on.
fn install(command: &mut Command) -> Result<(), String> {
    log(
        "installing now. This takes a while. Do not turn this PC off: it turns itself off when it is done.",
    );
    let (done, finished) = std::sync::mpsc::channel::<()>();
    let clock = std::thread::spawn(move || {
        let show = |text: &str| {
            if let Ok(mut screen) = OpenOptions::new().write(true).open("/dev/tty0") {
                let _ = screen.write_all(text.as_bytes());
            }
        };
        let mut minutes = 0;
        while finished.recv_timeout(Duration::from_mins(1)) == Err(RecvTimeoutError::Timeout) {
            minutes += 1;
            show(&format!("\rStill installing after {minutes} min. "));
        }
        show("\n");
    });
    let result = execute(command);
    drop(done);
    let _ = clock.join();
    result
}

/// `veg.abort_wait=<seconds>` (tests use 0); malformed values fall back to the default.
fn abort_wait(cmdline: &str) -> u64 {
    cmdline
        .split_ascii_whitespace()
        .find_map(|a| a.strip_prefix("veg.abort_wait="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_ABORT_WAIT)
}

fn probe() -> Result<String, String> {
    let output = Command::new("lsblk")
        .args([
            "--json",
            "--bytes",
            "--paths",
            "--tree",
            "--output",
            LSBLK_COLUMNS,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "lsblk failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let mut json: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    probe_safety(&mut json, Path::new("/sys"))?;
    Ok(json.to_string())
}

fn probe_safety(json: &mut serde_json::Value, sysfs: &Path) -> Result<(), String> {
    // An unreadable or malformed topology stays unknown and fails closed in selection.
    json["thunderbolt_attached"] = thunderbolt_attached(&sysfs.join("bus/thunderbolt/devices"))
        .ok()
        .into();
    for disk in json["blockdevices"]
        .as_array_mut()
        .ok_or("missing blockdevices")?
    {
        let internal = disk["name"].as_str().is_some_and(|name| {
            name.strip_prefix("/dev/")
                .filter(|n| !n.contains('/'))
                .is_some_and(|name| internal_sysfs(&sysfs.join("class/block").join(name)))
        });
        disk["internal"] = internal.into();
        disk["sysfs_path"] = disk["name"]
            .as_str()
            .and_then(|name| name.strip_prefix("/dev/"))
            .and_then(|name| fs::canonicalize(sysfs.join("class/block").join(name)).ok())
            .and_then(|path| path.to_str().map(str::to_owned))
            .into();
    }
    Ok(())
}

/// The bus contains domainN, N-0 for host routers and N-0:P.I for the host
/// routers' own on-board retimers. Every other entry is external (device
/// routers and their retimers, `XDomain` peers, unauthorised and unknown types).
fn thunderbolt_attached(devices: &Path) -> std::io::Result<bool> {
    let entries = match fs::read_dir(devices) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    for entry in entries {
        let entry = entry?;
        // Broken sysfs links indicate a changing topology, never a safe one.
        if !fs::metadata(entry.path())?.is_dir() {
            return Err(std::io::Error::other("unexpected Thunderbolt sysfs entry"));
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let host_router = |s: &str| s.strip_suffix("-0").is_some_and(digits);
        let host_retimer = name.split_once(':').is_some_and(|(router, port)| {
            host_router(router)
                && port
                    .split_once('.')
                    .is_some_and(|(p, i)| digits(p) && digits(i))
        });
        let host =
            name.strip_prefix("domain").is_some_and(digits) || host_router(&name) || host_retimer;
        if !host {
            return Ok(true);
        }
    }
    Ok(false)
}

const RAID_HINT: &str = " If a drive is missing from the list: a storage controller is in RAID mode, which can hide \
     drives. Set SATA/NVMe Operation to AHCI in the firmware setup and start from this stick again.";
const VIRTUALISATION_OFF: &str = "WARNING: virtualisation is off, so this PC cannot run workspaces yet. After the install, \
     open the firmware setup (often F2 or Del while the PC starts) and turn on Intel VT-x or AMD SVM.";

const PERSONALIZE: &str = "run `veg iso personalize` on your own computer, choose the disk to erase by its serial number \
     from the list below";
/// A stick that brings back a hub or adds a PC must be replaced by one that does the same.
const fn new_stick(config: &MediaConfig) -> &'static str {
    match config {
        MediaConfig::Fleet(c) if c.restore.is_some() => {
            "run `veg recover stick` on your own computer again, with --wipe-disk and the serial number of \
             the disk to erase from the list below"
        }
        MediaConfig::Fleet(c) if c.claim.is_some() => {
            "run `veg iso add` on your own computer, choose the disk to erase by its serial number from the \
             list below"
        }
        _ => PERSONALIZE,
    }
}

/// What the owner can do about an error that does not say so itself.
fn advice(drives: &str, new_stick: Option<&str>) -> String {
    let set = |flag: &AtomicBool| flag.load(Ordering::SeqCst);
    if let (true, Some(again)) = (set(&HUB_CLAIMED), new_stick) {
        format!(
            "a stick can set up a hub only once, so {again}, and start this PC from the new stick."
        )
    } else if set(&SELECTING) && !set(&SELECTED) {
        let usable = |line: &str| line.ends_with(": empty") || line.ends_with(": holds data");
        let mut text = if !drives.lines().any(usable) {
            "check that a drive of 64 GiB or more is connected and shows in the firmware setup (often F2 or \
             Del while the PC starts), then start this PC from the stick again."
                .into()
        } else if let Some(again) = new_stick {
            format!("{again}, and start this PC from the new stick.")
        } else {
            "to install on a disk that holds data, start this PC from the stick again, press `e` in the boot \
             menu, add veg.disk=<serial> to the end of the line and press Enter. That erases the disk."
                .into()
        };
        if raid_mode_storage(Path::new("/sys/bus/pci/devices")) {
            text.push_str(RAID_HINT);
        }
        text
    } else {
        "start this PC from the stick again. If it stops at the same point, write the stick again. If that \
         does not help, report the problem with a photo of this screen."
            .into()
    }
}

/// The last thing on the screen: what happened, what to do, and whether a disk was touched.
fn stopped(error: &str, advice: &str, drives: &str, written: bool) -> String {
    let error = error.split("\nCandidate disks:").next().unwrap_or(error);
    let error = if error.contains("What to do: ") {
        error.to_owned()
    } else {
        format!("{error}\nWhat to do: {advice}")
    };
    let state = if written {
        "The selected disk MAY HAVE BEEN MODIFIED."
    } else {
        "Nothing was written."
    };
    format!(
        "INSTALLATION STOPPED\n\nWhat happened: {error}\n\nDisks in this PC:{drives}\n\n{state}"
    )
}

/// A PCI mass-storage controller of class RAID (0x0104xx) not driven by Intel
/// VMD, as older firmware "RAID On" (RST `NVMe` remapping) presents it. VMD shares
/// the class but exposes its disks. Only used for the owner's hint after disk
/// selection failed; never for disk selection.
fn raid_mode_storage(devices: &Path) -> bool {
    fs::read_dir(devices).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let vmd = fs::read_link(entry.path().join("driver"))
                .is_ok_and(|driver| driver.file_name().is_some_and(|name| name == "vmd"));
            !vmd && fs::read_to_string(entry.path().join("class"))
                .is_ok_and(|class| class.trim().starts_with("0x0104"))
        })
    })
}

/// Fail closed on missing disk facts and unreadable ancestor attributes. `PCIe`
/// tunnels can look like ordinary `NVMe`: inspect every ancestor, not transport alone.
fn internal_sysfs(path: &Path) -> bool {
    let Ok(path) = fs::canonicalize(path) else {
        return false;
    };
    if path.starts_with("/sys/devices/virtual")
        || path.components().any(|c| c.as_os_str() == "nvme-subsystem")
        || !fs::read_to_string(path.join("removable")).is_ok_and(|s| s.trim() == "0")
    {
        return false;
    }
    path.ancestors().all(|ancestor| {
        let external_bus = match fs::read_link(ancestor.join("subsystem")) {
            Ok(s) => s
                .file_name()
                .is_some_and(|n| n == "usb" || n == "thunderbolt" || n == "usb4"),
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        let tunnel = ["usb4_port", "thunderbolt"].iter().any(|name| {
            fs::symlink_metadata(ancestor.join(name))
                .map_or_else(|e| e.kind() != std::io::ErrorKind::NotFound, |_| true)
        });
        let tunnel_name = ancestor.file_name().is_some_and(|name| {
            let name = name.to_string_lossy();
            name.starts_with("thunderbolt") || name.starts_with("usb4")
        });
        !external_bus
            && !tunnel
            && !tunnel_name
            && attribute_safe(ancestor, "removable", &["0", "fixed"])
            && attribute_safe(ancestor, "external_facing", &["0"])
    })
}

fn attribute_safe(ancestor: &Path, name: &str, safe: &[&str]) -> bool {
    match fs::read_to_string(ancestor.join(name)) {
        Ok(value) => safe.contains(&value.trim()),
        Err(e) => {
            e.kind() == std::io::ErrorKind::NotFound
                && fs::symlink_metadata(ancestor.join(name))
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        }
    }
}

/// A /dev/disk/by-id link for the selected whole disk, so a USB bridge reset that
/// renumbers /dev/sdX between selection and bootc cannot redirect the wipe.
fn stable_path(disk: &Device) -> Option<PathBuf> {
    let mut links: Vec<PathBuf> = fs::read_dir("/dev/disk/by-id")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            !name.contains("-part") && !name.starts_with("wwn-")
        })
        .filter(|p| fs::canonicalize(p).is_ok_and(|t| t == Path::new(&disk.name)))
        .collect();
    links.sort();
    links.into_iter().next()
}

fn install_command(name: &str, root_gib: Option<u64>) -> Command {
    let mut command = Command::new("bootc");
    command.args([
        "install",
        "to-disk",
        "--wipe",
        "--bootloader",
        "systemd",
        "--filesystem",
        "ext4",
        "--source-imgref",
        &format!("oci:{LAYOUT_REF}"),
        // Record a local archive transport, not a fictitious registry. Adoption
        // sets an owner-approved update source in a later task.
        "--target-transport",
        "oci",
        "--target-imgref",
        LAYOUT_REF,
        "--skip-fetch-check",
        "--karg=console=tty0",
        "--karg=console=ttyS0,115200",
        name,
    ]);
    if let Some(size) = root_gib {
        command.args(["--root-size", &format!("{size}G")]);
    }
    command
}

#[allow(clippy::too_many_lines)] // Keep validation and destructive write ordering together.
fn run(args: &[String], candidates: &mut String, drives: &mut String) -> Result<(), String> {
    let dry_run = args.first().is_some_and(|a| a == "--dry-run");
    let (json, cmdline) = if dry_run {
        let [_, snapshot_flag, path, cmdline_flag, cmdline] = args else {
            return Err("usage: veg-install --dry-run --snapshot <file> --cmdline <str>".into());
        };
        if snapshot_flag != "--snapshot" || cmdline_flag != "--cmdline" {
            return Err("usage: veg-install --dry-run --snapshot <file> --cmdline <str>".into());
        }
        (
            fs::read_to_string(path).map_err(|e| e.to_string())?,
            cmdline.clone(),
        )
    } else {
        if !args.is_empty() {
            return Err("unexpected installer arguments".into());
        }
        // Guard direct invocation as well as the systemd unit condition.
        let cmdline = fs::read_to_string("/proc/cmdline").map_err(|e| e.to_string())?;
        if !is_live(args, &cmdline) {
            return Err("missing live installer marker veg.install".into());
        }
        LIVE.store(true, Ordering::SeqCst);
        execute(Command::new("udevadm").args(["settle", "--timeout=30"]))?;
        (probe()?, cmdline)
    };
    // The raw probe goes to the journal and serial console only; the screen gets the summary.
    eprintln!("VegetableOS: Full disk snapshot: {json}");
    "(see the full disk snapshot in the journal and serial console)".clone_into(candidates);
    let snapshot = Snapshot::parse(&json).map_err(|e| e.to_string())?;
    *candidates = snapshot.candidates();
    *drives = snapshot.drives();
    let serial = parse_cmdline(&cmdline).map_err(|e| e.to_string())?;
    let boot = if dry_run {
        None
    } else {
        Some(boot_device(&snapshot).map_err(|e| e.to_string())?.clone())
    };
    let config = boot.as_ref().map(media::read).transpose()?.flatten();
    *NEW_STICK.lock().unwrap_or_else(PoisonError::into_inner) =
        config.as_ref().map(|c| new_stick(&c.parsed));
    let dmi = fs::read_to_string("/sys/class/dmi/id/product_uuid").unwrap_or_default();
    let dmi = dmi.trim();
    let choose = |snapshot: &Snapshot| match (&config, &boot) {
        (Some(c), Some(boot)) => match &c.parsed {
            MediaConfig::Single(c) => select_target(snapshot, &c.install.target, &boot.name),
            MediaConfig::Fleet(c) => select_fleet(snapshot, c, dmi, &boot.name),
        },
        _ => select(snapshot, serial),
    };
    SELECTING.store(true, Ordering::SeqCst);
    let disk = choose(&snapshot).map_err(|e| e.to_string())?;
    let storage = match (&config, &boot) {
        (Some(c), Some(boot)) => match &c.parsed {
            MediaConfig::Single(c) => c.install.storage.clone(),
            MediaConfig::Fleet(c) => veg_install::fleet_override(&snapshot, c, dmi, &boot.name)
                .map_err(|e| e.to_string())?
                .and_then(|o| o.storage.clone())
                .or_else(|| c.fleet.install.storage.clone()),
        },
        _ => None,
    };
    let storage = storage.as_ref();
    storage.map_or(Ok(()), Storage::validate)?;
    let root_gib = Storage::root_size(storage, disk.size);
    let config_target = match (&config, &boot) {
        (Some(c), Some(boot)) => Some(match &c.parsed {
            MediaConfig::Single(c) => &c.install.target,
            MediaConfig::Fleet(c) => veg_install::fleet_override(&snapshot, c, dmi, &boot.name)
                .map_err(|e| e.to_string())?
                .and_then(|o| o.target.as_ref())
                .unwrap_or(&c.fleet.install.target),
        }),
        _ => None,
    };
    let reason = match config_target {
        Some(veg_common::install_config::Target::Largest(_)) => {
            "config: largest internal SSD with wipe = true (within 2% is a tie)"
        }
        Some(veg_common::install_config::Target::Blank(_)) => "config: unique blank disk",
        Some(veg_common::install_config::Target::Serial(_)) => {
            "config: exact serial (data erase authorised)"
        }
        Some(veg_common::install_config::Target::Rule(_)) => {
            "config: unique bus/size/model rule with wipe = true"
        }
        None if serial.is_some() => "explicit veg.disk serial",
        None => "generic: unique blank disk",
    };
    log(&format!(
        "Chosen disk {}: model={} serial={} size={} bytes bus={}; {reason}",
        disk.name,
        veg_install::terminal_text(disk.model.as_deref().unwrap_or("unknown")),
        veg_install::terminal_text(disk.serial.as_deref().unwrap_or("unknown")),
        disk.size,
        veg_install::terminal_text(disk.tran.as_deref().unwrap_or(
            if disk.name.starts_with("/dev/vd") {
                "virtio"
            } else {
                "unknown"
            }
        ))
    ));
    if let Some(root) = root_gib {
        log(&format!(
            "Storage plan: {root} GiB for the OS, about {} GiB for workspaces.",
            (disk.size >> 30).saturating_sub(root + 2)
        ));
    } else {
        log(&format!(
            "NO workspace pool: disk too small. The OS gets the whole disk, and this machine cannot run workspaces. Sizes: {}.",
            Storage::summary(storage)
        ));
    }
    SELECTED.store(true, Ordering::SeqCst);
    eprintln!("VegetableOS: Candidate disks: {candidates}");
    if dry_run {
        log(&format!("Selected {}", disk.name));
        println!("{}", disk.name);
        return Ok(());
    }
    // The kernel registers this device only when the processor and firmware allow virtual machines.
    if !Path::new("/sys/class/misc/kvm").exists() {
        log(VIRTUALISATION_OFF);
    }
    if !fs::metadata(format!("{LAYOUT}/index.json")).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return Err(format!("missing or empty installation payload {LAYOUT}"));
    }
    // Re-probe and re-select immediately before the destructive step; the disk must be
    // the same device with the same serial and size, or we abort.
    execute(Command::new("udevadm").args(["settle", "--timeout=30"]))?;
    let fresh = Snapshot::parse(&probe()?).map_err(|e| e.to_string())?;
    if let Some(boot) = &boot
        && boot_device(&fresh).map_err(|e| e.to_string())? != boot
    {
        return Err("boot device changed between probes".into());
    }
    let again = choose(&fresh).map_err(|e| e.to_string())?;
    if again != disk {
        return Err(format!(
            "selected disk changed between probes ({} -> {}); refusing to write",
            disk.name, again.name
        ));
    }
    if let Some(config) = &config
        && let MediaConfig::Fleet(fleet) = &config.parsed
        && let Some(claim) = &fleet.claim
        && let Some(reason) =
            veg_install::fleet::claim_refusal(claim, disk.serial.as_deref().unwrap_or(""), dmi)
    {
        return Err(reason.into());
    }
    if disk.ro {
        return Err("install target is read-only; refusing to install".into());
    }
    // Serial targets explicitly authorise erasure in the existing config schema;
    // generic veg.disk hints do not authorise releasing active storage.
    let wipe = release::wipe_authorised(config_target);
    let force = release::force_authorised(config_target)
        || cmdline
            .split_ascii_whitespace()
            .any(|a| a == "veg.force" || a == "veg.force_wipe");
    if wipe {
        log(&format!(
            "config authorises wiping serial={} model={}{}",
            veg_install::terminal_text(disk.serial.as_deref().unwrap_or("unknown")),
            veg_install::terminal_text(disk.model.as_deref().unwrap_or("unknown")),
            if force {
                " (force wipe authorised)"
            } else {
                ""
            }
        ));
    }
    release::release(
        Path::new("/sys"),
        Path::new("/proc"),
        &disk.name,
        wipe,
        force,
        |message| log(&veg_install::terminal_text(message)),
        |program, args| {
            if program != "pvs" {
                let action = match program {
                    "swapoff" => "Turning off swap on the target disk",
                    "vgchange" => {
                        "Deactivating the target volume group, thin pools and logical volumes"
                    }
                    "wipefs" | "lvs" => "Inspecting target storage (read-only)",
                    _ => "Waiting for target storage release",
                };
                log(&format!("{action}: {program} {}", args.join(" ")));
            }
            let output = Command::new("timeout")
                .args(["--signal=KILL", "120", program])
                .args(args)
                .env("LC_ALL", "C")
                .output()
                .map_err(|e| e.to_string())?;
            if !output.status.success() {
                return Err(format!(
                    "{program} failed while releasing target storage: {}",
                    String::from_utf8_lossy(&output.stderr)
                ));
            }
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        },
    )?;
    // Brief kernel-enforced writable/exclusive probe, closed before bootc.
    drop(
        rustix::fs::open(
            &disk.name,
            rustix::fs::OFlags::RDWR | rustix::fs::OFlags::EXCL | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|_| "install target is not writable or is busy; refusing to install")?,
    );
    // A failed claim never reaches bootc. Keep the exclusive device handle alive
    // until all installed state has been carried and synced.
    let mut claim_guard = None;
    let mut handoff = None;
    if let (Some(config), Some(boot)) = (&config, &boot)
        && let MediaConfig::Fleet(fleet) = &config.parsed
    {
        if fleet.hub.is_some() {
            claim_guard = Some(media::claim_lock(boot, config)?);
        }
        let serial = disk
            .serial
            .as_deref()
            .ok_or("fleet target requires a disk serial")?;
        let model = fs::read_to_string("/sys/class/dmi/id/product_name")
            .unwrap_or_else(|_| "machine".into());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "invalid clock")?
            .as_secs();
        let (prepared, marker) =
            veg_install::fleet::Handoff::prepare(fleet, serial, dmi, model.trim(), now)?;
        if let Some(marker) = marker {
            // An attempted media replacement can have consumed the hub block
            // even when its verification fails; recovery must never restore it.
            media::claim(
                claim_guard.as_mut().ok_or("missing claim lock")?,
                config,
                marker,
                || HUB_CLAIMED.store(true, Ordering::SeqCst),
            )?;
            log("Fleet hub claimed: hub block erased; claim marker and identity readback verified");
        } else {
            log(
                "Fleet stick already claimed: installing node. This PC joins the hub this stick set up; it does not become a hub.",
            );
        }
        handoff = Some(prepared.encode()?);
    }
    let target = stable_path(&disk).unwrap_or_else(|| PathBuf::from(&disk.name));
    let target = target.to_str().ok_or("non-UTF-8 device path")?.to_owned();
    let mut command = install_command(&target, root_gib);
    log(&format!(
        "Selected {} ({}); command: {command:?}",
        disk.name, target
    ));
    WRITE_STARTED.store(true, Ordering::SeqCst);
    install(&mut command)?;
    let mut created_pool = None;
    if let Some(root) = root_gib {
        let installed = Snapshot::parse(&probe()?).map_err(|e| e.to_string())?;
        let same = installed.blockdevices.iter().any(|d| {
            d.name == disk.name
                && d.serial == disk.serial
                && d.size == disk.size
                && d.major_minor == disk.major_minor
                && !d.ro
        });
        if !same {
            return Err("target disk identity changed after bootc".into());
        }
        // Use the physical path whose serial/size/major:minor we just checked;
        // a by-id alias may have been retargeted since bootc opened it.
        created_pool = Some(storage::reserve(&disk.name, root, disk.size)?);
        log(
            "Reserved vegetableos-pool: GPT Linux LVM, blank signatures and root extent verified; pool setup will run automatically after boot.",
        );
    }
    if let (Some(config), Some(boot)) = (&config, &boot) {
        execute(Command::new("udevadm").args(["settle", "--timeout=30"]))?;
        media::carry_state(
            &disk,
            &Snapshot::parse(&probe()?).map_err(|e| e.to_string())?,
            Some(
                handoff
                    .as_deref()
                    .map_or(config.text.as_str(), String::as_str),
            ),
            created_pool.as_deref(),
        )?;
        log("private config carried to installed system for one-shot first boot");
        let media_snapshot = Snapshot::parse(&probe()?).map_err(|e| e.to_string())?;
        if boot_device(&media_snapshot).map_err(|e| e.to_string())? != boot {
            return Err("boot device changed before config wipe".into());
        }
        if matches!(config.parsed, MediaConfig::Fleet(_)) {
            log("Fleet profile retained on VEGCONFIG; stick stays sensitive until veg iso scrub");
        } else if media::wipe(boot, &config.partition)? {
            log("VEGCONFIG zeroed and readback verified");
        } else {
            log(
                "WARNING: boot medium is read-only and STILL HOLDS SECRETS. Secure or destroy the personalised optical medium.",
            );
        }
    }
    if config.is_none() && created_pool.is_some() {
        media::carry_state(
            &disk,
            &Snapshot::parse(&probe()?).map_err(|e| e.to_string())?,
            None,
            created_pool.as_deref(),
        )?;
    }
    drop(claim_guard);
    log(
        "installation complete. Remove the installer medium, then power the machine on. This PC now turns itself off.",
    );
    execute(Command::new("systemctl").arg("poweroff"))
}

#[allow(clippy::too_many_lines)] // Ordered console reporting and fail-closed poweroff.
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--auto-pool"] {
        let result = firstboot::automatic_pool(Path::new("/"), |program, args| {
            let out = Command::new("timeout")
                .args(["--signal=KILL", "180", program])
                .args(args)
                .output()
                .map_err(|_| "command")?;
            if out.status.success() {
                Ok(())
            } else {
                Err("command")
            }
        });
        if let Err(reason) = result {
            log(reason);
        }
        return ExitCode::SUCCESS;
    }
    if args == ["--firstboot"] {
        LIVE.store(true, Ordering::SeqCst);
        let root = fs::read_to_string("/proc/self/status").is_ok_and(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(2))
                == Some("0")
        });
        if !root {
            log("firstboot: failed:requires-root");
            return ExitCode::FAILURE;
        }
        let result = firstboot::consume(Path::new("/"), |program, args| {
            // No child output is forwarded to the journal (including errors).
            let out = Command::new(program)
                .args(args)
                .output()
                .map_err(|_| "command")?;
            if out.status.success() {
                Ok(())
            } else {
                Err("command")
            }
        });
        match result {
            Ok(()) => {
                log("firstboot: ok");
                if Path::new("/var/lib/vegetableos/fleet.json").exists()
                    && fs::read_to_string("/etc/vegetableos/role").is_ok_and(|s| s.trim() == "node")
                {
                    log(
                        "Fleet node waiting for hub and owner approval; install success is not adoption.",
                    );
                }
                if let Ok(status) = fs::read_to_string("/var/lib/vegetableos/tunnel-result") {
                    log(status.trim());
                }
                return ExitCode::SUCCESS;
            }
            Err(step) => {
                log(&format!("firstboot: failed:{step}"));
                return ExitCode::FAILURE;
            }
        }
    }
    let mut candidates = "(probe unavailable)".into();
    let mut drives = "\n  not read yet".into();
    match run(&args, &mut candidates, &mut drives) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Every detail goes to the journal and serial console; the screen gets the summary.
            // Selection errors carry the list; after selection it was already printed.
            if error.contains("Candidate disks:") || SELECTED.load(Ordering::SeqCst) {
                eprintln!("VegetableOS: installation aborted: {error}");
            } else {
                eprintln!(
                    "VegetableOS: installation aborted: {error}\nCandidate disks: {candidates}"
                );
            }
            // Dry runs are always safe on a development host, including bad args.
            let live = LIVE.load(Ordering::SeqCst);
            if live {
                let written = WRITE_STARTED.load(Ordering::SeqCst);
                let new_stick = *NEW_STICK.lock().unwrap_or_else(PoisonError::into_inner);
                log(&stopped(
                    &error,
                    &advice(&drives, new_stick),
                    &drives,
                    written,
                ));
                let wait = abort_wait(&fs::read_to_string("/proc/cmdline").unwrap_or_default());
                if wait > 0 {
                    let minutes = wait.div_ceil(60);
                    let unit = if minutes == 1 { "minute" } else { "minutes" };
                    log(&format!("Powering off in {minutes} {unit}."));
                    std::thread::sleep(Duration::from_secs(wait));
                }
            }
            if live && let Err(error) = execute(Command::new("systemctl").arg("poweroff")) {
                log(&format!(
                    "poweroff failed: {error}; installer remains stopped"
                ));
                loop {
                    std::thread::sleep(Duration::from_secs(60));
                }
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sysfs_requires_known_nonremovable_disk_and_excludes_usb_ancestors() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let bus = root.path().join("pci/controller");
        let disk = bus.join("block/sda");
        fs::create_dir_all(&disk).unwrap();
        assert!(!internal_sysfs(&disk));
        fs::write(disk.join("removable"), "0\n").unwrap();
        assert!(internal_sysfs(&disk));
        symlink("/sys/bus/usb", bus.join("subsystem")).unwrap();
        assert!(!internal_sysfs(&disk));
        fs::remove_file(bus.join("subsystem")).unwrap();
        for value in ["1\n", "", "unknown"] {
            fs::write(disk.join("removable"), value).unwrap();
            assert!(!internal_sysfs(&disk));
        }
    }

    #[test]
    fn sysfs_rejects_external_facing_pci_ancestor() {
        let root = tempfile::tempdir().unwrap();
        let port = root.path().join("pci/port");
        let disk = port.join("nvme/nvme0/nvme0n1");
        fs::create_dir_all(&disk).unwrap();
        fs::write(disk.join("removable"), "0\n").unwrap();
        fs::write(port.join("external_facing"), "1\n").unwrap();
        assert!(!internal_sysfs(&disk));
    }

    #[test]
    fn fake_sysfs_tunnelled_nvme_and_global_thunderbolt_guard() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let sys = root.path();
        let devices = sys.join("bus/thunderbolt/devices");
        fs::create_dir_all(devices.join("domain0")).unwrap();
        fs::create_dir_all(devices.join("0-0")).unwrap();
        fs::create_dir_all(sys.join("class/block")).unwrap();
        let internal = sys.join("devices/pci0000:00/0000:00:01.0/nvme/nvme0/nvme0n1");
        let external_port = sys.join("devices/pci0000:00/0000:00:02.0");
        let external = external_port.join("nvme/nvme1/nvme1n1");
        for (name, path) in [("nvme0n1", &internal), ("nvme1n1", &external)] {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("removable"), "0\n").unwrap();
            symlink(path, sys.join("class/block").join(name)).unwrap();
        }
        // PCIe tunnel has no USB parent and misleading lsblk hotplug=false.
        symlink(devices.join("0-0"), external_port.join("usb4_port")).unwrap();
        let disk = |name: &str, size: u64| {
            serde_json::json!({
                "name": name, "size": size, "type": "disk", "serial": name,
                "fstype": null, "pttype": "gpt", "mountpoints": [null], "tran": "nvme",
                "rota": false, "rm": false, "hotplug": false
            })
        };
        let mut json = serde_json::json!({"blockdevices": [
            disk("/dev/nvme0n1", 128 << 30), disk("/dev/nvme1n1", 1024 << 30)
        ]});
        let target = serde_json::from_value(serde_json::json!({
            "version": 1, "largest": "internal-ssd", "wipe": true
        }))
        .unwrap();
        let choose = |json: &serde_json::Value| {
            select_target(
                &Snapshot::parse(&json.to_string()).unwrap(),
                &target,
                "/dev/sda",
            )
        };
        probe_safety(&mut json, sys).unwrap();
        assert_eq!(json["thunderbolt_attached"], false);
        assert_eq!(json["blockdevices"][1]["internal"], false);
        // The larger tunnelled disk is not provably internal, so a smaller
        // internal disk is never erased in its place.
        let err = choose(&json).unwrap_err().to_string();
        assert!(err.contains("/dev/nvme1n1"));
        assert!(err.contains("could not be proved"));
        fs::create_dir(devices.join("0-1")).unwrap();
        probe_safety(&mut json, sys).unwrap();
        let err = choose(&json).unwrap_err().to_string();
        assert!(err.contains("Thunderbolt/USB4"));
        assert!(err.contains("unplug all external storage"));
        // Even with no external disk at all, any external router blocks the target.
        json["blockdevices"].as_array_mut().unwrap().pop();
        assert!(choose(&json).is_err());
        fs::remove_dir(devices.join("0-1")).unwrap();
        probe_safety(&mut json, sys).unwrap();
        assert_eq!(choose(&json).unwrap().name, "/dev/nvme0n1");
        // The host router's own on-board retimers are not external devices, but a
        // device router's retimers (and malformed names) are.
        fs::create_dir(devices.join("0-0:1.1")).unwrap();
        probe_safety(&mut json, sys).unwrap();
        assert_eq!(json["thunderbolt_attached"], false);
        for external in ["0-1:1.1", "0-0:1", "0-0:x.1"] {
            fs::create_dir(devices.join(external)).unwrap();
            probe_safety(&mut json, sys).unwrap();
            assert_eq!(json["thunderbolt_attached"], true, "{external}");
            fs::remove_dir(devices.join(external)).unwrap();
        }
        fs::remove_dir(devices.join("0-0:1.1")).unwrap();
        // Unknown topology must not permit a wipe.
        fs::remove_dir(devices.join("0-0")).unwrap();
        symlink(sys.join("missing"), devices.join("0-0")).unwrap();
        probe_safety(&mut json, sys).unwrap();
        assert!(json["thunderbolt_attached"].is_null());
        assert!(choose(&json).is_err());
    }

    #[test]
    fn sysfs_rejects_pci_removable_and_thunderbolt_subsystems_at_any_ancestor() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let port = root.path().join("pci/port");
        let disk = port.join("nvme/nvme0/nvme0n1");
        fs::create_dir_all(&disk).unwrap();
        fs::write(disk.join("removable"), "0\n").unwrap();
        for value in ["removable", "unknown", "1"] {
            fs::write(port.join("removable"), value).unwrap();
            assert!(!internal_sysfs(&disk));
        }
        fs::write(port.join("removable"), "fixed").unwrap();
        assert!(internal_sysfs(&disk));
        for bus in ["thunderbolt", "usb4"] {
            symlink(format!("/sys/bus/{bus}"), port.join("subsystem")).unwrap();
            assert!(!internal_sysfs(&disk));
            fs::remove_file(port.join("subsystem")).unwrap();
        }
        fs::write(port.join("external_facing"), "unknown").unwrap();
        assert!(!internal_sysfs(&disk));
    }

    #[test]
    fn raid_mode_storage_detects_only_raid_class_controllers() {
        let root = tempfile::tempdir().unwrap();
        let devices = root.path();
        assert!(!raid_mode_storage(&devices.join("missing")));
        for (name, class) in [
            ("0000:00:17.0", "0x010601\n"),
            ("0000:01:00.0", "0x010802\n"),
        ] {
            fs::create_dir_all(devices.join(name)).unwrap();
            fs::write(devices.join(name).join("class"), class).unwrap();
        }
        assert!(!raid_mode_storage(devices));
        fs::write(devices.join("0000:00:17.0").join("class"), "0x010400\n").unwrap();
        assert!(raid_mode_storage(devices));
        // Intel VMD shares the RAID class but exposes its disks: no hint.
        let drivers = root.path().join("drivers/vmd");
        fs::create_dir_all(&drivers).unwrap();
        std::os::unix::fs::symlink(&drivers, devices.join("0000:00:17.0").join("driver")).unwrap();
        assert!(!raid_mode_storage(devices));
    }

    #[test]
    fn only_a_marked_non_dry_run_is_live() {
        let none: [String; 0] = [];
        assert!(is_live(&none, "quiet veg.install console=ttyS0"));
        assert!(!is_live(&none, "quiet console=ttyS0"));
        assert!(!is_live(&["--dry-run".into()], "veg.install"));
        assert!(!is_live(&none, "veg.installer"));
    }

    #[test]
    fn a_stopped_install_ends_with_what_to_do() {
        let text = stopped(
            "found no disk\nCandidate disks: \n  many facts",
            "plug one in.",
            "\n  none found",
            false,
        );
        assert_eq!(
            text,
            "INSTALLATION STOPPED\n\nWhat happened: found no disk\nWhat to do: plug one in.\n\nDisks in this PC:\n  none found\n\nNothing was written."
        );
        // An error that knows better keeps its own advice.
        let text = stopped(veg_install::fleet::RECOVERY, "GENERIC ADVICE", "", true);
        assert_eq!(text.matches("What to do: ").count(), 1);
        assert!(!text.contains("GENERIC ADVICE") && text.contains("MAY HAVE BEEN MODIFIED"));
    }

    #[test]
    fn a_pc_without_a_usable_drive_is_not_told_to_choose_one() {
        SELECTING.store(true, Ordering::SeqCst);
        let stick = "\n  8 GB, Stick, serial 1: in use, or the installer stick";
        for drives in [
            "\n  none found",
            stick,
            "\n  32 GB, SSD, serial 2: too small",
        ] {
            assert!(
                advice(drives, None)
                    .starts_with("check that a drive of 64 GiB or more is connected")
            );
        }
        for state in ["empty", "holds data"] {
            let advice = advice(&format!("{stick}\n  512 GB, SSD, serial 3: {state}"), None);
            assert!(advice.contains("veg.disk=<serial>"));
        }
        // The new stick must do what this one did: a new hub would strand the other PCs.
        let text = include_str!("../../veg-common/tests/fixtures/fleet-v2.toml");
        let Ok(MediaConfig::Fleet(mut stick)) = MediaConfig::parse(text) else {
            panic!("fleet expected")
        };
        let again = |stick: &veg_common::install_config::fleet::FleetConfig| {
            let command = new_stick(&MediaConfig::Fleet(stick.clone()));
            advice("\n  512 GB, SSD, serial 3: holds data", Some(command))
        };
        assert!(again(&stick).starts_with("run `veg iso personalize`"));
        stick.restore = Some(Box::new(veg_common::recovery::Restore {
            created: 1,
            hostname: "veg-hub-01".into(),
            identity: String::new().into(),
            credential: String::new().into(),
            owner: String::new(),
            state: std::collections::BTreeMap::new(),
        }));
        assert!(again(&stick).starts_with("run `veg recover stick`"));
        HUB_CLAIMED.store(true, Ordering::SeqCst);
        let claimed = again(&stick);
        assert!(
            claimed.starts_with("a stick can set up a hub only once, so run `veg recover stick`")
        );
        assert!(claimed.contains("--wipe-disk"));
        HUB_CLAIMED.store(false, Ordering::SeqCst);
        stick.restore = None;
        stick.hub = None;
        stick.claim = Some(veg_common::install_config::fleet::Claim {
            dmi_uuid: None,
            serial: "HUB-DISK".into(),
            claimed_at: 1,
            hub_public_key: "ab".repeat(32),
        });
        assert!(again(&stick).starts_with("run `veg iso add`"));
        SELECTING.store(false, Ordering::SeqCst);
    }

    #[test]
    fn abort_wait_parsing() {
        assert_eq!(abort_wait("quiet veg.install"), DEFAULT_ABORT_WAIT);
        assert_eq!(abort_wait("veg.install veg.abort_wait=0"), 0);
        assert_eq!(abort_wait("veg.abort_wait=nope"), DEFAULT_ABORT_WAIT);
    }

    #[test]
    fn large_install_limits_root_using_supported_bootc_option() {
        let command = install_command("/dev/vda", Some(100));
        let args = command.get_args().collect::<Vec<_>>();
        assert!(args.windows(2).any(|p| p == ["--root-size", "100G"]));
    }

    #[test]
    fn installation_is_scoped_to_one_validated_device_and_local_archive() {
        let command = install_command("/dev/vda", None);
        assert_eq!(command.get_program(), "bootc");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                "install",
                "to-disk",
                "--wipe",
                "--bootloader",
                "systemd",
                "--filesystem",
                "ext4",
                "--source-imgref",
                "oci:/run/initramfs/live/veg/image:veg",
                "--target-transport",
                "oci",
                "--target-imgref",
                LAYOUT_REF,
                "--skip-fetch-check",
                "--karg=console=tty0",
                "--karg=console=ttyS0,115200",
                "/dev/vda",
            ]
        );
    }
}
