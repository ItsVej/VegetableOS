//! Offline ISO personalisation. Only the validated third GPT partition is changed.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
use veg_common::install_config::{InstallConfig, fleet::MediaConfig};
mod device;
use zeroize::Zeroizing;

use crate::fat;
mod github;
pub(crate) mod wizard;
use std::sync::atomic::{AtomicBool, Ordering};
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
fn install_interrupt_handler() -> Result<(), String> {
    ctrlc::set_handler(|| INTERRUPTED.store(true, Ordering::Relaxed)).map_err(|e| e.to_string())
}
fn check_interrupted() -> Result<(), String> {
    if INTERRUPTED.load(Ordering::Relaxed) {
        Err("Setup cancelled. No partial ISO was kept.".into())
    } else {
        Ok(())
    }
}
fn validate_input(path: &Path) -> Result<(), String> {
    let mut source = File::open(path).map_err(|e| e.to_string())?;
    let partition = locate(&mut source)?;
    read_config(&mut source, &partition)?;
    Ok(())
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn save_config(path: &Path, text: &str) -> Result<(), String> {
    let mut temp = tempfile::NamedTempFile::new_in(parent(path)).map_err(|e| e.to_string())?;
    temp.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    check_interrupted()?;
    temp.persist_noclobber(path)
        .map_err(|e| e.error.to_string())?;
    Ok(())
}
pub const USAGE: &str = "usage: veg iso personalize [--iso <generic>] [--config <vegos.toml>] [--hub-block <hub.toml>] [--out <personal> | --device <disk> [--erase ERASE]] [--fleet] [--plain] | veg iso inspect <iso> | veg iso scrub [--full] <device|iso>";
#[cfg(test)]
use veg_common::media::{BASIC_DATA, number};
use veg_common::media::{Partition, locate, read_config};

#[derive(serde::Deserialize)]
struct Version {
    version: u32,
}
fn load_config(path: &Path, hub: Option<&Path>) -> Result<Zeroizing<String>, String> {
    let mut text = Zeroizing::new(String::new());
    File::open(path)
        .map_err(|_| "cannot open config")?
        .take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "cannot read UTF-8 config")?;
    if text.len() > 1024 * 1024 {
        return Err("config exceeds 1 MiB".into());
    }
    let Some(path) = hub else {
        return Ok(text);
    };
    let version: Version = toml::from_str(&text).map_err(|_| "invalid config schema")?;
    let encoded = match version.version {
        1 => {
            let mut config: InstallConfig = toml::from_str(&text).map_err(|_| "invalid config schema")?;
            config.cloudflare = Some(crate::cloudflare::files::import(path, None)?);
            toml::to_string(&config)
        }
        2 => {
            let mut config: veg_common::install_config::fleet::FleetConfig = toml::from_str(&text).map_err(|_| "invalid fleet config schema")?;
            if config.claim.is_some() { return Err("cannot import a hub block into claimed media; start from an unclaimed fleet profile".into()); }
            config.hub = Some(crate::cloudflare::files::import(path, Some(&config.fleet.id))?);
            toml::to_string(&config)
        }
        _ => return Err("unsupported config version".into()),
    }.map_err(|_| "cannot encode imported config")?;
    let encoded = Zeroizing::new(encoded);
    MediaConfig::parse(&encoded)?;
    Ok(encoded)
}
fn personalize(
    input: &Path,
    config: &Path,
    output: &Path,
    fleet: bool,
    hub: Option<&Path>,
) -> Result<(), String> {
    let text = load_config(config, hub)?;
    let is_fleet = matches!(MediaConfig::parse(&text)?, MediaConfig::Fleet(_));
    if fleet && !is_fleet {
        return Err("--fleet needs a version 2 config".into());
    }
    let p = personalize_text(input, &text, output)?;
    println!(
        "Personalised ISO verified; VEGCONFIG bytes {}..{}. Treat media like a password.{}",
        p.offset,
        p.offset + p.size,
        if is_fleet {
            " Fleet media stay sensitive until scrubbed. A second stick would also try to become the hub."
        } else {
            ""
        }
    );
    Ok(())
}
fn personalize_text(input: &Path, text: &str, output: &Path) -> Result<Partition, String> {
    personalize_text_with_progress(input, text, output, |_, _| {})
}
fn personalize_text_with_progress(
    input: &Path,
    text: &str,
    output: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<Partition, String> {
    check_interrupted()?;
    let mut source = File::open(input).map_err(|e| e.to_string())?;
    let p = locate(&mut source)?;
    if std::fs::symlink_metadata(output).is_ok() {
        return Err("Output already exists; choose a new path.".into());
    }
    let _config = MediaConfig::parse(text)?;
    let bytes = fat::image(text)?;
    if fat::config(&bytes)?.as_ref().map(|s| s.as_str()) != Some(text) {
        return Err("FAT verification failed".into());
    }
    // Private staging file in the destination directory; publish only after
    // verification, without replacing existing files. Ctrl-C follows this same
    // error path, letting NamedTempFile remove the incomplete staging file.
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent(output)).map_err(|e| e.to_string())?;
    let dest = temporary.as_file_mut();
    let result: Result<(), String> = (|| {
        source.rewind().map_err(|e| e.to_string())?;
        let total = source.metadata().map_err(|e| e.to_string())?.len();
        let mut done = 0;
        let mut buffer = Zeroizing::new(vec![0; 1024 * 1024]);
        loop {
            check_interrupted()?;
            let n = source.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            dest.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            progress(done, total * 2);
        }
        dest.seek(SeekFrom::Start(p.offset))
            .map_err(|e| e.to_string())?;
        dest.write_all(&bytes).map_err(|e| e.to_string())?;
        dest.sync_all().map_err(|e| e.to_string())?;
        if locate(dest)? != p || read_config(dest, &p)?.as_ref().map(|s| s.as_str()) != Some(text) {
            return Err("personalised ISO verification failed".into());
        }
        verify_copy(&mut source, dest, &p, |verified| {
            progress(total + verified, total * 2);
        })?;
        progress(total * 2, total * 2);
        Ok(())
    })();
    result?;
    check_interrupted()?;
    temporary
        .persist_noclobber(output)
        .map_err(|e| e.error.to_string())?;
    File::open(parent(output))
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(p)
}
fn verify_copy(
    source: &mut File,
    dest: &mut File,
    p: &Partition,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let len = source.metadata().map_err(|e| e.to_string())?.len();
    if dest.metadata().map_err(|e| e.to_string())?.len() != len {
        return Err("ISO size changed".into());
    }
    let mut a = Zeroizing::new(vec![0; 1024 * 1024]);
    let mut b = Zeroizing::new(vec![0; a.len()]);
    let mut verified = 0;
    for (mut at, end) in [(0, p.offset), (p.offset + p.size, len)] {
        source
            .seek(SeekFrom::Start(at))
            .map_err(|e| e.to_string())?;
        dest.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        while at < end {
            check_interrupted()?;
            let n = usize::try_from((end - at).min(a.len() as u64))
                .map_err(|_| "ISO range overflow")?;
            source.read_exact(&mut a[..n]).map_err(|e| e.to_string())?;
            dest.read_exact(&mut b[..n]).map_err(|e| e.to_string())?;
            if a[..n] != b[..n] {
                return Err("ISO changed outside VEGCONFIG".into());
            }
            at += n as u64;
            verified += n as u64;
            progress(verified);
        }
    }
    Ok(())
}
fn inspect(path: &Path) -> Result<(), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    let p = veg_common::media::locate_device(&mut file, size)?;
    println!("VEGCONFIG: offset={} size={}", p.offset, p.size);
    match read_config(&mut file, &p)? {
        None => println!(
            "Generic installer; no vegos.toml.\n{}",
            veg_common::install_config::Storage::default().summary()
        ),
        Some(text) => match MediaConfig::parse(&text)? {
            MediaConfig::Single(c) => println!("{}", summary(&c)),
            MediaConfig::Fleet(c) => {
                println!("Fleet installer, fleet ID {}.", c.fleet.id);
                println!(
                    "Install target: {}",
                    wizard::target_summary(&c.fleet.install.target)
                );
                println!("Storage: {}", c.fleet.install.storage.summary());
                for o in &c.fleet.overrides {
                    if let Some(storage) = &o.storage {
                        println!(
                            "Override {} storage: {}",
                            o.serial
                                .as_deref()
                                .or(o.dmi.as_deref())
                                .unwrap_or("unknown"),
                            storage.summary()
                        );
                    }
                    if let Some(target) = &o.target {
                        println!(
                            "Override {}: {}",
                            o.serial
                                .as_deref()
                                .or(o.dmi.as_deref())
                                .unwrap_or("unknown"),
                            wizard::target_summary(target)
                        );
                    }
                }
                if let Some(claim) = c.claim {
                    println!(
                        "Cloudflare settings: claimed by {} on {}",
                        claim.serial,
                        utc_date(claim.claimed_at)
                    );
                } else {
                    println!("Cloudflare settings: present (unclaimed)");
                }
                println!(
                    "Join credential: {} {}, expires {}. Secrets redacted.",
                    c.join.use_cap,
                    if c.join.use_cap == 1 { "use" } else { "uses" },
                    utc_date(c.join.expires_at)
                );
            }
        },
    }
    Ok(())
}
fn summary(c: &InstallConfig) -> String {
    // Only validated identifiers and categorical values can reach the terminal.
    format!(
        "vegos.toml v{}: hostname={} role={:?}; owner keys={}; target={}; Wi-Fi={}; Cloudflare={}; adoption={}. Secrets redacted.\nStorage: {}",
        c.version,
        c.machine.hostname,
        c.machine.role,
        c.owner.ssh_keys.len(),
        match c.install.target {
            veg_common::install_config::Target::Blank(_) => "blank",
            veg_common::install_config::Target::Serial(_) => "serial",
            veg_common::install_config::Target::Rule(_) => "rule (wipe)",
            veg_common::install_config::Target::Largest(_) =>
                "largest internal SSD (wipe; >=64 GiB; within 2% of largest is a tie; unplug external storage; Thunderbolt/USB4 devices abort)",
        },
        c.network.wifi.is_some(),
        c.cloudflare.is_some(),
        c.adoption.is_some(),
        c.install.storage.summary()
    )
}
pub fn run(args: &[String]) -> Result<(), String> {
    if let [op, path] = args
        && op == "inspect"
    {
        return inspect(Path::new(path));
    }
    if let [op, path] = args
        && op == "scrub"
    {
        return device::scrub(Path::new(path), false);
    }
    if let [op, a, b] = args
        && op == "scrub"
        && (a == "--full" || b == "--full")
    {
        return device::scrub(Path::new(if a == "--full" { b } else { a }), true);
    }
    if args.first().map(String::as_str) != Some("personalize") {
        return Err(USAGE.into());
    }
    let plain = args[1..].iter().any(|arg| arg == "--plain");
    let fleet = args[1..].iter().any(|arg| arg == "--fleet");
    if args[1..]
        .iter()
        .filter(|arg| arg.as_str() == "--plain")
        .count()
        > 1
    {
        return Err(USAGE.into());
    }
    let options: Vec<_> = args[1..]
        .iter()
        .filter(|arg| !matches!(arg.as_str(), "--plain" | "--fleet"))
        .collect();
    let (mut iso, mut config, mut out, mut device, mut erase, mut hub) =
        (None, None, None, None, None, None);
    for pair in options.chunks(2) {
        let [flag, value] = pair else {
            return Err(USAGE.into());
        };
        if value.is_empty() {
            return Err(USAGE.into());
        }
        let dest = match flag.as_str() {
            "--iso" => &mut iso,
            "--config" => &mut config,
            "--hub-block" => &mut hub,
            "--out" => &mut out,
            "--device" => &mut device,
            "--erase" => &mut erase,
            _ => return Err(USAGE.into()),
        };
        if dest.replace(Path::new(value)).is_some() {
            return Err(USAGE.into());
        }
    }
    if hub.is_some() && config.is_none() {
        return Err("--hub-block requires --config; the wizard imports at Step 5".into());
    }
    if device.is_some() && out.is_some()
        || erase.is_some_and(|s| s != Path::new("ERASE"))
        || erase.is_some() && device.is_none()
    {
        return Err(USAGE.into());
    }
    install_interrupt_handler()?;
    if let Some(config) = config {
        if let Some(device) = device {
            let text = load_config(config, hub)?;
            let is_fleet = matches!(MediaConfig::parse(&text)?, MediaConfig::Fleet(_));
            if fleet && !is_fleet {
                return Err("--fleet needs a version 2 config".into());
            }
            device::personalize(iso.ok_or(USAGE)?, &text, device, erase.is_some())
        } else {
            personalize(iso.ok_or(USAGE)?, config, out.ok_or(USAGE)?, fleet, hub)
        }
    } else {
        wizard::run(iso, out, plain, fleet, device, erase.is_some()).map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests;

// The CLI targets Linux; use the native UTC formatter without another library.
fn utc_date(seconds: u64) -> String {
    std::process::Command::new("date")
        .args(["-u", "-d", &format!("@{seconds}"), "+%Y-%m-%d %H:%M UTC"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map_or_else(
            || format!("{seconds} seconds since Unix epoch (UTC)"),
            |o| String::from_utf8_lossy(&o.stdout).trim().to_owned(),
        )
}

#[cfg(test)]
mod date_tests {
    #[test]
    fn expiry_display_is_absolute_utc() {
        assert_eq!(super::utc_date(0), "1970-01-01 00:00 UTC");
        assert_eq!(super::utc_date(1_793_836_800), "2026-11-05 00:00 UTC");
    }
}
