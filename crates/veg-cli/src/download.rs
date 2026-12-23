//! Release files, checked against the keys pinned in this command before anything uses them.
use crate::iso::{check_interrupted, install_interrupt_handler};
use std::{
    fs::{self, File, OpenOptions},
    io::{IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use veg_common::release::{self, CliArtifact, Iso, Manifest, ReleaseKey};

/// Tries without a single new byte before giving up.
const TRIES: u32 = 3;

/// A folder with release files, on the web or on this computer.
struct Source {
    base: String,
    scheme: &'static str,
}
impl Source {
    fn parse(source: &str) -> Result<Self, String> {
        if source.starts_with("https://") {
            return Ok(Self {
                base: source.trim_end_matches('/').into(),
                scheme: "=https",
            });
        }
        let path = Path::new(source.strip_prefix("file://").unwrap_or(source));
        let path = fs::canonicalize(path)
            .map_err(|_| format!("{source} is neither an https:// address nor a folder"))?;
        let dir = if path.is_dir() {
            &path
        } else {
            path.parent().ok_or("release folder missing")?
        };
        let url = url::Url::from_directory_path(dir).map_err(|()| "invalid release folder")?;
        Ok(Self {
            base: url.as_str().trim_end_matches('/').into(),
            scheme: "=file",
        })
    }
    /// The same curl on Linux and macOS. It gives up on a stalled connection.
    fn curl(&self, name: &str, options: &[&str]) -> Command {
        let mut command = Command::new("curl");
        command.args(["-q", "--fail", "--silent", "--show-error", "--location"]);
        command.args(["--proto", self.scheme, "--proto-redir", self.scheme]);
        command.args(["--connect-timeout", "20", "--speed-limit", "1000"]);
        command.args(["--speed-time", "30"]);
        command.args(options);
        command.args(["--", &format!("{}/{name}", self.base)]);
        command
    }
    fn small(&self, name: &str) -> Result<Vec<u8>, String> {
        let output = self
            .curl(name, &["--max-filesize", "16384"])
            .output()
            .map_err(|e| format!("cannot run curl: {e}"))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(reason(&output.stderr))
        }
    }
    /// Append to `file` until it holds `end` bytes, the transfer ends or it fails.
    fn append(
        &self,
        name: &str,
        offset: u64,
        file: &File,
        end: u64,
        progress: &mut impl FnMut(u64),
    ) -> Result<(), Stopped> {
        let from = offset.to_string();
        let options = ["--continue-at", &from];
        let mut child = self
            .curl(name, if offset > 0 { &options } else { &[] })
            .stdin(Stdio::null())
            .stdout(
                file.try_clone()
                    .map_err(|e| Stopped::Failed(e.to_string()))?,
            )
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Stopped::Failed(format!("cannot run curl: {e}")))?;
        let status = loop {
            let done = file.metadata().map_or(0, |m| m.len());
            progress(done.min(end));
            if done > end || check_interrupted().is_err() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if done > end {
                    Stopped::TooLong
                } else {
                    Stopped::Failed("cancelled".into())
                });
            }
            if let Some(status) = child
                .try_wait()
                .map_err(|e| Stopped::Failed(e.to_string()))?
            {
                break status;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if file.metadata().map_or(0, |m| m.len()) > end {
            return Err(Stopped::TooLong);
        }
        if status.success() {
            return Ok(());
        }
        let mut text = Vec::new();
        if let Some(mut stderr) = child.stderr.take() {
            let _ = std::io::Read::read_to_end(&mut stderr, &mut text);
        }
        // curl 33: this server cannot continue a file halfway.
        Err(if status.code() == Some(33) {
            Stopped::CannotContinue
        } else {
            Stopped::Failed(reason(&text))
        })
    }
}
#[derive(Debug)]
enum Stopped {
    TooLong,
    CannotContinue,
    Failed(String),
}
fn reason(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().last().unwrap_or_default();
    let line = line.split_once(") ").map_or(line, |(_, reason)| reason);
    line.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// The folder of this command, if somebody was given `veg` together with its release.
fn beside(program: &Path) -> Option<String> {
    let folder = program.parent()?;
    let whole = ["manifest.json", "manifest.json.sig"]
        .iter()
        .all(|name| folder.join(name).is_file());
    whole.then(|| folder.to_str().map(ToOwned::to_owned))?
}

/// A release whose signature was accepted. Its files still have to match it.
pub(crate) struct Release {
    pub(crate) manifest: Manifest,
    files: Source,
    part: u64,
    /// This command lies in the release's folder.
    beside: bool,
}
impl Release {
    /// The newest release, or the one that `VEG_RELEASE_SOURCE` points to, or the one that this
    /// command lies in.
    pub(crate) fn latest() -> Result<Self, String> {
        let chosen = std::env::var("VEG_RELEASE_SOURCE").ok();
        let given = if chosen.is_none() {
            std::env::current_exe().ok().and_then(|veg| beside(&veg))
        } else {
            None
        };
        let beside = given.is_some();
        let source = chosen
            .or(given)
            .unwrap_or_else(|| veg_common::updates::DEFAULT_SOURCE.into());
        let keys: Vec<ReleaseKey> =
            serde_json::from_str(release::KEYS).map_err(|e| e.to_string())?;
        let mut found = Self::open(Source::parse(&source)?, &keys, release::ISO_PART)?;
        found.beside = beside;
        if source == veg_common::updates::DEFAULT_SOURCE {
            // A newer release may appear halfway: stay with the one that was checked.
            found.files = Source::parse(
                found
                    .manifest
                    .iso
                    .url
                    .rsplit_once('/')
                    .ok_or("invalid release address")?
                    .0,
            )?;
        }
        Ok(found)
    }
    fn open(files: Source, keys: &[ReleaseKey], part: u64) -> Result<Self, String> {
        let read = |name| {
            files.small(name).map_err(|e| {
                format!("Cannot read the VegetableOS release ({e}). Check your internet connection and try again.")
            })
        };
        let manifest = read("manifest.json")?;
        let signature = read("manifest.json.sig")?;
        let manifest = std::str::from_utf8(&signature)
            .map_err(|_| "release signature refused".to_owned())
            .and_then(|signature| release::verify_with(keys, &manifest, signature))
            .map_err(|e| {
                format!("This release is not signed by VegetableOS, so nothing was used from it ({e}). If your copy of veg is old, download veg again first.")
            })?;
        Ok(Self {
            manifest,
            files,
            part,
            beside: false,
        })
    }
    /// The whole installer, when this release is a folder on this computer. Not checked yet.
    pub(crate) fn here(&self) -> Option<PathBuf> {
        let folder = url::Url::parse(&self.files.base).ok()?;
        let folder = (folder.scheme() == "file").then(|| folder.to_file_path().ok())??;
        Some(folder.join(&self.manifest.iso.name)).filter(|iso| iso.is_file())
    }
    /// The same, checked.
    pub(crate) fn checked_here(&self) -> Result<Option<PathBuf>, String> {
        let Some(iso) = self.here() else {
            return Ok(None);
        };
        eprintln!("Checking the installer in {}…", iso.display());
        let file = File::open(&iso).map_err(|e| format!("cannot read {}: {e}", iso.display()))?;
        release::verify_iso(&self.manifest, file).map_err(|_| {
            format!(
                "{} does not match the signed release, so it was not used.",
                iso.display()
            )
        })?;
        Ok(Some(iso))
    }
    /// The checked installer, if this computer has the release: whole, or in parts beside this command.
    pub(crate) fn given(&self) -> Result<Option<PathBuf>, String> {
        if let Some(iso) = self.checked_here()? {
            return Ok(Some(iso));
        }
        if self.beside {
            eprintln!("Joining the parts of the installer…");
            return self.installer(&cache()?, |_| {}).map(Some);
        }
        Ok(None)
    }
    /// `veg` itself, for a platform such as `x86_64-unknown-linux-musl`.
    pub(crate) fn program(&self, platform: &str) -> Option<&CliArtifact> {
        let programs = self.manifest.cli.as_ref()?;
        programs.iter().find(|program| program.platform == platform)
    }
    /// Download that `veg` into an empty file, and check it.
    pub(crate) fn fetch(&self, program: &CliArtifact, path: &Path) -> Result<(), String> {
        let name = format!("veg-{}", program.platform);
        let open = |options: &mut OpenOptions| options.open(path).map_err(|e| e.to_string());
        let file = open(OpenOptions::new().append(true))?;
        let fetched = self
            .files
            .append(&name, 0, &file, program.size, &mut |_| {});
        if let Err(Stopped::Failed(reason)) = fetched {
            return Err(format!("Cannot download {name}: {reason}"));
        }
        if release::checksum(open(OpenOptions::new().read(true))?)?
            != (program.size, program.sha256.clone())
        {
            return Err(format!(
                "{name} does not match the signed release, so it was not used."
            ));
        }
        Ok(())
    }
    /// The checked installer in `dir`. It continues an earlier download.
    pub(crate) fn installer(
        &self,
        dir: &Path,
        mut progress: impl FnMut(u64),
    ) -> Result<PathBuf, String> {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let name = format!("vegetableos-{}.iso", self.manifest.tag);
        let path = dir.join(&name);
        if let Ok(file) = File::open(&path) {
            eprintln!("Checking the installer that is already here…");
            if release::verify_iso(&self.manifest, file).is_ok() {
                return Ok(path);
            }
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        let partial = dir.join(format!("{name}.partial"));
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .create(true)
            .open(&partial)
            .map_err(|e| format!("cannot write {}: {e}", partial.display()))?;
        file.try_lock()
            .map_err(|_| "Another veg is already downloading the installer.")?;
        let path = self.complete(&file, &partial, dir, &mut progress);
        let _ = file.unlock();
        path
    }
    fn complete(
        &self,
        file: &File,
        partial: &Path,
        dir: &Path,
        progress: &mut impl FnMut(u64),
    ) -> Result<PathBuf, String> {
        self.fill(file, dir, progress)?;
        file.sync_all().map_err(|e| e.to_string())?;
        eprintln!("\nChecking the installer against the signed release…");
        let input = File::open(partial).map_err(|e| e.to_string())?;
        if release::verify_iso(&self.manifest, input).is_err() {
            fs::remove_file(partial).map_err(|e| e.to_string())?;
            return Err("The download does not match the signed release, so it was deleted. Run the same command to download it again. If this happens twice, do not use the release.".into());
        }
        // Keep one installer: each takes gigabytes.
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let other = entry.file_name();
            let other = other.to_string_lossy();
            if other.starts_with("vegetableos-v")
                && (other.ends_with(".iso") || other.ends_with(".iso.partial"))
                && Path::new(&*other) != Path::new(partial.file_name().unwrap_or_default())
            {
                let _ = fs::remove_file(entry.path());
            }
        }
        let path = partial.with_extension("");
        fs::rename(partial, &path).map_err(|e| e.to_string())?;
        Ok(path)
    }
    fn fill(&self, file: &File, dir: &Path, progress: &mut impl FnMut(u64)) -> Result<(), String> {
        let Iso { size, .. } = self.manifest.iso;
        let length = || file.metadata().map(|m| m.len()).map_err(|e| e.to_string());
        if length()? > size {
            file.set_len(0).map_err(|e| e.to_string())?;
        }
        let space = rustix::fs::statvfs(dir).map_err(|e| e.to_string())?;
        let (free, need) = (space.f_bavail * space.f_frsize, size - length()?);
        if free < need {
            return Err(format!(
                "The installer needs {} of free space in {}, but only {} is left. Free some space and try again.",
                gigabytes(need),
                dir.display(),
                gigabytes(free)
            ));
        }
        let (mut best, mut tries) = (length()?, 0);
        loop {
            let have = length()?;
            if have == size {
                return Ok(());
            }
            let start = have - have % self.part;
            let end = size.min(start + self.part);
            let name = release::iso_part_name(have / self.part);
            let stopped = match self.files.append(&name, have - start, file, end, progress) {
                Ok(()) if length()? == end => continue,
                Ok(()) => format!("{name} is shorter than the signed release says"),
                Err(Stopped::TooLong) => {
                    file.set_len(start).map_err(|e| e.to_string())?;
                    return Err(format!(
                        "{name} is longer than the signed release says, so it was not used."
                    ));
                }
                Err(Stopped::CannotContinue) => {
                    file.set_len(start).map_err(|e| e.to_string())?;
                    continue;
                }
                Err(Stopped::Failed(reason)) => reason,
            };
            let have = length()?;
            check_interrupted().map_err(|_| paused("Download paused", have, size))?;
            if have > best {
                (best, tries) = (have, 0);
            }
            tries += 1;
            if tries == TRIES {
                return Err(paused(
                    &format!("The download stopped: {stopped}"),
                    have,
                    size,
                ));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
fn paused(what: &str, have: u64, size: u64) -> String {
    format!(
        "{what}. {} of {} is saved; run the same command to continue.",
        gigabytes(have),
        gigabytes(size)
    )
}
#[allow(clippy::cast_precision_loss)] // One decimal of a gigabyte.
pub(crate) fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}
fn cache() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty());
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|d| Path::new(d).is_absolute())
        .map(PathBuf::from)
        .or_else(|| {
            home.map(|h| {
                Path::new(&h).join(if cfg!(target_os = "macos") {
                    "Library/Caches"
                } else {
                    ".cache"
                })
            })
        })
        .map(|d| d.join("vegetableos"))
        .ok_or_else(|| "HOME is not set".into())
}
/// Download the newest installer, or take the one that is already here.
pub(crate) fn installer() -> Result<PathBuf, String> {
    install_interrupt_handler()?;
    let found = Release::latest()?;
    crate::update::newer(&found.manifest.created, crate::update::COMMITTED)?;
    let (tag, size) = (&found.manifest.tag, found.manifest.iso.size);
    eprintln!("VegetableOS {tag}: signature checked.");
    if let Some(path) = found.checked_here()? {
        crate::iso::validate_input(&path)?;
        return Ok(path);
    }
    let line = std::io::stderr().is_terminal();
    let mut shown: Option<Instant> = None;
    let path = found.installer(&cache()?, |done| {
        if line && shown.is_none_or(|t| t.elapsed() > Duration::from_millis(500) || done == size) {
            shown = Some(Instant::now());
            eprint!(
                "\rDownloading the installer: {} of {}  ",
                gigabytes(done),
                gigabytes(size)
            );
            let _ = std::io::stderr().flush();
        }
    });
    if path.is_err() && shown.is_some() {
        eprintln!();
    }
    let path = path?;
    crate::iso::validate_input(&path)?;
    Ok(path)
}
#[cfg(test)]
mod tests;
