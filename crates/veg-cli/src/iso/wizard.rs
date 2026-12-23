//! Guided terminal setup. Field predicates and config construction are independent
//! of prompt I/O; all writes use the same validated path as --config.
use super::github;
use crate::cloudflare::files::HubBlock;
use cliclack::{confirm, input, select};
use zeroize::Zeroizing;
pub(crate) mod theme;
use std::{
    fs,
    io::{self, IsTerminal, Read},
    path::{Path, PathBuf},
};
use veg_common::{
    install_config::{
        Blank, Bus, DiskRule, Install, Largest, LargestTarget, Network, Owner, RuleTarget, Secret,
        SerialTarget, Target, Wifi,
        fleet::{FleetConfig, JoinCredential, Naming, Profile},
    },
    validation::{
        owner_keys, public_key, safe_text, valid_disk_sizes, valid_github, valid_wifi_passphrase,
    },
};

#[derive(Debug)]
pub(crate) enum SetupError {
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
pub(crate) fn note(title: &str, body: impl std::fmt::Display) -> Result<()> {
    let width = usize::from(console::Term::stderr().size().1)
        .saturating_sub(8)
        .clamp(20, 72);
    let body = note_body(title, &body.to_string(), width);
    prompt(|| cliclack::note(title, body))
}
fn note_body(title: &str, body: &str, width: usize) -> String {
    let review = title.starts_with("Step 7");
    let mut paths = false;
    body.lines()
        .map(|line| {
            // review() puts its pre-wrapped path row last. Do not wrap it a
            // second time at spaces inside a path component.
            paths |= review && line.starts_with("Writes to");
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
        .join("\n")
}
pub(crate) fn ask(
    label: &str,
    default: &str,
    valid: impl Fn(&str) -> bool + 'static,
    error: &str,
) -> Result<String> {
    let error = error.to_owned();
    prompt(|| {
        let field = input(label).required(false);
        let field = if default.is_empty() {
            field.placeholder("")
        } else {
            field.default_input(default)
        };
        field
            .validate(move |s: &String| {
                if valid(s) {
                    Ok(())
                } else {
                    Err(textwrap::fill(&error, 72))
                }
            })
            .interact()
    })
}
fn text(s: &str) -> bool {
    safe_text(s, 256)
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
fn ssh_dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| SetupError::from("Cannot find home directory ($HOME is not set)."))?;
    Ok(home.join(".ssh"))
}
fn local_keys() -> Vec<PathBuf> {
    let Ok(dir_path) = ssh_dir() else {
        return Vec::new();
    };
    let Ok(dir) = fs::read_dir(dir_path) else {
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
fn check_existing_dedicated_key(dir: &Path) -> Result<Option<String>> {
    let priv_path = dir.join("id_ed25519_vegetableos");
    let pub_path = dir.join("id_ed25519_vegetableos.pub");

    if priv_path.symlink_metadata().is_ok() && pub_path.symlink_metadata().is_ok() {
        if priv_path.is_symlink()
            || pub_path.is_symlink()
            || !priv_path.is_file()
            || !pub_path.is_file()
        {
            return Err("Dedicated owner key paths must be regular files, never symlinks.".into());
        }
        let pub_line = read_limited(&pub_path)?
            .lines()
            .find(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                SetupError::from(format!(
                    "Existing public key {} is empty.",
                    pub_path.display()
                ))
            })?;
        public_key(&pub_line).map_err(SetupError::from)?;
        Ok(Some(pub_line))
    } else if priv_path.symlink_metadata().is_ok() || pub_path.symlink_metadata().is_ok() {
        let existing = if priv_path.exists() {
            &priv_path
        } else {
            &pub_path
        };
        Err(format!(
            "Key file {} already exists; refusing to overwrite. Move or remove it to generate a new key.",
            existing.display()
        )
        .into())
    } else {
        Ok(None)
    }
}

fn perform_dedicated_key_generation(
    dir: &Path,
    keygen_bin: &str,
    empty_passphrase: bool,
) -> Result<String> {
    let priv_path = dir.join("id_ed25519_vegetableos");
    let pub_path = dir.join("id_ed25519_vegetableos.pub");

    if priv_path.symlink_metadata().is_ok() || pub_path.symlink_metadata().is_ok() {
        let existing = if priv_path.exists() {
            &priv_path
        } else {
            &pub_path
        };
        return Err(format!(
            "Key file {} already exists; refusing to overwrite. Move or remove it to generate a new key.",
            existing.display()
        )
        .into());
    }

    if !dir.exists() {
        fs::create_dir_all(dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("Cannot protect SSH directory: {e}"))?;
        }
    }

    let check = std::process::Command::new(keygen_bin)
        .arg("-V")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if check.is_err() {
        return Err("OpenSSH `ssh-keygen` command not found on this computer. Please install OpenSSH or paste an existing public key.".into());
    }

    // Generate in a private staging directory. Publishing with hard links cannot
    // overwrite a file created after the initial check, including dangling symlinks.
    let staged = tempfile::Builder::new()
        .prefix(".vegetableos-key-")
        .tempdir_in(dir)
        .map_err(|e| format!("Cannot stage owner key: {e}"))?;
    let staged_private = staged.path().join("key");
    let staged_public = staged.path().join("key.pub");
    let comment = "vegetableos-owner";
    let mut cmd = std::process::Command::new(keygen_bin);
    cmd.args(["-t", "ed25519", "-C", comment, "-f"]);
    cmd.arg(&staged_private);

    if empty_passphrase {
        cmd.args(["-N", ""]);
    }

    cmd.stdin(std::process::Stdio::inherit());
    cmd.stdout(std::process::Stdio::inherit());
    cmd.stderr(std::process::Stdio::inherit());

    let status = cmd
        .status()
        .map_err(|e| format!("Failed to execute ssh-keygen: {e}"))?;
    if !status.success() {
        return Err("Key generation failed or was cancelled by user.".into());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged_private, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Cannot protect owner key: {e}"))?;
        fs::set_permissions(&staged_public, fs::Permissions::from_mode(0o644))
            .map_err(|e| format!("Cannot set public key permissions: {e}"))?;
    }

    if !staged_public.exists() {
        return Err("Public key was not created.".into());
    }

    let pub_line = read_limited(&staged_public)?
        .lines()
        .find(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| SetupError::from("Created public key file is empty."))?;
    public_key(&pub_line).map_err(SetupError::from)?;
    fs::hard_link(&staged_private, &priv_path)
        .map_err(|e| format!("Cannot save private key without overwriting: {e}"))?;
    fs::hard_link(&staged_public, &pub_path).map_err(|e| {
        format!(
            "Private key saved at {}; public key could not be saved without overwriting: {e}",
            priv_path.display()
        )
    })?;
    Ok(pub_line)
}

fn install_dedicated_key_identity(dir: &Path) -> Result<()> {
    let path = dir.join("config");
    let mut output =
        crate::cloudflare::files::Output::prepare(&path, true, true).map_err(SetupError::from)?;
    let marker = "# VegetableOS dedicated owner key (local computer only)";
    if !output
        .text()
        .map_err(SetupError::from)?
        .lines()
        .any(|line| line == marker)
    {
        // Host * closes the entry so unrelated SSH hosts keep their own settings.
        let text = format!(
            "{marker}\nHost veg-hub-*\n    IdentityFile ~/.ssh/id_ed25519_vegetableos\nHost *\n{}",
            output.text().map_err(SetupError::from)?
        );
        output.stage(text.as_bytes()).map_err(SetupError::from)?;
        output.publish().map_err(SetupError::from)?;
    }
    Ok(())
}

fn generate_or_reuse_dedicated_key(_plain: bool) -> Result<String> {
    let dir = ssh_dir()?;
    let priv_path = dir.join("id_ed25519_vegetableos");
    let pub_path = dir.join("id_ed25519_vegetableos.pub");

    if let Some(pub_line) = check_existing_dedicated_key(&dir)? {
        let label = github::picker_label(&pub_line);
        let confirmed = prompt(|| {
            confirm(format!(
                "Found existing dedicated owner key at {}:\n  {label}\nReuse this key?",
                pub_path.display()
            ))
            .initial_value(true)
            .interact()
        })?;
        if !confirmed {
            return Err(
                "Cancelled key reuse. Choose another key option or rename the existing key file."
                    .into(),
            );
        }
        install_dedicated_key_identity(&dir)?;
        return Ok(pub_line);
    }

    let proceed = prompt(|| {
        confirm(format!(
            "Generate a new dedicated Ed25519 owner key locally at {}?",
            priv_path.display()
        ))
        .initial_value(true)
        .interact()
    })?;
    if !proceed {
        return Err("Key generation cancelled.".into());
    }

    // OpenSSH owns the passphrase prompt on the terminal; never collect it in argv or env.
    let pub_line = perform_dedicated_key_generation(&dir, "ssh-keygen", false)?;
    install_dedicated_key_identity(&dir)?;

    let label = github::picker_label(&pub_line);
    let _ = cliclack::log::success(format!(
        "Dedicated owner key ready:\n  {label}\n  Private: {}\n  Public:  {}",
        priv_path.display(),
        pub_path.display()
    ));

    Ok(pub_line)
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
        "Step 2 of 7 · Your SSH keys",
        "These keys let you, the owner, sign in to your PCs over SSH.\nOnly public keys are stored.\nNot sure? Choose \"Create dedicated owner key\".",
    )?;
    loop {
        let source = prompt(|| {
            select("Where are your keys?")
                .initial_value(i32::from(current.is_some_and(|o| o.github.is_none())))
                .item(0, "GitHub username", "Fetches github.com/<user>.keys")
                .item(1, "Local public key files", "Pick from ~/.ssh/*.pub")
                .item(
                    2,
                    "Create dedicated owner key",
                    "Generates ~/.ssh/id_ed25519_vegetableos on this computer",
                )
                .item(
                    3,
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
                        username: None,
                        password_hash: None,
                        ssh_keys,
                        github: Some(user),
                    })
            }
            1 => {
                let files = local_keys();
                if files.is_empty() {
                    let create = prompt(|| {
                        confirm("No ~/.ssh/*.pub files found. Generate a dedicated owner key now?")
                            .initial_value(true)
                            .interact()
                    })?;
                    if create {
                        generate_or_reuse_dedicated_key(plain)
                            .and_then(|k| owner_keys(&[k]).map_err(SetupError::from))
                            .map(|ssh_keys| Owner {
                                username: None,
                                password_hash: None,
                                ssh_keys,
                                github: None,
                            })
                    } else {
                        Err("No ~/.ssh/*.pub files found. Generate one with `ssh-keygen -t ed25519`, or choose Paste or GitHub instead.".into())
                    }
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
                            username: None,
                            password_hash: None,
                            ssh_keys,
                            github: None,
                        })
                }
            }
            2 => generate_or_reuse_dedicated_key(plain)
                .and_then(|k| owner_keys(&[k]).map_err(SetupError::from))
                .map(|ssh_keys| Owner {
                    username: None,
                    password_hash: None,
                    ssh_keys,
                    github: None,
                }),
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
                        username: None,
                        password_hash: None,
                        ssh_keys,
                        github: None,
                    })
            }
        };
        match result {
            Ok(mut owner) => {
                owner.password_hash = current.and_then(|o| o.password_hash.clone());
                owner.username = Some(ask(
                    "Owner username",
                    &current.map_or_else(veg_common::install_config::default_owner_username, |o| {
                        o.username().to_owned()
                    }),
                    veg_common::install_config::valid_owner_username,
                    "Use a non-system lowercase username (maximum 32 characters).",
                )?);
                loop {
                    let has_existing = owner.password_hash.is_some();
                    note(
                        "Optional console password",
                        if has_existing {
                            "A local console password allows logging in directly at the machine's physical monitor and keyboard if network or SSH fails. Setting one is recommended for physical recovery.\n\nEnter a new password (hidden) to change it, or press Enter to keep the current password setting."
                        } else {
                            "A local console password allows logging in directly at the machine's physical monitor and keyboard if network or SSH fails. Setting one is recommended: without it you can only sign in over SSH with your key.\n\nEnter a password (hidden), or press Enter to skip setting one."
                        },
                    )?;
                    let password =
                        Zeroizing::new(prompt(|| console::Term::stderr().read_secure_line())?);
                    if !password.is_empty() {
                        note(
                            "Console password",
                            "Enter the same password again (hidden).",
                        )?;
                        let confirmation =
                            Zeroizing::new(prompt(|| console::Term::stderr().read_secure_line())?);
                        if *password != *confirmation {
                            prompt(|| cliclack::log::warning("Console passwords differ"))?;
                            continue;
                        }
                        let salt = veg_common::identity::random_hex(12)?;
                        let salt = veg_common::release::unhex(&salt)?;
                        owner.password_hash = Some(console_hash(&password, &salt)?);
                    }
                    break;
                }
                owner.validate()?;
                return Ok(owner);
            }
            Err(e @ SetupError::Terminal(_)) => {
                return Err(e);
            }
            Err(e) => prompt(|| cliclack::log::warning(e))?,
        }
    }
}
/// SHA-512 crypt. macOS's openssl cannot make one.
fn console_hash(password: &str, salt: &[u8]) -> Result<Secret> {
    use sha_crypt::{PasswordHasher, ShaCrypt};
    let hash = ShaCrypt::SHA512
        .hash_password_with_salt(password.as_bytes(), salt)
        .map_err(|_| "Password hashing failed")?;
    // 5000 rounds is what an entry without this field means.
    Ok(hash.to_string().replacen("rounds=5000$", "", 1).into())
}
const DRIVE: &str = "Which drive may the installer erase?";
const INTERNET: &str = "How will the PC reach the internet?";
fn target(step: &str, current: Option<&Target>) -> Result<Target> {
    loop {
        let chosen = match prompt(|| {
            select(format!("{step}{DRIVE}"))
                .initial_value(match current {
                    Some(Target::Serial(_)) => 1,
                    Some(Target::Rule(_)) => 2,
                    Some(Target::Largest(_)) => 3,
                    _ => 0,
                })
                .item(
                    0,
                    "Only an empty drive",
                    "Safest. Stops if the PC still has Windows, Linux or files on it.",
                )
                .item(
                    3,
                    "The largest internal SSD",
                    "For a used PC. Erases Windows, Linux and all files on it.",
                )
                .item(
                    1,
                    "One drive, by serial number",
                    "For one PC. Erases that drive, even if it holds data.",
                )
                .item(
                    2,
                    "Drives that match a rule",
                    "Matches bus, size and model, then erases the drive.",
                )
                .interact()
        })? {
            3 => {
                note(
                    "Permanent data loss",
                    "At install time, the largest internal SSD of at least 64 GiB will be erased, including all files and OSes. Unplug all external storage first. USB, removable, hotplug and live-media disks are excluded. Any attached Thunderbolt/USB4 device beyond host routers aborts. No candidate or disks within 2% of the largest abort. No restore can undo this install.",
                )?;
                if !erase_gate("the largest internal SSD of each PC this stick installs")? {
                    continue;
                }
                Ok(Target::Largest(LargestTarget {
                    version: 1,
                    largest: Largest::InternalSsd,
                    wipe: true,
                    force: false,
                }))
            }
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
                Ok(Target::Serial(SerialTarget {
                    serial,
                    force: false,
                }))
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
pub(super) fn erase_gate(target: &str) -> Result<bool> {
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
pub(super) fn device_gate(target: &str, description: &str, scrub: Option<bool>) -> Result<bool> {
    let target = terminal_text(target);
    note(
        &format!(
            "This {} {target}",
            if scrub.is_some() { "scrubs" } else { "erases" }
        ),
        format!(
            "{description}\n{}",
            match scrub {
                Some(true) =>
                    "Every logical sector is zeroed and verified. Everything on it is lost, including the installer.",
                Some(false) =>
                    "Only the settings area is zeroed: settings and secrets are erased.\nAn intact generic installer stays bootable.",
                None => "Everything on it is lost. Nothing else is touched.",
            }
        ),
    )?;
    prompt(|| {
        input(format!(
            "Type ERASE to {} {target}\nLeave empty to cancel; nothing is written.",
            if scrub.is_some() { "scrub" } else { "write" }
        ))
        .required(false)
        .validate(|v: &String| {
            if v.is_empty() || v == "ERASE" {
                Ok(())
            } else {
                Err("Type ERASE exactly, or leave empty to cancel.")
            }
        })
        .interact::<String>()
    })
    .map(|v| !v.is_empty())
}
fn network(step: &str, current: Option<&Network>) -> Result<Network> {
    let wifi = prompt(|| {
        select(format!("{step}{INTERNET}"))
            .initial_value(current.is_some_and(|n| n.wifi.is_some()))
            .item(false, "Network cable", "Recommended")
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
        force: false,
    }))
}
fn bus_label(bus: usize) -> &'static str {
    ["NVMe", "SATA", "USB", "SCSI", "Virtio"][bus]
}
pub(super) fn target_summary(t: &Target) -> String {
    match t {
        Target::Largest(_) => "Largest internal SSD (at least 64 GiB). Permanently erases that disk. No candidate or a tie aborts (within 2% of the largest). Unplug all external storage first; attached Thunderbolt/USB4 devices abort.".into(),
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
pub(super) fn terminal_text(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}
fn display_path(path: &Path) -> String {
    let path = std::env::var_os("HOME")
        .and_then(|home| path.strip_prefix(home).ok().map(|p| Path::new("~").join(p)))
        .unwrap_or_else(|| path.to_owned());
    terminal_text(&path.display().to_string())
}
/// Everything the questions collect. Cloudflare setup supplies the last part.
struct Answers {
    fleet: String,
    count: u32,
    days: u32,
    created_at: u64,
    secret: Secret,
    owner: Owner,
    target: Target,
    network: Network,
    hub: Option<HubBlock>,
}
impl Answers {
    fn expires_at(&self) -> u64 {
        self.created_at + u64::from(self.days) * 86400
    }
    fn profile(&self) -> FleetConfig {
        FleetConfig {
            version: 2,
            fleet: Profile {
                // Cloudflare settings only ever travel with the fleet they were made for.
                id: self
                    .hub
                    .as_ref()
                    .map_or(&self.fleet, |block| &block.fleet_id)
                    .clone(),
                recovery: None,
                owner: self.owner.clone(),
                install: Install {
                    storage: None,
                    target: self.target.clone(),
                },
                network: self.network.clone(),
                naming: Naming::default(),
                owner_passkey: None,
                overrides: vec![],
            },
            hub: self.hub.as_ref().map(|block| block.cloudflare.clone()),
            claim: None,
            restore: None,
            join: JoinCredential {
                secret: self.secret.clone(),
                expires_at: self.expires_at(),
                // The first PC becomes the hub and uses none.
                use_cap: self.count.saturating_sub(1).max(1),
            },
        }
    }
    fn text(&self) -> Result<Zeroizing<String>> {
        toml::to_string_pretty(&self.profile())
            .map(Zeroizing::new)
            .map_err(|_| "Could not encode the settings.".into())
    }
}
fn review(a: &Answers, writes_to: &str) -> String {
    let mut lines = vec![if a.count == 1 {
        "PCs          1".into()
    } else {
        format!(
            "PCs          {}. The first becomes the hub; the others can join it until {}",
            a.count,
            super::utc_date(a.expires_at())
        )
    }];
    lines.push(format!(
        "Your keys    {}{}",
        a.owner.ssh_keys.len(),
        a.owner
            .github
            .as_ref()
            .map_or_else(String::new, |u| format!(", from GitHub user {u}"))
    ));
    for key in &a.owner.ssh_keys {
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
    lines.push(format!("Drive        {}", target_summary(&a.target)));
    lines.push(match &a.network.wifi {
        None => "Network      Cable".into(),
        Some(w) => format!(
            "Network      Wi-Fi {}, passphrase (hidden)",
            terminal_text(&w.ssid)
        ),
    });
    if let Some(block) = &a.hub {
        let cf = &block.cloudflare;
        if let Some(owner) = &cf.owner_access {
            lines.push(format!("Canopy       https://{}", owner.hostname));
        }
        lines.push(format!("Remote SSH   {}", cf.ssh_hostname));
    }
    lines.push(wrap_path("Writes to", writes_to));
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

/// Asks for a new file, unless the installer goes straight to a stick.
fn destination(
    step: &str,
    name: &str,
    out: Option<&Path>,
    device: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(device) = device {
        return Ok(device.to_owned());
    }
    let free = (1..100)
        .map(|n| match n {
            1 => format!("{name}.iso"),
            n => format!("{name}-{n}.iso"),
        })
        .find(|name| output_ok(name))
        .unwrap_or_default();
    let path = ask(
        &format!("{step}Name for your installer file (it needs about 7 GB)"),
        &out.map_or(free, |p| p.display().to_string()),
        output_ok,
        "That file already exists, or its folder does not. Choose a new file name.",
    )
    .map(|s| expand_path(&s))?;
    tempfile::NamedTempFile::new_in(super::parent(&path))
        .map_err(|_| "output directory is not writable")?;
    Ok(path)
}
fn machines(current: u32) -> Result<u32> {
    note(
        "Step 1 of 7 · Your PCs",
        "The first PC you install becomes your hub: it runs workspaces and also\nCanopy, the page you control everything from. One PC is enough to start,\nand you can add more at any time.",
    )?;
    ask(
        "How many PCs will you install with this stick?",
        &current.to_string(),
        |s| s.parse::<u32>().is_ok_and(|n| (1..=1_000_000).contains(&n)),
        "Enter a number, 1 or higher.",
    )?
    .parse()
    .map_err(|_| "invalid number of PCs".into())
}
fn change_answer(a: &mut Answers, plain: bool) -> Result<()> {
    match prompt(|| {
        select("Which answer would you like to change?")
            .item(0, "Number of PCs", "And how long they may join")
            .item(1, "Your SSH keys", "Source, username and console password")
            .item(2, "Drive", "What the installer may erase")
            .item(3, "Network", "Cable or Wi-Fi")
            .interact()
    })? {
        0 => {
            a.count = machines(a.count)?;
            if a.count > 1 {
                a.days = ask(
                    "How many days may the other PCs join, starting today?",
                    &a.days.to_string(),
                    |s| s.parse::<u32>().is_ok_and(|n| (1..=365).contains(&n)),
                    "Enter a number from 1 to 365.",
                )?
                .parse()
                .map_err(|_| "invalid number of days")?;
            }
        }
        1 => a.owner = owner(Some(&a.owner), plain)?,
        2 => a.target = target("", Some(&a.target))?,
        _ => a.network = network("", Some(&a.network))?,
    }
    Ok(())
}
/// Pick up Cloudflare settings an earlier run left in this folder.
fn earlier_setup(args: &[String]) -> Result<(String, Option<HubBlock>)> {
    let (fleet, block) = crate::cloudflare::earlier(args)?;
    let Some(block) = block else {
        return Ok((fleet, None));
    };
    let path = display_path(&block.source);
    note(
        "Cloudflare is already set up",
        format!(
            "{path} holds the Cloudflare settings for https://{}.\nReuse them to install your first PC, or to install it again. Do not reuse them while a hub made with them is still running: this stick would make a second one.\nTo add a PC to a hub that is running, use veg iso add instead.",
            block
                .cloudflare
                .owner_access
                .as_ref()
                .map_or(&block.cloudflare.ssh_hostname, |owner| &owner.hostname)
        ),
    )?;
    if prompt(|| {
        confirm("Reuse these Cloudflare settings?")
            .initial_value(true)
            .interact()
    })? {
        return Ok((fleet, Some(block)));
    }
    Err(format!("Nothing was changed. To start over with new Cloudflare settings, run veg iso personalize in another folder, or move {path} away first.").into())
}
pub(crate) fn start_progress(
    plain: bool,
    message: &str,
    write: bool,
) -> Option<cliclack::ProgressBar> {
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
pub(crate) fn finish_progress(bar: Option<cliclack::ProgressBar>, message: &str, error: bool) {
    // cliclack 0.4 prints before clearing its ticker; clear first to prevent a stale frame.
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
}
pub(super) fn check_terminal() -> std::result::Result<(), String> {
    if io::stdin().is_terminal() && io::stderr().is_terminal() {
        return Ok(());
    }
    Err("Guided setup needs a terminal. Pass --config and --out for non-interactive use.".into())
}
#[allow(clippy::too_many_lines)] // One conversation, in the order the owner sees it.
pub(super) fn run(
    iso: &Path,
    out: Option<&Path>,
    plain: bool,
    device: Option<&Path>,
    erased: bool,
    setup_args: &[String],
) -> Result<()> {
    let plain = plain || std::env::var("VEG_PLAIN").as_deref() == Ok("1");
    theme::install(plain);
    prompt(|| cliclack::intro("VegetableOS · Make your installer"))?;
    note(
        "Welcome",
        "This asks about your PC, sets up Cloudflare for remote access, and writes an installer made for you.\nThe installer holds secrets: treat the file and the USB stick like a password.\nUse arrows to choose, Enter to continue, Ctrl-C to cancel.",
    )?;
    let (fleet, hub) = earlier_setup(setup_args)?;
    let mut answers = Answers {
        fleet,
        count: machines(1)?,
        days: 7,
        created_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "invalid clock")?
            .as_secs(),
        secret: veg_common::identity::random_hex(32)?.to_string().into(),
        owner: owner(None, plain)?,
        target: target("Step 3 of 7 · ", None)?,
        network: network("Step 4 of 7 · ", None)?,
        hub,
    };
    let out = destination("Step 5 of 7 · ", "vegetableos", out, device)?;
    // Everything that can be checked here is, before Cloudflare changes.
    super::preflight_config(&answers.text()?, true)?;
    if answers.hub.is_none() {
        note(
            "Step 6 of 7 · Cloudflare",
            "You reach your PC from anywhere through your own Cloudflare account. Only you can sign in.",
        )?;
        let mut args = setup_args.to_vec();
        if !args.iter().any(|v| v == "--hub-user") {
            args.extend(["--hub-user".into(), answers.owner.username().into()]);
        }
        answers.hub = Some(crate::cloudflare::inline(Some(&answers.fleet), &args)?);
    }
    let writes_to = if device.is_some() {
        format!("{}, erased and overwritten", display_path(&out))
    } else {
        display_path(&out)
    };
    loop {
        super::preflight_config(&answers.text()?, true)?;
        note(
            "Step 7 of 7 · Review — secrets hidden",
            review(&answers, &writes_to),
        )?;
        match prompt(|| {
            select("Is this right?")
                .item(0, "Create the installer", "")
                .item(1, "Change an answer", "")
                .item(2, "Quit", "")
                .interact()
        })? {
            0 => break,
            1 => change_answer(&mut answers, plain)?,
            _ => {
                crate::cloudflare::inline_recovery();
                return prompt(|| {
                    cliclack::outro_cancel("Setup cancelled. No installer was written.")
                });
            }
        }
    }
    let text = answers.text()?;
    let Some(next) = write(iso, &text, &out, device, erased, plain)? else {
        return Ok(());
    };
    note(
        "What to do now",
        what_now(&answers, device.is_none().then_some(&out)),
    )?;
    prompt(|| cliclack::outro("Your installer is ready. Write down what is printed below."))?;
    if let Some(next) = next {
        println!("{}", next.as_str());
    }
    Ok(())
}
/// Asks about the new PC, has `invite` fetch the hub's part, and writes the stick.
pub(super) fn add(
    iso: &Path,
    out: Option<&Path>,
    plain: bool,
    invite: impl FnOnce(Target, Network) -> std::result::Result<(Zeroizing<String>, u64), String>,
) -> Result<()> {
    let plain = plain || std::env::var("VEG_PLAIN").as_deref() == Ok("1");
    theme::install(plain);
    prompt(|| cliclack::intro("VegetableOS · Add a PC to your hub"))?;
    let target = target("", None)?;
    let network = network("", None)?;
    let out = destination("", "vegetableos-add", out, None)?;
    note(
        "Asking your hub",
        "Your hub makes the join code. Canopy goes away for a moment; workspaces keep running.\nYour browser may ask you to sign in to Cloudflare.",
    )?;
    let (text, expires) = invite(target, network)?;
    write_file(iso, &text, &out, plain)?;
    let mut lines = write_down(Some(&out));
    lines.push("Start the new PC from the stick. It installs by itself and turns itself off. Remove the stick and start it again.".into());
    lines.push("Then open Canopy, compare the code on the PC's screen and approve it.".into());
    lines.push(format!(
        "The stick works for more PCs too, until {}. Afterwards, erase it with veg iso scrub and delete the file.",
        super::utc_date(expires)
    ));
    note("What to do now", lines.join("\n"))?;
    prompt(|| cliclack::outro("Your installer is ready. Treat it like a password."))
}
fn write_down(file: Option<&PathBuf>) -> Vec<String> {
    file.map(|file| {
        format!(
            "Write {} to a USB stick of 8 GB or more with a disk imager or dd. That erases the stick.",
            display_path(file)
        )
    })
    .into_iter()
    .collect()
}
fn what_now(a: &Answers, file: Option<&PathBuf>) -> String {
    let mut lines = write_down(file);
    lines.push("Start the PC from the stick. It installs by itself and turns itself off. Remove the stick and start it again.".into());
    if a.count > 1 {
        lines.push("Install the PC you want as the hub first. Then start the others from the same stick: each one waits in Canopy until you approve it.".into());
    }
    lines.push(
        "Use one stick. A second copy of this installer would try to make a second hub.".into(),
    );
    lines.push("Afterwards, erase the stick with veg iso scrub and delete the file.".into());
    lines.join("\n")
}
type NextSteps = Option<Zeroizing<String>>;
/// Nothing when the owner did not confirm erasing the stick.
fn write(
    iso: &Path,
    text: &str,
    out: &Path,
    device: Option<&Path>,
    erased: bool,
    plain: bool,
) -> Result<Option<NextSteps>> {
    let Some(device) = device else {
        return write_file(iso, text, out, plain).map(Some);
    };
    let next = write_stick(iso, text, device, erased, plain)?;
    if next.is_none() {
        prompt(|| {
            cliclack::outro_cancel(format!(
                "Setup cancelled. Nothing was written to {}.",
                display_path(device)
            ))
        })?;
    }
    Ok(next)
}
fn write_file(iso: &Path, text: &str, out: &Path, plain: bool) -> Result<NextSteps> {
    let spinner = start_progress(plain, "Writing your installer and checking it", true);
    let mut last_percent = 0;
    let written = super::personalize_text_deferred(iso, text, out, |done, total| {
        let percent = done * 100 / total.max(1);
        if let Some(bar) = &spinner {
            bar.set_position(percent);
        } else if percent >= last_percent + 25 {
            eprintln!("Writing and checking: {percent}%");
            last_percent = percent;
        }
    });
    let message = if super::check_interrupted().is_err() {
        "Writing cancelled"
    } else if written.is_err() {
        "Writing failed"
    } else {
        "Installer written and checked"
    };
    finish_progress(spinner, message, written.is_err());
    Ok(written?.1)
}
fn write_stick(
    iso: &Path,
    text: &str,
    device: &Path,
    erased: bool,
    plain: bool,
) -> Result<Option<NextSteps>> {
    let spinner = start_progress(plain, "Preparing your installer", false);
    let prepared = super::device::prepare(iso, text);
    finish_progress(
        spinner,
        if prepared.is_ok() {
            "Installer prepared and checked"
        } else {
            "Preparing the installer failed"
        },
        prepared.is_err(),
    );
    let (_dir, image, next) = prepared?;
    let mut spinner: Option<cliclack::ProgressBar> = None;
    let mut last_percent = 0;
    let written = super::device::write_image(&image, device, erased, |phase, done, total| {
        if done == 0 {
            if let Some(bar) = spinner.take() {
                bar.clear();
            }
            last_percent = 0;
            spinner = start_progress(plain, &format!("{phase}: {}", display_path(device)), true);
        }
        let percent = done * 100 / total.max(1);
        if let Some(bar) = &spinner {
            bar.set_position(percent);
        } else if percent >= last_percent + 25 {
            eprintln!("{phase}: {percent}%");
            last_percent = percent;
        }
    });
    if matches!(written, Ok(false)) {
        return Ok(None);
    }
    finish_progress(
        spinner,
        if written.is_ok() {
            "Stick written and checked"
        } else {
            "Writing failed"
        },
        written.is_err(),
    );
    written?;
    Ok(Some(next))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn answers() -> Answers {
        let c = FleetConfig::parse(include_str!(
            "../../../veg-common/tests/fixtures/fleet-v2.toml"
        ))
        .unwrap();
        Answers {
            fleet: "00000000-0000-0000-0000-000000000020".into(),
            count: 1,
            days: 7,
            created_at: 1_800_000_000,
            secret: "ab".repeat(32).into(),
            owner: c.fleet.owner,
            target: Target::Blank(Blank::Blank),
            network: Network {
                wifi: Some(Wifi {
                    ssid: "FAKE".into(),
                    passphrase: "FAKE-SECRET-PASSWORD".to_owned().into(),
                }),
            },
            hub: Some(HubBlock {
                fleet_id: "00000000-0000-0000-0000-000000000099".into(),
                cloudflare: c.hub.unwrap(),
                source: "hub.toml".into(),
            }),
        }
    }
    #[test]
    fn answers_make_a_stick_for_one_pc_or_several() {
        let mut a = answers();
        // Cloudflare settings never travel with another fleet's name.
        let one = FleetConfig::parse(&a.text().unwrap()).unwrap();
        assert_eq!(one.fleet.id, a.hub.as_ref().unwrap().fleet_id);
        assert_eq!((one.join.use_cap, one.join.expires_at), (1, 1_800_604_800));
        a.count = 4;
        a.days = 2;
        let four = FleetConfig::parse(&a.text().unwrap()).unwrap();
        assert_eq!(
            (four.join.use_cap, four.join.expires_at),
            (3, 1_800_172_800)
        );
        assert!(what_now(&a, None).contains("approve"));
        a.count = 1;
        assert!(!what_now(&a, None).contains("approve"));
        // Before Cloudflare setup, everything else is already checked.
        a.hub = None;
        super::super::preflight_config(&a.text().unwrap(), true).unwrap();
        a.target = Target::Serial(SerialTarget {
            serial: String::new(),
            force: false,
        });
        assert!(super::super::preflight_config(&a.text().unwrap(), true).is_err());
    }
    #[test]
    fn review_shows_the_choices_and_hides_secrets() {
        assert!(size("64"));
        assert!(!size("0"));
        assert!(!size("1048577"));
        let a = answers();
        let review = review(&a, "~/vegetableos.iso");
        assert!(review.contains("passphrase (hidden)"));
        assert!(!review.contains("FAKE-SECRET-PASSWORD"));
        assert!(!review.contains(&"ab".repeat(32)));
        let cloudflare = &a.hub.as_ref().unwrap().cloudflare;
        assert!(!review.contains(cloudflare.credentials_json.expose()));
        assert!(review.contains(&cloudflare.ssh_hostname));
        assert!(review.ends_with("Writes to    ~/vegetableos.iso"));
    }

    #[test]
    fn console_password_hash_matches_openssl() {
        // printf %s 'correct horse' | openssl passwd -6 -stdin -salt V/WNdVLNY/mQVl4R
        let hash = console_hash("correct horse", b"a fixed salt").unwrap();
        assert!(veg_common::install_config::valid_password_hash(
            hash.expose()
        ));
        assert_eq!(
            hash.expose(),
            "$6$V/WNdVLNY/mQVl4R$opy6eJVj7JkVuwCk2euU4Z1xM0E15E0Cf5UTCfeyrYdjYRhks17Ly53NHkHzKjPxBiHMLANBBI.1yKRFeHFGC1"
        );
    }

    #[test]
    fn key_review_keeps_the_full_comment() {
        let mut a = answers();
        let material = a.owner.ssh_keys[0]
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        a.owner.ssh_keys = vec![format!("{material} laptop-2026 with a full owner comment")];
        let body = review(&a, "out.iso");
        assert!(body.contains("             laptop-2026 with a full owner comment"));
        assert!(!github::picker_label(&a.owner.ssh_keys[0]).contains("laptop"));
    }

    #[test]
    fn largest_target_review_and_config_preserve_erase_consent() {
        let mut a = answers();
        a.target = Target::Largest(LargestTarget {
            version: 1,
            largest: Largest::InternalSsd,
            wipe: true,
            force: false,
        });
        let summary = target_summary(&a.target);
        assert!(summary.contains("Largest internal SSD"));
        assert!(summary.contains("Permanently erases"));
        assert!(summary.contains("tie aborts"));
        assert!(summary.contains("within 2%"));
        assert!(summary.contains("Unplug all external storage"));
        assert!(review(&a, "out.iso").contains(&summary));
        let written = FleetConfig::parse(&a.text().unwrap()).unwrap();
        assert!(matches!(written.fleet.install.target, Target::Largest(t) if t.wipe && !t.force));
    }

    #[test]
    fn target_rules_and_output_paths() {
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

    #[test]
    fn dedicated_key_creation_and_reuse_in_tempdir() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let ssh_dir = temp.path().join(".ssh");

        // 1. Initial check: no key exists
        assert_eq!(check_existing_dedicated_key(&ssh_dir).unwrap(), None);

        // 2. Generation with invalid binary fails cleanly with prerequisite error
        let err =
            perform_dedicated_key_generation(&ssh_dir, "nonexistent-ssh-keygen-bin-xyz", true)
                .unwrap_err();
        assert!(err.to_string().contains("ssh-keygen"));

        // 3. Generation with platform ssh-keygen succeeds in tempdir
        let pub_key = perform_dedicated_key_generation(&ssh_dir, "ssh-keygen", true).unwrap();
        assert!(pub_key.starts_with("ssh-ed25519 "));
        assert!(public_key(&pub_key).is_ok());

        let priv_path = ssh_dir.join("id_ed25519_vegetableos");
        let pub_path = ssh_dir.join("id_ed25519_vegetableos.pub");
        assert!(priv_path.exists());
        assert!(pub_path.exists());

        // Check restrictive permissions
        let priv_mode = fs::metadata(&priv_path).unwrap().permissions().mode() & 0o777;
        let pub_mode = fs::metadata(&pub_path).unwrap().permissions().mode() & 0o777;
        let dir_mode = fs::metadata(&ssh_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(priv_mode, 0o600);
        assert_eq!(pub_mode, 0o644);
        assert_eq!(dir_mode, 0o700);

        install_dedicated_key_identity(&ssh_dir).unwrap();
        let config = fs::read_to_string(ssh_dir.join("config")).unwrap();
        assert!(
            config.contains(
                "Host veg-hub-*\n    IdentityFile ~/.ssh/id_ed25519_vegetableos\nHost *\n"
            )
        );
        install_dedicated_key_identity(&ssh_dir).unwrap();
        assert_eq!(config, fs::read_to_string(ssh_dir.join("config")).unwrap());
        // 4. Overwrite protection: calling generation again refuses to overwrite
        let err = perform_dedicated_key_generation(&ssh_dir, "ssh-keygen", true).unwrap_err();
        assert!(
            err.to_string()
                .contains("already exists; refusing to overwrite")
        );

        // 5. Existing key detection returns the generated public key
        let existing = check_existing_dedicated_key(&ssh_dir).unwrap();
        assert_eq!(existing, Some(pub_key));

        // 6. Partial key refusal: remove pub file, leaves only private key
        fs::remove_file(&pub_path).unwrap();
        let err = check_existing_dedicated_key(&ssh_dir).unwrap_err();
        assert!(
            err.to_string()
                .contains("already exists; refusing to overwrite")
        );
    }
}
