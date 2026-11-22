//! Host-only staging and deterministic publication. Ledger records are not authority.
#![allow(clippy::missing_errors_doc)]
pub mod connect;
pub mod provision;
pub mod repository_binding;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use veg_common::ledger::{
    ApprovalState, DecisionOutcome, Ledger, OperationKind, Payload, RuleCode, Trust,
};

const PUSH_TIMEOUT: Duration = Duration::from_secs(600);
const IMPORT_TIMEOUT: Duration = Duration::from_secs(60);
const LOCK_TIMEOUT: Duration = Duration::from_secs(60);
const SNAPSHOT_CAP: u64 = 1024 * 1024 * 1024;
const SNAPSHOT_FILES: u64 = 65536;
const FILE_COST: u64 = 4096;
const GIT_OUTPUT_CAP: u64 = 1024 * 1024;
fn receive_deadline() -> u64 {
    600
}
pub const ZERO: &str = "0000000000000000000000000000000000000000";
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub storage_device: Option<PathBuf>,
    pub node: String,
    pub task: String,
    pub workspace: String,
    #[serde(default = "receive_deadline")]
    pub receive_deadline_secs: u64,
    pub repo: String,
    pub default_branch: String,
    pub staging: PathBuf,
    pub publish_repo: PathBuf,
    pub receive_hooks: PathBuf,
    pub ledger: PathBuf,
    pub remote: String,
    pub api_base: String,
    pub app_id: u64,
    pub installation_id: u64,
    pub key: PathBuf,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub id: String,
    pub repo: String,
    pub branch: String,
    pub expected_head: String,
    pub new_head: String,
    pub payload_digest: String,
}
impl Binding {
    /// Canonical operation includes the immutable commit ID (tree, parents and metadata).
    #[must_use]
    pub fn digest(&self, c: &Config) -> String {
        format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&(
                    &c.node,
                    &c.task,
                    &c.workspace,
                    &self.repo,
                    &self.branch,
                    &self.expected_head,
                    &self.new_head
                ))
                .unwrap_or_default()
            )
        )
    }
}
fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| "clock error".into())
}
fn sha(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn command() -> Command {
    let mut c = Command::new("git");
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("HOME", "/var/empty");
    c.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.bigFileThreshold=1m",
        "-c",
        "transfer.fsckObjects=true",
        "-c",
        "fetch.fsckObjects=true",
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
        "-c",
        "credential.helper=",
        "-c",
        "core.askPass=",
        "-c",
        "http.proxy=",
        "-c",
        "push.followTags=false",
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.http.allow=always",
        "-c",
        "protocol.file.allow=always",
        "-c",
        "http.followRedirects=false",
        "-c",
        "http.lowSpeedLimit=1",
        "-c",
        "http.lowSpeedTime=30",
    ]);
    c
}
fn git(path: &Path, args: &[&str], token: Option<&str>) -> Result<Vec<u8>, String> {
    git_timeout(path, args, token, Duration::from_secs(30))
}
fn git_timeout(
    path: &Path,
    args: &[&str],
    token: Option<&str>,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    let mut c = command();
    c.arg("--git-dir").arg(path).args(args);
    if let Some(token) = token {
        // Environment belongs only to the host child, never an argv, config file or guest.
        c.env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.extraHeader")
            .env(
                "GIT_CONFIG_VALUE_0",
                format!(
                    "Authorization: Basic {}",
                    STANDARD.encode(format!("x-access-token:{token}"))
                ),
            );
    }
    let home = tempfile::tempdir().map_err(|_| "git home")?;
    c.env("HOME", home.path());
    bounded_git(c, timeout)
}
fn terminate(child: &mut std::process::Child) {
    if let Some(pid) = rustix::process::Pid::from_raw(child.id().cast_signed()) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.wait();
}
fn bounded_git(mut c: Command, timeout: Duration) -> Result<Vec<u8>, String> {
    use std::os::unix::process::CommandExt;
    c.process_group(0);
    let mut child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "git unavailable")?;
    let stdout = child.stdout.take().ok_or("git stdout")?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        stdout
            .take(GIT_OUTPUT_CAP + 1)
            .read_to_end(&mut out)
            .map(|_| out)
    });
    let deadline = Instant::now() + timeout;
    loop {
        if reader.is_finished() {
            break;
        }
        if Instant::now() >= deadline {
            terminate(&mut child);
            return Err("git deadline exceeded".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let Ok(Ok(out)) = reader.join() else {
        terminate(&mut child);
        return Err("git read failed".into());
    };
    if out.len() as u64 > GIT_OUTPUT_CAP {
        terminate(&mut child);
        return Err("git output limit".into());
    }
    loop {
        if let Some(status) = child.try_wait().map_err(|_| "git wait failed")? {
            if !status.success() {
                return Err("git operation failed".into());
            }
            break;
        }
        if Instant::now() >= deadline {
            terminate(&mut child);
            return Err("git deadline exceeded".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(out)
}
// Adopt orphaned receive helpers so cleanup can reap the whole group, not just
// receive-pack. serve handles one connection at a time and only receive spawns
// children there; publish never enables this flag, and fork does not inherit it.
// Leaving it enabled is harmless: waitpgid only reaps this private receive group.
fn spawn_receive(c: &mut Command) -> Result<std::process::Child, String> {
    use rustix::process::Pid;
    use std::os::unix::process::CommandExt;
    rustix::process::set_child_subreaper(Some(Pid::INIT)).map_err(|_| "receive subreaper")?;
    c.process_group(0)
        .spawn()
        .map_err(|_| "receive spawn failed".into())
}
fn receive_until(
    mut child: std::process::Child,
    deadline: Instant,
) -> Result<std::process::ExitStatus, String> {
    use rustix::process::{
        Pid, Signal, WaitId, WaitIdOptions, WaitOptions, kill_process_group, waitid, waitpgid,
    };
    let group = Pid::from_raw(child.id().cast_signed()).ok_or("receive pid")?;
    let status = loop {
        // Observe exit without reaping: the leader must reserve its PID/PGID
        // until after the group signal, including when it exits without helpers.
        match waitid(
            WaitId::Pid(group),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        ) {
            Ok(Some(_)) => break Ok(()),
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => break Err("receive wait failed".to_string()),
            Ok(None) => {}
        }
        if Instant::now() >= deadline {
            break Err("receive deadline exceeded".to_string());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // Also clean up helpers after an early receive-pack exit or wait error.
    match kill_process_group(group, Signal::KILL) {
        Ok(()) | Err(rustix::io::Errno::SRCH) => {}
        Err(e) => return Err(format!("receive group kill: {e}")),
    }
    let reaped = child.wait().map_err(|_| "receive wait failed");
    loop {
        match waitpgid(group, WaitOptions::empty()) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(rustix::io::Errno::CHILD) => break,
            Err(e) => return Err(format!("receive group reap: {e}")),
        }
    }
    // Preserve the existing deadline result (a killed receive is logged as denied).
    match status {
        Ok(()) => reaped.map_err(str::to_string),
        Err(e) if e == "receive deadline exceeded" => reaped.map_err(str::to_string),
        Err(e) => Err(e),
    }
}

/// Import through a private object-only snapshot. Never ask root Git to open staging:
/// in particular its config, refs, hooks and objects/info/alternates are excluded.
fn import_commit(c: &Config, head: &str) -> Result<(), String> {
    import_before(c, head, Instant::now() + IMPORT_TIMEOUT)
}
#[allow(clippy::too_many_lines)]
fn import_before(c: &Config, head: &str, deadline: Instant) -> Result<(), String> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::os::{fd::AsRawFd, unix::fs::DirBuilderExt};
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let stage = open(&c.staging, flags, Mode::empty()).map_err(|_| "staging directory")?;
    let objects = openat(&stage, "objects", flags, Mode::empty()).map_err(|_| "staging objects")?;
    #[cfg(test)]
    assert_import_cloexec(&stage);
    #[cfg(test)]
    assert_import_cloexec(&objects);
    // A fixed private sibling is safe to clean while holding receive.lock.
    let scratch = c.publish_repo.with_extension("import");
    if scratch.exists() {
        fs::remove_dir_all(&scratch).map_err(|_| "snapshot cleanup")?;
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&scratch)
        .map_err(|_| "snapshot directory")?;
    let temp = tempfile::tempdir_in(&scratch).map_err(|_| "snapshot directory")?;
    let snapshot = temp.path().join("snapshot.git");
    git_timeout(
        &snapshot,
        &["-c", "init.templateDir=", "init", "--bare"],
        None,
        time_left(deadline)?,
    )?;
    let mut remaining = SNAPSHOT_CAP;
    let mut files = SNAPSHOT_FILES;
    for entry in fs::read_dir(format!("/proc/self/fd/{}", objects.as_raw_fd()))
        .map_err(|_| "objects listing")?
    {
        time_left(deadline)?;
        let name = entry.map_err(|_| "object entry")?.file_name();
        let Some(name) = name.to_str() else {
            return Err("object name".into());
        };
        if name != "pack" && !(name.len() == 2 && name.bytes().all(|b| b.is_ascii_hexdigit())) {
            continue;
        }
        let dir = openat(&objects, name, flags, Mode::empty()).map_err(|_| "object directory")?;
        #[cfg(test)]
        assert_import_cloexec(&dir);
        let dest = snapshot.join("objects").join(name);
        fs::create_dir_all(&dest).map_err(|_| "snapshot objects")?;
        for file in fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))
            .map_err(|_| "object listing")?
        {
            time_left(deadline)?;
            let file = file.map_err(|_| "object entry")?.file_name();
            let Some(file) = file.to_str() else {
                return Err("object name".into());
            };
            let valid = if name == "pack" {
                file.strip_prefix("pack-")
                    .and_then(|s| s.strip_suffix(".pack").or_else(|| s.strip_suffix(".idx")))
                    .is_some_and(sha)
            } else {
                file.len() == 38 && file.bytes().all(|b| b.is_ascii_hexdigit())
            };
            if !valid {
                continue;
            }
            let fd = openat(
                &dir,
                file,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| "object file")?;
            #[cfg(test)]
            assert_import_cloexec(&fd);
            let input = fs::File::from(fd);
            if !input.metadata().map_err(|_| "object metadata")?.is_file() {
                return Err("object type".into());
            }
            let mut output = fs::File::create(dest.join(file)).map_err(|_| "snapshot file")?;
            copy_object(input, &mut output, deadline, &mut remaining, &mut files)?;
        }
    }
    git_timeout(
        &c.publish_repo,
        &[
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            snapshot.to_str().ok_or("snapshot path")?,
            head,
        ],
        None,
        time_left(deadline)?,
    )?;
    time_left(deadline)?;
    if String::from_utf8(git_timeout(
        &c.publish_repo,
        &["rev-parse", &format!("{head}^{{commit}}")],
        None,
        time_left(deadline)?,
    )?)
    .map_err(|_| "invalid import head")?
    .trim()
        != head
    {
        return Err("import head mismatch".into());
    }
    time_left(deadline)?;
    Ok(())
}
// Called on the actual import opens, including the object file openat.
#[cfg(test)]
fn assert_import_cloexec(fd: &impl std::os::fd::AsFd) {
    assert!(
        rustix::io::fcntl_getfd(fd)
            .unwrap()
            .contains(rustix::io::FdFlags::CLOEXEC)
    );
}

fn time_left(deadline: Instant) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| "import deadline exceeded".into())
}
fn copy_object(
    mut input: impl Read,
    output: &mut impl Write,
    deadline: Instant,
    remaining: &mut u64,
    files: &mut u64,
) -> Result<(), String> {
    *files = files.checked_sub(1).ok_or("snapshot file limit")?;
    *remaining = remaining
        .checked_sub(FILE_COST)
        .ok_or("snapshot size limit")?;
    let mut copied = 0u64;
    let mut buffer = [0u8; 8192];
    loop {
        time_left(deadline)?;
        let n = input.read(&mut buffer).map_err(|_| "snapshot copy")?;
        if n == 0 {
            return Ok(());
        }
        let extra =
            (copied + n as u64).saturating_sub(FILE_COST) - copied.saturating_sub(FILE_COST);
        *remaining = remaining.checked_sub(extra).ok_or("snapshot size limit")?;
        output
            .write_all(&buffer[..n])
            .map_err(|_| "snapshot copy")?;
        copied += n as u64;
    }
}

/// The supervisor provisions all publication state; a receiver may own none of it.
pub fn publication_repository(path: &Path) -> Result<(), String> {
    fn check(path: &Path) -> Result<(), String> {
        let m = fs::symlink_metadata(path).map_err(|_| "publication metadata")?;
        if m.uid() != 0 || m.mode() & 0o022 != 0 || (!m.is_dir() && !m.is_file()) {
            return Err("publication state must be root-owned and non-writable".into());
        }
        if m.is_dir() {
            for entry in fs::read_dir(path).map_err(|_| "publication listing")? {
                check(&entry.map_err(|_| "publication entry")?.path())?;
            }
        }
        Ok(())
    }
    check(path)?;
    for ancestor in path.ancestors().skip(1) {
        let m = fs::symlink_metadata(ancestor).map_err(|_| "publication ancestor")?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("publication ancestor".into());
        }
    }
    if fs::read_to_string(path.join("config")).map_err(|_| "publication config")?
        != "[core]\n\tbare = true\n\trepositoryformatversion = 0\n"
        || path.join("objects/info/alternates").exists()
    {
        return Err("publication requires fixed config and no alternates".into());
    }
    Ok(())
}

fn text_git(path: &Path, args: &[&str], token: Option<&str>) -> Result<String, String> {
    String::from_utf8(git(path, args, token)?)
        .map(|s| s.trim().to_owned())
        .map_err(|_| "non UTF-8 git output".into())
}
/// Releases the lock even if a concurrent fork retains its open file description.
#[derive(Debug)]
pub struct LockGuard(fs::File);
impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
/// Serializes replay checks and ledger appends across host processes.
/// Remote CAS is serialized by the separate per-repository receive lock.
pub fn lock(config: &Config) -> Result<LockGuard, String> {
    lock_path(&config.ledger.with_extension("publisher.lock"))
}
pub fn receive_lock(config: &Config) -> Result<LockGuard, String> {
    checked_receive_lock(&config.staging, Instant::now() + LOCK_TIMEOUT)
}
fn checked_receive_lock(staging: &Path, deadline: Instant) -> Result<LockGuard, String> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let directory = fs::File::from(
        open(
            staging,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| "staging directory")?,
    );
    let owner = directory.metadata().map_err(|_| "staging owner")?.uid();
    let fd = openat(
        &directory,
        "receive.lock",
        OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| "invalid receive lock")?;
    let f = fs::File::from(fd);
    let m = f.metadata().map_err(|_| "lock metadata")?;
    if !m.is_file() || m.uid() != owner || m.nlink() != 1 || m.mode() & 0o077 != 0 {
        return Err("invalid receive lock".into());
    }
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(LockGuard(f)),
            Err(fs::TryLockError::WouldBlock) => {}
            Err(_) => return Err("publisher lock failed".into()),
        }
        if Instant::now() >= deadline {
            return Err("receive lock deadline exceeded".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn lock_path(path: &Path) -> Result<LockGuard, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    f.lock().map_err(|_| "publisher lock failed")?;
    Ok(LockGuard(f))
}
/// Root-only configuration/key checks for the executable; tests use host-owned temporary state.
pub fn private_file(path: &Path) -> Result<(), String> {
    let m = fs::symlink_metadata(path).map_err(|_| "missing private file")?;
    if !m.is_file() || m.uid() != 0 || m.gid() != 0 || m.mode() & 0o777 != 0o600 || m.nlink() != 1 {
        return Err("file must be root:root 0600, regular and unlinked".into());
    }
    for p in path.ancestors().skip(1) {
        let m = fs::symlink_metadata(p).map_err(|_| "invalid ancestor")?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("insecure ancestor".into());
        }
    }
    Ok(())
}
/// Sign on the host using the existing publisher RS256 implementation.
pub fn app_jwt(app_id: u64, key: &Path) -> Result<String, String> {
    let t = now()?;
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let claims = URL_SAFE_NO_PAD.encode(
        json!({"iat":t.saturating_sub(60),"exp":t+540,"iss":app_id.to_string()}).to_string(),
    );
    let signed = format!("{header}.{claims}");
    let mut child = Command::new("openssl")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args(["dgst", "-sha256", "-sign"])
        .arg(key)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "JWT signing failed")?;
    child
        .stdin
        .take()
        .ok_or("JWT stdin")?
        .write_all(signed.as_bytes())
        .map_err(|_| "JWT signing failed")?;
    let out = child.wait_with_output().map_err(|_| "JWT signing failed")?;
    if !out.status.success() {
        return Err("JWT signing failed".into());
    }
    Ok(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(out.stdout)))
}
/// Mint a short-lived App JWT using the host OpenSSL tool, then exchange it.
/// Neither key, JWT, token nor HTTP response errors are emitted in diagnostics.
pub fn installation_token(c: &Config) -> Result<String, String> {
    let jwt = app_jwt(c.app_id, &c.key)?;
    let agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .new_agent();
    let response = agent.post(format!("{}/app/installations/{}/access_tokens", c.api_base.trim_end_matches('/'), c.installation_id)).header("Authorization", &format!("Bearer {jwt}")).header("Accept", "application/vnd.github+json").header("User-Agent", "VegetableOS-publisher").header("Content-Type", "application/json").send(json!({"repositories":[c.repo.split('/').nth(1).ok_or("invalid repo")?],"permissions":{"contents":"write"}}).to_string()).map_err(|_| "installation token exchange failed")?.body_mut().read_to_string().map_err(|_| "invalid token response")?;
    let value: serde_json::Value =
        serde_json::from_str(&response).map_err(|_| "invalid token response")?;
    let token = value["token"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() < 4096
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        })
        .ok_or("invalid installation token")?;
    Ok(token.to_owned())
}

fn fleet_or_unresolved_runner(runs_on: &serde_json::Value) -> bool {
    let fleet = |label: &str| {
        let label = label.to_ascii_lowercase();
        label.contains("${{") || label == "self-hosted" || label.starts_with("vegetableos")
    };
    match runs_on {
        serde_json::Value::String(label) => fleet(label),
        serde_json::Value::Array(labels) => {
            labels.iter().any(|label| label.as_str().is_none_or(fleet))
        }
        _ => true,
    }
}

/// True when a permissions value grants writes beyond PR comments and reviews.
fn comment_plus_writes(permissions: &serde_json::Value) -> bool {
    match permissions {
        serde_json::Value::Null => false,
        serde_json::Value::Object(m) => m.iter().any(|(k, v)| {
            v != "read" && v != "none" && !matches!(k.as_str(), "issues" | "pull-requests")
        }),
        _ => true,
    }
}

fn permissions(v: &serde_json::Value, review: bool) -> Result<(), String> {
    let m = v
        .as_object()
        .ok_or("permissions must be an explicit mapping")?;
    for (key, value) in m {
        let k = key.as_str();
        let v = value.as_str().ok_or("dynamic permission")?;
        let known = [
            "actions",
            "attestations",
            "checks",
            "contents",
            "deployments",
            "discussions",
            "id-token",
            "issues",
            "models",
            "packages",
            "pages",
            "pull-requests",
            "security-events",
            "statuses",
        ];
        if (review && v != "none" && !matches!(k, "contents" | "issues" | "pull-requests"))
            || !known.contains(&k)
            || !matches!(v, "read" | "none" | "write")
            || (v == "write" && review && !matches!(k, "issues" | "pull-requests"))
            || (k == "id-token" && v != "none")
        {
            return Err("workflow grants unsafe or unknown permissions".into());
        }
    }
    Ok(())
}
/// Deliberately conservative: every job explicitly declares row-11 permissions.
/// Privileged workflows are allowed only for exact default-branch pushes/tags
/// only; dispatch and PRs require review-level permissions.
fn workflow_syntax_policy(source: &str, default: &str) -> Result<(), String> {
    let mut options = serde_saphyr::Options::default();
    options.duplicate_keys = serde_saphyr::DuplicateKeyPolicy::Error;
    options.merge_keys = serde_saphyr::MergeKeyPolicy::Error;
    let v: serde_json::Value = serde_saphyr::from_str_with_options(source, options)
        .map_err(|_| "ambiguous workflow YAML")?;
    let on = &v["on"];
    let mut privileged = true;
    let events: Vec<(String, serde_json::Value)> = if let Some(m) = on.as_object() {
        m.iter()
            .map(|(k, v)| Ok((k.to_owned(), v.clone())))
            .collect::<Result<_, String>>()?
    } else if let Some(a) = on.as_array() {
        a.iter()
            .map(|e| {
                Ok((
                    e.as_str().ok_or("unknown trigger")?.to_owned(),
                    serde_json::Value::Null,
                ))
            })
            .collect::<Result<_, String>>()?
    } else {
        vec![(
            on.as_str().ok_or("missing workflow triggers")?.to_owned(),
            serde_json::Value::Null,
        )]
    };
    if events.is_empty() {
        return Err("missing workflow triggers".into());
    }
    for (event, cfg) in events {
        match event.as_str() {
            "push" => {
                let safe = cfg.as_object().is_some_and(|m| {
                    !m.is_empty()
                        && m.keys().all(|k| matches!(k.as_str(), "branches" | "tags"))
                        && m.iter().all(|(k, v)| {
                            v.as_array().is_some_and(|a| {
                                !a.is_empty()
                                    && a.iter().all(|x| {
                                        x.as_str().is_some_and(|s| {
                                            if k == "branches" {
                                                s == default
                                            } else {
                                                !s.starts_with('!') && !s.is_empty()
                                            }
                                        })
                                    })
                            })
                        })
                });
                privileged &= safe;
            }
            "pull_request" | "workflow_dispatch" | "workflow_run" => privileged = false,
            _ => return Err("unsupported workflow trigger".into()),
        }
    }
    if v["permissions"]["packages"] == "write" {
        return Err("workflow grants unsafe or unknown permissions".into());
    }
    if !v["permissions"].is_null() {
        permissions(&v["permissions"], !privileged)?;
    }
    let jobs = v["jobs"]
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or("workflow has no jobs")?;
    for (_, job) in jobs {
        // Hosted runners stay as on master. A fleet label, or a label this audit cannot resolve
        // (expressions, objects), may only carry row 17's grants: reads plus PR comment/review.
        if !job["runs-on"].is_null()
            && fleet_or_unresolved_runner(&job["runs-on"])
            && (comment_plus_writes(&v["permissions"]) || comment_plus_writes(&job["permissions"]))
        {
            return Err("fleet or unresolved runner with write permissions".into());
        }
        if job["permissions"]["packages"] == "write" {
            return Err("workflow grants unsafe or unknown permissions".into());
        }
        // Every job declares permissions, including narrowly triggered privileged jobs.
        permissions(&job["permissions"], !privileged)?;
        if !job["uses"].is_null() {
            return Err("reusable workflow cannot be audited locally".into());
        }
        if let Some(steps) = job["steps"].as_array() {
            for step in steps {
                if step["uses"].as_str().is_some_and(|s| s.starts_with("./")) {
                    return Err("local actions cannot be audited".into());
                }
                if step["uses"].as_str().is_some_and(|s| {
                    s.split_once('@').is_some_and(|(name, _)| {
                        name.split_once('/')
                            .is_some_and(|(_, repo)| repo.eq_ignore_ascii_case("checkout"))
                    })
                }) && step["with"]["persist-credentials"].as_bool() != Some(false)
                {
                    return Err("checkout must disable credential persistence".into());
                }
            }
        }
    }
    Ok(())
}

fn job_context_policy(job: &serde_json::Value, policy: &serde_json::Value) -> Result<(), String> {
    for (key, entry) in job.as_object().ok_or("invalid job")? {
        if key == "steps" {
            continue;
        }
        let text = if key == "if" && entry.as_str().is_some_and(|s| !s.contains("${{")) {
            format!("${{{{ {} }}}}", entry.as_str().unwrap_or(""))
        } else {
            entry.to_string()
        };
        for expression in text.split("${{").skip(1) {
            let expression = expression.split("}}").next().unwrap_or("");
            // Fail closed on unknown expression syntax at job scope.
            let mut quoted = false;
            let mut word = String::new();
            let mut nested = false;
            for ch in expression.chars().chain(std::iter::once('\0')) {
                if ch == '\'' {
                    quoted = !quoted;
                }
                if quoted {
                    continue;
                }
                if ch.is_whitespace() {
                    continue;
                }
                if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                    word.push(ch);
                    continue;
                }
                if ch != '('
                    && !nested
                    && !matches!(word.as_str(), "true" | "false" | "null")
                    && !word.bytes().next().is_some_and(|b| b.is_ascii_digit())
                    && !word.is_empty()
                    && !policy["job_contexts"][key]
                        .as_array()
                        .is_some_and(|a| a.contains(&serde_json::json!(word)))
                {
                    return Err("forbidden job context".into());
                }
                nested = ch == '.' || ch == '[';
                word.clear();
            }
        }
    }
    Ok(())
}

fn approved_action(action: &serde_json::Value, versioned: &serde_json::Value) -> bool {
    if versioned
        .as_array()
        .is_some_and(|versions| versions.contains(action))
    {
        return true;
    }
    let Some((name, pin)) = action.as_str().and_then(|s| s.split_once('@')) else {
        return false;
    };
    name.contains('/')
        && !name.starts_with('.')
        && pin.len() == 40
        && pin.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The host binary embeds this policy: guest edits cannot change its authority.
/// The JS checker loads the same checked-in contract.
pub fn workflow_policy_file(
    source: &str,
    filename: &str,
    repo: &str,
    default: &str,
) -> Result<(), String> {
    let policy: serde_json::Value =
        serde_json::from_str(include_str!("../../../policy/workflows.json"))
            .map_err(|_| "invalid embedded workflow policy")?;
    let contract_repo = policy["repositories"].as_object().and_then(|repositories| {
        repositories
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(repo))
    });
    let Some((_, workflows)) = contract_repo else {
        return workflow_syntax_policy(source, default);
    };
    let mut options = serde_saphyr::Options::default();
    options.duplicate_keys = serde_saphyr::DuplicateKeyPolicy::Error;
    options.merge_keys = serde_saphyr::MergeKeyPolicy::Error;
    let mut value: serde_json::Value = serde_saphyr::from_str_with_options(source, options)
        .map_err(|_| "ambiguous workflow YAML")?;
    let contract = &workflows[filename];
    if contract.is_null() {
        return Err("workflow grants unsafe or unknown permissions".into());
    }
    let events = value["on"]
        .as_object()
        .ok_or("workflow triggers must be a mapping")?;
    if events.keys().any(|event| {
        !contract["triggers"]
            .as_array()
            .is_some_and(|a| a.contains(&serde_json::json!(event)))
    }) || (events.contains_key("push")
        && !contract["push"].is_null()
        && events["push"] != contract["push"])
    {
        return Err("unsupported workflow trigger".into());
    }
    if (!contract["exact_events"].is_null() && value["on"] != contract["exact_events"])
        || (!contract["permissions"].is_null() && value["permissions"] != contract["permissions"])
    {
        return Err("release workflow contract refused".into());
    }
    if let Some(filters) = events.get("push")
        && !filters.as_object().is_some_and(|m| {
            !m.is_empty()
                && m.iter().all(|(key, values)| {
                    values.as_array().is_some_and(|a| {
                        !a.is_empty()
                            && a.iter().all(|v| {
                                policy["push_filters"][key]
                                    .as_array()
                                    .is_some_and(|allowed| allowed.contains(v))
                            })
                    })
                })
        })
    {
        return Err("unsupported workflow trigger".into());
    }
    permissions(&value["permissions"], true)?;
    if value["permissions"].as_object().is_some_and(|m| {
        m.iter()
            .any(|(k, v)| v != "none" && (policy["permissions"][k] != *v))
    }) {
        return Err("workflow grants unsafe or unknown permissions".into());
    }
    let jobs = value["jobs"]
        .as_object_mut()
        .ok_or("workflow has no jobs")?;
    for (id, job) in jobs {
        let allowed = &contract["jobs"][id];
        let grants = job["permissions"]
            .as_object()
            .ok_or("permissions must be an explicit mapping")?;
        if allowed.is_null()
            || (allowed["exact_permissions"] == true
                && job["permissions"] != allowed["permissions"])
            || grants
                .iter()
                .any(|(k, v)| v != "none" && allowed["permissions"][k] != *v)
            || (!allowed["if"].is_null() && job["if"] != allowed["if"])
        {
            return Err("workflow grants unsafe or unknown permissions".into());
        }
        job_context_policy(job, &policy)?;
        let runner = job["runs-on"].as_str().ok_or("unknown runner")?;
        if (!allowed["runner"].is_null() && allowed["runner"] != runner)
            || (runner != "ubuntu-latest"
                && allowed["runner"] != runner
                && !(runner == "vegetableos-ci" && filename == "review.yml"))
        {
            return Err("unknown runner".into());
        }
        for step in job["steps"].as_array().into_iter().flatten() {
            if !step["uses"].is_null()
                && !approved_action(&step["uses"], &allowed["versioned_actions"])
            {
                return Err("action must be pinned".into());
            }
        }
        // Legacy YAML/checkout checks below need no write authority; the shared
        // contract above is the sole source of job grants.
        job["permissions"] = serde_json::json!({"contents":"read"});
        job["runs-on"] = serde_json::json!("ubuntu-latest");
    }
    workflow_syntax_policy(&value.to_string(), default)
}

fn decision(
    c: &Config,
    l: &mut Ledger,
    b: &Binding,
    rule: RuleCode,
    detail: &str,
) -> Result<(), String> {
    l.append(
        &c.node,
        "publisher",
        Trust::Trusted,
        Payload::Decision {
            task: c.task.clone(),
            outcome: if rule == RuleCode::WithinPolicy {
                DecisionOutcome::Allow
            } else {
                DecisionOutcome::Deny
            },
            rule,
            detail: Some(detail.into()),
            reservation: None,
            request: b.id.clone(),
            operation_digest: Some(b.digest(c)),
        },
        None,
    )?;
    Ok(())
}
/// Supplies an exclusively host-owned staging repository; locks are acquired here.
/// A consumed binding remains consumed on crashes/network errors (fail closed).
pub fn publish(c: &Config, l: &mut Ledger, b: &Binding) -> Result<(), String> {
    publish_inner(c, l, b, None)
}

/// Root supervisor seam: authorization must consume a node-verified assertion.
/// A pending row alone never authorizes. A retry needs a fresh binding ID.
pub fn publish_authorized(
    c: &Config,
    l: &mut Ledger,
    b: &Binding,
    authorize: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    publish_inner(c, l, b, Some(Box::new(authorize)))
}

fn publish_inner(
    c: &Config,
    l: &mut Ledger,
    b: &Binding,
    authorize: Option<Box<dyn FnOnce() -> Result<(), String> + '_>>,
) -> Result<(), String> {
    let _repo_lock = receive_lock(c)?;
    let binding = Payload::PublishBinding {
        task: c.task.clone(),
        repo: b.repo.clone(),
        branch: b.branch.clone(),
        expected_head_sha: b.expected_head.clone(),
        new_head: Some(b.new_head.clone()),
        request: Some(b.id.clone()),
        payload_digest: b.payload_digest.clone(),
    };
    if binding.validate(Trust::Untrusted).is_err() {
        let mut safe = b.clone();
        safe.id = format!("invalid-{}", b.digest(c));
        let _ledger_lock = lock(c)?;
        if !l.publisher_request_seen(&c.node, &safe.id)? {
            decision(c, l, &safe, RuleCode::InvalidRequest, "invalid_metadata")?;
        }
        return Err("invalid binding metadata".into());
    }
    let ledger_lock = lock(c)?;
    if l.publisher_request_seen(&c.node, &b.id)? {
        return Err("binding replayed".into());
    }
    l.append(&c.node, "publisher", Trust::Trusted, binding, None)?;
    drop(ledger_lock);
    // Consume BEFORE all external effects. No retries using the same ID.
    let result = (|| {
        let approved = if let Some(authorize) = authorize {
            require_pending(c, l, b)?;
            authorize()?;
            l.append(
                &c.node,
                "publisher",
                Trust::Trusted,
                Payload::Approval {
                    task: c.task.clone(),
                    operation: OperationKind::Publish,
                    expires_utc: now()?,
                    operation_digest: b.digest(c),
                    state: ApprovalState::Consumed,
                },
                None,
            )?;
            true
        } else {
            false
        };
        guarded_publish(c, b, approved)
    })();
    let _ledger_lock = lock(c)?;
    match &result {
        Ok(()) => decision(c, l, b, RuleCode::WithinPolicy, "published")?,
        Err(e) if e == "pending passkey approval" || e == "git output limit" => {
            pending(c, l, b)?;
            decision(c, l, b, RuleCode::ApprovalRequired, "passkey_required")?;
        }
        Err(e) if e == "publish outcome unknown" => {
            decision(c, l, b, RuleCode::PolicyDenied, "outcome_unknown")?;
        }
        Err(_) => decision(c, l, b, RuleCode::PolicyDenied, "publish_failed")?,
    }
    if result
        .as_ref()
        .err()
        .is_some_and(|e| e == "git output limit")
    {
        return Err("pending passkey approval".into());
    }
    result
}
fn check_panic_barriers(paths: &[&Path]) -> Result<(), String> {
    for path in paths {
        if path.try_exists().map_err(|e| e.to_string())? {
            return Err("node panic active; publish refused".into());
        }
    }
    Ok(())
}
#[cfg(test)]
#[test]
fn publish_barrier_refuses_either_marker_and_query_errors() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("panic.json");
    let fallback = dir.path().join("panic-fallback");
    assert!(check_panic_barriers(&[&marker, &fallback]).is_ok());
    for path in [&marker, &fallback] {
        fs::write(path, "panic").unwrap();
        assert!(check_panic_barriers(&[&marker, &fallback]).is_err());
        fs::remove_file(path).unwrap();
    }
    fs::write(&marker, "panic").unwrap();
    assert!(check_panic_barriers(&[&marker.join("invalid")]).is_err());
}
#[allow(
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons
)] // Git paths are case sensitive; keep guard order visible.
fn guarded_publish(c: &Config, b: &Binding, approved: bool) -> Result<(), String> {
    if b.repo != c.repo || !sha(&b.new_head) || b.payload_digest != b.digest(c) {
        return Err("binding mismatch".into());
    }

    if !approved && (b.branch != format!("agent/{}", c.task) || b.new_head == ZERO) {
        return Err("pending passkey approval".into());
    }
    if b.new_head != ZERO {
        import_commit(c, &b.new_head)?;
    }
    let mut publication = c.clone();
    publication.staging.clone_from(&c.publish_repo);
    let c = &publication;
    if b.new_head != ZERO {
        text_git(
            &c.staging,
            &["cat-file", "-e", &format!("{}^{{commit}}", b.new_head)],
            None,
        )?;
    }
    let default_ref = format!("refs/heads/{}", c.default_branch);
    // Supervisor refreshes the host-owned default ref before submitting a binding.
    // Inspect everything locally before minting any credential.
    let default_sha = text_git(&c.staging, &["rev-parse", &default_ref], None)?;
    inspect_tree(c, &default_sha).map_err(|_| "default branch policy denied")?;
    let target_ref = if b.branch.starts_with("refs/tags/") {
        b.branch.clone()
    } else {
        format!("refs/heads/{}", b.branch)
    };
    let old = &b.expected_head;
    let base = if old == ZERO { &default_sha } else { old };
    if b.new_head != ZERO {
        let changed = git(
            &c.staging,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                base,
                &b.new_head,
            ],
            None,
        )?;
        let guarded = changed
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .any(|p| {
                p == b"policy/workflows.json"
                    || p.split(|b| *b == b'/').any(|part| {
                        matches!(
                            part,
                            b".opencode"
                                | b"opencode.json"
                                | b"opencode.jsonc"
                                | b"AGENTS.md"
                                | b"CLAUDE.md"
                                | b"CONTEXT.md"
                                | b".agents"
                                | b".claude"
                        )
                    })
                    || p == b".github"
                    || p == b".github/workflows"
                    || p == b".github/actions"
                    || p.starts_with(b".github/workflows/")
                    || p.starts_with(b".github/actions/")
                    || p.ends_with(b"action.yml")
                    || p.ends_with(b"action.yaml")
            });
        let action_ref = !git(
            &c.staging,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--name-only",
                "--no-renames",
                "-z",
                "-Guses[[:space:]]*:",
                base,
                &b.new_head,
            ],
            None,
        )?
        .is_empty();
        let fast_forward = old == ZERO
            || git(
                &c.staging,
                &["merge-base", "--is-ancestor", old, &b.new_head],
                None,
            )
            .is_ok();
        if !approved && (!fast_forward || guarded || action_ref) {
            return Err("pending passkey approval".into());
        }
        inspect_tree(c, &b.new_head)?;
    }
    let token = installation_token(c)?;
    let result = (|| {
        if remote_head(c, &default_ref, &token)? != default_sha
            || remote_head(c, &target_ref, &token)? != *old
        {
            return Err("expected head mismatch".into());
        }
        // Panic writes these outside the workspace lock, including while remote
        // head inspection is in flight. Recheck at the last point before push.
        check_panic_barriers(&[
            Path::new("/var/lib/vegetableos/panic.json"),
            Path::new("/run/vegetableos/panic-fallback"),
        ])?;
        let pushed = git_timeout(
            &c.staging,
            &[
                "push",
                &format!(
                    "--force-with-lease={target_ref}:{}",
                    if old == ZERO { "" } else { &old }
                ),
                &c.remote,
                &format!(
                    "{}:{target_ref}",
                    if b.new_head == ZERO { "" } else { &b.new_head }
                ),
            ],
            Some(&token),
            PUSH_TIMEOUT,
        );
        if pushed.is_err() {
            // The server may have applied the CAS before transport failure.
            return match remote_head(c, &target_ref, &token) {
                Ok(head) if head == b.new_head => Ok(()),
                _ => Err("publish outcome unknown".into()),
            };
        }
        Ok(())
    })();
    revoke_token(c, &token);
    result
}
#[allow(clippy::case_sensitive_file_extension_comparisons)]
fn inspect_tree(c: &Config, head: &str) -> Result<(), String> {
    let tree = git(
        &c.staging,
        &["ls-tree", "-r", "-z", head, "--", ".github"],
        None,
    )?;
    for entry in tree.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let entry = std::str::from_utf8(entry).map_err(|_| "invalid workflow path")?;
        let (meta, path) = entry.split_once('\t').ok_or("invalid tree")?;
        if meta.starts_with("120000") || meta.starts_with("160000") {
            return Err("pending passkey approval".into());
        }
        if path.starts_with(".github/workflows/") {
            if !path.ends_with(".yml") && !path.ends_with(".yaml") {
                return Err("unknown workflow file".into());
            }
            let source = text_git(
                &c.staging,
                &["cat-file", "blob", &format!("{head}:{path}")],
                None,
            )?;
            workflow_policy_file(
                &source,
                path.trim_start_matches(".github/workflows/"),
                &c.repo,
                &c.default_branch,
            )?;
        }
    }
    Ok(())
}
fn revoke_token(c: &Config, token: &str) {
    let agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .new_agent();
    if agent
        .delete(format!(
            "{}/installation/token",
            c.api_base.trim_end_matches('/')
        ))
        .header("Authorization", &format!("Bearer {token}"))
        .header("User-Agent", "VegetableOS-publisher")
        .call()
        .is_err()
    {
        eprintln!("publisher: token revocation failed");
    }
}
fn remote_head(c: &Config, reference: &str, token: &str) -> Result<String, String> {
    let line = text_git(
        &c.staging,
        &["ls-remote", "--refs", &c.remote, reference],
        Some(token),
    )?;
    if line.is_empty() {
        return Ok(ZERO.into());
    }
    let (sha, name) = line.split_once('\t').ok_or("invalid remote head")?;
    if !self::sha(sha) || name != reference {
        return Err("ambiguous remote head".into());
    }
    Ok(sha.into())
}
/// Native Git wire protocol over a host-only Unix socket; no shell or guest path.
pub fn receive(
    c: &Config,
    ledger: &mut Ledger,
    stream: std::os::unix::net::UnixStream,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(60)))
        .map_err(|e| e.to_string())?;
    let input: std::os::fd::OwnedFd = stream.try_clone().map_err(|e| e.to_string())?.into();
    let output: std::os::fd::OwnedFd = stream.into();
    let _repo_lock = receive_lock(c)?;
    let home = tempfile::tempdir().map_err(|_| "receive home")?;
    let mut receive = command();
    receive
        .env("HOME", home.path())
        .env("VEG_PUBLISH_REF", format!("refs/heads/agent/{}", c.task))
        .args([
            "-c",
            &format!("core.hooksPath={}", c.receive_hooks.display()),
            "-c",
            "receive.hideRefs=refs",
            "-c",
            &format!("receive.hideRefs=!refs/heads/agent/{}", c.task),
        ])
        .args([
            "-c",
            "receive.fsckObjects=true",
            "-c",
            "receive.autogc=false",
            "-c",
            "receive.maxInputSize=268435456",
            "receive-pack",
        ])
        .arg(&c.staging)
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(output))
        .stderr(Stdio::null());
    let status = receive_until(
        spawn_receive(&mut receive)?,
        Instant::now() + Duration::from_secs(c.receive_deadline_secs),
    )?;
    let _ledger_lock = lock(c)?;
    ledger.append(
        &c.node,
        "publisher",
        Trust::Trusted,
        Payload::Decision {
            task: c.task.clone(),
            outcome: if status.success() {
                DecisionOutcome::Allow
            } else {
                DecisionOutcome::Deny
            },
            rule: if status.success() {
                RuleCode::WithinPolicy
            } else {
                RuleCode::InvalidRequest
            },
            detail: Some("staging_receive".into()),
            reservation: None,
            request: format!(
                "staging-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| "clock error")?
                    .as_nanos()
            ),
            operation_digest: None,
        },
        None,
    )?;
    if !status.success() {
        return Err("staging receive failed".into());
    }
    Ok(())
}

/// Require a live, host-observed pending operation with this exact digest.
pub fn require_pending(c: &Config, l: &Ledger, b: &Binding) -> Result<(), String> {
    if b.repo != c.repo || b.payload_digest != b.digest(c) {
        return Err("binding mismatch".into());
    }
    let time = now()?;
    if l.records_for_actor("publisher")?.iter().any(|r| {
        r.node == c.node
            && r.trust == Trust::Trusted
            && matches!(&r.data,
        Payload::Approval { task, operation: OperationKind::Publish, operation_digest,
            state: ApprovalState::Pending, expires_utc } if task == &c.task &&
            operation_digest == &b.digest(c) && *expires_utc > time)
    }) {
        Ok(())
    } else {
        Err("no live pending publish".into())
    }
}

fn pending(c: &Config, l: &mut Ledger, b: &Binding) -> Result<(), String> {
    l.append(
        &c.node,
        "publisher",
        Trust::Trusted,
        Payload::Approval {
            task: c.task.clone(),
            operation: OperationKind::Publish,
            expires_utc: now()? + 600,
            operation_digest: b.digest(c),
            state: ApprovalState::Pending,
        },
        None,
    )?;
    Ok(())
}

/// A single workspace listener: errors never tear down the serving loop.
pub fn serve(c: &Config, ledger: &mut Ledger, listener: &std::os::unix::net::UnixListener) -> ! {
    let mut window = Instant::now();
    let mut rows = 0;
    loop {
        if let Ok((stream, _)) = listener.accept() {
            if window.elapsed() >= Duration::from_secs(60) {
                window = Instant::now();
                rows = 0;
            }
            if rows >= 60 {
                drop(stream);
                continue;
            }
            rows += 1;
            if receive(c, ledger, stream).is_err() {
                eprintln!("publisher: staging receive failed");
            }
        } else {
            eprintln!("publisher: accept failed");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
/// Exact production destinations; no guest controls either URL.
pub fn production_destination(c: &Config) -> Result<(), String> {
    if c.remote != format!("https://github.com/{}.git", c.repo)
        || c.api_base != "https://api.github.com"
    {
        return Err("production requires pinned GitHub HTTPS destination".into());
    }
    Ok(())
}

/// systemd's portable user-name limit is 31 bytes; the prefix uses 14.
pub fn receiver_workspace(workspace: &str) -> Result<(), String> {
    if workspace.len() > 17 || !veg_common::validation::valid_team(workspace) {
        return Err(
            "receiver workspace must be 1-17 lowercase letters, digits or interior hyphens".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receive_deadline_reaps_group_before_unlock() {
        use rustix::process::{Pid, test_kill_process_group};
        use std::io::{BufRead, BufReader};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("publisher.lock");
        let held = lock_path(&path).unwrap();
        let inherited = held.0.try_clone().unwrap();
        let probe = fs::File::open(&path).unwrap();
        let mut command = Command::new("sh");
        // The shell waits for a helper which has itself forked. Readiness proves
        // both generations exist before we trigger the deadline, without sleeps.
        command
            .args(["-c", "sh -c 'sleep 600 & echo ready; wait' & wait"])
            .stdout(Stdio::piped());
        let mut child = spawn_receive(&mut command).unwrap();
        let group = Pid::from_raw(child.id().cast_signed()).unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready, "ready\n");
        assert!(matches!(
            probe.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        assert!(!receive_until(child, Instant::now()).unwrap().success());
        assert_eq!(test_kill_process_group(group), Err(rustix::io::Errno::SRCH));
        // Even after cleanup the repository remains locked until its guard drops.
        assert!(matches!(
            probe.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(held);
        assert!(probe.try_lock().is_ok());
        drop(inherited);
    }

    #[test]
    fn receive_early_exit_reaps_helper_before_return() {
        use rustix::process::{
            Pid, WaitId, WaitIdOptions, WaitOptions, test_kill_process_group, waitid, waitpid,
        };
        use std::io::{BufRead, BufReader};
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 600 & echo $!; exit 7"])
            .stdout(Stdio::piped());
        let mut child = spawn_receive(&mut command).unwrap();
        let group = Pid::from_raw(child.id().cast_signed()).unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        let helper = Pid::from_raw(ready.trim().parse().unwrap()).unwrap();
        // Block until the leader exits but leave it waitable for receive_until.
        waitid(
            WaitId::Pid(group),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        )
        .unwrap();
        assert_eq!(
            receive_until(child, Instant::now() + Duration::from_secs(5))
                .unwrap()
                .code(),
            Some(7)
        );
        // ECHILD proves the adopted helper was reaped, rather than left a zombie.
        assert!(matches!(
            waitpid(Some(helper), WaitOptions::NOHANG),
            Err(rustix::io::Errno::CHILD)
        ));
        assert_eq!(test_kill_process_group(group), Err(rustix::io::Errno::SRCH));
    }

    #[test]
    fn import_opens_are_cloexec() {
        let temp = tempfile::tempdir().unwrap();
        let stage = temp.path().join("stage.git");
        fs::create_dir(&stage).unwrap();
        assert!(
            Command::new("git")
                .args(["init", "--bare"])
                .arg(&stage)
                .output()
                .unwrap()
                .status
                .success()
        );
        // Exercise stage, objects, fanout directory and object-file opens. The
        // invalid loose object makes fetch fail only after all CLOEXEC checks.
        let objects = stage.join("objects/aa");
        fs::create_dir(&objects).unwrap();
        fs::write(objects.join("a".repeat(38)), b"invalid object").unwrap();
        let c: Config = serde_json::from_value(json!({
            "node": "node", "task": "task", "workspace": "workspace", "repo": "repo",
            "default_branch": "master", "staging": stage,
            "publish_repo": temp.path().join("publish.git"), "receive_hooks": "unused",
            "ledger": "unused", "remote": "unused", "api_base": "unused",
            "app_id": 1, "installation_id": 1, "key": "unused"
        }))
        .unwrap();
        assert_eq!(
            import_before(&c, &"a".repeat(40), Instant::now() + IMPORT_TIMEOUT).unwrap_err(),
            "git operation failed"
        );
    }

    #[test]
    fn locks_release_while_inherited_description_remains_open() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("receive.lock");
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let ledger_path = temp.path().join("publisher.lock");
        for (path, held) in [
            (
                &path,
                checked_receive_lock(temp.path(), Instant::now() + LOCK_TIMEOUT).unwrap(),
            ),
            (&ledger_path, lock_path(&ledger_path).unwrap()),
        ] {
            assert!(
                rustix::io::fcntl_getfd(&held.0)
                    .unwrap()
                    .contains(rustix::io::FdFlags::CLOEXEC)
            );
            // dup and fork retain the same open file description. Keep it alive
            // deterministically, instead of racing another thread's fork/exec.
            let inherited = held.0.try_clone().unwrap();
            let probe = fs::File::open(path).unwrap();
            assert!(matches!(
                probe.try_lock(),
                Err(fs::TryLockError::WouldBlock)
            ));
            drop(held);
            assert!(probe.try_lock().is_ok());
            drop(inherited);
        }
    }
    #[test]
    fn lock_and_copy_are_bounded() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("receive.lock");
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let held = checked_receive_lock(temp.path(), Instant::now() + LOCK_TIMEOUT).unwrap();
        let start = Instant::now();
        assert_eq!(
            checked_receive_lock(temp.path(), start + Duration::from_millis(50)).unwrap_err(),
            "receive lock deadline exceeded"
        );
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(held);
        assert!(checked_receive_lock(temp.path(), Instant::now() + LOCK_TIMEOUT).is_ok());
        let mut out = Vec::new();
        let mut budget = FILE_COST;
        let mut count = 2;
        let deadline = Instant::now() + IMPORT_TIMEOUT;
        copy_object(&[][..], &mut out, deadline, &mut budget, &mut count).unwrap();
        assert_eq!(budget, 0);
        assert_eq!(
            copy_object(&[][..], &mut out, deadline, &mut budget, &mut count).unwrap_err(),
            "snapshot size limit"
        );
        count = 0;
        assert_eq!(
            copy_object(&[][..], &mut out, deadline, &mut budget, &mut count).unwrap_err(),
            "snapshot file limit"
        );
        count = 1;
        budget = SNAPSHOT_CAP;
        assert_eq!(
            copy_object(&[1][..], &mut out, Instant::now(), &mut budget, &mut count).unwrap_err(),
            "import deadline exceeded"
        );
        count = 1;
        budget = FILE_COST;
        assert!(
            copy_object(
                &vec![0; usize::try_from(FILE_COST).unwrap() + 1][..],
                &mut out,
                deadline,
                &mut budget,
                &mut count
            )
            .is_err()
        );
    }
    #[test]
    fn children_have_deadlines_output_caps_and_inspection_limits() {
        let mut sleeper = Command::new("sh");
        sleeper.args(["-c", "sleep 10"]);
        let start = Instant::now();
        assert_eq!(
            bounded_git(sleeper, Duration::from_millis(100)).unwrap_err(),
            "git deadline exceeded"
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        let flood = Command::new("yes");
        assert_eq!(
            bounded_git(flood, Duration::from_secs(2)).unwrap_err(),
            "git output limit"
        );
        let args: Vec<_> = command()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for setting in [
            "core.bigFileThreshold=1m",
            "transfer.fsckObjects=true",
            "fetch.fsckObjects=true",
            "gc.auto=0",
            "maintenance.auto=false",
        ] {
            assert!(args.iter().any(|a| a == setting));
        }
        assert!(PUSH_TIMEOUT > Duration::from_secs(30));
        assert!(command().get_envs().any(|(k,v)| k == "GIT_NO_REPLACE_OBJECTS" && v == Some(std::ffi::OsStr::new("1"))));
    }
}
