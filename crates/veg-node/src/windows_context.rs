//! A read-only, per-workspace delivery disc. Windows applies it in the user's session.
use crate::{incus::api, windows_setup, workspace};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub(crate) const DEVICE: &str = "context";
const REVISION: &str = "user.vegetableos.context-revision";
const INSTALL: &str = include_str!("../../../templates/windows-11/install-context.ps1");
const ENABLE: &str = include_str!("../../../templates/windows-11/enable-context.ps1");
const SYNC: &str = include_str!("../../../templates/windows-11/sync-context.ps1");
const SSH: &str = include_str!("../../../templates/windows-11/enable-ssh.ps1");
const CONFIGURE_SSH: &str = include_str!("../../../templates/windows-11/configure-access.ps1");
const CHECK_SSH: &str = include_str!("../../../templates/windows-11/check-access.ps1");
const SSH_ACL: &str = include_str!("../../../templates/windows-11/ssh-directory.ps1");
/// Root-only directory documented for per-workspace Windows credentials.
const CREDENTIALS: &str = "/var/lib/vegetableos/windows-credentials";
const SHELL_KEY: &str = "id_ed25519";
const SHELL_PUBLIC: &str = "id_ed25519.pub";
const ED25519_PREFIX: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI";

fn volume(instance: &Value) -> Result<String, String> {
    Ok(format!(
        "win-context-{}",
        windows_setup::identity(instance)?
    ))
}

pub(crate) fn device(instance: &Value) -> Result<Value, String> {
    Ok(
        json!({"type":"disk","pool":"workspaces","source":volume(instance)?,"io.bus":"usb","readonly":"true"}),
    )
}

fn attached(instance: &Value) -> Result<bool, String> {
    let current = &instance["expanded_devices"][DEVICE];
    if current.is_null() {
        Ok(false)
    } else if *current == device(instance)? {
        Ok(true)
    } else {
        Err("Windows instructions device changed".into())
    }
}

fn checked_volume(instance: &Value, path: &str, name: &str) -> Result<Option<Value>, String> {
    let current = api("GET", path, None, true)?;
    if let Some(ref volume) = current
        && (volume["content_type"] != "iso"
            || volume["used_by"].as_array().is_none_or(|refs| {
                refs.iter().any(|r| {
                    r != &format!("/1.0/instances/{name}")
                        && r != &format!("/1.0/instances/{name}?project=default")
                })
            }))
    {
        return Err("Windows instructions volume changed".into());
    }
    if current.is_none() && attached(instance)? {
        return Err("Windows instructions volume is missing".into());
    }
    Ok(current)
}

fn revision(payload: &str, ssh: &str, owner_keys: &str, browser_key: &str) -> String {
    veg_common::identity::digest_hex(
        format!("{payload}\n{INSTALL}\n{ENABLE}\n{SYNC}\n{SSH}\n{CONFIGURE_SSH}\n{CHECK_SSH}\n{SSH_ACL}\n{ssh}\n{owner_keys}\n{browser_key}").as_bytes(),
    )
}

/// The caller holds the workspace lock and has validated the instance layout.
pub(crate) fn deliver(name: &str, instance: &Value) -> Result<(), String> {
    let attached = attached(instance)?;
    let payload = crate::instructions::windows_context(name)?.to_string();
    let owner_keys = crate::t3_access::windows_owner_keys().unwrap_or_default();
    let address = crate::windows_workspace::reserved_address(name)?
        .ok_or("Windows workspace address unavailable")?;
    let id = windows_setup::identity(instance)?;
    let ssh = json!({"id":id,"address":address,"gateway":veg_common::egress::HOST}).to_string();
    let browser_key = ensure_shell_key(instance).unwrap_or_else(|error| {
        eprintln!("warning: Windows terminal key unavailable for {name}: {error}");
        String::new()
    });
    let revision = revision(&payload, &ssh, &owner_keys, &browser_key);
    let volume = volume(instance)?;
    let path = format!("/storage-pools/workspaces/volumes/custom/{volume}");
    let existing = checked_volume(instance, &path, name)?;
    let changed = existing
        .as_ref()
        .is_none_or(|v| v["config"][REVISION] != revision);
    if changed {
        let dir =
            tempfile::tempdir_in(workspace::runtime_directory()?).map_err(|e| e.to_string())?;
        let iso = build_context_disc(dir.path(), &payload, &ssh, &owner_keys, &browser_key)?;
        if attached {
            detach(name)?;
        }
        if existing.is_some() {
            api("DELETE", &path, None, false)?;
        }
        workspace::command_status(
            "/usr/bin/incus",
            &[
                "storage",
                "volume",
                "import",
                "workspaces",
                iso.to_str()
                    .ok_or("invalid Windows instructions disc path")?,
                &volume,
                "--type=iso",
                "--quiet",
            ],
            None,
        )?;
        api(
            "PATCH",
            &path,
            Some(&json!({"config":{(REVISION):revision}})),
            false,
        )?;
    }
    if changed || !attached {
        workspace::command_status(
            "/usr/bin/incus",
            &[
                "config",
                "device",
                "add",
                name,
                DEVICE,
                "disk",
                "pool=workspaces",
                &format!("source={volume}"),
                "io.bus=usb",
                "readonly=true",
            ],
            None,
        )?;
    }
    Ok(())
}

fn build_context_disc(
    dir: &Path,
    payload: &str,
    ssh: &str,
    owner_keys: &str,
    browser_key: &str,
) -> Result<PathBuf, String> {
    let disc = dir.join("disc");
    fs::create_dir(&disc).map_err(|e| e.to_string())?;
    for (file, text) in [
        ("context.json", payload),
        ("install-context.ps1", INSTALL),
        ("enable-context.ps1", ENABLE),
        ("sync-context.ps1", SYNC),
        ("enable-ssh.ps1", SSH),
        ("configure-access.ps1", CONFIGURE_SSH),
        ("check-access.ps1", CHECK_SSH),
        ("ssh-directory.ps1", SSH_ACL),
        ("ssh.json", ssh),
        ("owner-keys.txt", owner_keys),
    ] {
        windows_setup::private_file(&disc.join(file), text.as_bytes())?;
    }
    if !browser_key.is_empty() {
        windows_setup::private_file(&disc.join("browser-key.txt"), browser_key.as_bytes())?;
    }
    let path = dir.join("context.iso");
    let iso = path
        .to_str()
        .ok_or("invalid Windows instructions disc path")?;
    workspace::command_status(
        "/usr/bin/xorriso",
        &[
            "-as",
            "mkisofs",
            "-quiet",
            "-V",
            "VEGINSTR",
            "-J",
            "-R",
            "-o",
            iso,
            disc.to_str().ok_or("invalid disc path")?,
        ],
        None,
    )?;
    Ok(path)
}

fn detach(name: &str) -> Result<(), String> {
    workspace::command_status(
        "/usr/bin/incus",
        &["config", "device", "remove", name, DEVICE],
        None,
    )?;
    Ok(())
}

/// Only the owner shell on this node can connect stdin/stdout to a Windows workspace.
pub(crate) fn ssh_proxy(name: &str) -> Result<(), String> {
    use std::{
        io,
        net::{Shutdown, SocketAddr, TcpStream},
        time::Duration,
    };
    if !rustix::process::geteuid().is_root() {
        return Err("Windows SSH proxy requires effective uid 0".into());
    }
    workspace::validate_name(name)?;
    let guard = workspace::operation_lock()?;
    crate::panic::allow_operations()?;
    let address = crate::windows_workspace::reserved_address(name)?
        .ok_or("Windows workspace address unavailable")?;
    let vm = api("GET", &format!("/instances/{name}"), None, false)?
        .ok_or("Windows workspace not found")?;
    crate::windows_workspace::validate(&vm, name, Some(&address))?;
    if vm["status_code"] != 103 || vm["expanded_devices"]["eth0"]["ipv4.address"] != address {
        return Err("Start the Windows workspace before connecting over SSH.".into());
    }
    let endpoint: SocketAddr = format!("{address}:22")
        .parse()
        .map_err(|_| "invalid Windows workspace address")?;
    let mut peer = TcpStream::connect_timeout(&endpoint, Duration::from_secs(5))
        .map_err(|_| "Windows OpenSSH is not reachable. Enable SSH from the workspace desktop.")?;
    drop(guard);
    let mut writer = peer.try_clone().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut writer);
        let _ = writer.shutdown(Shutdown::Write);
    });
    io::copy(&mut peer, &mut io::stdout().lock()).map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn forget(name: &str, instance: &Value) -> Result<(), String> {
    let id = match windows_setup::identity(instance) {
        Ok(id) => id,
        Err(_) if instance["expanded_devices"][DEVICE].is_null() => return Ok(()),
        Err(error) => return Err(error),
    };
    let path = format!(
        "/storage-pools/workspaces/volumes/custom/{}",
        volume(instance)?
    );
    if checked_volume(instance, &path, name)?.is_some() {
        if attached(instance)? {
            detach(name)?;
        }
        api("DELETE", &path, None, false)?;
    }
    let root = Path::new(CREDENTIALS);
    crate::init::safe_path(&shell_directory(root, id))?;
    forget_shell_key_in(root, id)?;
    match fs::remove_file(host_key_path(root, id)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// Per-workspace browser shell identity: `<credentials>/<volatile.uuid>.ssh`.
fn shell_directory(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.ssh"))
}

/// Pin the public key from the validated VM's local Incus console.
/// The caller holds the workspace lock.
pub(crate) fn shell_host_key(name: &str, instance: &Value) -> Result<String, String> {
    let id = windows_setup::identity(instance)?;
    let root = Path::new(CREDENTIALS);
    crate::init::safe_path(&host_key_path(root, id))?;
    pinned_host_key(root, id, || {
        let log = workspace::command_status(
            "/usr/bin/incus",
            &[
                "console",
                name,
                "--force-local",
                "--project",
                "default",
                "--show-log",
            ],
            None,
        )?;
        reported_host_key(&log, id).ok_or_else(|| "Windows SSH host key unavailable".into())
    })
}

fn host_key_path(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.host.pub"))
}

fn pinned_host_key(
    root: &Path,
    id: &str,
    discover: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    use std::io::Write;
    verified_root(root)?;
    let path = host_key_path(root, id);
    match fs::symlink_metadata(&path) {
        Ok(file)
            if file.is_file()
                && file.uid() == rustix::process::geteuid().as_raw()
                && file.nlink() == 1
                && file.mode() & 0o777 == 0o600
                && file.len() <= 512 =>
        {
            return public_line(&fs::read_to_string(&path).map_err(|err| err.to_string())?);
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err("unsafe Windows SSH host key path".into()),
    }
    let key = discover()?;
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|err| err.to_string())?;
    file.write_all(key.as_bytes())
        .and_then(|()| file.as_file().sync_all())
        .map_err(|err| err.to_string())?;
    file.persist_noclobber(path)
        .map_err(|err| err.to_string())?;
    fs::File::open(root)
        .and_then(|dir| dir.sync_all())
        .map_err(|err| err.to_string())?;
    Ok(key)
}

fn reported_host_key(log: &str, id: &str) -> Option<String> {
    let prefix = format!("VEGETABLEOS_SSH_HOST_KEY:{id}:");
    let mut keys = log.lines().filter_map(|line| {
        let text = line.strip_prefix(&prefix)?;
        if text.len() > 512 {
            return None;
        }
        veg_common::validation::public_key(text)
            .ok()
            .filter(|key| key.starts_with("ssh-ed25519 "))
    });
    let key = keys.next()?;
    // A key change requires explicit verification in the graphical console.
    keys.all(|other| other == key).then_some(key)
}

/// Returns the verified private key the node uses for the owner's browser shell
/// as the fixed Windows guest user `veg`. It never generates a key.
pub(crate) fn shell_identity(instance: &Value) -> Result<PathBuf, String> {
    let id = windows_setup::identity(instance)?;
    let root = Path::new(CREDENTIALS);
    crate::init::safe_path(&shell_directory(root, id).join(SHELL_KEY))?;
    shell_identity_in(root, id)
}

/// Called under the workspace lock before staging the context disc. Returns the
/// public half for VEGINSTR; the private half stays in the root-only directory.
fn ensure_shell_key(instance: &Value) -> Result<String, String> {
    let id = windows_setup::identity(instance)?;
    windows_setup::ensure_credentials_directory()?;
    let root = Path::new(CREDENTIALS);
    crate::init::safe_path(&shell_directory(root, id).join(SHELL_KEY))?;
    ensure_shell_key_in(root, id)
}

fn shell_identity_in(root: &Path, id: &str) -> Result<PathBuf, String> {
    let directory = shell_directory(root, id);
    verified_shell_key(root, &directory)?;
    Ok(directory.join(SHELL_KEY))
}

fn ensure_shell_key_in(root: &Path, id: &str) -> Result<String, String> {
    let directory = shell_directory(root, id);
    let exists = match fs::symlink_metadata(&directory) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err("Windows browser shell key unavailable".into()),
    };
    if !exists {
        let failed = |_| "Windows browser shell key generation failed";
        verified_root(root)?;
        let temporary = tempfile::Builder::new()
            .prefix(".shell-")
            .tempdir_in(root)
            .map_err(failed)?;
        fs::set_permissions(temporary.path(), fs::Permissions::from_mode(0o700)).map_err(failed)?;
        let key = temporary.path().join(SHELL_KEY);
        workspace::command_status(
            "/usr/bin/ssh-keygen",
            &[
                "-q",
                "-t",
                "ed25519",
                "-N",
                "",
                "-C",
                "vegetableos-browser-shell",
                "-f",
                key.to_str()
                    .ok_or("invalid Windows browser shell key path")?,
            ],
            None,
        )
        .map_err(|_| "Windows browser shell key generation failed")?;
        for file in [SHELL_KEY, SHELL_PUBLIC] {
            let path = temporary.path().join(file);
            // Independent of the service umask: both halves stay root-only.
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(failed)?;
            fs::File::open(path)
                .and_then(|file| file.sync_all())
                .map_err(failed)?;
        }
        // Validate before publishing so a bad generation never becomes the identity.
        verified_shell_key(root, temporary.path())?;
        fs::File::open(temporary.path())
            .and_then(|dir| dir.sync_all())
            .map_err(failed)?;
        fs::rename(temporary.path(), &directory).map_err(failed)?;
        fs::File::open(root)
            .and_then(|dir| dir.sync_all())
            .map_err(failed)?;
    }
    verified_shell_key(root, &directory)
}

fn verified_root(root: &Path) -> Result<(), String> {
    let owner = rustix::process::geteuid().as_raw();
    let metadata = fs::symlink_metadata(root).map_err(|_| "Windows credentials unavailable")?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o777 != 0o700 {
        return Err("insecure Windows credentials directory".into());
    }
    Ok(())
}

/// Accepts only a private, plain Ed25519 key pair and returns its public line.
fn verified_shell_key(root: &Path, directory: &Path) -> Result<String, String> {
    verified_root(root)?;
    let owner = rustix::process::geteuid().as_raw();
    let unsafe_key = || "unsafe Windows browser shell key".to_string();
    let metadata =
        fs::symlink_metadata(directory).map_err(|_| "Windows browser shell key unavailable")?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o777 != 0o700 {
        return Err(unsafe_key());
    }
    let mut entries = fs::read_dir(directory)
        .map_err(|_| unsafe_key())?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| unsafe_key())?;
    entries.sort();
    if entries != [SHELL_KEY, SHELL_PUBLIC] {
        return Err(unsafe_key());
    }
    let read = |file: &str, limit: u64| -> Result<String, String> {
        let path = directory.join(file);
        let m = fs::symlink_metadata(&path).map_err(|_| unsafe_key())?;
        if !m.is_file()
            || m.uid() != owner
            || m.nlink() != 1
            || m.len() > limit
            || m.mode() & 0o777 != 0o600
        {
            return Err(unsafe_key());
        }
        fs::read_to_string(path).map_err(|_| unsafe_key())
    };
    let pair = veg_common::workspace_ssh::KeyPair {
        private_key: read(SHELL_KEY, 8192)?,
        public_key: read(SHELL_PUBLIC, 1024)?,
    };
    pair.validate()
        .map_err(|_| "invalid Windows browser shell key".to_string())?;
    public_line(&pair.public_key)
}

/// The guest accepts exactly `ssh-ed25519 <base64>`; drop the comment.
fn public_line(text: &str) -> Result<String, String> {
    let mut fields = text.split_ascii_whitespace();
    let key = match (fields.next(), fields.next()) {
        (Some(kind), Some(body)) => format!("{kind} {body}"),
        _ => return Err("invalid Windows browser shell key".into()),
    };
    if key.len() != ED25519_PREFIX.len() + 43
        || !key.starts_with(ED25519_PREFIX)
        || !key[ED25519_PREFIX.len()..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
    {
        return Err("invalid Windows browser shell key".into());
    }
    Ok(format!("{key}\n"))
}

fn forget_shell_key_in(root: &Path, id: &str) -> Result<(), String> {
    let directory = shell_directory(root, id);
    match fs::symlink_metadata(&directory) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
        Ok(m) if m.is_dir() && !m.is_symlink() => {
            verified_root(root)?;
            // remove_dir_all never follows symlinks inside the directory.
            fs::remove_dir_all(&directory).map_err(|e| e.to_string())?;
            fs::File::open(root)
                .and_then(|dir| dir.sync_all())
                .map_err(|e| e.to_string())
        }
        Ok(_) => Err("unsafe Windows browser shell key path".into()),
    }
}

#[test]
fn context_disk_is_bound_to_the_windows_instance() {
    let mut vm = json!({"config":{"volatile.uuid":"ae994ccb-9a08-474f-a4fd-61549391c1b5"}});
    vm["expanded_devices"][DEVICE] = device(&vm).unwrap();
    assert!(attached(&vm).unwrap());
    vm["expanded_devices"][DEVICE]["readonly"] = json!("false");
    assert!(attached(&vm).is_err());
}

#[cfg(test)]
mod shell_key_tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const ID: &str = "ae994ccb-9a08-474f-a4fd-61549391c1b5";

    #[test]
    fn console_host_key_requires_the_workspace_id_and_rejects_conflicting_keys() {
        let report = |id: &str, suffix: &str| {
            format!("VEGETABLEOS_SSH_HOST_KEY:{id}:{ED25519_PREFIX}{suffix}\r\n")
        };
        let first = report(ID, &"B".repeat(43));
        let second = report(ID, &"C".repeat(43));
        let invalid = report(ID, "bad");
        let other = report("00000000-0000-0000-0000-000000000000", &"C".repeat(43));
        assert!(reported_host_key(&other, ID).is_none());
        assert!(reported_host_key(&invalid, ID).is_none());
        assert!(reported_host_key(&format!("{other}{invalid}{first}{first}"), ID).is_some());
        assert!(reported_host_key(&format!("{first}{second}"), ID).is_none());
    }

    fn root() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        root
    }

    #[test]
    fn windows_ssh_host_pin_survives_a_console_reset_and_rejects_symlinks() {
        let root = root();
        let key = format!("{ED25519_PREFIX}{}\n", "B".repeat(43));
        assert!(pinned_host_key(root.path(), ID, || Err("not yet".into())).is_err());
        assert_eq!(
            pinned_host_key(root.path(), ID, || Ok(key.clone())).unwrap(),
            key
        );
        assert_eq!(
            pinned_host_key(root.path(), ID, || panic!(
                "pinned key must not be rediscovered"
            ))
            .unwrap(),
            key
        );
        let path = host_key_path(root.path(), ID);
        fs::remove_file(&path).unwrap();
        symlink("missing.pub", &path).unwrap();
        assert!(pinned_host_key(root.path(), ID, || Ok(key)).is_err());
    }

    #[test]
    fn browser_shell_key_is_generated_once_and_only_its_public_half_is_returned() {
        let root = root();
        assert!(shell_identity_in(root.path(), ID).is_err());
        assert!(!shell_directory(root.path(), ID).exists());
        let public = ensure_shell_key_in(root.path(), ID).unwrap();
        assert!(public.starts_with(ED25519_PREFIX) && public.ends_with('\n'));
        assert_eq!(public.len(), ED25519_PREFIX.len() + 44);
        assert!(!public.contains("PRIVATE") && !public.contains("vegetableos"));
        let key = shell_identity_in(root.path(), ID).unwrap();
        assert_eq!(key, root.path().join(format!("{ID}.ssh/id_ed25519")));
        let private = fs::read_to_string(&key).unwrap();
        assert!(private.contains("OPENSSH PRIVATE KEY"));
        for path in [key.clone(), key.with_extension("pub")] {
            assert_eq!(fs::metadata(path).unwrap().mode() & 0o777, 0o600);
        }
        let directory = fs::metadata(key.parent().unwrap()).unwrap();
        assert_eq!(directory.mode() & 0o777, 0o700);
        assert_eq!(ensure_shell_key_in(root.path(), ID).unwrap(), public);
        assert_eq!(fs::read_to_string(&key).unwrap(), private);
        // No staging directory is left beside the identity.
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        let other = "7b705918-ad23-4c37-8641-eaed91091a96";
        assert_ne!(ensure_shell_key_in(root.path(), other).unwrap(), public);
        forget_shell_key_in(root.path(), ID).unwrap();
        assert!(!shell_directory(root.path(), ID).exists());
        assert!(shell_identity_in(root.path(), ID).is_err());
        assert!(shell_identity_in(root.path(), other).is_ok());
        forget_shell_key_in(root.path(), ID).unwrap();
    }

    #[test]
    fn browser_shell_key_refuses_unsafe_or_mismatched_files() {
        type Tamper = fn(&Path);
        let cases: [(&str, Tamper); 7] = [
            ("symlinked private key", |dir| {
                fs::remove_file(dir.join(SHELL_KEY)).unwrap();
                symlink(SHELL_PUBLIC, dir.join(SHELL_KEY)).unwrap();
            }),
            ("readable private key", |dir| {
                fs::set_permissions(dir.join(SHELL_KEY), fs::Permissions::from_mode(0o644))
                    .unwrap();
            }),
            ("open directory", |dir| {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
            }),
            ("extra file", |dir| {
                fs::write(dir.join("authorized_keys"), "").unwrap();
            }),
            ("hard link", |dir| {
                fs::hard_link(dir.join(SHELL_KEY), dir.join("../linked")).unwrap();
            }),
            ("mismatched public key", |dir| {
                fs::write(
                    dir.join(SHELL_PUBLIC),
                    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n",
                )
                .unwrap();
            }),
            ("missing public key", |dir| {
                fs::remove_file(dir.join(SHELL_PUBLIC)).unwrap();
            }),
        ];
        for (case, tamper) in cases {
            let root = root();
            ensure_shell_key_in(root.path(), ID).unwrap();
            let directory = shell_directory(root.path(), ID);
            tamper(&directory);
            assert!(shell_identity_in(root.path(), ID).is_err(), "{case}");
            // Generation never replaces or repairs a tampered identity.
            assert!(ensure_shell_key_in(root.path(), ID).is_err(), "{case}");
            assert!(directory.is_dir(), "{case}");
        }
        let root = root();
        ensure_shell_key_in(root.path(), ID).unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(shell_identity_in(root.path(), ID).is_err());
        assert!(ensure_shell_key_in(root.path(), "7b705918-ad23-4c37-8641-eaed91091a96").is_err());
    }

    #[test]
    fn forgetting_a_browser_shell_key_never_follows_symlinks() {
        let root = root();
        let target = tempfile::tempdir().unwrap();
        fs::write(target.path().join("keep"), "x").unwrap();
        symlink(target.path(), shell_directory(root.path(), ID)).unwrap();
        assert!(forget_shell_key_in(root.path(), ID).is_err());
        assert!(shell_identity_in(root.path(), ID).is_err());
        assert!(ensure_shell_key_in(root.path(), ID).is_err());
        assert!(target.path().join("keep").exists());
        fs::remove_file(shell_directory(root.path(), ID)).unwrap();

        // Inner symlinks are removed, not followed.
        ensure_shell_key_in(root.path(), ID).unwrap();
        symlink(target.path(), shell_directory(root.path(), ID).join("link")).unwrap();
        forget_shell_key_in(root.path(), ID).unwrap();
        assert!(target.path().join("keep").exists());
        assert!(!shell_directory(root.path(), ID).exists());
    }

    #[test]
    fn browser_shell_public_line_is_exactly_one_bare_ed25519_key() {
        let body = "AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        assert_eq!(
            public_line(&format!("ssh-ed25519 {body} vegetableos-browser-shell\n")).unwrap(),
            format!("ssh-ed25519 {body}\n")
        );
        for bad in [
            String::new(),
            "ssh-ed25519".into(),
            format!("ssh-rsa {body}"),
            format!("restrict ssh-ed25519 {body}"),
            format!("ssh-ed25519 {body}A"),
            format!("ssh-ed25519 {}", &body[..body.len() - 1]),
            format!("ssh-ed25519 {}=", &body[..body.len() - 1]),
            format!("ssh-ed25519 {}-", &body[..body.len() - 1]),
            format!("ssh-ed25519 AAAAC3NzaC1yc2EAAAADAQAB{}", &body[24..]),
        ] {
            assert!(public_line(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn browser_shell_identity_requires_the_workspace_identity_and_changes_the_revision() {
        assert!(shell_identity(&json!({"config":{}})).is_err());
        assert!(shell_identity(&json!({"config":{"volatile.uuid":"../../etc"}})).is_err());
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
        assert_ne!(revision("p", "s", "o", ""), revision("p", "s", "o", key));
        assert_eq!(revision("p", "s", "o", key), revision("p", "s", "o", key));
    }
}
