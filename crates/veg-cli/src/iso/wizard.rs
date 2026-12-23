//! Guided terminal setup. Field predicates and config construction are independent
//! of prompt I/O; all writes use the same validated path as --config.
use super::github;
use cliclack::{confirm, input, select};
use zeroize::Zeroizing;
pub(crate) mod theme;
use std::{
    fs,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
};
use veg_common::{
    install_config::{
        Adoption, Blank, Bus, Cloudflare, DiskRule, Install, InstallConfig, Largest, LargestTarget,
        Machine, Network, Owner, Role, RuleTarget, Secret, SerialTarget, Target, Wifi,
    },
    validation::{
        owner_keys, public_key, safe_text, valid_disk_sizes, valid_github, valid_hostname,
        valid_hub, valid_pairing_secret, valid_wifi_passphrase,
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
        .join("\n")
}
pub(crate) fn ask(
    label: &str,
    default: &str,
    valid: impl Fn(&str) -> bool + 'static,
    error: &str,
) -> Result<String> {
    ask_with_placeholder(label, default, "", valid, error)
}
fn ask_with_placeholder(
    label: &str,
    default: &str,
    placeholder: &str,
    valid: impl Fn(&str) -> bool + 'static,
    error: &str,
) -> Result<String> {
    let error = error.to_owned();
    prompt(|| {
        let field = input(label).required(false);
        let field = if default.is_empty() {
            field.placeholder(placeholder)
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
    owner_for(current, plain, false)
}
fn owner_for(current: Option<&Owner>, plain: bool, fleet: bool) -> Result<Owner> {
    note(
        "Step 2 of 7 · Owner SSH keys",
        if fleet {
            "These keys get SSH access to every machine as owner.\nOnly public keys are stored."
        } else {
            "These keys get SSH access to the host as owner. Only public keys are stored."
        },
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
                            "A local console password allows logging in directly at the machine's physical monitor and keyboard if network or SSH fails. Setting one is recommended for physical recovery.\n\nEnter a password (hidden), or press Enter to skip setting one."
                        },
                    )?;
                    let password =
                        Zeroizing::new(prompt(|| console::Term::stderr().read_secure_line())?);
                    if !password.is_empty() {
                        note(
                            "Console password",
                            "Confirm the password (hidden); Enter at the first prompt skips it.",
                        )?;
                        let confirmation =
                            Zeroizing::new(prompt(|| console::Term::stderr().read_secure_line())?);
                        if *password != *confirmation {
                            prompt(|| cliclack::log::warning("Console passwords differ"))?;
                            continue;
                        }
                        let mut child = std::process::Command::new("openssl")
                            .args(["passwd", "-6", "-stdin"])
                            .stdin(std::process::Stdio::piped())
                            .stdout(std::process::Stdio::piped())
                            .stderr(std::process::Stdio::null())
                            .spawn()
                            .map_err(SetupError::Terminal)?;
                        child
                            .stdin
                            .take()
                            .ok_or("password pipe")?
                            .write_all(password.as_bytes())
                            .map_err(SetupError::Terminal)?;
                        let output = child.wait_with_output().map_err(SetupError::Terminal)?;
                        if !output.status.success() {
                            return Err("Password hashing failed".into());
                        }
                        owner.password_hash = Some(
                            String::from_utf8(output.stdout)
                                .map_err(|_| "Password hashing failed")?
                                .trim()
                                .to_owned()
                                .into(),
                        );
                        break;
                    } else if owner.password_hash.is_none() {
                        let confirm_skip = prompt(|| {
                            confirm("Skip setting a console password? Physical login will be unavailable; owner-key SSH will be your sole local recovery route.")
                                .initial_value(false)
                                .interact()
                        })?;
                        if confirm_skip {
                            break;
                        }
                    } else {
                        // Preserving existing password
                        break;
                    }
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
fn target(current: Option<&Target>) -> Result<Target> {
    target_for(current, false)
}
fn target_for(current: Option<&Target>, fleet: bool) -> Result<Target> {
    loop {
        let chosen = match prompt(|| {
            select("Step 3 of 7 · Install target")
                .initial_value(match current {
                    Some(Target::Serial(_)) => 1,
                    Some(Target::Rule(_)) => 2,
                    Some(Target::Largest(_)) => 3,
                    _ => 0,
                })
                .item(
                    0,
                    "Blank disk",
                    if fleet {
                        "Safest. Applies to every machine."
                    } else {
                        "Safest. More than one match aborts the install."
                    },
                )
                .item(
                    1,
                    "Disk by serial",
                    if fleet {
                        "One machine only; use config overrides for a fleet."
                    } else {
                        "Erases that disk, even if it holds data."
                    },
                )
                .item(
                    2,
                    "Internal disk by rule",
                    "Matches bus, size and model, then erases it.",
                )
                .item(
                    3,
                    "Largest internal SSD",
                    "Erases the largest internal SSD; disks within 2% tie and abort.",
                )
                .interact()
        })? {
            3 => {
                note(
                    "Permanent data loss",
                    "At install time, the largest internal SSD of at least 64 GiB will be erased, including all files and OSes. Unplug all external storage first. USB, removable, hotplug and live-media disks are excluded. Any attached Thunderbolt/USB4 device beyond host routers aborts. No candidate or disks within 2% of the largest abort. Default storage: 100 GiB root and at least 64 GiB pool on disks >= 167 GiB. Smaller disks install with NO workspace pool. No restore can undo this install.",
                )?;
                if !erase_gate("the largest internal SSD on each machine")? {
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
                    "The disk with this serial will be erased, even if it holds data.\nDefault storage: 100 GiB root and at least 64 GiB pool on disks >= 167 GiB. Smaller disks install with NO workspace pool. No restore can undo this install.\nFind its serial on the target: lsblk -b -o NAME,MODEL,SERIAL,SIZE,TRAN",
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
                    "The matching internal disk will be erased, including all files and OSes.\nDefault storage: 100 GiB root and at least 64 GiB pool on disks >= 167 GiB. Smaller disks install with NO workspace pool. No restore can undo this install. More than one match aborts the install.\nFind values on the target: lsblk -b -o NAME,MODEL,SERIAL,SIZE,TRAN",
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
pub(super) fn device_gate(
    target: &str,
    description: &str,
    scrub: Option<bool>,
    saved: Option<&Path>,
) -> Result<bool> {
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
    let hint = saved.map_or_else(
        || "Leave empty to cancel; nothing is written.".into(),
        |p| {
            format!(
                "Leave empty to cancel. Your answers are in {}.",
                display_path(p)
            )
        },
    );
    prompt(|| {
        input(format!(
            "Type ERASE to {} {target}\n{hint}",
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
    cloudflare_fields(current, None).map(Some)
}
fn cloudflare_fields(current: Option<&Cloudflare>, fleet: Option<&str>) -> Result<Cloudflare> {
    if let Some(current) = current
        && prompt(|| {
            confirm("Keep the imported hub block? (values hidden)")
                .initial_value(true)
                .interact()
        })?
    {
        return Ok(current.clone());
    }
    Ok(crate::cloudflare::inline(fleet, &[])?.cloudflare)
}

fn use_hub_fleet(block: &crate::cloudflare::files::HubBlock, fleet: &mut String) -> Result<bool> {
    if fleet.is_empty() {
        fleet.clone_from(&block.fleet_id);
        note(
            "Fleet ID from hub.toml",
            format!("{fleet} taken from {}.", display_path(&block.source)),
        )?;
        return Ok(true);
    }
    if block.fleet_id == *fleet {
        return Ok(true);
    }
    note(
        "Fleet ID mismatch",
        format!(
            "{} was made for fleet {}.\nStep 1 has {}.",
            display_path(&block.source),
            block.fleet_id,
            fleet
        ),
    )?;
    if prompt(|| {
        confirm("Use that file's fleet ID instead?")
            .initial_value(true)
            .interact()
    })? {
        fleet.clone_from(&block.fleet_id);
        note("Fleet ID", format!("Step 1 fleet ID is now {fleet}."))?;
        Ok(true)
    } else {
        note(
            "Choose another hub block",
            format!("Keeping Step 1's fleet ID {fleet}. Choose a hub block made for that fleet."),
        )?;
        Ok(false)
    }
}
fn required_hub_block(
    current: Option<&crate::cloudflare::files::HubBlock>,
    fleet: &mut String,
) -> Result<crate::cloudflare::files::HubBlock> {
    note(
        "Step 5 of 7 · Hub remote access",
        "The first machine becomes the hub. Configure its remote access here on your own computer.",
    )?;
    if let Some(current) = current
        && prompt(|| {
            confirm(format!(
                "Keep the imported hub block for fleet {}?\n(values hidden)",
                current.fleet_id
            ))
            .initial_value(true)
            .interact()
        })?
        && use_hub_fleet(current, fleet)?
    {
        return Ok(current.clone());
    }
    choose_hub_block(fleet)
}
fn choose_hub_block(fleet: &mut String) -> Result<crate::cloudflare::files::HubBlock> {
    let block = crate::cloudflare::inline(Some(fleet), &[])?;
    if !use_hub_fleet(&block, fleet)? {
        return Err("fleet mismatch".into());
    }
    Ok(block)
}

fn check_hub_fleet(block: Option<&crate::cloudflare::files::HubBlock>, fleet: &str) -> Result<()> {
    if block.is_some_and(|block| block.fleet_id == fleet) {
        Ok(())
    } else {
        Err("Imported hub block and fleet ID differ; refusing to write media.".into())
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
        force: false,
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
pub(super) fn saved_device_command(iso: &Path, saved: &Path) -> String {
    // The image is already written: never fail the run over this hint, so keep a
    // relative path if the working directory cannot be resolved.
    let iso = std::path::absolute(iso).unwrap_or_else(|_| iso.to_owned());
    let saved = std::path::absolute(saved).unwrap_or_else(|_| saved.to_owned());
    let quote = |path: &Path| {
        let text = terminal_text(&path.display().to_string());
        if !text.is_empty()
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        {
            text
        } else {
            format!("'{}'", text.replace('\'', "'\\''"))
        }
    };
    // One line, printed outside the frame: borders and inserted newlines would
    // break a copied command.
    format!(
        "veg iso personalize --iso {} --config {} --device /dev/sdX",
        quote(&iso),
        quote(&saved)
    )
}
pub(super) fn terminal_text(s: &str) -> String {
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
    lines.push(format!("Storage      {}", c.install.storage.summary()));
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
    device: Option<&Path>,
) -> Result<(PathBuf, PathBuf, Option<PathBuf>)> {
    files_for(config, iso, out, save, device, false)
}
fn files_for(
    config: &InstallConfig,
    iso: Option<&Path>,
    out: Option<&Path>,
    save: Option<&Path>,
    device: Option<&Path>,
    fleet: bool,
) -> Result<(PathBuf, PathBuf, Option<PathBuf>)> {
    note(
        "Step 6 of 7 · Files",
        "Choose a locally built generic ISO and a new output file.\nExisting files are never overwritten.",
    )?;
    let iso = loop {
        let default = iso
            .filter(|p| p.is_file())
            .map_or_else(latest_iso, |p| p.display().to_string());
        let path = expand_path(&ask_with_placeholder(
            "Input generic ISO",
            &default,
            "Path to the generic ISO from cargo xtask iso",
            |s| expand_path(s).is_file(),
            "Choose an existing ISO file.",
        )?);
        match super::validate_input(&path) {
            Ok(()) => break path,
            Err(e) => prompt(|| cliclack::log::warning(e))?,
        }
    };
    let default_out = out.map_or_else(
        || {
            if fleet {
                "veg-fleet.iso".into()
            } else {
                format!("{}-personal.iso", config.machine.hostname)
            }
        },
        |p| p.display().to_string(),
    );
    let out = if let Some(device) = device {
        device.to_path_buf()
    } else if fleet {
        ask(
            "Fleet ISO output path",
            &default_out,
            output_ok,
            "Choose a new file in an existing directory.",
        )
        .map(|v| expand_path(&v))?
    } else {
        output_path(Path::new(&default_out))?
    };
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
    let mut message = "Setup cancelled. Nothing was written.".to_owned();
    if let Some(path) = path {
        let text =
            Zeroizing::new(toml::to_string_pretty(config).map_err(|_| "Could not encode config.")?);
        super::save_config(&path, &text)?;
        message = format!(
            "Setup cancelled. No ISO was written. Your answers are in {}.",
            display_path(&path)
        );
    }
    crate::cloudflare::inline_recovery();
    prompt(|| cliclack::outro_cancel(message))
}
fn change_answer(
    config: &mut InstallConfig,
    iso: &mut PathBuf,
    out: &mut PathBuf,
    save: &mut Option<PathBuf>,
    plain: bool,
    device: Option<&Path>,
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
        _ => (*iso, *out, *save) = files(config, Some(iso), Some(out), save.as_deref(), device)?,
    }
    Ok(())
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
#[allow(clippy::too_many_lines)]
pub(super) fn run(
    iso: Option<&Path>,
    out: Option<&Path>,
    plain: bool,
    fleet_mode: bool,
    device: Option<&Path>,
    erased: bool,
    setup_args: &[String],
) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err("Guided setup needs a terminal. Pass --iso, --config and --out for non-interactive use.".into());
    }
    let plain = plain || std::env::var("VEG_PLAIN").as_deref() == Ok("1");
    theme::install(plain);
    prompt(|| {
        cliclack::intro(if fleet_mode {
            "VegetableOS · Fleet installer"
        } else {
            "VegetableOS · Personal installer"
        })
    })?;
    note(
        "Welcome",
        if fleet_mode {
            "Create the installer for a whole fleet: one stick installs every machine.\nIt will hold secrets: treat the ISO and the stick like a password until you scrub it.\nYou will need: owner public keys, Wi-Fi details if not Ethernet, disk rules if the machines are not blank, and a Cloudflare domain. Cloudflare setup runs here on your computer.\nUse arrows to choose, Enter to continue, Ctrl-C to cancel."
        } else {
            "Create a personal copy of the generic ISO for ONE machine.\nIt may hold secrets: treat the resulting stick like a password until installed.\nYou will need: an owner public key, the target disk's serial or model if not using a blank disk, Wi-Fi details, and for a hub a Cloudflare domain. Cloudflare setup runs here.\nUse arrows to choose, Enter to continue, Ctrl-C to cancel."
        },
    )?;
    let mut fleet = if fleet_mode {
        Some(fleet_settings(None)?)
    } else {
        None
    };
    let initial_role = if fleet_mode {
        Role::Hub
    } else {
        role(&Role::Hub)?
    };
    let initial_machine = Machine {
        hostname: if fleet_mode {
            "veg-hub-01".into()
        } else {
            hostname(if initial_role == Role::Hub {
                "veg-hub-01"
            } else {
                "veg-node-01"
            })?
        },
        role: initial_role,
    };
    let initial_owner = owner_for(None, plain, fleet_mode)?;
    let install = Install {
        storage: veg_common::install_config::Storage::default(),
        target: target_for(None, fleet_mode)?,
    };
    let initial_network = network(None)?;
    let initial_cloudflare = None;
    let initial_adoption = if initial_machine.role == Role::Node {
        Some(adoption(None)?)
    } else {
        None
    };
    let mut config = assemble(
        initial_machine,
        initial_owner,
        install,
        initial_network,
        initial_cloudflare,
        initial_adoption,
    )?;
    let (mut iso, mut out, mut save) = files_for(&config, iso, out, None, device, fleet_mode)?;
    if let Some(path) = device {
        super::device::preflight(path, Some(&iso))?;
    }
    if device.is_none() {
        if fs::symlink_metadata(&out).is_ok() {
            return Err("Output already exists; choose a new path.".into());
        }
        tempfile::NamedTempFile::new_in(super::parent(&out))
            .map_err(|_| "output directory is not writable")?;
    }
    let preflight_text = Zeroizing::new(
        if let Some(f) = &fleet {
            toml::to_string(&fleet_profile(&config, f))
        } else {
            toml::to_string(&config)
        }
        .map_err(|_| "Could not encode config.")?,
    );
    super::preflight_config(&preflight_text, fleet_mode)?;
    let mut imported_hub = if config.machine.role == Role::Hub {
        let mut owner_setup_args = setup_args.to_vec();
        if !owner_setup_args.iter().any(|v| v == "--hub-user") {
            owner_setup_args.extend(["--hub-user".into(), config.owner.username().into()]);
        }
        let block =
            crate::cloudflare::inline(fleet.as_ref().map(|f| f.id.as_str()), &owner_setup_args)?;
        if let Some(f) = &mut fleet
            && !use_hub_fleet(&block, &mut f.id)?
        {
            return Err("fleet mismatch".into());
        }
        config.cloudflare = Some(block.cloudflare.clone());
        Some(block)
    } else {
        None
    };

    loop {
        config.validate()?;
        let mut body = review(&config, &iso, &out, save.as_deref());
        if let Some(f) = &fleet {
            body = body.lines().skip(1).collect::<Vec<_>>().join("\n");
            let nodes = f.count.saturating_sub(1);
            let node_label = if nodes == 1 { "node" } else { "nodes" };
            let uses = if f.cap == 1 { "use" } else { "uses" };
            let join = if f.cap < nodes {
                format!("{} {uses} for {nodes} nodes", f.cap)
            } else {
                format!("{} {uses}", f.cap)
            };
            body = format!(
                "Fleet        {} machines: 1 hub, {nodes} {node_label}\nFleet ID     {}\nJoin         {join}, expires {}\nHostnames    veg-<model>-NN, assigned by the hub\n{}{}",
                f.count,
                f.id,
                super::utc_date(f.created_at + u64::from(f.days) * 86400),
                if device.is_none() {
                    "Stick        Write to ONE stick; keep private until veg iso scrub\n"
                } else {
                    ""
                },
                body
            );
            body = body.replace(
                "Blank disk. More than one match aborts the install.",
                "Blank disk on every machine.\n             Two blank disks abort that machine's install.",
            );
        }
        if let Some(device) = device {
            let output = wrap_path("Output ISO", &display_path(&out));
            body = body.replace(
                &output,
                &format!(
                    "{}\n             Keep it private until {}",
                    wrap_path(
                        "Stick",
                        &format!("{}, erased and overwritten", display_path(device))
                    ),
                    if fleet_mode {
                        "veg iso scrub"
                    } else {
                        "the install has finished"
                    }
                ),
            );
        }
        note("Step 7 of 7 · Review — secrets hidden", body)?;
        match prompt(|| {
            select("Review your answers")
                .item(0, "Create the installer", "")
                .item(1, "Change an answer", "")
                .item(2, "Quit", "")
                .interact()
        })? {
            0 => break,
            1 => {
                if let Some(f) = &mut fleet {
                    let choice = prompt(|| {
                        select("Change an answer")
                            .item(
                                0,
                                "Fleet size and join lifetime",
                                "Machine count and credential expiry",
                            )
                            .item(
                                6,
                                "Join credential use cap",
                                "Nodes use one each; the hub uses none.",
                            )
                            .item(1, "Owner SSH keys", "Public keys only")
                            .item(2, "Install target", "Blank, serial or rule")
                            .item(3, "Network", "Ethernet or Wi-Fi")
                            .item(4, "Hub remote access", "Cloudflare settings for the hub")
                            .item(5, "Files", "Input, output and saved answers")
                            .interact()
                    })?;
                    match choice {
                        0 => {
                            *f = fleet_settings(Some(f))?;
                            if let Some(block) = &imported_hub
                                && !use_hub_fleet(block, &mut f.id)?
                            {
                                imported_hub = Some(choose_hub_block(&mut f.id)?);
                            }
                            config.cloudflare = imported_hub.as_ref().map(|b| b.cloudflare.clone());
                        }
                        6 => {
                            note(
                                "Join credential use cap",
                                "Nodes use one each; the hub uses none.",
                            )?;
                            f.cap = ask(
                                "Maximum uses of this stick's join credential",
                                &f.cap.to_string(),
                                |s| s.parse::<u32>().is_ok_and(|n| (1..=1_000_000).contains(&n)),
                                "Enter a number from 1 to 1,000,000.",
                            )?
                            .parse()
                            .map_err(|_| "invalid use cap")?;
                            let nodes = f.count.saturating_sub(1);
                            if f.cap < nodes {
                                prompt(|| {
                                    cliclack::log::warning(format!(
                                        "Only {} of {nodes} nodes can join with this cap. The rest will be refused.",
                                        f.cap
                                    ))
                                })?;
                            }
                        }
                        1 => config.owner = owner_for(Some(&config.owner), plain, true)?,
                        2 => {
                            config.install.target = target_for(Some(&config.install.target), true)?;
                        }
                        3 => config.network = network(Some(&config.network))?,
                        4 => {
                            imported_hub =
                                Some(required_hub_block(imported_hub.as_ref(), &mut f.id)?);
                            config.cloudflare = imported_hub.as_ref().map(|b| b.cloudflare.clone());
                        }
                        _ => {
                            (iso, out, save) = files_for(
                                &config,
                                Some(&iso),
                                Some(&out),
                                save.as_deref(),
                                device,
                                true,
                            )?;
                        }
                    }
                } else {
                    change_answer(&mut config, &mut iso, &mut out, &mut save, plain, device)?;
                }
            }
            _ => {
                if let Some(f) = &fleet {
                    return quit_fleet(&config, f, &out, save.as_deref());
                }
                return quit(&config, &out, save.as_deref());
            }
        }
    }
    let text = if let Some(f) = &fleet {
        check_hub_fleet(imported_hub.as_ref(), &f.id)?;
        fleet_text(&config, f)?
    } else {
        Zeroizing::new(toml::to_string_pretty(&config).map_err(|_| "Could not encode config.")?)
    };
    if let Some(path) = &save {
        super::save_config(path, &text)?;
    }
    // Once saved, all later errors (including Ctrl-C) identify the reusable config.
    let result = (|| {
        let next;
        if let Some(f) = &fleet {
            check_hub_fleet(imported_hub.as_ref(), &f.id).map_err(|e| e.to_string())?;
        }
        if let Some(device) = device {
            let spinner = start_progress(
                plain,
                if fleet_mode {
                    "Preparing the fleet image"
                } else {
                    "Preparing the personal image"
                },
                false,
            );
            let prepared = super::device::prepare(&iso, &text);
            finish_progress(
                spinner,
                if prepared.is_ok() {
                    if fleet_mode {
                        "Fleet image prepared and verified"
                    } else {
                        "Personal image prepared and verified"
                    }
                } else {
                    "Preparing image failed"
                },
                prepared.is_err(),
            );
            let (_dir, image, prepared_next) = prepared?;
            next = prepared_next;
            let mut spinner: Option<cliclack::ProgressBar> = None;
            let mut last_percent = 0;
            let written = super::device::write_image(
                &image,
                device,
                erased,
                save.as_deref(),
                |phase, done, total| {
                    if done == 0 {
                        if let Some(bar) = spinner.take() {
                            bar.clear();
                        }
                        last_percent = 0;
                        spinner = start_progress(
                            plain,
                            &format!("{phase}: {}", display_path(device)),
                            true,
                        );
                    }
                    let percent = done * 100 / total.max(1);
                    if let Some(bar) = &spinner {
                        bar.set_position(percent);
                    } else if percent >= last_percent + 25 {
                        eprintln!("{phase}: {percent}%");
                        last_percent = percent;
                    }
                },
            );
            if matches!(written, Ok(false)) {
                return prompt(|| {
                    cliclack::outro_cancel(format!(
                        "Setup cancelled. Nothing was written to {}.",
                        display_path(device)
                    ))
                })
                .map_err(|e| e.to_string());
            }
            finish_progress(
                spinner,
                if written.is_ok() {
                    "Stick written and verified"
                } else {
                    "Writing failed"
                },
                written.is_err(),
            );
            written?;
        } else {
            let spinner = start_progress(
                plain,
                if fleet_mode {
                    "Writing the fleet ISO and verifying it"
                } else {
                    "Writing the personal ISO and verifying it"
                },
                true,
            );
            let mut last_percent = 0;
            let written = super::personalize_text_deferred(&iso, &text, &out, |done, total| {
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
            } else if written.is_err() {
                "Writing failed"
            } else if fleet_mode {
                "Fleet ISO written and verified"
            } else {
                "Personal ISO written and verified"
            };
            finish_progress(spinner, message, written.is_err());
            let (_, prepared_next) = written?;
            next = prepared_next;
        }
        if next.is_none() {
            if fleet_mode {
                let first = if device.is_some() {
                    "Unplug the stick and boot the hub machine from it first, in UEFI mode.".into()
                } else {
                    let file =
                        terminal_text(&out.file_name().unwrap_or_default().to_string_lossy());
                    let write = if save.is_some() {
                        format!(
                            "Write {file} to ONE USB stick with a disk imager or dd, or run the command printed at the end. Check the device name twice: the stick is overwritten."
                        )
                    } else {
                        format!(
                            "Write {file} to ONE USB stick with a disk imager or dd. Check the device name twice: the stick is overwritten."
                        )
                    };
                    format!("{write}\nBoot the machine you want as the hub first, in UEFI mode.")
                };
                let f = fleet.as_ref().ok_or("Missing fleet answers")?;
                note("Next steps", format!("{first}\nThen boot every other machine from the same stick.\nNodes wait in the hub until you approve them with your passkey.\nNever write this image to a second stick: it would try to become another hub.\nJoin credential expires {}.\nAfter the last install, run veg iso scrub on the stick. Until then it holds the join credential and any Wi-Fi passphrase, even after they expire.", super::utc_date(f.created_at + u64::from(f.days) * 86400))).map_err(|e| e.to_string())?;
            } else if device.is_some() {
                note("Next steps", format!("Boot {} from this stick in UEFI mode.\nKeep the stick private until the install has finished.", config.machine.hostname)).map_err(|e| e.to_string())?;
            } else {
                let command = if save.is_some() {
                    ", or run the command printed at the end"
                } else {
                    ""
                };
                note("Next steps", format!("Write {} to a USB stick with a disk imager or dd{command}.\nCheck the device name twice: the stick is overwritten.\nBoot {} from it in UEFI mode.\nKeep the stick private until the install has finished.", terminal_text(&out.file_name().unwrap_or_default().to_string_lossy()), config.machine.hostname)).map_err(|e| e.to_string())?;
            }
        }
        prompt(|| {
            cliclack::outro(if fleet_mode {
                "Fleet installer ready. Keep the ISO and the stick private until scrubbed."
            } else {
                "Personal installer ready. Treat the ISO and USB stick like a password."
            })
        })
        .map_err(|e| e.to_string())?;
        if let (None, Some(path)) = (device, save.as_ref()) {
            // The dialog is on stderr; only the command itself goes to stdout.
            eprintln!(
                "\nTo write the stick from this computer, replace /dev/sdX with its device name:"
            );
            println!("{}", saved_device_command(&iso, path));
        }
        if let Some(next) = next {
            println!("{}", next.as_str());
        }
        Ok(())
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

#[derive(Debug)]
struct FleetAnswers {
    id: String,
    secret: Secret,
    count: u32,
    days: u32,
    cap: u32,
    created_at: u64,
}
fn fleet_settings(current: Option<&FleetAnswers>) -> Result<FleetAnswers> {
    note(
        "Step 1 of 7 · Fleet",
        "One stick installs every machine. The first machine you boot from it\nbecomes the hub and takes the Cloudflare settings off the stick. Every\nmachine after that installs as a node and waits in the hub for your\npasskey approval.\nNodes prove they came from this stick with a join credential that\nexpires. Choose how many machines and for how long.",
    )?;
    let number = |s: &str| s.parse::<u32>().is_ok_and(|n| (1..=1_000_000).contains(&n));
    let count: u32 = ask(
        "How many machines will this stick install, hub included?",
        &current.map_or(2, |f| f.count).to_string(),
        number,
        "Enter a number from 1 to 1,000,000.",
    )?
    .parse()
    .map_err(|_| "invalid machine count")?;
    let days = ask(
        "How many days may machines join, starting today?",
        &current.map_or(7, |f| f.days).to_string(),
        |s| s.parse::<u32>().is_ok_and(|n| (1..=365).contains(&n)),
        "Enter a number from 1 to 365.",
    )?
    .parse()
    .map_err(|_| "invalid join lifetime")?;
    let cap = current
        .filter(|f| f.count == count)
        .map_or(count.saturating_sub(1).max(1), |f| f.cap);
    let id = ask_with_placeholder(
        if current.is_some() {
            "Fleet ID from veg cloudflare setup\n(clear it to take it from hub.toml at Step 5)"
        } else {
            "Fleet ID from veg cloudflare setup\n(leave empty to take it from hub.toml at Step 5)"
        },
        current.map_or("", |f| f.id.as_str()),
        "empty: use the ID in hub.toml",
        |s| s.is_empty() || veg_common::validation::valid_uuid(s),
        "Enter the lowercase UUID printed by veg cloudflare setup, or leave this empty.",
    )?;
    Ok(FleetAnswers {
        id,
        secret: if let Some(f) = current {
            f.secret.clone()
        } else {
            veg_common::identity::random_hex(32)?.to_string().into()
        },
        count,
        days,
        cap,
        created_at: current.map_or(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| "invalid clock")?
                .as_secs(),
            |f| f.created_at,
        ),
    })
}
fn fleet_profile(
    c: &InstallConfig,
    f: &FleetAnswers,
) -> veg_common::install_config::fleet::FleetConfig {
    use veg_common::install_config::fleet::{FleetConfig, JoinCredential, Naming, Profile};
    FleetConfig {
        version: 2,
        fleet: Profile {
            id: f.id.clone(),
            recovery: None,
            owner: c.owner.clone(),
            install: c.install.clone(),
            network: c.network.clone(),
            naming: Naming::default(),
            owner_passkey: None,
            overrides: vec![],
        },
        hub: c.cloudflare.clone(),
        claim: None,
        restore: None,
        join: JoinCredential {
            secret: f.secret.clone(),
            expires_at: f.created_at + u64::from(f.days) * 86400,
            use_cap: f.cap,
        },
    }
}
fn fleet_text(c: &InstallConfig, f: &FleetAnswers) -> Result<Zeroizing<String>> {
    let fleet = fleet_profile(c, f);
    fleet.validate()?;
    toml::to_string_pretty(&fleet)
        .map(Zeroizing::new)
        .map_err(|_| SetupError::from("Could not encode fleet config."))
}
fn quit_fleet(c: &InstallConfig, f: &FleetAnswers, out: &Path, save: Option<&Path>) -> Result<()> {
    let path = match save {
        Some(path) => Some(path.to_owned()),
        None if prompt(|| confirm(SAVE_QUESTION).initial_value(false).interact())? => {
            Some(config_path(out, None)?)
        }
        None => None,
    };
    let message = if let Some(path) = path {
        super::save_config(&path, &fleet_text(c, f)?)?;
        format!(
            "Setup cancelled. No ISO was written. Your answers are in {}.",
            display_path(&path)
        )
    } else {
        "Setup cancelled. Nothing was written.".into()
    };
    crate::cloudflare::inline_recovery();
    prompt(|| cliclack::outro_cancel(message))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_write_requires_retained_import_fleet_binding() {
        let c = veg_common::install_config::fleet::FleetConfig::parse(include_str!(
            "../../../veg-common/tests/fixtures/fleet-v2.toml"
        ))
        .unwrap();
        let block = crate::cloudflare::files::HubBlock {
            fleet_id: "00000000-0000-0000-0000-000000000020".into(),
            cloudflare: c.hub.unwrap(),
            source: "hub.toml".into(),
        };
        assert!(check_hub_fleet(Some(&block), &block.fleet_id).is_ok());
        assert!(check_hub_fleet(Some(&block), "00000000-0000-0000-0000-000000000099").is_err());
        assert!(check_hub_fleet(None, &block.fleet_id).is_err());
    }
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
    fn largest_target_review_and_saved_config_preserve_erase_consent() {
        let mut c = InstallConfig::parse(include_str!(
            "../../../veg-common/tests/fixtures/vegos.toml"
        ))
        .unwrap();
        c.install.target = Target::Largest(LargestTarget {
            version: 1,
            largest: Largest::InternalSsd,
            wipe: true,
            force: false,
        });
        let summary = target_summary(&c.install.target);
        assert!(summary.contains("Largest internal SSD"));
        assert!(summary.contains("Permanently erases"));
        assert!(summary.contains("tie aborts"));
        assert!(summary.contains("within 2%"));
        assert!(summary.contains("Unplug all external storage"));
        let text = review(
            &c,
            Path::new("generic.iso"),
            Path::new("personal.iso"),
            None,
        );
        assert!(text.contains("Largest internal SSD"));
        let serialized = toml::to_string(&c).unwrap();
        InstallConfig::parse(&serialized).unwrap();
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
