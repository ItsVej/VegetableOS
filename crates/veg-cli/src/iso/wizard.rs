//! Guided terminal setup. Field predicates and config construction are independent
//! of prompt I/O; all writes use the same validated path as --config.
use super::github;
use cliclack::{confirm, input, select};
use zeroize::Zeroizing;
mod theme;
use std::{
    fs,
    io::{self, IsTerminal, Read},
    path::{Path, PathBuf},
};
use veg_common::{
    install_config::{
        Adoption, Blank, Bus, Cloudflare, DiskRule, Install, InstallConfig, Machine, Network,
        Owner, Role, RuleTarget, Secret, SerialTarget, Target, TunnelCredentials, Wifi,
    },
    validation::{
        owner_keys, public_key, safe_text, valid_aud, valid_disk_sizes, valid_dns, valid_github,
        valid_hostname, valid_hub, valid_pairing_secret, valid_team, valid_wifi_passphrase,
    },
};

#[derive(Debug)]
pub(super) enum SetupError {
    Terminal(io::Error),
    Invalid(String),
}
impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Terminal(e) if e.kind() == io::ErrorKind::Interrupted => {
                f.write_str("Setup cancelled. No partial ISO was kept.")
            }
            Self::Terminal(e) => write!(f, "Terminal input failed: {e}"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}
impl From<String> for SetupError {
    fn from(s: String) -> Self {
        Self::Invalid(s)
    }
}
impl From<&str> for SetupError {
    fn from(s: &str) -> Self {
        Self::Invalid(s.into())
    }
}
type Result<T> = std::result::Result<T, SetupError>;
fn prompt<T>(operation: impl FnOnce() -> io::Result<T>) -> Result<T> {
    super::check_interrupted()?;
    operation().map_err(SetupError::Terminal)
}
fn note(title: &str, body: impl std::fmt::Display) -> Result<()> {
    let width = usize::from(console::Term::stderr().size().1)
        .saturating_sub(8)
        .clamp(20, 72);
    let review = title.starts_with("Step 7");
    let mut paths = false;
    let body = body
        .to_string()
        .lines()
        .map(|line| {
            // review() puts its pre-wrapped path rows last. Do not wrap them a
            // second time at spaces inside a path component.
            paths |= review && line.starts_with("Input ISO");
            if paths {
                return line.to_owned();
            }
            textwrap::fill(
                line,
                textwrap::Options::new(width)
                    .break_words(false)
                    .word_separator(textwrap::WordSeparator::AsciiSpace)
                    .word_splitter(textwrap::WordSplitter::NoHyphenation)
                    .wrap_algorithm(textwrap::WrapAlgorithm::FirstFit)
                    .subsequent_indent(if review { "             " } else { "" }),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    prompt(|| cliclack::note(title, body))
}
fn ask(label: &str, default: &str, valid: fn(&str) -> bool, error: &'static str) -> Result<String> {
    prompt(|| {
        let field = input(label);
        let field = if default.is_empty() {
            field.placeholder(match label {
                "Input generic ISO" => "Path to the generic ISO from cargo xtask iso",
                "SSH hostname routed to this tunnel" => "for example ssh.example.com",
                _ => "",
            })
        } else {
            field.default_input(default)
        };
        field
            .validate(move |s: &String| if valid(s) { Ok(()) } else { Err(error) })
            .interact()
    })
}
fn text(s: &str) -> bool {
    safe_text(s, 256)
}
fn fqdn(s: &str) -> bool {
    valid_dns(s, true)
}
fn size(s: &str) -> bool {
    s.parse::<u64>().is_ok_and(|n| (1..=1_048_576).contains(&n))
}
fn secret(label: &str, valid: fn(&str) -> bool, error: &'static str) -> Result<Secret> {
    prompt(|| {
        cliclack::password(label)
            .validate(move |s: &String| if valid(s) { Ok(()) } else { Err(error) })
            .interact()
    })
    .map(Secret::from)
}
fn read_limited(path: &Path) -> Result<Zeroizing<String>> {
    let mut s = Zeroizing::new(String::new());
    fs::File::open(path)
        .map_err(|_| "Cannot open that file; check its path and permissions.")?
        .take(1024 * 1024 + 1)
        .read_to_string(&mut s)
        .map_err(|_| "Cannot read that file as UTF-8.")?;
    if s.len() > 1024 * 1024 {
        return Err("File exceeds 1 MiB.".into());
    }
    Ok(s)
}
fn local_keys() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let Ok(dir) = fs::read_dir(PathBuf::from(home).join(".ssh")) else {
        return Vec::new();
    };
    let mut files: Vec<_> = dir
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|s| s == "pub") && p.is_file())
        .collect();
    files.sort();
    files
}
fn choose_keys(keys: &[String], labels: &[String], current: Option<&Owner>) -> Result<Vec<String>> {
    let mut picker =
        cliclack::multiselect("Choose 1–8 owner keys (space to toggle, Enter to continue)")
            .required(true)
            .initial_values(
                current
                    .map(|o| {
                        keys.iter()
                            .enumerate()
                            .filter_map(|(i, k)| o.ssh_keys.contains(k).then_some(i))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
            );
    for (i, key) in keys.iter().enumerate() {
        let fingerprint = github::picker_label(key);
        let kind = fingerprint.split_once(' ').map_or("SSH", |(kind, _)| kind);
        let label = labels.get(i).cloned().unwrap_or(fingerprint.clone());
        let width = usize::from(console::Term::stderr().size().1)
            .saturating_sub(9)
            .min(71);
        let hint = if labels.is_empty() {
            github::comment(key)
        } else {
            format!("{kind}, comment {}", github::comment(key))
        };
        picker = picker.item(
            i,
            github::clipped(&label, width),
            github::clipped(&hint, 59),
        );
    }
    loop {
        let selected = prompt(|| picker.interact())?;
        let selected: Vec<_> = selected.into_iter().map(|i| keys[i].clone()).collect();
        match owner_keys(&selected) {
            Ok(keys) => return Ok(keys),
            Err(e) => prompt(|| cliclack::log::warning(e))?,
        }
    }
}
fn owner(current: Option<&Owner>, plain: bool) -> Result<Owner> {
    note(
        "Step 2 of 7 · Owner SSH keys",
        "These keys get SSH access to the host as owner. Only public keys are stored.",
    )?;
    loop {
        let source = prompt(|| {
            select("Where are your keys?")
                .initial_value(i32::from(current.is_some_and(|o| o.github.is_none())))
                .item(
                    0,
                    "GitHub username",
                    "Fetches github.com/<user>.keys; the only network call",
                )
                .item(1, "Local public key files", "Pick from ~/.ssh/*.pub")
                .item(
                    2,
                    "Paste a public key",
                    "Only the public line, never a private key",
                )
                .interact()
        })?;
        let result = match source {
            0 => {
                let user = ask(
                    "GitHub username",
                    current.and_then(|o| o.github.as_deref()).unwrap_or(""),
                    valid_github,
                    "Use 1–39 letters/digits and single interior hyphens.",
                )?;
                let spinner = start_progress(plain, "Fetching public keys from GitHub", false);
                let keys = github::fetch(&user);
                let message = match &keys {
                    Ok(keys) => format!(
                        "Fetched {} public key{} for {user}",
                        keys.len(),
                        if keys.len() == 1 { "" } else { "s" }
                    ),
                    Err(_) => "Could not fetch keys from GitHub".into(),
                };
                finish_progress(spinner, &message, keys.is_err());
                super::check_interrupted()?;
                keys.map_err(SetupError::from)
                    .and_then(|k| choose_keys(&k, &[], current))
                    .map(|ssh_keys| Owner {
                        ssh_keys,
                        github: Some(user),
                    })
            }
            1 => {
                let files = local_keys();
                if files.is_empty() {
                    Err("No ~/.ssh/*.pub files found. Choose paste or GitHub instead.".into())
                } else {
                    let keys = files.iter().try_fold(
                        (Vec::new(), Vec::new()),
                        |(mut keys, mut labels), path| {
                            for line in read_limited(path)?.lines().filter(|s| !s.trim().is_empty())
                            {
                                public_key(line)?;
                                let description = github::picker_label(line);
                                let fingerprint =
                                    description.split_once(' ').map_or("", |(_, fp)| fp);
                                let width = usize::from(console::Term::stderr().size().1)
                                    .saturating_sub(9)
                                    .min(71);
                                let filename = terminal_text(
                                    &path.file_name().unwrap_or_default().to_string_lossy(),
                                );
                                labels.push(format!(
                                    "{}  {fingerprint}",
                                    github::clipped(
                                        &filename,
                                        width.saturating_sub(
                                            console::measure_text_width(fingerprint) + 2
                                        )
                                    )
                                ));
                                keys.push(line.to_owned());
                            }
                            Ok::<_, SetupError>((keys, labels))
                        },
                    );
                    keys.and_then(|(keys, labels)| choose_keys(&keys, &labels, current))
                        .map(|ssh_keys| Owner {
                            ssh_keys,
                            github: None,
                        })
                }
            }
            _ => {
                let mut keys = Vec::new();
                loop {
                    keys.push(ask(
                        "Paste one OpenSSH public key",
                        "",
                        |s| public_key(s).is_ok(),
                        "Enter a valid OpenSSH public key, without options.",
                    )?);
                    if keys.len() == 8
                        || !prompt(|| {
                            confirm("Add another owner key?")
                                .initial_value(false)
                                .interact()
                        })?
                    {
                        break;
                    }
                }
                owner_keys(&keys)
                    .map_err(SetupError::from)
                    .map(|ssh_keys| Owner {
                        ssh_keys,
                        github: None,
                    })
            }
        };
        match result {
            Ok(owner) => return Ok(owner),
            Err(e @ SetupError::Terminal(_)) => {
                return Err(e);
            }
            Err(e) => prompt(|| cliclack::log::warning(e))?,
        }
    }
}
fn target(current: Option<&Target>) -> Result<Target> {
    loop {
        let chosen = match prompt(|| {
            select("Step 3 of 7 · Install target")
                .initial_value(match current {
                    Some(Target::Serial(_)) => 1,
                    Some(Target::Rule(_)) => 2,
                    _ => 0,
                })
                .item(
                    0,
                    "Blank disk",
                    "Safest. More than one match aborts the install.",
                )
                .item(
                    1,
                    "Disk by serial",
                    "Erases that disk, even if it holds data.",
                )
                .item(
                    2,
                    "Internal disk by rule",
                    "Matches bus, size and model, then erases it.",
                )
                .interact()
        })? {
            0 => Ok(Target::Blank(Blank::Blank)),
            1 => {
                note(
                    "This erases a disk",
                    "The disk with this serial will be erased, even if it holds data.\nNo restore can undo this install.\nFind its serial on the target: lsblk -b -o NAME,MODEL,SERIAL,SIZE,TRAN",
                )?;
                let serial = ask(
                    "Exact target disk serial",
                    match current {
                        Some(Target::Serial(t)) => &t.serial,
                        _ => "",
                    },
                    text,
                    "Enter the serial exactly as lsblk prints it. No control characters.",
                )?;
                if !erase_gate(&format!("the disk with serial {serial}"))? {
                    continue;
                }
                Ok(Target::Serial(SerialTarget { serial }))
            }
            _ => {
                note(
                    "This erases a disk",
                    "The matching internal disk will be erased, including all files and OSes.\nNo restore can undo this install. More than one match aborts the install.\nFind values on the target: lsblk -b -o NAME,MODEL,SERIAL,SIZE,TRAN",
                )?;
                let (bus, min, max, model) = rule_fields(current)?;
                if !erase_gate(&format!(
                    "the matching {} disk, model {model}",
                    bus_label(bus)
                ))? {
                    continue;
                }
                disk_rule(bus, min, max, model)
            }
        };
        return chosen;
    }
}
fn rule_fields(current: Option<&Target>) -> Result<(usize, u64, u64, String)> {
    let bus = prompt(|| {
        select("Target disk bus")
            .initial_value(match current {
                Some(Target::Rule(t)) => match t.rule.bus {
                    Bus::Nvme => 0,
                    Bus::Sata => 1,
                    Bus::Usb => 2,
                    Bus::Scsi => 3,
                    Bus::Virtio => 4,
                },
                _ => 0,
            })
            .item(0, "NVMe", "Internal PCIe SSD")
            .item(1, "SATA", "Internal drive")
            .item(2, "USB", "External drive")
            .item(3, "SCSI", "SCSI drive")
            .item(4, "Virtio", "Virtual drive")
            .interact()
    })?;
    let min = ask(
        "Smallest matching disk, in GiB",
        &match current {
            Some(Target::Rule(t)) => (t.rule.min_size >> 30).to_string(),
            _ => "64".into(),
        },
        size,
        "Enter whole GiB from 1 to 1048576.",
    )?
    .parse::<u64>()
    .map_err(|_| "invalid size")?;
    let max = loop {
        let max = ask(
            "Largest matching disk, in GiB",
            &match current {
                Some(Target::Rule(t)) => (t.rule.max_size >> 30).to_string(),
                _ => "1024".into(),
            },
            size,
            "Enter whole GiB from 1 to 1048576.",
        )?
        .parse::<u64>()
        .map_err(|_| "invalid size")?;
        if max >= min {
            break max;
        }
        prompt(|| cliclack::log::warning("Maximum must be at least the minimum; try again."))?;
    };
    let model = ask(
        "Exact disk model (no wildcards)",
        match current {
            Some(Target::Rule(t)) => &t.rule.model,
            _ => "",
        },
        text,
        "Enter the model exactly as lsblk prints it. No control characters.",
    )?;
    Ok((bus, min, max, model))
}
fn erase_gate(target: &str) -> Result<bool> {
    prompt(|| {
        input(format!(
            "Type ERASE to erase {target}\nLeave empty to choose another target."
        ))
        .required(false)
        .validate(|s: &String| {
            if s.is_empty() || s == "ERASE" {
                Ok(())
            } else {
                Err("Type ERASE exactly, or leave empty to choose another target.")
            }
        })
        .interact::<String>()
    })
    .map(|s| !s.is_empty())
}
fn network(current: Option<&Network>) -> Result<Network> {
    let wifi = prompt(|| {
        select("Step 4 of 7 · Network")
            .initial_value(current.is_some_and(|n| n.wifi.is_some()))
            .item(false, "Ethernet", "Recommended. Uses DHCP.")
            .item(
                true,
                "Wi-Fi",
                "Saves the network name and passphrase on the stick",
            )
            .interact()
    })?;
    if !wifi {
        return Ok(Network::default());
    }
    Ok(Network {
        wifi: Some(Wifi {
            ssid: ask(
                "Wi-Fi network name (SSID)",
                current
                    .and_then(|n| n.wifi.as_ref())
                    .map_or("", |w| w.ssid.as_str()),
                |s| safe_text(s, 32),
                "Enter the network name, 1–32 characters, no control characters.",
            )?,
            passphrase: loop {
                if let Some(wifi) = current.and_then(|n| n.wifi.as_ref())
                    && prompt(|| {
                        confirm("Keep the current Wi-Fi passphrase? (hidden)")
                            .initial_value(true)
                            .interact()
                    })?
                {
                    break wifi.passphrase.clone();
                }
                let first = secret(
                    "Wi-Fi passphrase (hidden)",
                    valid_wifi_passphrase,
                    "Use 8–63 printable ASCII characters or 64 hexadecimal digits.",
                )?;
                let second = secret(
                    "Confirm Wi-Fi passphrase (hidden)",
                    valid_wifi_passphrase,
                    "Repeat the same passphrase.",
                )?;
                if first.expose() == second.expose() {
                    break first;
                }
                prompt(|| cliclack::log::warning("Passphrases did not match; enter them again."))?;
            },
        }),
    })
}
fn cloudflare(current: Option<&Cloudflare>) -> Result<Option<Cloudflare>> {
    note(
        "Step 5 of 7 · Hub remote access",
        "Cloudflare Tunnel carries SSH; Access restricts who can connect.\nThis wizard never contacts Cloudflare. You can set this up later.",
    )?;
    if !prompt(|| {
        confirm("Configure Cloudflare now?")
            .initial_value(current.is_some())
            .interact()
    })? {
        return Ok(None);
    }
    loop {
        note(
            "Tunnel credentials",
            "Use the JSON file from `cloudflared tunnel create` on your own machine.\nIt contains the tunnel ID and a revocable secret; never share it.",
        )?;
        let json = if let Some(cf) = current {
            if prompt(|| {
                confirm("Keep the current tunnel credentials? (hidden)")
                    .initial_value(true)
                    .interact()
            })? {
                Some(Zeroizing::new(cf.credentials_json.expose().to_owned()))
            } else {
                None
            }
        } else {
            None
        };
        let json = if let Some(json) = json {
            Ok(json)
        } else {
            let path = ask(
                "Tunnel credentials JSON file",
                "",
                |s| expand_path(s).is_file(),
                "Choose an existing readable JSON file.",
            )?;
            read_limited(&expand_path(&path))
        };
        let result = json.and_then(|json| {
            let credentials = TunnelCredentials::parse(&json)?;
            let id = credentials.tunnel_id.clone();
            drop(credentials);
            let cf = Cloudflare {
                tunnel_id: id,
                credentials_json: json.to_string().into(),
                ssh_hostname: ask(
                    "SSH hostname routed to this tunnel",
                    current.map_or("", |cf| cf.ssh_hostname.as_str()),
                    fqdn,
                    "Use a lowercase fully qualified DNS hostname.",
                )?,
                access_team: ask(
                    "Access team name (prefix of <team>.cloudflareaccess.com)",
                    current.map_or("", |cf| cf.access_team.as_str()),
                    valid_team,
                    "Use 1–63 lowercase letters/digits/hyphens; no edge hyphen.",
                )?,
                access_aud: ask(
                    "Access AUD tag (Zero Trust > Access > application > Overview)",
                    current.map_or("", |cf| cf.access_aud.as_str()),
                    valid_aud,
                    "Paste the application's 64 lowercase hexadecimal AUD tag.",
                )?,
            };
            cf.validate_credentials().map_err(SetupError::from)?;
            Ok(cf)
        });
        match result {
            Ok(cf) => return Ok(Some(cf)),
            Err(e @ SetupError::Terminal(_)) => {
                return Err(e);
            }
            Err(e) => prompt(|| cliclack::log::warning(e))?,
        }
    }
}
fn adoption(current: Option<&Adoption>) -> Result<Adoption> {
    note(
        "Step 5 of 7 · Join an existing hub",
        "Get the hub address and a single-use pairing secret from the hub's pairing output.\nThe secret is stored on the personal stick; treat it like a password.",
    )?;
    Ok(Adoption {
        hub: ask(
            "Hub hostname or IP (optional :port)",
            current.map_or("", |a| a.hub.as_str()),
            valid_hub,
            "Enter a hostname or IP, with an optional valid port.",
        )?,
        pairing_secret: if let Some(a) = current {
            if prompt(|| {
                confirm("Keep the current pairing secret? (hidden)")
                    .initial_value(true)
                    .interact()
            })? {
                a.pairing_secret.clone()
            } else {
                pairing_secret()?
            }
        } else {
            pairing_secret()?
        },
    })
}
fn pairing_secret() -> Result<Secret> {
    secret(
        "Single-use pairing secret (hidden)",
        valid_pairing_secret,
        "Paste the pairing secret exactly as the hub printed it (at least 16 characters).",
    )
}
fn expand_path(s: &str) -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        if s == "~" {
            return PathBuf::from(home);
        }
        if let Some(rest) = s.strip_prefix("~/") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(s)
}
fn disk_rule(bus: usize, min_gib: u64, max_gib: u64, model: String) -> Result<Target> {
    let min = min_gib.checked_mul(1 << 30).ok_or("Disk size overflow")?;
    let max = max_gib.checked_mul(1 << 30).ok_or("Disk size overflow")?;
    if !valid_disk_sizes(min, max) || !safe_text(&model, 256) {
        return Err("Invalid disk rule bounds or model".into());
    }
    let bus = match bus {
        0 => Bus::Nvme,
        1 => Bus::Sata,
        2 => Bus::Usb,
        3 => Bus::Scsi,
        4 => Bus::Virtio,
        _ => return Err("Invalid disk bus".into()),
    };
    Ok(Target::Rule(RuleTarget {
        rule: DiskRule {
            bus,
            min_size: min,
            max_size: max,
            model,
        },
        wipe: true,
    }))
}
fn assemble(
    machine: Machine,
    owner: Owner,
    install: Install,
    network: Network,
    cloudflare: Option<Cloudflare>,
    adoption: Option<Adoption>,
) -> Result<InstallConfig> {
    let config = InstallConfig {
        version: 1,
        machine,
        owner,
        install,
        network,
        cloudflare,
        adoption,
    };
    config.validate()?;
    Ok(config)
}
fn bus_label(bus: usize) -> &'static str {
    ["NVMe", "SATA", "USB", "SCSI", "Virtio"][bus]
}
fn target_summary(t: &Target) -> String {
    match t {
        Target::Blank(_) => "Blank disk. More than one match aborts the install.".into(),
        Target::Serial(t) => format!(
            "Disk with serial {}\n             Erases that disk, even if it holds data.",
            t.serial
        ),
        Target::Rule(t) => format!(
            "{} disk, {} to {} GiB, model {}\n             Erases that disk. More than one match aborts the install.",
            match t.rule.bus {
                Bus::Nvme => "NVMe",
                Bus::Sata => "SATA",
                Bus::Usb => "USB",
                Bus::Scsi => "SCSI",
                Bus::Virtio => "Virtio",
            },
            t.rule.min_size >> 30,
            t.rule.max_size >> 30,
            t.rule.model
        ),
    }
}
fn latest_iso() -> String {
    fs::read_dir("target")
        .ok()
        .into_iter()
        .flatten()
        .filter_map(std::result::Result::ok)
        .map(|e| e.path().join("vegetableos-live.iso"))
        .filter(|p| p.is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        .map_or_else(String::new, |p| p.display().to_string())
}
fn terminal_text(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}
fn abbreviated(value: &str) -> String {
    // IDs are validated ASCII. Show both ends so the review fits an 80-column terminal.
    format!("{}…{}", &value[..4], &value[value.len() - 4..])
}
fn display_path(path: &Path) -> String {
    let path = std::env::var_os("HOME")
        .and_then(|home| path.strip_prefix(home).ok().map(|p| Path::new("~").join(p)))
        .unwrap_or_else(|| path.to_owned());
    terminal_text(&path.display().to_string())
}
fn review(c: &InstallConfig, iso: &Path, out: &Path, save: Option<&Path>) -> String {
    let mut lines = vec![
        format!(
            "Machine      {}, {}",
            c.machine.hostname,
            if c.machine.role == Role::Hub {
                "hub"
            } else {
                "node"
            }
        ),
        format!(
            "Owner keys   {}{}",
            c.owner.ssh_keys.len(),
            c.owner
                .github
                .as_ref()
                .map_or_else(String::new, |u| format!(", from GitHub user {u}"))
        ),
    ];
    for key in &c.owner.ssh_keys {
        lines.push(format!("             {}", github::picker_label(key)));
        let comment = github::comment(key);
        if !comment.is_empty() {
            let width = usize::from(console::Term::stderr().size().1)
                .saturating_sub(21)
                .clamp(1, 59);
            for line in textwrap::wrap(&comment, width) {
                lines.push(format!("             {line}"));
            }
        }
    }
    lines.push(format!(
        "Install      {}",
        target_summary(&c.install.target)
    ));
    lines.push(match &c.network.wifi {
        None => "Network      Ethernet (DHCP)".into(),
        Some(w) => format!(
            "Network      Wi-Fi {}, passphrase (hidden)",
            terminal_text(&w.ssid)
        ),
    });
    if c.machine.role == Role::Hub {
        lines.push(match &c.cloudflare {
            None => "Remote SSH   Set up later".into(),
            Some(cf) => format!("Remote SSH   {} via tunnel {}, credentials (hidden)\n             Access team {}, AUD {}", cf.ssh_hostname, abbreviated(&cf.tunnel_id), cf.access_team, abbreviated(&cf.access_aud)),
        });
    }
    if let Some(a) = &c.adoption {
        lines.push(format!("Hub          {}, pairing secret (hidden)", a.hub));
    }
    for (label, path) in [
        ("Input ISO", Some(iso)),
        ("Output ISO", Some(out)),
        ("Config file", save),
    ] {
        let value = path.map_or_else(|| "Not saved".into(), display_path);
        lines.push(wrap_path(label, &value));
    }
    lines.join("\n")
}
fn wrap_path(label: &str, path: &str) -> String {
    let width = usize::from(console::Term::stderr().size().1)
        .saturating_sub(8)
        .clamp(20, 72);
    let mut result = format!("{label:<13}");
    let mut column = 13;
    for segment in path.split_inclusive('/') {
        let len = console::measure_text_width(segment);
        if column > 13 && column + len > width {
            result.push_str("\n             ");
            column = 13;
        }
        result.push_str(segment);
        column += len;
    }
    result
}
fn output_ok(s: &str) -> bool {
    let p = expand_path(s);
    !s.is_empty()
        && !s.chars().any(char::is_control)
        && !p.exists()
        && fs::symlink_metadata(&p).is_err()
        && p.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .is_dir()
}

fn role(current: &Role) -> Result<Role> {
    prompt(|| {
        select("Step 1 of 7 · Machine role")
            .initial_value(i32::from(*current != Role::Hub))
            .item(
                0,
                "Hub",
                "Your first machine; manages the fleet and owner access",
            )
            .item(1, "Node", "Joins an existing hub to run workspaces")
            .interact()
    })
    .map(|r| if r == 0 { Role::Hub } else { Role::Node })
}
fn hostname(default: &str) -> Result<String> {
    ask(
        "Machine hostname",
        default,
        valid_hostname,
        "Use lowercase DNS labels (letters, digits, hyphens), up to 64 characters.",
    )
}
fn output_path(default: &Path) -> Result<PathBuf> {
    ask(
        "Personal ISO output path",
        &default.display().to_string(),
        output_ok,
        "Choose a new file in an existing directory.",
    )
    .map(|s| expand_path(&s))
}
const SAVE_QUESTION: &str =
    "Also save these answers as vegos.toml for reuse? It holds the same secrets.";
fn files(
    config: &InstallConfig,
    iso: Option<&Path>,
    out: Option<&Path>,
    save: Option<&Path>,
) -> Result<(PathBuf, PathBuf, Option<PathBuf>)> {
    note(
        "Step 6 of 7 · Files",
        "Choose a locally built generic ISO and a new output file.\nExisting files are never overwritten.",
    )?;
    let iso = loop {
        let default = iso
            .filter(|p| p.is_file())
            .map_or_else(latest_iso, |p| p.display().to_string());
        let path = expand_path(&ask(
            "Input generic ISO",
            &default,
            |s| expand_path(s).is_file(),
            "Choose an existing ISO file.",
        )?);
        match super::validate_input(&path) {
            Ok(()) => break path,
            Err(e) => prompt(|| cliclack::log::warning(e))?,
        }
    };
    let default_out = out.map_or_else(
        || format!("{}-personal.iso", config.machine.hostname),
        |p| p.display().to_string(),
    );
    let out = output_path(Path::new(&default_out))?;
    let save = if prompt(|| {
        confirm(SAVE_QUESTION)
            .initial_value(save.is_some())
            .interact()
    })? {
        Some(config_path(&out, save)?)
    } else {
        None
    };
    Ok((iso, out, save))
}
fn config_path(out: &Path, default: Option<&Path>) -> Result<PathBuf> {
    loop {
        let path = expand_path(&ask(
            "Save config path",
            &default.map_or_else(|| "vegos.toml".into(), |p| p.display().to_string()),
            output_ok,
            "Choose a new file in an existing directory.",
        )?);
        let destination = |p: &Path| {
            fs::canonicalize(super::parent(p))
                .ok()
                .map(|parent| parent.join(p.file_name().unwrap_or_default()))
        };
        if destination(&path) != destination(out) {
            return Ok(path);
        }
        prompt(|| {
            cliclack::log::warning(
                "Config and ISO need different output paths; choose another config file.",
            )
        })?;
    }
}
fn quit(config: &InstallConfig, out: &Path, save: Option<&Path>) -> Result<()> {
    let path = match save {
        Some(path) => Some(path.to_owned()),
        None if prompt(|| confirm(SAVE_QUESTION).initial_value(false).interact())? => {
            Some(config_path(out, None)?)
        }
        None => None,
    };
    let mut message = "Setup cancelled. No partial ISO was kept.".to_owned();
    if let Some(path) = path {
        let text =
            Zeroizing::new(toml::to_string_pretty(config).map_err(|_| "Could not encode config.")?);
        super::save_config(&path, &text)?;
        message = format!("{message} Your answers are in {}.", display_path(&path));
    }
    prompt(|| cliclack::outro_cancel(message))
}
fn change_answer(
    config: &mut InstallConfig,
    iso: &mut PathBuf,
    out: &mut PathBuf,
    save: &mut Option<PathBuf>,
    plain: bool,
) -> Result<()> {
    let step = prompt(|| {
        select("Which answer would you like to change?")
            .item(0, "Role", "Hub or node")
            .item(1, "Hostname", "Machine name and default output filename")
            .item(2, "Owner SSH keys", "Source and selection")
            .item(3, "Install target", "Blank, serial or rule")
            .item(4, "Network", "Ethernet or Wi-Fi")
            .item(
                5,
                "Remote access or hub pairing",
                "Cloudflare for a hub, pairing for a node",
            )
            .item(6, "Files", "Input ISO, output ISO, saved config")
            .interact()
    })?;
    match step {
        0 => {
            let selected_role = role(&config.machine.role)?;
            let changed_role = selected_role != config.machine.role;
            config.machine.role = selected_role;
            if changed_role {
                (config.cloudflare, config.adoption) = if config.machine.role == Role::Hub {
                    (cloudflare(config.cloudflare.as_ref())?, None)
                } else {
                    (None, Some(adoption(config.adoption.as_ref())?))
                };
            }
        }
        1 => {
            let old_hostname = config.machine.hostname.clone();
            let old_default = PathBuf::from(format!("{old_hostname}-personal.iso"));
            config.machine.hostname = hostname(&old_hostname)?;
            if config.machine.hostname != old_hostname && *out == old_default {
                *out = output_path(Path::new(&format!(
                    "{}-personal.iso",
                    config.machine.hostname
                )))?;
            }
        }
        2 => config.owner = owner(Some(&config.owner), plain)?,
        3 => config.install.target = target(Some(&config.install.target))?,
        4 => config.network = network(Some(&config.network))?,
        5 => {
            (config.cloudflare, config.adoption) = if config.machine.role == Role::Hub {
                (cloudflare(config.cloudflare.as_ref())?, None)
            } else {
                (None, Some(adoption(config.adoption.as_ref())?))
            }
        }
        _ => (*iso, *out, *save) = files(config, Some(iso), Some(out), save.as_deref())?,
    }
    Ok(())
}
fn start_progress(plain: bool, message: &str, write: bool) -> Option<cliclack::ProgressBar> {
    if plain {
        eprintln!("{message}");
        return None;
    }
    let bar = if write {
        cliclack::progress_bar(100).with_template("{msg} {wide_bar} {percent}%")
    } else {
        cliclack::spinner()
    };
    bar.start(message);
    Some(bar)
}
fn finish_progress(bar: Option<cliclack::ProgressBar>, message: &str, error: bool) {
    // cliclack 0.4 prints before clearing its ticker; clear first to prevent a stale frame.
    let plain = bar.is_none();
    if let Some(bar) = bar {
        bar.clear();
    }
    if super::check_interrupted().is_err() {
        let _ = cliclack::log::remark(message);
    } else if error {
        let _ = cliclack::log::warning(message);
    } else {
        let _ = cliclack::log::success(message);
    }
    if plain {
        // Screen-reader pacing: separate the result from the next prompt.
        eprintln!();
    }
}
pub fn run(iso: Option<&Path>, out: Option<&Path>, plain: bool) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err("Guided setup needs a terminal. Pass --iso, --config and --out for non-interactive use.".into());
    }
    let plain = plain || std::env::var("VEG_PLAIN").as_deref() == Ok("1");
    theme::install(plain);
    prompt(|| cliclack::intro("VegetableOS · Personal installer"))?;
    note(
        "Welcome",
        "Create a personal copy of the generic ISO for ONE machine.\nIt may hold secrets: treat the resulting stick like a password until installed.\nYou will need: an owner public key, the target disk's serial or model if not using a blank disk, Wi-Fi details, and for a hub the tunnel JSON, team name and AUD tag.\nUse arrows to choose, Enter to continue, Ctrl-C to cancel.",
    )?;
    let initial_role = role(&Role::Hub)?;
    let initial_machine = Machine {
        hostname: hostname(if initial_role == Role::Hub {
            "veg-hub-01"
        } else {
            "veg-node-01"
        })?,
        role: initial_role,
    };
    let initial_owner = owner(None, plain)?;
    let install = Install {
        target: target(None)?,
    };
    let initial_network = network(None)?;
    let (initial_cloudflare, initial_adoption) = if initial_machine.role == Role::Hub {
        (cloudflare(None)?, None)
    } else {
        (None, Some(adoption(None)?))
    };
    let mut config = assemble(
        initial_machine,
        initial_owner,
        install,
        initial_network,
        initial_cloudflare,
        initial_adoption,
    )?;
    let (mut iso, mut out, mut save) = files(&config, iso, out, None)?;
    loop {
        config.validate()?;
        note(
            "Step 7 of 7 · Review — secrets hidden",
            review(&config, &iso, &out, save.as_deref()),
        )?;
        match prompt(|| {
            select("Review your answers")
                .item(0, "Create the installer", "")
                .item(1, "Change an answer", "")
                .item(2, "Quit", "")
                .interact()
        })? {
            0 => break,
            1 => {
                change_answer(&mut config, &mut iso, &mut out, &mut save, plain)?;
            }
            _ => return quit(&config, &out, save.as_deref()),
        }
    }
    let text =
        Zeroizing::new(toml::to_string_pretty(&config).map_err(|_| "Could not encode config.")?);
    if let Some(path) = &save {
        super::save_config(path, &text)?;
    }
    // Once saved, all later errors (including Ctrl-C) identify the reusable config.
    let result = (|| {
        let spinner = start_progress(plain, "Writing the personal ISO and verifying it", true);
        let mut last_percent = 0;
        let result = super::personalize_text_with_progress(&iso, &text, &out, |done, total| {
            let percent = done * 100 / total.max(1);
            if let Some(bar) = &spinner {
                bar.set_position(percent);
            } else if percent >= last_percent + 25 {
                eprintln!("Writing and verifying: {percent}%");
                last_percent = percent;
            }
        });
        let message = if super::check_interrupted().is_err() {
            "Writing cancelled"
        } else if result.is_ok() {
            "Personal ISO written and verified"
        } else {
            "Writing failed"
        };
        finish_progress(spinner, message, result.is_err());
        result?;
        note("Next steps", format!("Write {} to a USB stick with a disk imager or dd.\nCheck the device name twice: the stick is overwritten.\nBoot {} from it in UEFI mode.\nKeep the stick private until the install has finished.", terminal_text(&out.file_name().unwrap_or_default().to_string_lossy()), config.machine.hostname)).map_err(|e| e.to_string())?;
        prompt(|| {
            cliclack::outro(
                "Personal installer ready. Treat the ISO and USB stick like a password.",
            )
        })
        .map_err(|e| e.to_string())
    })();
    result.map_err(|e| match &save {
        Some(path) => format!(
            "{e}\nYour answers are in {}. Retry using --config with this file.",
            display_path(path)
        )
        .into(),
        None => SetupError::from(e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_validate_and_review_redacts() {
        assert!(valid_hostname("veg-hub-01"));
        assert!(!valid_hostname("Bad Name"));
        assert!(size("64"));
        assert!(!size("0"));
        assert!(!size("1048577"));
        let base = include_str!("../../../veg-common/tests/fixtures/vegos.toml");
        let c = InstallConfig::parse(&format!(
            "{base}\n[network.wifi]\nssid = 'FAKE'\npassphrase = 'FAKE-SECRET-PASSWORD'\n"
        ))
        .unwrap();
        let review = review(
            &c,
            Path::new("generic.iso"),
            Path::new("personal.iso"),
            None,
        );
        assert!(review.contains("(hidden)"));
        assert!(!review.contains("FAKE-SECRET-PASSWORD"));
        let encoded = toml::to_string_pretty(&c).unwrap();
        assert!(InstallConfig::parse(&encoded).is_ok());
        assert_eq!(
            super::super::fat::image(&encoded).unwrap(),
            super::super::fat::image(&encoded).unwrap()
        );
    }

    #[test]
    fn key_review_keeps_the_full_comment() {
        let mut config = InstallConfig::parse(include_str!(
            "../../../veg-common/tests/fixtures/vegos.toml"
        ))
        .unwrap();
        let material = config.owner.ssh_keys[0]
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        config.owner.ssh_keys = vec![format!("{material} laptop-2026 with a full owner comment")];
        let body = review(&config, Path::new("in.iso"), Path::new("out.iso"), None);
        assert!(body.contains("             laptop-2026 with a full owner comment"));
        assert!(!github::picker_label(&config.owner.ssh_keys[0]).contains("laptop"));
    }

    #[test]
    fn target_construction_paths_and_role_branching() {
        for (choice, bus) in [
            (0, "Nvme"),
            (1, "Sata"),
            (2, "Usb"),
            (3, "Scsi"),
            (4, "Virtio"),
        ] {
            let target = disk_rule(choice, 64, 1024, "FAKE-MODEL".into()).unwrap();
            let Target::Rule(rule) = &target else {
                panic!("rule expected")
            };
            assert_eq!(rule.rule.min_size, 68_719_476_736);
            assert_eq!(rule.rule.max_size, 1_099_511_627_776);
            assert!(rule.wipe);
            assert_eq!(format!("{:?}", rule.rule.bus), bus);
            let summary = target_summary(&target);
            assert!(summary.contains("Erases"));
            assert!(summary.contains("64 to 1024 GiB"));
        }
        assert!(disk_rule(5, 64, 1024, "FAKE".into()).is_err());
        assert!(disk_rule(0, 1024, 64, "FAKE".into()).is_err());
        assert!(disk_rule(0, u64::MAX, u64::MAX, "FAKE".into()).is_err());
        let base = include_str!("../../../veg-common/tests/fixtures/vegos.toml");
        let c = InstallConfig::parse(base).unwrap();
        assert!(assemble(c.machine, c.owner, c.install, c.network, None, None).is_ok());
        let c = InstallConfig::parse(base).unwrap();
        let machine = Machine {
            hostname: c.machine.hostname,
            role: Role::Node,
        };
        assert!(assemble(machine, c.owner, c.install, c.network, None, None).is_err());
        let c = InstallConfig::parse(&format!(
            "{}\n[adoption]\nhub = '192.0.2.1:443'\npairing_secret = 'FAKE-PAIRING-DO-NOT-PRINT'",
            base.replace("role = \"hub\"", "role = \"node\"")
        ))
        .unwrap();
        let summary = review(&c, Path::new("in.iso"), Path::new("out.iso"), None);
        assert!(!summary.contains("FAKE-PAIRING-DO-NOT-PRINT"));
        assert!(!summary.contains("Cloudflare"));
        assert!(!summary.contains("Remote SSH"));
        assert!(summary.contains("pairing secret (hidden)"));
        assert!(assemble(c.machine, c.owner, c.install, c.network, None, c.adoption).is_ok());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("exists");
        fs::write(&path, "FAKE").unwrap();
        assert!(!output_ok(path.to_str().unwrap()));
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path().join("absent"), &link).unwrap();
        assert!(!output_ok(link.to_str().unwrap()));
        assert!(output_ok(dir.path().join("new").to_str().unwrap()));
        assert!(!expand_path("~/test").starts_with("~"));
    }
    /// Test-only PTY entry point used by scripts/record-config-wizard.py.
    #[test]
    #[ignore = "run through the local fixture PTY recorder"]
    fn recording_driver() {
        let mut args = vec!["personalize".to_owned()];
        if std::env::var("VEG_TEST_PLAIN_FLAG").as_deref() == Ok("1") {
            args.push("--plain".into());
        }
        println!("Recording CLI: veg iso {}", args.join(" "));
        super::super::run(&args).unwrap();
    }
}
