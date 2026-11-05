//! Stage private local outputs before any remote change; publish atomically.
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use veg_common::{
    install_config::Cloudflare,
    validation::{valid_aud, valid_dns, valid_team, valid_uuid},
};
use zeroize::Zeroizing;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HubBlock {
    pub fleet_id: String,
    pub cloudflare: Cloudflare,
    // Local display provenance; never part of the private import format.
    #[serde(skip)]
    pub source: PathBuf,
}
pub fn import(path: &Path, fleet: Option<&str>) -> Result<Cloudflare, String> {
    let block = read_block(path)?;
    if let Some(fleet) = fleet.filter(|id| *id != block.fleet_id) {
        return Err(format!(
            "This hub block was made for fleet {}, but the config file names fleet {fleet}. Choose the hub block made for that fleet, or change the config file's fleet ID to {}.",
            block.fleet_id, block.fleet_id
        ));
    }
    Ok(block.cloudflare)
}
pub(super) enum BlockError {
    NotHubBlock,
    Damaged,
}
pub(crate) fn read_block(path: &Path) -> Result<HubBlock, String> {
    let mut bytes = Zeroizing::new(Vec::new());
    fs::File::open(path)
        .and_then(|file| file.take(1024 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|_| {
            format!(
                "Cannot open {}. Check the path and permissions.",
                path.display()
            )
        })?;
    parse_block(path, &bytes).map_err(|error| match error {
        BlockError::NotHubBlock => format!("{} is not a hub block from veg cloudflare setup. Choose the hub.toml it wrote.", path.display()),
        BlockError::Damaged => format!("{} is a damaged hub block. Recover it with veg cloudflare setup --force --hub-out {} --fleet-id <fleet ID>, then choose it here again.", path.display(), path.display()),
    })
}
pub(super) fn parse_block(path: &Path, bytes: &[u8]) -> Result<HubBlock, BlockError> {
    // Setup only writes ASCII TOML, so non-UTF-8 bytes can never be its hub block.
    let text = std::str::from_utf8(bytes).map_err(|_| BlockError::NotHubBlock)?;
    let mut block: HubBlock = toml::from_str(text).map_err(|_| {
        // Only recognise incomplete hub files by both of their top-level fields.
        // Arbitrary text/TOML must never become replaceable merely via --force.
        let fleet = text.lines().any(|line| {
            line.trim()
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "fleet_id")
        });
        let cloudflare = text.lines().any(|line| {
            line.split('#')
                .next()
                .is_some_and(|line| line.trim() == "[cloudflare]")
        });
        if fleet && cloudflare && toml::from_str::<toml::Value>(text).is_err() {
            BlockError::Damaged
        } else {
            BlockError::NotHubBlock
        }
    })?;
    block.source = path.to_path_buf();
    let hub = &block.cloudflare;
    if bytes.len() > 1024 * 1024
        || !valid_uuid(&block.fleet_id)
        || !valid_uuid(&hub.tunnel_id)
        || !valid_dns(&hub.ssh_hostname, true)
        || !valid_team(&hub.access_team)
        || !valid_aud(&hub.access_aud)
        || hub.owner_access.as_ref().is_some_and(|o| {
            !o.valid() || o.team != hub.access_team || o.hostname == hub.ssh_hostname
        })
        || hub.validate_credentials().is_err()
    {
        return Err(BlockError::Damaged);
    }
    Ok(block)
}
const BEGIN: &str = "# BEGIN VegetableOS hub ";
const END: &str = "# END VegetableOS hub ";
pub(crate) fn ssh(
    text: &str,
    fleet: &str,
    hostname: &str,
    user: &str,
    path: &Path,
) -> Result<(String, String), String> {
    let begin = format!("{BEGIN}{fleet}");
    let end = format!("{END}{fleet}");
    let block = format!(
        "{begin}\n# VegetableOS hub jump host. Do not point T3 Code or editors at it.\nHost veg-hub-{fleet}\n    HostName {hostname}\n    User {user}\n    ProxyCommand cloudflared access ssh --hostname {hostname}\n    ForwardAgent no\n# Host * closes this entry; your own entries below are unchanged.\nHost *\n{end}\n"
    );
    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let starts: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_end_matches('\n') == begin)
        .map(|(i, _)| i)
        .collect();
    let ends: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_end_matches('\n') == end)
        .map(|(i, _)| i)
        .collect();
    let (old, new) = match (starts.as_slice(), ends.as_slice()) {
        ([], []) => (
            String::new(),
            format!("{block}{}{text}", if text.is_empty() { "" } else { "\n" }),
        ),
        ([start], [stop]) if start < stop => (
            lines[*start..=*stop].concat(),
            format!(
                "{}{}{}",
                lines[..*start].concat(),
                block,
                lines[*stop + 1..].concat()
            ),
        ),
        _ => {
            return Err(
                "malformed or duplicate managed SSH block; repair its markers first".into(),
            );
        }
    };
    if old == block {
        return Ok((new, "SSH block already present; unchanged.".into()));
    }
    let mut diff = format!(
        "--- {} (current managed block)\n+++ proposed managed block\n",
        path.display()
    );
    for (prefix, source) in [('-', old.as_str()), ('+', block.as_str())] {
        for line in source.lines() {
            diff.push(prefix);
            diff.push_str(line);
            diff.push('\n');
        }
    }
    Ok((new, diff))
}
pub(crate) struct Output {
    path: PathBuf,
    original: Option<Zeroizing<Vec<u8>>>,
    mode: u32,
    owner: Option<(u32, u32)>,
    replace: bool,
    temp: Option<tempfile::NamedTempFile>,
    published: bool,
}
impl Output {
    pub fn prepare(path: &Path, replace: bool, private: bool) -> Result<Self, String> {
        Self::prepare_for_owner(path, replace, private, sudo_owner(), false)
    }
    pub(super) fn prepare_private(path: &Path, replace: bool) -> Result<Self, String> {
        Self::prepare_for_owner(path, replace, true, sudo_owner(), true)
    }
    fn prepare_for_owner(
        path: &Path,
        replace: bool,
        private: bool,
        owner: Option<(u32, u32)>,
        invoking_user: bool,
    ) -> Result<Self, String> {
        let original = match fs::symlink_metadata(path) {
            Ok(m) if m.file_type().is_file() => {
                if !replace {
                    return Err(format!(
                        "{} already exists. Rerun with --force to rotate the tunnel\ncredential and replace it; the credential on any installed hub stops\nworking and that hub must be reinstalled or updated by hand.",
                        path.display()
                    ));
                }
                if m.len() > 1024 * 1024 {
                    return Err("output exceeds 1 MiB".into());
                }
                let mode = if private {
                    0o600
                } else {
                    m.permissions().mode() & 0o777
                };
                let file = fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(
                        i32::try_from(rustix::fs::OFlags::NOFOLLOW.bits())
                            .map_err(|_| "invalid open flags")?,
                    )
                    .open(path)
                    .map_err(|_| "cannot read output")?;
                let mut bytes = Zeroizing::new(Vec::new());
                file.take(1024 * 1024 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "cannot read output")?;
                if bytes.len() > 1024 * 1024 {
                    return Err("output exceeds 1 MiB".into());
                }
                Some((bytes, mode, (m.uid(), m.gid())))
            }
            Ok(_) => return Err("output must be a regular file, never a symlink".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err("cannot inspect output".into()),
        };
        let owner = output_owner(
            rustix::process::geteuid().as_raw(),
            invoking_user,
            owner,
            original.as_ref().map(|(_, _, owner)| *owner),
        );
        let (original, mode) = original.map_or((None, 0o600), |(b, m, _)| (Some(b), m));
        let temp = tempfile::NamedTempFile::new_in(super::parent(path))
            .map_err(|_| "cannot stage output in its directory")?;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|_| "cannot set output permissions")?;
        set_owner(temp.as_file(), owner)?;
        Ok(Self {
            path: path.into(),
            original,
            mode,
            owner,
            replace,
            temp: Some(temp),
            published: false,
        })
    }
    pub(super) fn matches_original(&self, bytes: Option<&[u8]>) -> bool {
        self.original.as_ref().map(|bytes| bytes.as_slice()) == bytes
    }
    pub fn text(&self) -> Result<&str, String> {
        self.original.as_ref().map_or(Ok(""), |b| {
            std::str::from_utf8(b).map_err(|_| "SSH config must be UTF-8".into())
        })
    }
    pub fn stage(&mut self, bytes: &[u8]) -> Result<(), String> {
        let temp = self.temp.as_mut().ok_or("output staging unavailable")?;
        temp.write_all(bytes)
            .and_then(|()| temp.as_file().sync_all())
            .map_err(|_| "cannot stage output".into())
    }
    pub fn publish(&mut self) -> Result<(), String> {
        // Refuse concurrent edits rather than replacing work read before the API calls.
        let current = fs::symlink_metadata(&self.path);
        match (&self.original, current) {
            (None, Err(e)) if e.kind() == std::io::ErrorKind::NotFound => (),
            (Some(old), Ok(m))
                if m.is_file()
                    && !m.file_type().is_symlink()
                    && fs::read(&self.path)
                        .is_ok_and(|b| Zeroizing::new(b).as_slice() == old.as_slice()) => {}
            _ => return Err("output changed during setup; refusing to overwrite".into()),
        }
        let temp = self.temp.take().ok_or("output staging unavailable")?;
        if self.replace && self.original.is_some() {
            temp.persist(&self.path)
        } else {
            temp.persist_noclobber(&self.path)
        }
        .map_err(|_| "cannot publish output")?;
        self.published = true;
        fs::File::open(super::parent(&self.path))
            .and_then(|f| f.sync_all())
            .map_err(|_| "cannot sync output directory")?;
        Ok(())
    }
    pub fn rollback(&mut self) -> Result<(), String> {
        if !self.published {
            return Ok(());
        }
        if let Some(old) = &self.original {
            let mut temp = tempfile::NamedTempFile::new_in(super::parent(&self.path))
                .map_err(|_| "cannot restore output")?;
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(self.mode))
                .map_err(|_| "cannot restore output mode")?;
            set_owner(temp.as_file(), self.owner)?;
            temp.write_all(old)
                .and_then(|()| temp.as_file().sync_all())
                .map_err(|_| "cannot restore output")?;
            temp.persist(&self.path)
                .map_err(|_| "cannot restore output")?;
        } else {
            fs::remove_file(&self.path).map_err(|_| "cannot remove output")?;
        }
        self.published = false;
        Ok(())
    }
}

// Only root may use sudo's invoking identity. Missing or invalid IDs grant no trust.
pub(super) fn sudo_owner() -> Option<(u32, u32)> {
    invoking_owner(
        rustix::process::geteuid().as_raw(),
        std::env::var("SUDO_UID").ok().as_deref(),
        std::env::var("SUDO_GID").ok().as_deref(),
    )
}
fn invoking_owner(euid: u32, uid: Option<&str>, gid: Option<&str>) -> Option<(u32, u32)> {
    if euid != 0 {
        return None;
    }
    Some((uid?.parse().ok()?, gid?.parse().ok()?))
}
// Existing files retain their owner; plain prepare never opts in to sudo ownership.
// Only root can (and needs to) set ownership; a normal user's files keep the default owner.
fn output_owner(
    euid: u32,
    invoking_user: bool,
    requested: Option<(u32, u32)>,
    original: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if euid != 0 {
        return None;
    }
    original
        .or(requested.filter(|_| invoking_user))
        .filter(|&(uid, gid)| {
            uid != rustix::process::geteuid().as_raw() || gid != rustix::process::getegid().as_raw()
        })
}
fn set_owner(file: &fs::File, owner: Option<(u32, u32)>) -> Result<(), String> {
    if let Some((uid, gid)) = owner {
        rustix::fs::fchown(
            file,
            Some(rustix::process::Uid::from_raw(uid)),
            Some(rustix::process::Gid::from_raw(gid)),
        )
        .map_err(|_| "cannot set output ownership")?;
    }
    Ok(())
}

pub(super) fn resume_path(hub: &Path) -> PathBuf {
    let mut path = hub.as_os_str().to_owned();
    path.push(".resume");
    path.into()
}
pub(super) fn resume_output(hub: &Path) -> Result<Output, String> {
    resume_output_for_owner(hub, sudo_owner())
}
fn resume_output_for_owner(hub: &Path, sudo: Option<(u32, u32)>) -> Result<Output, String> {
    let directory =
        fs::canonicalize(super::parent(hub)).map_err(|_| "cannot inspect resume directory")?;
    let uid = sudo.map_or(rustix::process::geteuid().as_raw(), |(uid, _)| uid);
    let private_group = if sudo.is_none() {
        private_primary_group(uid)
    } else {
        None
    };
    for (index, parent) in directory.ancestors().enumerate() {
        let meta = fs::metadata(parent).map_err(|_| "cannot inspect resume directory")?;
        if !trusted_directory(
            meta.uid(),
            meta.permissions().mode(),
            uid,
            index == 0,
            private_group == Some(meta.gid()),
        ) {
            return Err(format!(
                "Choose --hub-out outside directories owned or writable by other users (including group/world-writable directories) so private resume state can be kept safely. For group write, use chmod g-w {}.",
                parent.display()
            ));
        }
    }
    let path = resume_path(hub);
    if let Ok(meta) = fs::symlink_metadata(&path)
        && !private_resume(&meta, uid)
    {
        return Err("Resume file must be owned by the current user and have mode 0600; check its ownership and permissions.".into());
    }
    Output::prepare_for_owner(&path, true, true, sudo, true)
}
pub(super) fn resume_state(output: &Output) -> Result<Option<super::provision::Resume>, String> {
    if output.original.is_none() {
        return Ok(None);
    }
    serde_json::from_str(output.text()?).map(Some).map_err(|_| "Invalid resume file. Clean up the saved fleet's tunnel, Access applications and DNS in the dashboard, then remove the resume file.".into())
}

// A sticky shared ancestor (e.g. /tmp) cannot rename a trusted owner's child.
// The output directory itself must never permit other users to create entries.
fn trusted_directory(owner: u32, mode: u32, uid: u32, output: bool, private_group: bool) -> bool {
    (owner == 0 || owner == uid)
        && (mode & 0o002 == 0 && (mode & 0o020 == 0 || private_group)
            || !output && mode & 0o1000 != 0)
}
fn private_primary_group(uid: u32) -> Option<u32> {
    let read = |args: &[&str]| {
        let output = std::process::Command::new("getent")
            .args(args)
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).ok())
            .flatten()
    };
    let passwd = read(&["passwd"])?;
    let user = passwd.lines().find_map(|line| {
        let fields: Vec<_> = line.split(':').collect();
        (fields.len() == 7 && fields[2].parse::<u32>().ok() == Some(uid))
            .then(|| (fields[0], fields[3]))
    })?;
    let group = read(&["group", user.1])?;
    private_group_members(&passwd, &group, user.0, uid, user.1.parse().ok()?)
}
fn private_group_members(passwd: &str, group: &str, user: &str, uid: u32, gid: u32) -> Option<u32> {
    let fields: Vec<_> = group.trim_end().split(':').collect();
    if fields.len() != 4
        || fields[2].parse::<u32>().ok() != Some(gid)
        || fields[3]
            .split(',')
            .any(|member| !member.is_empty() && member != user)
        || passwd.lines().any(|line| {
            let fields: Vec<_> = line.split(':').collect();
            fields.len() != 7
                || fields[3].parse::<u32>().ok() == Some(gid)
                    && fields[2].parse::<u32>().ok() != Some(uid)
        })
    {
        return None;
    }
    Some(gid)
}
fn private_resume(meta: &fs::Metadata, uid: u32) -> bool {
    meta.is_file()
        && !meta.file_type().is_symlink()
        && meta.permissions().mode() & 0o777 == 0o600
        && meta.uid() == uid
}
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    #[test]
    fn owner_selection_limits_sudo_to_private_outputs_and_preserves_existing_owners() {
        let sudo = Some((12345, 12345));
        assert_eq!(output_owner(0, false, sudo, None), None); // plain SSH config
        assert_eq!(output_owner(0, true, sudo, None), sudo); // hub and resume
        let original = Some((23456, 23456));
        assert_eq!(output_owner(0, true, sudo, original), original); // replacement and rollback
        assert_eq!(output_owner(0, false, sudo, original), original);
        // A normal user never changes ownership, even when the original has another group.
        assert_eq!(output_owner(1000, false, None, Some((1000, 4242))), None);
        assert_eq!(output_owner(1000, true, sudo, original), None);
    }
    #[test]
    fn sudo_invoking_user_owns_private_outputs_and_can_resume() {
        let uid = rustix::process::geteuid().as_raw();
        let gid = rustix::process::getegid().as_raw();
        let owner = invoking_owner(0, Some(&uid.to_string()), Some(&gid.to_string()));
        assert_eq!(owner, Some((uid, gid)));
        assert_eq!(invoking_owner(1000, Some("1001"), Some("1001")), None);
        assert_eq!(invoking_owner(0, Some("invalid"), Some("1001")), None);
        assert_eq!(invoking_owner(0, Some("1000"), None), None);
        let dir = tempfile::tempdir_in(".").unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let hub = dir.path().join("hub.toml");
        let mut output = Output::prepare_for_owner(&hub, false, true, owner, true).unwrap();
        output.stage(b"private hub").unwrap();
        output.publish().unwrap();
        let mut resume = resume_output_for_owner(&hub, owner).unwrap();
        resume.stage(b"private checkpoint").unwrap();
        resume.publish().unwrap();
        for path in [&hub, &resume_path(&hub)] {
            let meta = fs::metadata(path).unwrap();
            assert_eq!((meta.uid(), meta.gid()), (uid, gid));
            assert_eq!(meta.mode() & 0o777, 0o600);
        }
        assert!(resume_output_for_owner(&hub, None).is_ok());
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o770)).unwrap();
        assert!(resume_output_for_owner(&hub, owner).is_err());
        assert!(!trusted_directory(uid + 1, 0o700, uid, true, false));
    }
    #[test]
    fn resume_ancestors_require_trusted_owners_and_handle_sticky_parents() {
        for owner in [0, 1000] {
            assert!(trusted_directory(owner, 0o755, 1000, true, false));
            for mode in [0o775, 0o777, 0o1777] {
                assert!(!trusted_directory(owner, mode, 1000, true, false));
            }
            assert!(trusted_directory(owner, 0o1777, 1000, false, false));
            assert!(!trusted_directory(owner, 0o777, 1000, false, false));
        }
        assert!(!trusted_directory(1001, 0o755, 1000, false, false));
        assert!(!trusted_directory(1001, 0o1777, 1000, false, false));
    }
    #[test]
    fn resume_accepts_only_private_primary_group_write() {
        let passwd = "owner:x:1000:1000::/home/owner:/bin/bash";
        assert_eq!(
            private_group_members(passwd, "owner:x:1000:", "owner", 1000, 1000),
            Some(1000)
        );
        assert_eq!(
            private_group_members(passwd, "owner:x:1000:owner", "owner", 1000, 1000),
            Some(1000)
        );
        assert_eq!(
            private_group_members(passwd, "owner:x:1000:other", "owner", 1000, 1000),
            None
        );
        assert_eq!(
            private_group_members(
                &format!("{passwd}\nother:x:1001:1000::/:/bin/bash"),
                "owner:x:1000:",
                "owner",
                1000,
                1000
            ),
            None
        );
        assert!(trusted_directory(1000, 0o775, 1000, true, true));
        assert!(!trusted_directory(1000, 0o777, 1000, true, true));
        assert!(!trusted_directory(1000, 0o775, 1000, true, false));
    }
    #[test]
    fn resume_metadata_requires_current_owner_even_with_private_mode() {
        let file = tempfile::NamedTempFile::new_in(".").unwrap();
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .unwrap();
        let meta = file.as_file().metadata().unwrap();
        assert!(private_resume(&meta, meta.uid()));
        assert!(!private_resume(&meta, meta.uid() + 1));
    }
}
