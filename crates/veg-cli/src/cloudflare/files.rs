//! Stage private local outputs before any remote change; publish atomically.
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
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
pub(super) fn ssh(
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
pub(super) struct Output {
    path: PathBuf,
    original: Option<Zeroizing<Vec<u8>>>,
    mode: u32,
    replace: bool,
    temp: Option<tempfile::NamedTempFile>,
    published: bool,
}
impl Output {
    pub fn prepare(path: &Path, replace: bool, private: bool) -> Result<Self, String> {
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
                Some((bytes, mode))
            }
            Ok(_) => return Err("output must be a regular file, never a symlink".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err("cannot inspect output".into()),
        };
        let (original, mode) = original.map_or((None, 0o600), |(b, m)| (Some(b), m));
        let temp = tempfile::NamedTempFile::new_in(super::parent(path))
            .map_err(|_| "cannot stage output in its directory")?;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|_| "cannot set output permissions")?;
        Ok(Self {
            path: path.into(),
            original,
            mode,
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
