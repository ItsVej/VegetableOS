//! The live service's only destructive operation is bootc on the selected disk.

use std::{
    fs,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use veg_install::{Device, Snapshot, boot_device, firstboot, parse_cmdline, select, select_target};
mod media;

/// OCI image *directory* layout on the read-only ISO. bootc reads blobs in place; an
/// `oci-archive` would first be untarred into the live system's RAM-backed /var/tmp.
const LAYOUT: &str = "/run/initramfs/live/veg/image";
const LAYOUT_REF: &str = "/run/initramfs/live/veg/image:veg";
const LSBLK_COLUMNS: &str = "NAME,TYPE,SIZE,SERIAL,FSTYPE,PTTYPE,MOUNTPOINTS,TRAN,MODEL,MAJ:MIN";
/// Seconds an abort diagnostic stays on screen before power-off (owner must read the serials).
const DEFAULT_ABORT_WAIT: u64 = 600;

/// Set immediately before bootc runs: from then on the disk may have been modified.
static WRITE_STARTED: AtomicBool = AtomicBool::new(false);
/// Set once a disk was selected; the `veg.disk` hint only helps for selection failures.
static SELECTED: AtomicBool = AtomicBool::new(false);
/// Set just before selection runs; together with `SELECTED` it scopes the `veg.disk` hint.
static SELECTING: AtomicBool = AtomicBool::new(false);
/// Only a confirmed live installer (booted with `veg.install`) writes to the screen, waits
/// and powers off. A bare invocation on a dev host never does.
static LIVE: AtomicBool = AtomicBool::new(false);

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
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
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

fn install_command(name: &str) -> Command {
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
    command
}

#[allow(clippy::too_many_lines)] // Keep validation and destructive write ordering together.
fn run(args: &[String], candidates: &mut String) -> Result<(), String> {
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
    SELECTING.store(true, Ordering::SeqCst);
    let serial = parse_cmdline(&cmdline).map_err(|e| e.to_string())?;
    let boot = if dry_run {
        None
    } else {
        Some(boot_device(&snapshot).map_err(|e| e.to_string())?.clone())
    };
    let config = boot.as_ref().map(media::read).transpose()?.flatten();
    let choose = |snapshot: &Snapshot| match (&config, &boot) {
        (Some(c), Some(boot)) => select_target(snapshot, &c.parsed.install.target, &boot.name),
        _ => select(snapshot, serial),
    };
    let disk = choose(&snapshot).map_err(|e| e.to_string())?;
    let reason = match config.as_ref().map(|c| &c.parsed.install.target) {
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
    log(&format!("Chosen disk {}: {reason}", disk.name));
    SELECTED.store(true, Ordering::SeqCst);
    log(&format!("Candidate disks: {candidates}"));
    if dry_run {
        log(&format!("Selected {}", disk.name));
        println!("{}", disk.name);
        return Ok(());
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
    let target = stable_path(&disk).unwrap_or_else(|| PathBuf::from(&disk.name));
    let target = target.to_str().ok_or("non-UTF-8 device path")?.to_owned();
    let mut command = install_command(&target);
    log(&format!(
        "Selected {} ({}); command: {command:?}",
        disk.name, target
    ));
    WRITE_STARTED.store(true, Ordering::SeqCst);
    execute(&mut command)?;
    if let (Some(config), Some(boot)) = (&config, &boot) {
        execute(Command::new("udevadm").args(["settle", "--timeout=30"]))?;
        media::carry(
            &disk,
            &Snapshot::parse(&probe()?).map_err(|e| e.to_string())?,
            config,
        )?;
        log("private config carried to installed system for one-shot first boot");
        let media_snapshot = Snapshot::parse(&probe()?).map_err(|e| e.to_string())?;
        if boot_device(&media_snapshot).map_err(|e| e.to_string())? != boot {
            return Err("boot device changed before config wipe".into());
        }
        if media::wipe(boot, &config.partition)? {
            log("VEGCONFIG zeroed and readback verified");
        } else {
            log(
                "WARNING: boot medium is read-only and STILL HOLDS SECRETS. Secure or destroy the personalised optical medium.",
            );
        }
    }
    log("installation complete. Remove the installer medium, then power the machine on.");
    execute(Command::new("systemctl").arg("poweroff"))
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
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
                if Path::new("/etc/cloudflared/config.yml").exists()
                    && !Path::new("/etc/cloudflared/ACCESS-POLICY-VERIFIED").exists()
                {
                    log("Tunnel disabled: awaiting the owner's Access check (T15 step 6).");
                    log(
                        "At the console or over key-only LAN SSH, verify Access, then run as root:",
                    );
                    log(firstboot::ACCESS_CHECK_COMMAND);
                    log("Then: systemctl enable --now vegetableos-cloudflared.service");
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
    match run(&args, &mut candidates) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Selection errors carry the list; after selection it was already printed.
            if error.contains("Candidate disks:") || SELECTED.load(Ordering::SeqCst) {
                log(&format!("installation aborted: {error}"));
            } else {
                log(&format!(
                    "installation aborted: {error}\nCandidate disks: {candidates}"
                ));
            }
            // Dry runs are always safe on a development host, including bad args.
            let live = LIVE.load(Ordering::SeqCst);
            if live {
                let wait = abort_wait(&fs::read_to_string("/proc/cmdline").unwrap_or_default());
                if wait > 0 {
                    let state = if WRITE_STARTED.load(Ordering::SeqCst) {
                        "The selected disk MAY HAVE BEEN MODIFIED (bootc had started)."
                    } else {
                        "Nothing was written."
                    };
                    let hint = if SELECTED.load(Ordering::SeqCst)
                        || !SELECTING.load(Ordering::SeqCst)
                    {
                        ""
                    } else {
                        " To install to a disk that holds data, reboot this medium, press `e` in the boot \
                         menu and append veg.disk=<serial> to the options, then press Enter."
                    };
                    let minutes = wait.div_ceil(60);
                    let unit = if minutes == 1 { "minute" } else { "minutes" };
                    log(&format!("{state}{hint} Powering off in {minutes} {unit}."));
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
    fn only_a_marked_non_dry_run_is_live() {
        let none: [String; 0] = [];
        assert!(is_live(&none, "quiet veg.install console=ttyS0"));
        assert!(!is_live(&none, "quiet console=ttyS0"));
        assert!(!is_live(&["--dry-run".into()], "veg.install"));
        assert!(!is_live(&none, "veg.installer"));
    }

    #[test]
    fn abort_wait_parsing() {
        assert_eq!(abort_wait("quiet veg.install"), DEFAULT_ABORT_WAIT);
        assert_eq!(abort_wait("veg.install veg.abort_wait=0"), 0);
        assert_eq!(abort_wait("veg.abort_wait=nope"), DEFAULT_ABORT_WAIT);
    }

    #[test]
    fn installation_is_scoped_to_one_validated_device_and_local_archive() {
        let command = install_command("/dev/vda");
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
