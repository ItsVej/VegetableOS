//! Offline ISO personalisation. Only the validated third GPT partition is changed.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
use veg_common::install_config::{InstallConfig, Storage, fleet::MediaConfig};
mod device;
use zeroize::Zeroizing;

use crate::fat;
mod github;
pub(crate) mod wizard;
use std::sync::{
    Arc, LazyLock,
    atomic::{AtomicBool, Ordering},
};
static INTERRUPTED: LazyLock<Arc<AtomicBool>> = LazyLock::new(Arc::default);
/// Ctrl-C asks the running step to stop cleanly. Calling this twice is harmless.
pub(crate) fn install_interrupt_handler() -> Result<(), String> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    for signal in [SIGHUP, SIGINT, SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&INTERRUPTED)).map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub(crate) fn check_interrupted() -> Result<(), String> {
    if INTERRUPTED.load(Ordering::Relaxed) {
        Err("Setup cancelled. No partial ISO was kept.".into())
    } else {
        Ok(())
    }
}
/// Which settings an installer understands, as image/build-live-iso.sh writes it.
const INSTALLER: u32 = 3;
/// Where an ISO names its application: the primary volume descriptor.
const APPLICATION: u64 = 16 * 2048 + 574;
pub(crate) fn validate_input(path: &Path) -> Result<(), String> {
    let mut source = File::open(path).map_err(|e| e.to_string())?;
    let mut application = [0; 128];
    source
        .seek(SeekFrom::Start(APPLICATION))
        .and_then(|_| source.read_exact(&mut application))
        .map_err(|e| e.to_string())?;
    let known = std::str::from_utf8(&application)
        .ok()
        .and_then(|name| name.trim().strip_prefix("VEGETABLEOS INSTALLER "))
        .and_then(|number| number.parse::<u32>().ok());
    if known.is_none_or(|number| number < INSTALLER) {
        return Err(
            "This installer is older than your veg command. Use both from the same release.".into(),
        );
    }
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
pub const USAGE: &str = "usage: veg iso personalize [--iso <installer>] [--config <vegos.toml>] [--hub-block <hub.toml>] [--out <personal> | --device <disk> [--erase ERASE]] [--fleet] [--plain] [--force-wipe] | veg iso inspect <iso> | veg iso scrub [--full] <device|iso>";
#[cfg(test)]
use veg_common::media::{BASIC_DATA, number};
use veg_common::media::{Partition, locate, read_config, read_mounted_config};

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
/// Validate the complete local profile before the setup callback can prompt or call an API.
pub(crate) fn preflight_config(text: &str, fleet: bool) -> Result<(), String> {
    let version: Version = toml::from_str(text).map_err(|_| "invalid config schema")?;
    if fleet && version.version != 2 {
        return Err("--fleet needs a version 2 config. Drop --fleet for a single-machine stick, or create a fleet profile with veg iso personalize --fleet without --config.".into());
    }
    if version.version == 2 {
        let config: veg_common::install_config::fleet::FleetConfig =
            toml::from_str(text).map_err(|_| "invalid fleet config schema")?;
        config.validate_setup_profile()?;
    } else {
        MediaConfig::parse(text)?;
    }
    // Check local media encoding/size before any remote setup.
    let mut measured = Zeroizing::new(text.to_owned());
    let config: toml::Value = toml::from_str(text).map_err(|_| "invalid config schema")?;
    let key = if version.version == 2 {
        "hub"
    } else {
        "cloudflare"
    };
    let needs_hub = config.get(key).is_none()
        && (version.version == 2 && config.get("claim").is_none()
            || version.version == 1 && config["machine"]["role"].as_str() == Some("hub"));
    if needs_hub {
        measured.push_str(&maximum_hub_block(key)?);
    } else if config
        .get(key)
        .and_then(|c| c.get("owner_access"))
        .is_some()
    {
        // Media generation adds a bootstrap hash and expiry after setup.
        measured.push_str("\n#");
        measured.push_str(&"x".repeat(512));
        measured.push('\n');
    }
    fat::image(&measured)?;
    Ok(())
}
// Upper bounds for setup-produced fields, including TOML escaping and the
// bootstrap/verification metadata added after setup. No real credentials here.
fn maximum_hub_block(key: &str) -> Result<String, String> {
    use veg_common::install_config::{AccessVerification, Cloudflare, OwnerAccess};
    let cloudflare = Cloudflare {
        operator_access: Some(veg_common::operator_access::Identity {
            access: OwnerAccess {
                hostname: "x".repeat(253),
                team: "x".repeat(63),
                audience: "0".repeat(64),
                email: "\u{7f}".repeat(254),
            },
            access_client_id: "x".repeat(256).into(),
            access_client_secret: "\"".repeat(512).into(),
        }),
        tunnel_id: "0".repeat(36),
        credentials_json: format!(
            r#"{{"AccountTag":"{}","TunnelID":"{}","TunnelSecret":"{}"}}"#,
            "0".repeat(32),
            "0".repeat(36),
            "0".repeat(44)
        )
        .into(),
        ssh_hostname: "x".repeat(253),
        access_team: "x".repeat(63),
        access_aud: "0".repeat(64),
        owner_access: Some(OwnerAccess {
            hostname: "x".repeat(253),
            team: "x".repeat(63),
            audience: "0".repeat(64),
            email: "\u{7f}".repeat(254),
        }),
        owner_bootstrap: Some(veg_common::bootstrap::Bootstrap {
            hash: [255; 32],
            expires: i64::MAX as u64,
            replaces: None,
        }),
        access_verification: Some(AccessVerification {
            config_sha256: "0".repeat(64),
            verified_at: i64::MAX as u64,
            owner_policy: false,
            ui_redirect: false,
            ssh_redirect: false,
        }),
    };
    let value = toml::Value::try_from(cloudflare).map_err(|_| "cannot measure hub block")?;
    let wrapper = toml::Value::Table([(key.to_owned(), value)].into_iter().collect());
    toml::to_string(&wrapper)
        .map(|text| format!("\n{text}"))
        .map_err(|_| "cannot measure hub block".into())
}
/// Shared decision for flagged media creation; callback permits hermetic API tests.
pub(crate) fn setup_missing_hub(
    text: &str,
    fleet: bool,
    setup: impl FnOnce(Option<&str>) -> Result<crate::cloudflare::files::HubBlock, String>,
) -> Result<Option<crate::cloudflare::files::HubBlock>, String> {
    preflight_config(text, fleet)?;
    let version: Version = toml::from_str(text).map_err(|_| "invalid config schema")?;
    if version.version == 2 {
        let config: veg_common::install_config::fleet::FleetConfig =
            toml::from_str(text).map_err(|_| "invalid fleet config schema")?;
        config.validate_setup_profile()?;
        if config.hub.is_none() && config.claim.is_none() {
            return setup(Some(&config.fleet.id)).map(Some);
        }
    }
    match MediaConfig::parse(text)? {
        MediaConfig::Single(c)
            if c.machine.role == veg_common::install_config::Role::Hub
                && c.cloudflare.is_none() =>
        {
            setup(None).map(Some)
        }
        MediaConfig::Fleet(c) if c.hub.is_none() && c.claim.is_none() => {
            setup(Some(&c.fleet.id)).map(Some)
        }
        _ => Ok(None),
    }
}
fn apply_force_wipe(text: &str, force_wipe: bool) -> Result<Zeroizing<String>, String> {
    if !force_wipe {
        return Ok(Zeroizing::new(text.to_owned()));
    }
    let mut config = MediaConfig::parse(text)?;
    match &mut config {
        MediaConfig::Single(c) => c.install.target.set_force(true),
        MediaConfig::Fleet(c) => c.fleet.install.target.set_force(true),
    }
    let encoded = match &config {
        MediaConfig::Single(c) => toml::to_string(c),
        MediaConfig::Fleet(c) => toml::to_string(c),
    }
    .map_err(|e| format!("cannot encode config: {e}"))?;
    Ok(Zeroizing::new(encoded))
}

fn personalize(
    input: &Path,
    config: &Path,
    output: &Path,
    fleet: bool,
    hub: Option<&Path>,
    force_wipe: bool,
) -> Result<(), String> {
    let raw_text = load_config(config, hub)?;
    let text = apply_force_wipe(&raw_text, force_wipe)?;
    let is_fleet = matches!(MediaConfig::parse(&text)?, MediaConfig::Fleet(_));
    if fleet && !is_fleet {
        return Err("--fleet needs a version 2 config".into());
    }
    let (p, next) = personalize_text_deferred(input, &text, output, |_, _| {})?;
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
    if let Some(next) = next {
        println!("{}", next.as_str());
    }
    Ok(())
}
/// Where an installer comes from and goes to. Without an ISO, `veg` downloads the newest.
#[derive(Default)]
pub(crate) struct Media<'a> {
    iso: Option<&'a Path>,
    out: Option<&'a Path>,
    device: Option<&'a Path>,
    erase: Option<&'a Path>,
}
impl<'a> Media<'a> {
    /// A complete choice: one image, and one place to write it.
    pub(crate) fn parse(options: &[(&str, &'a str)]) -> Result<Self, String> {
        let mut media = Self::default();
        for (flag, value) in options {
            let place = match *flag {
                "--iso" => &mut media.iso,
                "--out" => &mut media.out,
                "--device" => &mut media.device,
                "--erase" => &mut media.erase,
                _ => return Err(USAGE.into()),
            };
            if value.is_empty() || place.replace(Path::new(*value)).is_some() {
                return Err(USAGE.into());
            }
        }
        if media.out.is_none() && media.device.is_none() {
            return Err("say where to write to: --out or --device".into());
        }
        media.check_arguments()?;
        Ok(media)
    }
    fn check_arguments(&self) -> Result<(), String> {
        if self.device.is_some() && self.out.is_some()
            || self.erase.is_some_and(|s| s != Path::new("ERASE"))
            || self.erase.is_some() && self.device.is_none()
        {
            return Err(USAGE.into());
        }
        if self.device.is_some() && !rustix::process::geteuid().is_root() {
            return Err("Writing a stick needs root: rerun with sudo, or use --out <file> and write it with dd.".into());
        }
        Ok(())
    }
    pub(crate) fn preflight(&self) -> Result<(), String> {
        if let Some(input) = self.iso {
            validate_input(input)?;
        }
        if let Some(path) = self.out {
            if std::fs::symlink_metadata(path).is_ok() {
                return Err("Output already exists; choose a new path.".into());
            }
            tempfile::NamedTempFile::new_in(parent(path))
                .map_err(|_| "output directory is not writable")?;
        }
        if let Some(path) = self.device {
            device::preflight(path, self.iso)?;
        }
        Ok(())
    }
    pub(crate) fn write(&self, text: &str) -> Result<(), String> {
        install_interrupt_handler()?;
        let downloaded;
        let iso = if let Some(iso) = self.iso {
            iso
        } else {
            downloaded = crate::download::installer()?;
            &downloaded
        };
        if let Some(device) = self.device {
            return device::personalize(iso, text, device, self.erase.is_some());
        }
        let (_, next) = personalize_text_deferred(iso, text, self.out.ok_or(USAGE)?, |_, _| {})?;
        if let Some(next) = next {
            println!("{}", next.as_str());
        }
        Ok(())
    }
}
#[cfg(test)]
fn personalize_text(input: &Path, text: &str, output: &Path) -> Result<Partition, String> {
    personalize_text_with_progress(input, text, output, |_, _| {})
}
#[allow(clippy::too_many_lines)] // Keep media generation, verification and one-time code display together.
fn personalize_text_deferred(
    input: &Path,
    text: &str,
    output: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<(Partition, Option<Zeroizing<String>>), String> {
    check_interrupted()?;
    let mut source = File::open(input).map_err(|e| e.to_string())?;
    let p = locate(&mut source)?;
    if std::fs::symlink_metadata(output).is_ok() {
        return Err("Output already exists; choose a new path.".into());
    }
    let mut config = MediaConfig::parse(text)?;
    let mut restoring = false;
    let mut recovery_code = None;
    let cf = match &mut config {
        MediaConfig::Single(c) => c.cloudflare.as_mut(),
        MediaConfig::Fleet(c) => {
            restoring = c.restore.is_some();
            if c.hub.is_some() && c.fleet.recovery.is_none() {
                let code = veg_common::recovery::code()?;
                c.fleet.recovery = Some(veg_common::recovery::public(&code)?);
                recovery_code = Some(code);
            }
            c.hub.as_mut()
        }
    };
    let mut bootstrap_code = None;
    let mut login = None;
    // The passkey of a restored hub comes back with it.
    if let Some(cf) = cf.filter(|c| !restoring && c.owner_access.is_some()) {
        let code = veg_common::bootstrap::code()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "clock unavailable")?
            .as_secs();
        cf.owner_bootstrap = Some(veg_common::bootstrap::Bootstrap {
            hash: veg_common::bootstrap::hash(&code)?,
            expires: now + 14 * 86400,
            replaces: None,
        });
        login = cf
            .owner_access
            .as_ref()
            .map(|owner| (owner.team.clone(), owner.hostname.clone()));
        bootstrap_code = Some(code);
    }
    let encoded = Zeroizing::new(
        if bootstrap_code.is_none() && recovery_code.is_none() {
            Ok(text.to_owned())
        } else {
            match &config {
                MediaConfig::Single(c) => toml::to_string(c),
                MediaConfig::Fleet(c) => toml::to_string(c),
            }
        }
        .map_err(|_| "cannot encode media")?,
    );
    let text = encoded.as_str();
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
    let next: Vec<_> = bootstrap_code
        .zip(login)
        .map(|(code, (_team, hostname))| next_steps(&hostname, &code))
        .into_iter()
        .chain(recovery_code.map(|code| crate::recover::keep(&code)))
        .collect();
    let next = Zeroizing::new(next.join("\n\n"));
    Ok((p, Some(next).filter(|n| !n.is_empty())))
}
#[cfg(test)]
fn personalize_text_with_progress(
    input: &Path,
    text: &str,
    output: &Path,
    progress: impl FnMut(u64, u64),
) -> Result<Partition, String> {
    let (p, next) = personalize_text_deferred(input, text, output, progress)?;
    if let Some(next) = next {
        println!("{}", next.as_str());
    }
    Ok(p)
}

fn next_steps(hostname: &str, code: &str) -> String {
    format!(
        "Next: boot this stick on your machine. When it's done, open https://{hostname} and enter your setup code: {code}\nThis code is shown once. Keep it until you have signed in (expires in 14 days)."
    )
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
    match read_mounted_config(&mut file, &p)? {
        None => println!(
            "Generic installer; no vegos.toml.\n{}",
            Storage::summary(None)
        ),
        Some(text) => match MediaConfig::parse(&text)? {
            MediaConfig::Single(c) => println!("{}", summary(&c)),
            MediaConfig::Fleet(c) => {
                println!("Fleet installer, fleet ID {}.", c.fleet.id);
                println!(
                    "Install target: {}",
                    wizard::target_summary(&c.fleet.install.target)
                );
                println!(
                    "Storage: {}",
                    Storage::summary(c.fleet.install.storage.as_ref())
                );
                for o in &c.fleet.overrides {
                    if let Some(storage) = &o.storage {
                        println!(
                            "Override {} storage: {}",
                            o.serial
                                .as_deref()
                                .or(o.dmi.as_deref())
                                .unwrap_or("unknown"),
                            Storage::summary(Some(storage))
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
                if let Some(hub) = &c.restore {
                    println!(
                        "Restores the hub {} as it was on {}.",
                        hub.hostname,
                        utc_date(hub.created)
                    );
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
        match &c.install.target {
            veg_common::install_config::Target::Blank(_) => "blank",
            veg_common::install_config::Target::Serial(s) => {
                if s.force {
                    "serial (force wipe)"
                } else {
                    "serial"
                }
            }
            veg_common::install_config::Target::Rule(r) => {
                if r.force {
                    "rule (wipe; force wipe)"
                } else {
                    "rule (wipe)"
                }
            }
            veg_common::install_config::Target::Largest(l) => {
                if l.force {
                    "largest internal SSD (wipe; force wipe; >=64 GiB; within 2% of largest is a tie; unplug external storage; Thunderbolt/USB4 devices abort)"
                } else {
                    "largest internal SSD (wipe; >=64 GiB; within 2% of largest is a tie; unplug external storage; Thunderbolt/USB4 devices abort)"
                }
            }
        },
        c.network.wifi.is_some(),
        c.cloudflare.is_some(),
        c.adoption.is_some(),
        Storage::summary(c.install.storage.as_ref())
    )
}
fn split_setup_args(args: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
    let mut setup_args = Vec::new();
    let mut media_args = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if matches!(
            arg.as_str(),
            "--zone"
                | "--owner-email"
                | "--ui-hostname"
                | "--ssh-hostname"
                | "--fleet-id"
                | "--hub-out"
                | "--ssh-config"
        ) {
            setup_args.extend([arg.clone(), iter.next().ok_or(USAGE)?.clone()]);
        } else if matches!(arg.as_str(), "--non-interactive" | "--force" | "--restart") {
            setup_args.push(arg.clone());
        } else {
            media_args.push(arg.clone());
        }
    }
    Ok((media_args, setup_args))
}
pub fn run(args: &[String]) -> Result<(), String> {
    let result = run_inner(args);
    if result.is_err() {
        crate::cloudflare::inline_recovery();
    }
    result
}
#[allow(clippy::too_many_lines)] // Sequential preflight and read-back transaction.
fn run_inner(args: &[String]) -> Result<(), String> {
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
    let force_wipe = args[1..].iter().any(|arg| arg == "--force-wipe");
    if args[1..]
        .iter()
        .filter(|arg| arg.as_str() == "--plain")
        .count()
        > 1
    {
        return Err(USAGE.into());
    }
    if args[1..]
        .iter()
        .filter(|arg| arg.as_str() == "--fleet")
        .count()
        > 1
    {
        return Err(USAGE.into());
    }
    if args[1..]
        .iter()
        .filter(|arg| arg.as_str() == "--force-wipe")
        .count()
        > 1
    {
        return Err(USAGE.into());
    }
    let (media_args, setup_args) = split_setup_args(&args[1..])?;
    let options: Vec<_> = media_args
        .iter()
        .filter(|arg| !matches!(arg.as_str(), "--plain" | "--fleet" | "--force-wipe"))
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
    if config.is_some() && out.is_none() && device.is_none() {
        return Err("say where to write to: --out or --device".into());
    }
    if config.is_none() {
        if force_wipe {
            return Err("--force-wipe requires --config".into());
        }
        wizard::check_terminal()?;
    }
    let media = Media {
        iso,
        out,
        device,
        erase,
    };
    media.check_arguments()?;
    if let Some(path) = config {
        preflight_config(&load_config(path, hub)?, fleet)?;
    }
    media.preflight()?;
    // Before any question or Cloudflare change, so a failed download costs no answers.
    let downloaded;
    let iso = if let Some(iso) = iso {
        iso
    } else {
        downloaded = crate::download::installer()?;
        &downloaded
    };
    if let Some(path) = device {
        device::preflight(path, Some(iso))?;
    }
    crate::cloudflare::INLINE_ARGS.with(|a| a.borrow_mut().clone_from(&setup_args));
    install_interrupt_handler()?;
    let generated;
    if let Some(config_path) = config
        && hub.is_none()
    {
        let text = load_config(config_path, None)?;
        if let Some(block) = setup_missing_hub(&text, fleet, |fleet_id| {
            crate::cloudflare::inline(fleet_id, &setup_args)
        })? {
            generated = block.source;
            hub = Some(generated.as_path());
        }
    }
    if let Some(config) = config {
        if let Some(device) = device {
            let raw_text = load_config(config, hub)?;
            let text = apply_force_wipe(&raw_text, force_wipe)?;
            let is_fleet = matches!(MediaConfig::parse(&text)?, MediaConfig::Fleet(_));
            if fleet && !is_fleet {
                return Err("--fleet needs a version 2 config".into());
            }
            device::personalize(iso, &text, device, erase.is_some())
        } else {
            personalize(iso, config, out.ok_or(USAGE)?, fleet, hub, force_wipe)
        }
    } else {
        wizard::run(iso, out, plain, fleet, device, erase.is_some(), &setup_args)
            .map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests;

// The system's own formatter, without another library. GNU and macOS spell it differently.
pub(crate) fn utc_date(seconds: u64) -> String {
    let time = if cfg!(target_os = "macos") {
        ["-r".into(), seconds.to_string()]
    } else {
        ["-d".into(), format!("@{seconds}")]
    };
    std::process::Command::new("date")
        .arg("-u")
        .args(time)
        .arg("+%Y-%m-%d %H:%M UTC")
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
