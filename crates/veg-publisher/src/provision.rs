//! Receiver-state provisioning. Run as the receiver inside its systemd state namespace.
//! This does not enable a service, establish a binding, or authorize publication.
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

/// Keep repository configuration inert; receive policy is supplied by the guarded child.
pub const STAGING_CONFIG: &str = "[core]\n\tbare = true\n\trepositoryformatversion = 0\n";

fn owned(path: &Path, directory: bool, mode: u32) -> Result<(), String> {
    let m = fs::symlink_metadata(path).map_err(|_| "missing receiver state")?;
    if m.uid() != rustix::process::geteuid().as_raw()
        || m.gid() != rustix::process::getegid().as_raw()
        || m.mode() & 0o7777 != mode
        || if directory {
            !m.is_dir()
        } else {
            !m.is_file() || m.nlink() != 1
        }
    {
        return Err(format!(
            "unexpected receiver ownership, mode or file type: {} (mode {:o})",
            path.display(),
            m.mode() & 0o7777
        ));
    }
    Ok(())
}
fn parent(path: &Path) -> Result<&Path, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|p| matches!(p, std::path::Component::ParentDir))
    {
        return Err("receiver path must be absolute and canonical".into());
    }
    let parent = path.parent().ok_or("receiver parent missing")?;
    // The caller supplies the namespace-visible state directory, never a guest path.
    owned(parent, true, 0o700)?;
    for ancestor in parent.ancestors() {
        if !fs::symlink_metadata(ancestor)
            .map_err(|_| "receiver ancestor unavailable")?
            .is_dir()
        {
            return Err("receiver ancestors must be real directories".into());
        }
    }
    Ok(parent)
}

/// Validate the process-owned repository without executing Git or repairing drift.
pub fn validate_staging(path: &Path) -> Result<(), String> {
    parent(path)?;
    owned(path, true, 0o700)?;
    owned(&path.join("config"), false, 0o600)?;
    owned(&path.join("HEAD"), false, 0o600)?;
    if fs::read(path.join("HEAD")).map_err(|_| "receiver HEAD unavailable")?
        != b"ref: refs/heads/master\n"
    {
        return Err("receiver HEAD drift".into());
    }
    owned(&path.join("receive.lock"), false, 0o600)?;
    if fs::read(path.join("config")).map_err(|_| "receiver config unavailable")?
        != STAGING_CONFIG.as_bytes()
    {
        return Err("receiver config drift".into());
    }
    for forbidden in [
        "objects/info/alternates",
        "objects/info/http-alternates",
        "shallow",
        "commondir",
        "gitdir",
    ] {
        match fs::symlink_metadata(path.join(forbidden)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err("unexpected receiver indirection".into()),
        }
    }
    for name in [
        "objects",
        "objects/info",
        "objects/pack",
        "refs",
        "refs/heads",
        "refs/tags",
    ] {
        let m =
            fs::symlink_metadata(path.join(name)).map_err(|_| "receiver structure unavailable")?;
        if !m.is_dir() || m.uid() != rustix::process::geteuid().as_raw() || m.mode() & 0o022 != 0 {
            return Err("unexpected receiver structure".into());
        }
    }
    Ok(())
}

/// Create once with no-replace publication. Existing unexpected state is never modified.
/// The caller must serialize provisioning with service lifecycle changes.
pub fn initialize_staging(path: &Path) -> Result<(), String> {
    let parent = parent(path)?;
    match fs::symlink_metadata(path) {
        Ok(_) => return validate_staging(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err("receiver metadata unavailable".into()),
    }
    let staging = tempfile::tempdir_in(parent).map_err(|_| "receiver temporary state")?;
    fs::set_permissions(staging.path(), fs::Permissions::from_mode(0o700))
        .map_err(|_| "receiver mode")?;
    let mut git = crate::command();
    git.args([
        "-c",
        "init.defaultBranch=master",
        "init",
        "--bare",
        "--template=",
        "--object-format=sha1",
    ])
    .arg(staging.path());
    crate::bounded_git(git, std::time::Duration::from_secs(30))?;
    fs::set_permissions(staging.path(), fs::Permissions::from_mode(0o700))
        .map_err(|_| "receiver mode")?;
    let head = staging.path().join("HEAD");
    fs::set_permissions(&head, fs::Permissions::from_mode(0o600))
        .map_err(|_| "receiver HEAD mode")?;
    fs::File::open(head)
        .and_then(|f| f.sync_all())
        .map_err(|_| "receiver HEAD sync")?;
    let config = staging.path().join("config");
    fs::write(&config, STAGING_CONFIG).map_err(|_| "receiver config")?;
    fs::set_permissions(&config, fs::Permissions::from_mode(0o600))
        .map_err(|_| "receiver config mode")?;
    fs::File::open(config)
        .and_then(|f| f.sync_all())
        .map_err(|_| "receiver config sync")?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(staging.path().join("receive.lock"))
        .map_err(|_| "receiver lock")?;
    lock.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| "receiver lock mode")?;
    lock.sync_all().map_err(|_| "receiver lock sync")?;
    validate_staging(staging.path())?;
    fs::File::open(staging.path())
        .and_then(|f| f.sync_all())
        .map_err(|_| "receiver state sync")?;
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        staging.path(),
        rustix::fs::CWD,
        path,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(|_| "receiver destination appeared")?;
    fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|_| "receiver parent sync")?;
    validate_staging(path)
}

/// Require an explicitly mounted, persistent filesystem with a hard capacity ceiling.
/// A directory on the host root filesystem, tmpfs or missing capacity is not a quota.
pub fn validate_capacity(bytes: &[u8], expected_device: Option<&str>) -> Result<(), String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "invalid quota report")?;
    let rows = v["filesystems"]
        .as_array()
        .filter(|v| v.len() == 1)
        .ok_or("one bounded filesystem required")?;
    if let Some(expected) = expected_device
        && (expected.is_empty() || rows[0]["maj:min"].as_str() != Some(expected))
    {
        return Err("receiver mounted device drift".into());
    }
    let size = rows[0]["size"]
        .as_u64()
        .or_else(|| rows[0]["size"].as_str().and_then(|s| s.parse().ok()))
        .ok_or("missing capacity")?;
    if size == 0
        || size > 4 * 1024 * 1024 * 1024
        || !matches!(rows[0]["fstype"].as_str(), Some("ext4" | "xfs" | "btrfs"))
    {
        return Err("publisher requires a persistent filesystem at most 4 GiB".into());
    }
    Ok(())
}

/// Read identity without opening the block device (also inside `PrivateDevices`).
pub fn block_device_number(path: &Path) -> Result<String, String> {
    use std::os::unix::fs::FileTypeExt;
    let m = fs::metadata(path).map_err(|_| "receiver block device unavailable")?;
    if !m.file_type().is_block_device() {
        return Err("receiver device is not a block device".into());
    }
    Ok(format!(
        "{}:{}",
        rustix::fs::major(m.rdev()),
        rustix::fs::minor(m.rdev())
    ))
}
