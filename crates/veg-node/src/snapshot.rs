//! Paired local-disk snapshots. All callers hold workspace.lock.

use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Clean,
    Crash,
    Tenant,
    Change,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    name: String,
    kind: Kind,
    created: u64,
    #[serde(default)]
    template: Option<String>,
    #[serde(default)]
    guest_image: Option<Value>,
}
impl Snapshot {
    pub(crate) fn parse(name: &str) -> Result<Self, String> {
        let parts: Vec<_> = name.split('-').collect();
        if parts.len() != 3 {
            return Err("invalid snapshot name".into());
        }
        let kind = match parts[0] {
            "clean" => Kind::Clean,
            "crash" => Kind::Crash,
            "tenant" => Kind::Tenant,
            "change" => Kind::Change,
            _ => return Err("invalid snapshot kind".into()),
        };
        let number = |s: &str| -> Result<u64, String> {
            let n = s.parse::<u64>().map_err(|_| "invalid snapshot timestamp")?;
            if n.to_string() != s {
                return Err("noncanonical snapshot timestamp".into());
            }
            Ok(n)
        };
        let created = number(parts[1])?;
        if number(parts[2])? >= 1_000_000_000 {
            return Err("invalid snapshot nonce".into());
        }
        Ok(Self {
            name: name.into(),
            kind,
            created,
            template: Some(ws::TEMPLATE.into()),
            guest_image: None,
        })
    }
    fn for_instance(name: &str, instance: &Value) -> Result<Self, String> {
        let mut snapshot = Self::parse(name)?;
        snapshot.template = Some(
            instance["expanded_config"]["user.vegetableos.template"]
                .as_str()
                .ok_or("missing snapshot template version")?
                .to_owned(),
        );
        Ok(snapshot)
    }
    fn order(&self) -> (u64, u32) {
        (
            self.created,
            self.name
                .rsplit('-')
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
        )
    }
    fn expires(&self) -> u64 {
        self.created.saturating_add(match self.kind {
            Kind::Clean => 7 * 86400,
            Kind::Crash | Kind::Tenant | Kind::Change => 86400,
        })
    }
}

const CAP: usize = 64;
fn prunable(rows: &[Snapshot], now: u64, limit: usize, protected: &[&str]) -> Vec<String> {
    let newest = rows
        .iter()
        .filter(|s| s.kind == Kind::Clean)
        .max_by_key(|s| s.order())
        .map(|s| s.name.as_str());
    let mut sorted: Vec<_> = rows
        .iter()
        .filter(|s| matches!(s.kind, Kind::Clean | Kind::Crash))
        .collect();
    sorted.sort_by_key(|s| s.order());
    let protected =
        |s: &Snapshot| newest == Some(s.name.as_str()) || protected.contains(&s.name.as_str());
    let mut selected: Vec<String> = sorted
        .iter()
        .filter(|s| !protected(s) && now >= s.created && now >= s.expires())
        .map(|s| s.name.clone())
        .collect();
    let mut left = sorted.len() - selected.len();
    for s in sorted {
        if left <= limit {
            break;
        }
        if !protected(s) && !selected.contains(&s.name) {
            selected.push(s.name.clone());
            left -= 1;
        }
    }
    selected
}

fn with_pre_snapshot<T>(
    pre: impl FnOnce() -> Result<T, String>,
    restore: impl FnOnce(&T) -> Result<(), String>,
) -> Result<(), String> {
    let pre = pre().map_err(|e| format!("pre-snapshot failed; restore aborted: {e}"))?;
    restore(&pre)
}

fn crash_if_admitted(
    admission: Result<(), String>,
    capture: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    match admission {
        Ok(()) => capture(),
        Err(e) => {
            eprintln!("SNAPSHOT-SKIP: pool admission: {e}");
            Ok(())
        }
    }
}

use crate::{incus, workspace as ws};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
const ROOT: &str = "/var/lib/vegetableos/snapshots";
const CAPTURE_FREEZE: &str = "frozen-by-capture";
use veg_common::RESTORE_SCOPE;

// A thread-local journal root lets unit tests exercise the real entry guards.
#[cfg(test)]
thread_local! {
    pub(crate) static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
fn root() -> PathBuf {
    #[cfg(test)]
    if let Some(root) = TEST_ROOT.with(|r| r.borrow().clone()) {
        return root;
    }
    PathBuf::from(ROOT)
}
fn safe_path(path: &Path) -> Result<(), String> {
    #[cfg(test)]
    if TEST_ROOT.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|root| path.starts_with(root))
    }) {
        return Ok(());
    }
    crate::init::safe_path(path)
}
fn unknown_mutation() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    snapshot: Snapshot,
    // Pending is durable before the first Incus mutation. On interruption fail
    // closed; never advertise half a pair or silently accumulate orphan disks.
    ready: bool,
    // Fsync BEFORE the first snapshot POST (or deletion). Older records fail closed.
    #[serde(default = "unknown_mutation")]
    mutation_started: bool,
}
pub(crate) fn directory(project: &str) -> Result<PathBuf, String> {
    let dir = root().join(project);
    safe_path(&dir)?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|e| e.to_string())?;
    Ok(dir)
}
fn project_of(dir: &Path) -> Result<&str, String> {
    dir.file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid journal directory".into())
}
pub(crate) fn durable(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = dir.join(name);
    let tmp = dir.join(".pending");
    safe_path(&path)?;
    safe_path(&tmp)?;
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        // A power cut can leave one behind. What it announced never began.
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())?;
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
// This host record is outside both guest rollback and upgrade authorization.
// Only workspace deletion removes it; repeated upgrades never replace it.
pub(crate) fn require_no_guest_image(project: &str) -> Result<(), String> {
    let path = directory(project)?.join("guest-image.json");
    safe_path(&path)?;
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("stale guest-image record; inspect before creating workspace".into());
    }
    Ok(())
}
pub(crate) fn guest_image(project: &str, instance: &Value) -> Result<Value, String> {
    guest_image_with_persistence(project, instance, true)
}
fn guest_image_with_persistence(
    project: &str,
    instance: &Value,
    persist: bool,
) -> Result<Value, String> {
    let dir = root().join(project);
    safe_path(&dir)?;
    let path = dir.join("guest-image.json");
    safe_path(&path)?;
    match fs::read(&path) {
        Ok(bytes) => {
            let image: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            if let Some(fingerprint) = instance["expanded_config"]["volatile.base_image"].as_str()
                && image["fingerprint"].as_str() != Some(fingerprint)
            {
                return Err("stale guest-image record; inspect".into());
            }
            Ok(image)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let config = &instance["expanded_config"];
            let version = config["image.version"]
                .as_str()
                .filter(|v| !v.is_empty())
                .ok_or("missing guest image.version; inspect original image before upgrading")?;
            let fingerprint = config["volatile.base_image"]
                .as_str()
                .filter(|f| f.len() == 64 && f.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or("missing or invalid guest image fingerprint")?;
            let image = json!({"version":version,"fingerprint":fingerprint});
            if persist {
                durable(
                    &directory(project)?,
                    "guest-image.json",
                    &serde_json::to_vec(&image).map_err(|e| e.to_string())?,
                )?;
            }
            Ok(image)
        }
        Err(e) => Err(e.to_string()),
    }
}
fn versions(image: &Value, template: &str) -> String {
    format!(
        "guest image {}, config {}",
        image["version"].as_str().unwrap_or("unknown"),
        template.trim_start_matches("ubuntu-26.04-")
    )
}
pub(crate) fn image_status(project: &str, instance: &Value) -> Result<String, String> {
    Ok(versions(
        &guest_image(project, instance)?,
        instance["expanded_config"]["user.vegetableos.template"]
            .as_str()
            .unwrap_or("unknown"),
    ))
}

fn remove(dir: &Path, name: &str) -> Result<(), String> {
    fs::remove_file(dir.join(name)).map_err(|e| e.to_string())?;
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
fn rows(project: &str) -> Result<Vec<Snapshot>, String> {
    let dir = root().join(project);
    safe_path(&dir)?;
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut rows = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "invalid journal filename")?;
        if matches!(
            name.as_str(),
            ".pending" // See durable().
                | "restore.json"
                | "broker-refresh-required"
                | "template-upgrade.json"
                | "guest-image.json"
                | "broker-tokens.json"
                | "delivered-binding.json"
                | "claude-install.json"
                | "grok-install.json"
                | "antigravity-install.json"
                | "muse-install.json"
                | "opencode-install.json"
                | "codex-install.json"
                | "agy-install.json"
                | "pi-install.json"
                | CAPTURE_FREEZE
        ) {
            continue;
        }
        safe_path(&entry.path())?;
        let stem = name
            .strip_suffix(".json")
            .ok_or("incomplete snapshot journal; inspect before continuing")?;
        let parsed = Snapshot::parse(stem)?;
        let r: Record = serde_json::from_slice(&fs::read(entry.path()).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if !r.ready
            || r.snapshot.name != parsed.name
            || r.snapshot.kind != parsed.kind
            || r.snapshot.created != parsed.created
        {
            return Err(format!(
                "incomplete snapshot pair {stem}; inspect Incus and node journal before continuing"
            ));
        }
        rows.push(r.snapshot);
    }
    rows.sort_by_key(Snapshot::order);
    Ok(rows)
}
fn save(project: &str, s: &Snapshot, ready: bool, mutation_started: bool) -> Result<(), String> {
    durable(
        &directory(project)?,
        &format!("{}.json", s.name),
        &serde_json::to_vec(&Record {
            snapshot: s.clone(),
            ready,
            mutation_started,
        })
        .map_err(|e| e.to_string())?,
    )
}
fn clock() -> Result<u64, String> {
    // No environment/config override is compiled into the shipped release.
    #[cfg(debug_assertions)]
    {
        let path = Path::new("/run/vegetableos/snapshot-test-clock");
        if path.exists() {
            safe_path(path)?;
            if fs::read_to_string("/sys/class/dmi/id/sys_vendor")
                .map_err(|e| e.to_string())?
                .trim()
                != "QEMU"
            {
                return Err("test clock requires a debug binary inside QEMU".into());
            }
            return fs::read_to_string(path)
                .map_err(|e| e.to_string())?
                .trim()
                .parse()
                .map_err(|_| "invalid test clock".into());
        }
    }
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs())
}
fn paths(project: &str, name: &str) -> [String; 2] {
    [
        format!("{}/snapshots/{name}", ws::instance_path(project)),
        format!("{}/snapshots/{name}", ws::volume_path(project)),
    ]
}
fn verify_pair(project: &str, name: &str) -> Result<(), String> {
    for p in paths(project, name) {
        incus::api("GET", &p, None, false)?;
    }
    Ok(())
}
fn prune(project: &str, limit: usize, protected: &[&str]) -> Result<(), String> {
    prune_class(project, limit, protected, Kind::Crash)
}
fn tenant_prunable(rows: &[Snapshot], now: u64, limit: usize) -> Vec<String> {
    scoped_prunable(rows, now, limit, Kind::Tenant)
}
fn scoped_prunable(rows: &[Snapshot], now: u64, limit: usize, kind: Kind) -> Vec<String> {
    let mut rows: Vec<_> = rows.iter().filter(|s| s.kind == kind).collect();
    rows.sort_by_key(|s| s.order());
    rows.iter()
        .enumerate()
        .filter(|(i, s)| {
            *i < rows.len().saturating_sub(limit) || (now >= s.created && now >= s.expires())
        })
        .map(|(_, s)| s)
        .map(|s| s.name.clone())
        .collect()
}
fn tenant_budget(rows: &[Snapshot], now: u64, interval: u64) -> Result<(), String> {
    scoped_budget(rows, now, interval, Kind::Tenant)
}
pub(crate) fn scoped_budget(
    rows: &[Snapshot],
    now: u64,
    interval: u64,
    kind: Kind,
) -> Result<(), String> {
    if rows
        .iter()
        .any(|s| s.kind == kind && now < s.created.saturating_add(interval))
    {
        return Err(format!(
            "{} checkpoint rate limit",
            if kind == Kind::Change {
                "change"
            } else {
                "tenant"
            }
        ));
    }
    Ok(())
}
fn prune_class(project: &str, limit: usize, protected: &[&str], kind: Kind) -> Result<(), String> {
    allow_start(project)?; // An interrupted restore pins every pair for recovery.
    let all = rows(project)?;
    for name in if kind == Kind::Tenant {
        tenant_prunable(&all, clock()?, limit)
    } else if kind == Kind::Change {
        scoped_prunable(&all, clock()?, limit, kind)
    } else {
        prunable(&all, clock()?, limit, protected)
    } {
        let s = all
            .iter()
            .find(|s| s.name == name)
            .ok_or("snapshot row missing")?;
        // A failed deletion leaves a non-ready record and blocks more captures.
        save(project, s, false, true)?;
        for p in paths(project, &name) {
            incus::api("DELETE", &p, None, false)?;
        }
        remove(&directory(project)?, &format!("{name}.json"))?;
        println!("SNAPSHOT-PRUNED: {project} {name}");
    }
    if rows(project)?
        .iter()
        .filter(|s| {
            if matches!(kind, Kind::Tenant | Kind::Change) {
                s.kind == kind
            } else {
                matches!(s.kind, Kind::Clean | Kind::Crash)
            }
        })
        .count()
        > limit
    {
        return Err("snapshot count cap is pinned; refusing capture".into());
    }
    Ok(())
}
pub(crate) fn begin_template_refresh(
    dir: &Path,
    template: &veg_common::release::WorkspaceTemplate,
) -> Result<(), String> {
    durable(
        dir,
        "template-refresh.json",
        &serde_json::to_vec(template).map_err(|e| e.to_string())?,
    )
}
pub(crate) fn finish_template_refresh(
    dir: &Path,
    template: &veg_common::release::WorkspaceTemplate,
) -> Result<(), String> {
    durable(
        dir,
        "guest-image.json",
        &serde_json::to_vec(&json!({
            "version":template.version.trim_start_matches("ubuntu-26.04-"),
            "fingerprint":template.digest.trim_start_matches("sha256:")
        }))
        .map_err(|e| e.to_string())?,
    )?;
    remove(dir, "template-refresh.json")
}
pub(crate) fn allow_recovery_barriers(project: &str) -> Result<(), String> {
    let refresh = root().join(project).join("template-refresh.json");
    safe_path(&refresh)?;
    if refresh.exists() {
        return Err("template refresh recovery required; keep workspace stopped and inspect checkpoint and root image".into());
    }
    let path = root().join(project).join("restore.json");
    safe_path(&path)?;
    if path.exists() {
        return Err(
            "restore recovery required; VM must stay stopped; inspect restore.json and both disks"
                .into(),
        );
    }
    Ok(())
}

pub(crate) fn allow_start(project: &str) -> Result<(), String> {
    allow_recovery_barriers(project)?;
    rows(project)?; // Pending captures/deletions also block start and mutations.
    let marker = root().join(project).join(CAPTURE_FREEZE);
    safe_path(&marker)?;
    if marker.exists() {
        return Err("capture freeze recovery required; run snapshot tick before continuing".into());
    }
    Ok(())
}

pub(crate) fn capture_owned(project: &str) -> bool {
    root().join(project).join(CAPTURE_FREEZE).exists()
}
/// Under workspace.lock, validate capture recovery but never resume before passkey consumption.
pub(crate) fn recover_for_thaw(project: &str) -> Result<(), String> {
    if capture_owned(project) {
        return recover_pending(&directory(project)?, true, || Ok(()));
    }
    recover_stopped(project) // The timer cannot repair it while the machine is frozen.
}

// Only a durable capture owner marker authorises tick to resume a frozen VM.
// An operator pause (or future panic freeze) outside a capture's freeze window is never
// undone by this timer; panic must take the workspace lock to stay outside that window.
fn recover_pending(
    dir: &Path,
    frozen: bool,
    mut unfreeze: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    if dir.join("restore.json").exists() {
        return Err("SNAPSHOT-FROZEN: journal or restore recovery required".into());
    }
    let marker = dir.join(CAPTURE_FREEZE);
    safe_path(&marker)?;
    let owner = if marker.exists() {
        let name = fs::read_to_string(&marker).map_err(|e| e.to_string())?;
        let snapshot = Snapshot::parse(&name)?;
        if !matches!(snapshot.kind, Kind::Crash | Kind::Tenant | Kind::Change) {
            return Err("invalid capture freeze marker".into());
        }
        Some(name)
    } else {
        None
    };
    if frozen && owner.is_none() {
        return Err("SNAPSHOT-FROZEN-UNOWNED: no capture freeze marker; operator or panic freeze left untouched".into());
    }
    let pending: Vec<_> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|e| {
            e.file_name().to_string_lossy().starts_with("crash-")
                || e.file_name().to_string_lossy().starts_with("clean-")
                || e.file_name().to_string_lossy().starts_with("tenant-")
                || e.file_name().to_string_lossy().starts_with("change-")
        })
        .map(|e| {
            safe_path(&e.path())?;
            let record: Record =
                serde_json::from_slice(&fs::read(e.path()).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if e.file_name().to_str() != Some(&format!("{}.json", record.snapshot.name))
                || !matches!(
                    record.snapshot.kind,
                    Kind::Crash | Kind::Clean | Kind::Tenant | Kind::Change
                )
            {
                return Err("invalid crash journal record".into());
            }
            Ok((e.file_name(), record))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let pending: Vec<_> = pending.into_iter().filter(|(_, r)| !r.ready).collect();
    if pending.is_empty() {
        if let Some(owner) = owner {
            // Check clean records and unexpected files too, before resuming.
            if !rows(project_of(dir)?)?.iter().any(|s| s.name == owner) {
                return Err("SNAPSHOT-FROZEN: capture freeze marker has no complete pair".into());
            }
            if frozen {
                unfreeze().map_err(|e| format!("SNAPSHOT-FROZEN: resume failed: {e}"))?;
            }
            remove(dir, CAPTURE_FREEZE)?;
            println!("SNAPSHOT-RECOVERED: {}; no pending capture", dir.display());
        }
        return Ok(());
    }
    if pending.len() != 1 {
        return Err(if frozen {
            "SNAPSHOT-FROZEN: unexpected journal; inspect both namespaces"
        } else {
            "SNAPSHOT-STUCK: unexpected journal; inspect both namespaces"
        }
        .into());
    }
    if frozen {
        if owner.as_deref() != Some(pending[0].1.snapshot.name.as_str()) {
            return Err(
                "SNAPSHOT-FROZEN: capture freeze marker does not match pending capture".into(),
            );
        }
        unfreeze().map_err(|e| format!("SNAPSHOT-FROZEN: resume failed: {e}"))?;
    }
    if let Some(owner) = owner {
        if owner != pending[0].1.snapshot.name {
            return Err(
                "SNAPSHOT-STUCK: capture freeze marker does not match pending capture".into(),
            );
        }
        remove(dir, CAPTURE_FREEZE)?;
    }
    if pending[0].1.mutation_started {
        // Neither taking nor pruning a snapshot changes the live disks, and this name was
        // unused before. So what there is of the pair can go.
        delete_pair(project_of(dir)?, &pending[0].1.snapshot.name)?;
    }
    remove(
        dir,
        pending[0].0.to_str().ok_or("invalid journal filename")?,
    )?;
    println!(
        "SNAPSHOT-RECOVERED: {}; unfinished snapshot removed",
        dir.display()
    );
    Ok(())
}
/// Under workspace.lock: an unfinished snapshot must not keep a workspace off or frozen.
pub(crate) fn recover_stopped(project: &str) -> Result<(), String> {
    let dir = directory(project)?;
    if dir.join("restore.json").exists() {
        return Ok(()); // allow_start() refuses; both recovery pairs stay.
    }
    recover_pending(&dir, false, || Err("not frozen".into()))
}
fn freeze_for_capture(
    dir: &Path,
    name: &str,
    freeze: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    // A failed/timeout response may still have frozen the VM. Retain ownership
    // and the pre-mutation record for tick to inspect even on request failure.
    durable(dir, CAPTURE_FREEZE, name.as_bytes())?;
    freeze()
}
/// Read-only admission under workspace.lock, before any approval consumption or capture.
pub(crate) fn change_admit(project: &str, free: bool) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("change-admit", serde_json::json!(free)) {
        return result.map(|_| ());
    }
    crate::panic::allow_operations()?;
    allow_start(project)?;
    let instance = ws::checked_instance(project)?;
    if instance["status_code"] != 103 {
        return Err("change checkpoint requires running VM".into());
    }
    guest_image_with_persistence(project, &instance, false)?;
    if free {
        let interval = std::env::var("VEG_TENANT_CHECKPOINT_INTERVAL_SECONDS")
            .map_or(Ok(600), |s| {
                s.parse::<u64>().map_err(|_| "invalid checkpoint interval")
            })?;
        if interval == 0 {
            return Err("checkpoint interval must be positive".into());
        }
        scoped_budget(&rows(project)?, clock()?, interval, Kind::Change)?;
    }
    crate::pool::snapshot_admit()
}
pub(crate) fn capture(
    project: &str,
    kind: Kind,
    protected: &[&str],
) -> Result<Option<Snapshot>, String> {
    capture_version(project, kind, protected, false)
}
pub(crate) fn capture_for_refresh(project: &str, kind: Kind) -> Result<Option<Snapshot>, String> {
    capture_version(project, kind, &[], true)
}
#[allow(clippy::too_many_lines)] // Keep panic admission, retention and paired capture in one auditable sequence.
fn capture_version(
    project: &str,
    kind: Kind,
    protected: &[&str],
    allow_upgrade: bool,
) -> Result<Option<Snapshot>, String> {
    // Tenant captures must refuse before pruning or freezing, including when only the
    // broker revocation or nft fence survived panic. The caller holds the workspace lock.
    if matches!(kind, Kind::Tenant | Kind::Change) {
        crate::panic::allow_operations()?;
    }
    // A crash capture freezes the VM, and resuming it needs the full (broker and nft) panic
    // check. Never freeze a VM this capture could not resume: skip it while that check fails.
    if kind == Kind::Crash
        && let Err(error) = crate::panic::allow_operations()
    {
        eprintln!(
            "SNAPSHOT-SKIPPED: {project}; panic state unverifiable ({error}); VM left running"
        );
        return Ok(None);
    }
    allow_start(project)?;
    let instance = if allow_upgrade {
        ws::checked_refresh_instance(project)?
    } else {
        ws::checked_instance(project)?
    };
    let expected = if kind == Kind::Clean { 102 } else { 103 };
    if instance["status_code"] != expected {
        return Err("clean capture requires stopped VM; crash capture requires running VM".into());
    }
    if matches!(kind, Kind::Tenant | Kind::Change) {
        if kind == Kind::Tenant {
            let interval = std::env::var("VEG_TENANT_CHECKPOINT_INTERVAL_SECONDS")
                .map_or(Ok(600), |s| {
                    s.parse::<u64>().map_err(|_| "invalid checkpoint interval")
                })?;
            if interval == 0 {
                return Err("checkpoint interval must be positive".into());
            }
            tenant_budget(&rows(project)?, clock()?, interval)?;
        }
        prune_class(project, 7, &[], kind)?;
    } else {
        prune(project, CAP - 1, protected)?;
    }
    if kind == Kind::Clean {
        crate::pool::snapshot_admit()?;
    } else {
        let mut admitted = false;
        crash_if_admitted(crate::pool::snapshot_admit(), || {
            admitted = true;
            Ok(())
        })?;
        if !admitted {
            return Ok(None);
        }
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let label = if kind == Kind::Clean {
        "clean"
    } else if kind == Kind::Change {
        "change"
    } else if kind == Kind::Tenant {
        "tenant"
    } else {
        "crash"
    };
    let mut s = Snapshot::for_instance(
        &format!("{label}-{}-{}", clock()?, stamp.subsec_nanos()),
        &instance,
    )?;
    s.guest_image = Some(guest_image(project, &instance)?);
    if directory(project)?
        .join(format!("{}.json", s.name))
        .exists()
    {
        return Err("snapshot name collision".into());
    }
    // Refuse collisions in either namespace before recording ownership.
    for p in paths(project, &s.name) {
        if incus::api("GET", &p, None, true)?.is_some() {
            return Err("snapshot already exists outside journal".into());
        }
    }
    save(project, &s, false, false)?;
    let started = Instant::now();
    if kind != Kind::Clean {
        freeze_for_capture(&directory(project)?, &s.name, || {
            ws::state(project, "freeze")
        })?;
    }
    let result = (|| {
        save(project, &s, false, true)?;
        // VM vCPUs are stopped for BOTH storage operations. Never capture RAM;
        // Incus's stateful snapshots cannot make the custom disk atomic.
        incus::api(
            "POST",
            &format!("{}/snapshots", ws::instance_path(project)),
            Some(&json!({"name":s.name,"stateful":false})),
            false,
        )?;
        incus::api(
            "POST",
            &format!("{}/snapshots", ws::volume_path(project)),
            Some(&json!({"name":s.name})),
            false,
        )?;
        verify_pair(project, &s.name)?;
        save(project, &s, true, true)
    })();
    // Always attempt resume even when either storage operation fails. If the process is
    // killed, the next tick or start removes what there is of the pair.
    if kind != Kind::Clean {
        let resumed = ws::state(project, "unfreeze");
        println!(
            "SNAPSHOT-PAUSE: {project} {:.3} ms (freeze request through resume completion)",
            started.elapsed().as_secs_f64() * 1000.0
        );
        resumed?;
        remove(&directory(project)?, CAPTURE_FREEZE)?;
    }
    result?;
    println!(
        "SNAPSHOT-CREATED: {project} {} kind={label} created={} expires={}",
        s.name,
        s.created,
        s.expires()
    );
    Ok(Some(s))
}
fn clean(project: &str, stop: bool) -> Result<(), String> {
    let instance = ws::checked_instance(project)?;
    let running = instance["status_code"] == 103;
    if running && !stop {
        return Err("VM is running; use --stop to stop, capture clean, and restart".into());
    }
    if running {
        ws::lifecycle("stop", project)?;
    }
    let result = capture(project, Kind::Clean, &[]);
    if running {
        ws::lifecycle("start", project)?;
    }
    result.map(|_| ())
}
fn restore(project: &str, name: &str) -> Result<(), String> {
    println!("{RESTORE_SCOPE}");
    Snapshot::parse(name)?;
    allow_start(project)?;
    let live = ws::checked_instance(project)?;
    let row = rows(project)?
        .into_iter()
        .find(|s| s.name == name)
        .ok_or("no complete snapshot pair with that name")?;
    verify_pair(project, name)?;
    // Validate saved policy BEFORE stopping or rolling back either disk. Incus
    // snapshot GETs have config/devices but no expanded fields or instance type.
    let target = incus::api("GET", &paths(project, name)[0], None, false)?
        .ok_or("target instance snapshot missing")?;
    let volume = incus::api("GET", &paths(project, name)[1], None, false)?
        .ok_or("target volume snapshot missing")?;
    let version = target["config"]["user.vegetableos.template"]
        .as_str()
        .ok_or("snapshot has no template version")?;
    if row.template.as_deref().is_some_and(|v| v != version) {
        return Err("snapshot journal and saved template version differ; refusing".into());
    }
    let migration = snapshot_needs_upgrade(&target, &live);
    if migration {
        let path = directory(project)?.join("template-upgrade.json");
        safe_path(&path)?;
        let authorization: Value = match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
            Err(e) => return Err(e.to_string()),
        };
        require_upgrade(&authorization, version, project)?;
        validate_upgrade_target(&target, &volume, project)?;
    } else {
        validate_target(&target, &volume, project)?;
    }
    crate::pool::snapshot_admit()?;
    // This is a temporary maintenance stop, not task termination. Preserve the
    // bindings so rotation can retain task identity, pause state and expiry.
    // The VM's /run tmpfs disappears; start later delivers the replacement.
    ws::maintenance_stop(project, &ws::checked_instance(project)?)?;
    with_pre_snapshot(
        || capture(project, Kind::Clean, &[name])?.ok_or("clean capture skipped".into()),
        |pre| {
            let dir = directory(project)?;
            with_restore_barrier(&dir, name, &pre.name, || {
                println!("PRE-RESTORE-SNAPSHOT: {}", pre.name);
                // Persist before rollback, outside the guest and snapshot pair.
                durable(
                &dir,
                "broker-refresh-required",
                b"revoke old workspace binding and issue new broker credentials before access\n",
            )?;
                incus::api(
                    "PUT",
                    &ws::instance_path(project),
                    Some(&json!({"restore":name,"stateful":false})),
                    false,
                )?;
                incus::api(
                    "PUT",
                    &ws::volume_path(project),
                    Some(&json!({"restore":name})),
                    false,
                )?;
                restore_config(project, migration)?;
                ws::checked_instance(project)?;
                refresh_broker(&dir, || {
                    crate::panic::broker_request(
                        &json!({"command":"reissue_workspace","workspace":project}),
                    )
                })?;
                println!(
                    "WORKSPACE-RESTORED: {project} {name}; VM left stopped; next workspace start delivers replacement task token"
                );
                Ok(())
            })
        },
    )
}
fn snapshot_needs_upgrade(target: &Value, live: &Value) -> bool {
    target["config"]["user.vegetableos.template"] != ws::TEMPLATE
        || target["devices"]["root"]["size"] != live["expanded_devices"]["root"]["size"]
}

fn restore_config(project: &str, migration: bool) -> Result<(), String> {
    if migration {
        let restored = ws::get_instance(project)?.ok_or("restored workspace missing")?;
        ws::apply_template(project, &restored)?;
    }
    Ok(())
}

// Remove and fsync before delivering to the host provisioner. Failure never prints tokens.
pub(crate) fn take_broker_tokens(dir: &Path) -> Result<Vec<u8>, String> {
    let bytes = fs::read(dir.join("broker-tokens.json")).map_err(|e| e.to_string())?;
    remove(dir, "broker-tokens.json")?;
    Ok(bytes)
}
fn refresh_broker(
    dir: &Path,
    reissue: impl FnOnce() -> Result<String, String>,
) -> Result<(), String> {
    let result = (|| {
        let tokens = reissue()?;
        let _: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&tokens).map_err(|e| e.to_string())?;
        durable(dir, "broker-tokens.json", tokens.as_bytes())?;
        remove(dir, "broker-refresh-required")
    })();
    result.map_err(|e: String| format!("broker token re-issue failed; workspace stays blocked and stopped; retain restore.json and broker-refresh-required: {e}"))
}
fn validate_target(instance: &Value, volume: &Value, project: &str) -> Result<(), String> {
    let instance = json!({"name":format!("ws-{project}"), "type":"virtual-machine",
        "profiles":instance["profiles"], "expanded_config":instance["config"],
        "expanded_devices":instance["devices"]});
    ws::validate_instance(&instance, project)?;
    let mut volume = volume.clone();
    // Incus returns the snapshot's name, not its parent volume's name.
    volume["name"] = json!(format!("ws-{project}"));
    volume["type"] = json!("custom");
    ws::validate_volume(&volume, project)
}

fn require_upgrade(authorization: &Value, version: &str, project: &str) -> Result<(), String> {
    if authorization["target"] != ws::TEMPLATE
        || !authorization["sources"]
            .as_array()
            .is_some_and(|a| a.contains(&json!(version)))
    {
        return Err(format!(
            "snapshot template {version} differs from current {}; run veg-node workspace upgrade {project} explicitly before restore",
            ws::TEMPLATE
        ));
    }
    Ok(())
}
pub(crate) fn require_reserved_upgrade(project: &str, version: &str) -> Result<(), String> {
    let path = directory(project)?.join("template-upgrade.json");
    safe_path(&path)?;
    let authorization: Value = serde_json::from_slice(
        &fs::read(path).map_err(|_| "old reservation requires an explicit workspace upgrade")?,
    )
    .map_err(|e| e.to_string())?;
    require_upgrade(&authorization, version, project)
}
fn validate_upgrade_target(instance: &Value, volume: &Value, project: &str) -> Result<(), String> {
    let candidate = json!({"name":format!("ws-{project}"), "type":"virtual-machine",
        "profiles":instance["profiles"], "expanded_config":instance["config"],
        "expanded_devices":instance["devices"]});
    let upgraded = ws::upgraded_instance(&candidate, project)?;
    validate_target(
        &json!({"profiles":upgraded["profiles"],
        "config":upgraded["expanded_config"], "devices":upgraded["expanded_devices"]}),
        volume,
        project,
    )
}
pub(crate) fn authorize_upgrade(project: &str, source: &str) -> Result<(), String> {
    authorize_upgrade_with(project, source, |path| {
        incus::api("GET", path, None, false)?.ok_or("snapshot missing during upgrade".into())
    })
}
fn authorize_upgrade_with(
    project: &str,
    source: &str,
    mut get: impl FnMut(&str) -> Result<Value, String>,
) -> Result<(), String> {
    let direction = ws::upgrade_direction(source)?;
    let mut sources = std::collections::BTreeSet::from([source.to_owned()]);
    // Retain previously checked policy sources across repeated compatibility
    // upgrades, including a rerun with no snapshots left in the journal.
    let previous = directory(project)?.join("template-upgrade.json");
    safe_path(&previous)?;
    match fs::read(previous) {
        Ok(bytes) => {
            let record: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            if record["target"] == source || record["target"] == ws::TEMPLATE {
                for version in record["sources"]
                    .as_array()
                    .ok_or("invalid upgrade sources")?
                {
                    let version = version.as_str().ok_or("invalid upgrade source")?;
                    ws::upgrade_direction(version)?;
                    sources.insert(version.to_owned());
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }

    for row in rows(project)? {
        let instance = get(&paths(project, &row.name)[0])?;
        let volume = get(&paths(project, &row.name)[1])?;
        validate_upgrade_target(&instance, &volume, project)?;
        let version = instance["config"]["user.vegetableos.template"]
            .as_str()
            .ok_or("missing snapshot template version")?;
        if row.template.as_deref().is_some_and(|v| v != version) {
            return Err("snapshot journal and saved template version differ; refusing".into());
        }
        sources.insert(version.to_owned());
    }
    // Re-check panic containment right before committing authorization in case
    // Frost arrived while iterating saved snapshots.
    crate::panic::allow_operations()?;
    durable(
        &directory(project)?,
        "template-upgrade.json",
        &serde_json::to_vec(&json!({"target":ws::TEMPLATE,"sources":sources,"live_source":source,"direction":direction}))
            .map_err(|e| e.to_string())?,
    )
}

fn with_restore_barrier(
    dir: &Path,
    target: &str,
    pre: &str,
    rollback: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    durable(
        dir,
        "restore.json",
        &serde_json::to_vec(&json!({"target":target,"pre_restore":pre}))
            .map_err(|e| e.to_string())?,
    )?;
    rollback()?;
    remove(dir, "restore.json")
}
#[cfg(test)]
thread_local! { pub(crate) static TICK_INSTANCE: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) }; }
fn tick_instances() -> Result<Value, String> {
    #[cfg(test)]
    if let Some(instance) = TICK_INSTANCE.with(|v| v.borrow().clone()) {
        return Ok(serde_json::json!([instance]));
    }
    incus::api("GET", "/instances?recursion=1", None, false)?.ok_or("missing instances".into())
}
fn tick_instance(project: &str) -> Result<Value, String> {
    #[cfg(test)]
    if let Some(instance) = TICK_INSTANCE.with(|v| v.borrow().clone()) {
        return Ok(instance);
    }
    ws::checked_refresh_instance(project)
}
fn is_workspace_instance(instance: &Value, project: &str) -> bool {
    instance["name"].as_str() == Some(format!("ws-{project}").as_str())
}
fn tick() -> Result<(), String> {
    let instances = tick_instances()?;
    let mut failed = false;
    for instance in instances.as_array().ok_or("invalid instance list")? {
        let Some(project) = instance["expanded_config"]["user.vegetableos.project"].as_str() else {
            continue;
        };
        // Fixed runtime names from changes_vm::instance are not workspaces.
        if instance["name"]
            .as_str()
            .is_some_and(|name| crate::changes_vm::RUNTIME_INSTANCES.contains(&name))
        {
            continue;
        }
        let result = (|| {
            if !is_workspace_instance(instance, project) {
                return Err(format!(
                    "unexpected project-tagged instance {}",
                    instance["name"].as_str().unwrap_or("(unnamed)")
                ));
            }
            ws::validate_name(project)?;
            let instance = tick_instance(project)?;
            if ws::validate_instance(&instance, project).is_err() {
                eprintln!(
                    "SNAPSHOT-STATUS: {project}: upgrade available; run veg-node workspace upgrade {project} explicitly"
                );
            }
            // Restore recovery always takes precedence over capture recovery.
            if !directory(project)?.join("restore.json").exists() {
                let frozen = instance["status_code"] == 110;
                recover_pending(&directory(project)?, frozen, || {
                    ws::state(project, "unfreeze")
                })
                .map_err(|e| {
                    if e.starts_with("SNAPSHOT-") {
                        e
                    } else {
                        format!(
                            "{}: {e}",
                            if frozen {
                                "SNAPSHOT-FROZEN"
                            } else {
                                "SNAPSHOT-STUCK"
                            }
                        )
                    }
                })?;
            }
            prune_class(project, 8, &[], Kind::Tenant)?;
            prune_class(project, 8, &[], Kind::Change)?;
            prune(project, CAP, &[])?;
            if instance["status_code"] == 103 {
                capture_version(project, Kind::Crash, &[], true)?;
            }
            Ok::<(), String>(())
        })();
        if let Err(e) = result {
            eprintln!("SNAPSHOT-TICK-ERROR: {project}: {e}");
            failed = true;
        }
    }
    if failed {
        Err("one or more workspace snapshot ticks failed".into())
    } else {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root())
            .map_err(|e| e.to_string())?;
        durable(
            &root(),
            "last-successful-tick",
            clock()?.to_string().as_bytes(),
        )
    }
}
/// Owner recovery listing: complete local snapshot pairs, newest first.
pub(crate) fn owner_list(project: &str) -> Result<Value, String> {
    ws::validate_name(project)?;
    let mut snapshots = rows(project)?;
    snapshots.sort_by_key(|s| std::cmp::Reverse(s.order()));
    Ok(
        json!({"scope":RESTORE_SCOPE,"snapshots":snapshots.iter().map(|s| json!({"name":s.name,"kind":s.kind,"created":s.created,"expires":s.expires()})).collect::<Vec<_>>()}),
    )
}
/// Prepare a passkey-bound restore of an existing pair; the Approvals flow applies it.
pub(crate) fn owner_prepare_restore(project: &str, name: &str) -> Result<Value, String> {
    ws::validate_name(project)?;
    Snapshot::parse(name)?;
    if !rows(project)?.iter().any(|s| s.name == name) {
        return Err("no complete snapshot pair with that name".into());
    }
    crate::approve::pending_restore(project, name)
}
pub(crate) fn accepts(args: &[String]) -> bool {
    matches!(args, [a] if a == "snapshot-tick")
        || matches!(args, [a,_] if a == "snapshot" || a == "snapshots" || a == "take-broker-tokens" || a == "checkpoint" || a == "tenant-checkpoint")
        || matches!(args, [a,_,flag] if a == "snapshot" && flag == "--stop")
        || matches!(args, [a,_,_,flag] if a == "restore" && (flag == "--break-glass" || flag == "--prepare"))
        || matches!(args, [a,_,_,flag,_] if a == "restore" && flag == "--approval")
}
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    match args[0].as_str() {
        "take-broker-tokens" => {
            if crate::init::effective_uid()? != "0" {
                return Err("token delivery requires root".into());
            }
            // workspace::run already holds the operation lock.
            let tokens = take_broker_tokens(&directory(&args[1])?)?;
            std::io::stdout()
                .lock()
                .write_all(&tokens)
                .map_err(|e| e.to_string())
        }
        "snapshot-tick" => tick(),
        "tenant-checkpoint" => capture(&args[1], Kind::Tenant, &[])?
            .ok_or_else(|| "checkpoint skipped: pool admission".into())
            .map(|_| ()),
        "checkpoint" => capture(&args[1], Kind::Crash, &[])?
            .ok_or_else(|| "checkpoint skipped: pool admission".into())
            .map(|_| ()),
        "snapshot" => clean(&args[1], args.len() == 3),
        "restore" => {
            if crate::init::effective_uid()? != "0" {
                return Err("restore requires local root".into());
            }
            if args[3] == "--prepare" {
                return crate::approve::prepare_restore(&args[1], &args[2]);
            }
            if args[3] == "--approval" {
                crate::approve::restore(&args[1], &args[2], &args[4])?;
            } else {
                crate::approve::break_glass(&args[1], &args[2])?;
            }
            restore(&args[1], &args[2])
        }
        "snapshots" => {
            let instance = ws::get_instance(&args[1])?.ok_or("workspace does not exist")?;
            println!("{}", image_status(&args[1], &instance)?);
            println!(
                "NAME KIND CREATED_UNIX EXPIRES_UNIX (newest clean retained even after expiry)"
            );
            for s in rows(&args[1])? {
                println!(
                    "{} {:?} {} {} {}",
                    s.name,
                    s.kind,
                    s.created,
                    s.expires(),
                    versions(
                        s.guest_image.as_ref().unwrap_or(&Value::Null),
                        s.template.as_deref().unwrap_or("unknown")
                    )
                );
            }
            Ok(())
        }
        _ => Err("invalid snapshot command".into()),
    }
}

fn delete_pair(project: &str, name: &str) -> Result<(), String> {
    for p in paths(project, name) {
        if incus::api("GET", &p, None, true)?.is_some() {
            incus::api("DELETE", &p, None, false)?;
        }
    }
    Ok(())
}
pub(crate) fn delete_all(project: &str) -> Result<(), String> {
    allow_start(project)?;
    for s in rows(project)? {
        delete_pair(project, &s.name)?;
        remove(&directory(project)?, &format!("{}.json", s.name))?;
    }
    Ok(())
}
pub(crate) fn forget(project: &str) -> Result<(), String> {
    let dir = directory(project)?;
    safe_path(&dir)?;
    fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

pub(crate) fn latest_tenant(project: &str) -> Result<Value, String> {
    let snapshot = rows(project)?
        .into_iter()
        .filter(|s| s.kind == Kind::Tenant)
        .max_by_key(Snapshot::order)
        .ok_or("checkpoint unavailable")?;
    Ok(json!({"snapshot":snapshot.name,"timestamp":snapshot.created}))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Journal(PathBuf);
    impl Journal {
        fn new() -> Self {
            let path = tempfile::tempdir().unwrap().keep();
            TEST_ROOT.with(|r| *r.borrow_mut() = Some(path.clone()));
            Self(path)
        }
    }
    impl Drop for Journal {
        fn drop(&mut self) {
            TEST_ROOT.with(|r| *r.borrow_mut() = None);
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    #[test]
    fn snapshot_tick_skips_only_known_runtime_vms_and_reports_strays() {
        let journal = Journal::new();
        for name in ["op-operator", "bot-rakazo", "stray-assistant"] {
            TICK_INSTANCE.with(|v| {
                *v.borrow_mut() = Some(json!({
                    "name":name,"status_code":103,
                    "expanded_config":{"user.vegetableos.project":"assistant"}
                }));
            });
            let before = fs::read(journal.0.join("last-successful-tick")).ok();
            let result = tick();
            TICK_INSTANCE.with(|v| *v.borrow_mut() = None);
            if name == "stray-assistant" {
                assert_eq!(
                    result.unwrap_err(),
                    "one or more workspace snapshot ticks failed"
                );
            } else {
                result.unwrap();
            }
            let after = fs::read(journal.0.join("last-successful-tick")).unwrap();
            if name == "stray-assistant" {
                assert_eq!(Some(after), before);
            } else {
                assert!(String::from_utf8(after).unwrap().parse::<u64>().unwrap() > 0);
            }
        }
    }
    #[test]
    fn stopped_snapshot_tick_accepts_recorded_older_template_and_refuses_drift_or_newer() {
        let _journal = Journal::new();
        for (version, drift, accepted) in [
            (ws::TEMPLATE, false, true),
            ("ubuntu-26.04-3.2.0", false, true),
            ("ubuntu-26.04-3.2.0", true, false),
            ("ubuntu-26.04-99.0.0", false, false),
        ] {
            let mut instance = ws::desired("alpha");
            instance["name"] = json!("ws-alpha");
            instance["status_code"] = json!(102);
            instance["expanded_config"]["user.vegetableos.template"] = json!(version);
            if drift {
                instance["expanded_config"]["security.secureboot"] = json!("true");
            }
            let listed = instance.clone();
            incus::TEST_API.with(|api| *api.borrow_mut() = Some(Box::new(move |method, path| {
                assert_eq!(method, "GET");
                Ok(Some(match path {
                    "/instances?recursion=1" => json!([listed]),
                    "/instances/ws-alpha" => instance.clone(),
                    _ => json!({"name":"ws-alpha", "type":"custom", "content_type":"block", "config":json!({"size":"64GiB", "user.vegetableos.project":"alpha"})}),
                }))
            })));
            let result = tick();
            incus::TEST_API.with(|api| *api.borrow_mut() = None);
            assert_eq!(
                result.is_ok(),
                accepted,
                "{version} drift={drift}: {result:?}"
            );
        }
    }
    #[test]
    fn fleet_update_refresh_journal_blocks_start_until_image_record_is_durable() {
        let dir = tempfile::tempdir().unwrap();
        TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let workspace = directory("alpha").unwrap();
        let template = veg_common::release::WorkspaceTemplate {
            version: ws::TEMPLATE.into(),
            digest: format!("sha256:{}", "a".repeat(64)),
        };
        begin_template_refresh(&workspace, &template).unwrap();
        assert!(
            allow_start("alpha")
                .unwrap_err()
                .contains("template refresh recovery")
        );
        finish_template_refresh(&workspace, &template).unwrap();
        assert!(!workspace.join("template-refresh.json").exists());
        let image: Value =
            serde_json::from_slice(&fs::read(workspace.join("guest-image.json")).unwrap()).unwrap();
        assert_eq!(image["fingerprint"], "a".repeat(64));
        TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn stale_guest_provenance_refuses_recreated_instance_and_fresh_create() {
        let _journal = Journal::new();
        require_no_guest_image("alpha").unwrap();
        let mut instance = ws::desired("alpha");
        instance["expanded_config"]["image.version"] = json!("3.1.0");
        instance["expanded_config"]["volatile.base_image"] = json!("a".repeat(64));
        let original = guest_image("alpha", &instance).unwrap();
        assert_eq!(
            require_no_guest_image("alpha").unwrap_err(),
            "stale guest-image record; inspect before creating workspace"
        );
        instance["expanded_config"]["volatile.base_image"] = json!("b".repeat(64));
        assert_eq!(
            guest_image("alpha", &instance).unwrap_err(),
            "stale guest-image record; inspect"
        );
        instance["expanded_config"]["volatile.base_image"] = json!("a".repeat(64));
        assert_eq!(guest_image("alpha", &instance).unwrap(), original);
    }
    #[test]
    fn refresh_checkpoint_keeps_old_config_for_upgrade_authorization() {
        let _journal = Journal::new();
        let mut instance = ws::desired("alpha");
        instance["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-3.2.0");
        let snapshot = Snapshot::for_instance("clean-1-0", &instance).unwrap();
        save("alpha", &snapshot, true, true).unwrap();
        assert_eq!(
            rows("alpha").unwrap()[0].template.as_deref(),
            Some("ubuntu-26.04-3.2.0")
        );
        authorize_upgrade_with("alpha", "ubuntu-26.04-3.2.0", |path| {
            if path.contains("/instances/") {
                Ok(json!({"profiles":[], "config":instance["expanded_config"], "devices":instance["expanded_devices"]}))
            } else {
                Ok(json!({"content_type":"block", "config":{"size":"64GiB", "user.vegetableos.project":"alpha"}}))
            }
        }).unwrap();
    }
    #[test]
    fn guest_provenance_survives_upgrade_and_is_shown_and_snapshotted() {
        let _journal = Journal::new();
        let mut instance = ws::desired("alpha");
        instance["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-3.1.0");
        instance["expanded_config"]["image.version"] = json!("3.1.0");
        instance["expanded_config"]["volatile.base_image"] = json!("a".repeat(64));
        let original = guest_image("alpha", &instance).unwrap();
        let upgraded = ws::upgraded_instance(&instance, "alpha").unwrap();
        assert_eq!(guest_image("alpha", &upgraded).unwrap(), original);
        assert_eq!(
            image_status("alpha", &upgraded).unwrap(),
            "guest image 3.1.0, config 3.7.0"
        );
        // A later upgrade must not overwrite the original host record.
        instance["expanded_config"]["image.version"] = json!("3.2.0");
        assert_eq!(guest_image("alpha", &instance).unwrap(), original);
        let mut snapshot = Snapshot::parse("clean-1-0").unwrap();
        snapshot.guest_image = Some(original.clone());
        save("alpha", &snapshot, true, true).unwrap();
        let row = rows("alpha").unwrap().pop().unwrap();
        assert_eq!(row.guest_image.unwrap(), original);
        assert_eq!(row.template.as_deref(), Some(ws::TEMPLATE));
        authorize_upgrade_with("alpha", "ubuntu-26.04-3.1.0", |_| {
            Err("no saved pair".into())
        })
        .unwrap_err();
        assert_eq!(guest_image("alpha", &upgraded).unwrap(), original);
    }
    #[test]
    fn stale_upgrade_target_with_matching_sources_is_refused() {
        let old = "ubuntu-26.04-3.1.0";
        assert!(require_upgrade(&json!({"target":old,"sources":[old]}), old, "alpha").is_err());
    }
    #[test]
    fn authorize_upgrade_refuses_journal_saved_mismatch() {
        let _journal = Journal::new();
        let mut snapshot = Snapshot::parse("clean-1-0").unwrap();
        snapshot.template = Some("ubuntu-26.04-3.0.0".into());
        save("alpha", &snapshot, true, true).unwrap();
        let desired = ws::desired("alpha");
        let instance = json!({"profiles":[],"config":desired["expanded_config"],"devices":desired["expanded_devices"]});
        let volume = json!({"content_type":"block","config":{"size":"4GiB","user.vegetableos.project":"alpha"}});
        let error = authorize_upgrade_with("alpha", ws::TEMPLATE, |path| {
            Ok(if path.starts_with("/instances/") {
                instance.clone()
            } else {
                volume.clone()
            })
        })
        .unwrap_err();
        assert!(error.contains("journal and saved template version differ"));
        assert!(
            !directory("alpha")
                .unwrap()
                .join("template-upgrade.json")
                .exists()
        );
    }
    #[test]
    fn upgrade_record_includes_direction_and_live_source() {
        let _journal = Journal::new();
        assert!(require_reserved_upgrade("alpha", "ubuntu-26.04-3.1.0").is_err());
        authorize_upgrade_with("alpha", "ubuntu-26.04-3.1.0", |_| panic!("no snapshots")).unwrap();
        let record: Value = serde_json::from_slice(
            &fs::read(directory("alpha").unwrap().join("template-upgrade.json")).unwrap(),
        )
        .unwrap();
        require_reserved_upgrade("alpha", "ubuntu-26.04-3.1.0").unwrap();
        assert!(require_reserved_upgrade("alpha", "ubuntu-26.04-3.0.0").is_err());
        assert_eq!(record["direction"], "upgrade");
        assert_eq!(record["live_source"], "ubuntu-26.04-3.1.0");
        authorize_upgrade_with("alpha", ws::TEMPLATE, |_| panic!("no snapshots")).unwrap();
        require_reserved_upgrade("alpha", "ubuntu-26.04-3.1.0").unwrap();
    }
    fn assert_blocked(message: &str) {
        assert!(allow_start("alpha").unwrap_err().contains(message));
        assert!(prune("alpha", CAP, &[]).unwrap_err().contains(message));
        assert!(
            capture("alpha", Kind::Clean, &[])
                .unwrap_err()
                .contains(message)
        );
        assert!(
            capture("alpha", Kind::Crash, &[])
                .unwrap_err()
                .contains(message)
        );
    }
    #[test]
    fn same_version_restore_reapplies_growth_while_stopped() {
        let live = ws::desired("alpha");
        let mut target =
            json!({"config":live["expanded_config"], "devices":live["expanded_devices"]});
        assert!(!snapshot_needs_upgrade(&target, &live));
        target["devices"]["root"]["size"] = json!("12GiB");
        let migration = snapshot_needs_upgrade(&target, &live);
        assert!(migration);
        for running in [false, true] {
            let mut restored = live.clone();
            restored["expanded_devices"] = target["devices"].clone();
            restored["status_code"] = json!(if running { 103 } else { 102 });
            let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let observed = calls.clone();
            incus::TEST_API.with(|api| {
                *api.borrow_mut() = Some(Box::new(move |method, path| {
                    observed.borrow_mut().push(method.to_owned());
                    assert_eq!(path, "/instances/ws-alpha");
                    Ok(Some(restored.clone()))
                }));
            });
            let result = restore_config("alpha", migration);
            incus::TEST_API.with(|api| *api.borrow_mut() = None);
            assert_eq!(result.is_err(), running);
            assert_eq!(
                *calls.borrow(),
                if running {
                    vec!["GET"]
                } else {
                    vec!["GET", "PATCH"]
                }
            );
        }
    }

    #[test]
    fn snapshot_version_requires_explicit_upgrade_and_exact_isolation() {
        let old = "ubuntu-26.04-3.1.0";
        assert!(
            require_upgrade(&Value::Null, old, "alpha")
                .unwrap_err()
                .contains("upgrade alpha")
        );
        let authorization = json!({"target":ws::TEMPLATE, "sources":[old]});
        require_upgrade(&authorization, old, "alpha").unwrap();
        assert!(require_upgrade(&authorization, "unknown", "alpha").is_err());
        let desired = ws::desired("alpha");
        let mut instance = json!({"profiles":[], "config":desired["expanded_config"], "devices":desired["expanded_devices"]});
        instance["config"]["user.vegetableos.template"] = json!(old);
        instance["devices"]["root"]["size"] = json!("12GiB");
        let volume = json!({"content_type":"block", "config":{"size":"8GiB","user.vegetableos.project":"alpha"}});
        assert!(validate_target(&instance, &volume, "alpha").is_err());
        validate_upgrade_target(&instance, &volume, "alpha").unwrap();
        instance["config"]["user.vegetableos.template"] = json!(ws::TEMPLATE);
        // A 3.5.0 snapshot from before root growth also requires authorization.
        assert!(validate_target(&instance, &volume, "alpha").is_err());
        validate_upgrade_target(&instance, &volume, "alpha").unwrap();
        let mut shrink = instance.clone();
        shrink["devices"]["root"]["size"] = json!("64GiB");
        assert!(validate_upgrade_target(&shrink, &volume, "alpha").is_err());
        for key in ["security.guestapi", "raw.qemu", "security.nesting"] {
            let mut bad = instance.clone();
            bad["config"][key] = json!("true");
            assert!(validate_upgrade_target(&bad, &volume, "alpha").is_err());
        }
        instance["devices"]["eth0"]["network"] = json!("other");
        assert!(validate_upgrade_target(&instance, &volume, "alpha").is_err());
        let snapshot = Snapshot::parse("clean-1-0").unwrap();
        assert_eq!(
            serde_json::to_value(snapshot).unwrap()["template"],
            ws::TEMPLATE
        );
    }
    #[test]
    fn saved_snapshot_policy_is_validated_before_restore() {
        let desired = ws::desired("alpha");
        let instance = json!({"profiles":[], "config":desired["expanded_config"],
            "devices":desired["expanded_devices"]});
        let volume = json!({"name":"clean-1-0", "content_type":"block",
            "config":{"size":"4GiB", "user.vegetableos.project":"alpha"}});
        validate_target(&instance, &volume, "alpha").unwrap();
        for key in ["raw.qemu", "security.guestapi"] {
            let mut bad = instance.clone();
            bad["config"][key] = json!("true");
            assert!(validate_target(&bad, &volume, "alpha").is_err());
        }
        let mut bad = instance.clone();
        bad["devices"]["workspace"]["source"] = json!("ws-beta");
        assert!(validate_target(&bad, &volume, "alpha").is_err());
        let mut bad_volume = volume;
        bad_volume["config"]["size"] = json!("0GiB");
        assert!(validate_target(&instance, &bad_volume, "alpha").is_err());
    }

    #[test]
    fn failed_or_interrupted_restore_blocks_start_prune_capture_and_success_clears() {
        let _journal = Journal::new();
        let dir = directory("alpha").unwrap();
        let target = Snapshot::parse("clean-1-0").unwrap();
        let pre = Snapshot::parse("clean-2-0").unwrap();
        save("alpha", &target, true, true).unwrap();
        save("alpha", &pre, true, true).unwrap();
        with_restore_barrier(&dir, &target.name, &pre.name, || {
            Err("rollback failed".into())
        })
        .unwrap_err();
        assert_blocked("restore recovery required");
        assert_eq!(rows("alpha").unwrap().len(), 2);
        // Simulate a process interrupted after the barrier was fsynced.
        assert!(dir.join("restore.json").exists());
        with_restore_barrier(&dir, &target.name, &pre.name, || {
            assert_blocked("restore recovery required");
            Ok(())
        })
        .unwrap();
        assert!(!dir.join("restore.json").exists());
        allow_start("alpha").unwrap();
    }
    #[test]
    fn reissue_failure_keeps_restore_barriers_and_success_persists_tokens() {
        let _journal = Journal::new();
        let dir = directory("alpha").unwrap();
        durable(&dir, "broker-refresh-required", b"pending").unwrap();
        let error = with_restore_barrier(&dir, "clean-1-0", "clean-2-0", || {
            refresh_broker(&dir, || Err("unavailable".into()))
        })
        .unwrap_err();
        assert!(error.contains("workspace stays blocked"));
        assert!(dir.join("restore.json").exists());
        assert!(dir.join("broker-refresh-required").exists());
        assert!(allow_start("alpha").is_err());
        refresh_broker(&dir, || Ok(r#"{"task":"replacement"}"#.into())).unwrap();
        assert!(!dir.join("broker-refresh-required").exists());
        assert_eq!(
            fs::read_to_string(dir.join("broker-tokens.json")).unwrap(),
            r#"{"task":"replacement"}"#
        );
    }
    #[test]
    fn token_delivery_removes_private_file_before_returning_bytes() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("broker-tokens.json"), b"private tokens").unwrap();
        assert_eq!(take_broker_tokens(dir.path()).unwrap(), b"private tokens");
        assert!(!dir.path().join("broker-tokens.json").exists());
        assert!(take_broker_tokens(dir.path()).is_err());
    }
    #[test]
    fn pending_pair_blocks_later_operations() {
        let _journal = Journal::new();
        save("alpha", &Snapshot::parse("crash-1-0").unwrap(), false, true).unwrap();
        assert_blocked("incomplete snapshot pair");
    }
    #[test]
    fn thaw_recovery_clears_owned_capture_without_resuming() {
        let _journal = Journal::new();
        let s = Snapshot::parse("crash-1-0").unwrap();
        save("alpha", &s, false, false).unwrap();
        let dir = directory("alpha").unwrap();
        durable(&dir, CAPTURE_FREEZE, s.name.as_bytes()).unwrap();
        recover_for_thaw("alpha").unwrap();
        assert!(!capture_owned("alpha"));
        allow_start("alpha").unwrap();
        // A snapshot that ended early without a freeze must not keep the machine frozen either.
        save("alpha", &s, false, false).unwrap();
        recover_for_thaw("alpha").unwrap();
        allow_start("alpha").unwrap();
    }
    #[test]
    fn a_record_cut_short_while_written_blocks_nothing() {
        let _journal = Journal::new();
        let dir = directory("alpha").unwrap();
        save("alpha", &Snapshot::parse("crash-1-0").unwrap(), true, true).unwrap();
        fs::write(dir.join(".pending"), b"{\"snap, longer than the next one").unwrap();
        recover_stopped("alpha").unwrap();
        allow_start("alpha").unwrap();
        assert_eq!(rows("alpha").unwrap().len(), 1);
        durable(&dir, "guest-image.json", b"{}").unwrap();
        assert_eq!(fs::read(dir.join("guest-image.json")).unwrap(), b"{}");
        assert!(!dir.join(".pending").exists());
    }
    #[test]
    fn interrupted_capture_without_mutation_unfreezes_and_clears() {
        let _journal = Journal::new();
        let s = Snapshot::parse("crash-1-0").unwrap();
        save("alpha", &s, false, false).unwrap();
        let dir = directory("alpha").unwrap();
        durable(&dir, CAPTURE_FREEZE, s.name.as_bytes()).unwrap();
        let resumed = std::cell::Cell::new(false);
        recover_pending(&dir, true, || {
            resumed.set(true);
            Ok(())
        })
        .unwrap();
        assert!(resumed.get());
        assert!(rows("alpha").unwrap().is_empty());
        allow_start("alpha").unwrap();
    }
    #[test]
    fn frozen_without_capture_marker_is_left_frozen_even_with_a_ready_journal() {
        let _journal = Journal::new();
        let dir = directory("alpha").unwrap();
        save("alpha", &Snapshot::parse("crash-1-0").unwrap(), true, true).unwrap();
        assert!(
            recover_pending(&dir, true, || panic!("operator/panic freeze resumed"))
                .unwrap_err()
                .contains("SNAPSHOT-FROZEN-UNOWNED")
        );
        // A pending record alone cannot prove who froze the VM either.
        save(
            "alpha",
            &Snapshot::parse("crash-2-0").unwrap(),
            false,
            false,
        )
        .unwrap();
        assert!(
            recover_pending(&dir, true, || panic!("unowned pending freeze resumed"))
                .unwrap_err()
                .contains("SNAPSHOT-FROZEN-UNOWNED")
        );
    }
    #[test]
    fn frozen_ready_capture_resumes_only_with_its_marker_and_no_barrier() {
        let _journal = Journal::new();
        let dir = directory("alpha").unwrap();
        let s = Snapshot::parse("crash-1-0").unwrap();
        save("alpha", &s, true, true).unwrap();
        durable(&dir, CAPTURE_FREEZE, s.name.as_bytes()).unwrap();
        assert!(
            allow_start("alpha")
                .unwrap_err()
                .contains("capture freeze recovery")
        );
        for file in ["restore.json", "unexpected"] {
            fs::write(dir.join(file), b"{}").unwrap();
            assert!(recover_pending(&dir, true, || panic!("unsafe resume")).is_err());
            fs::remove_file(dir.join(file)).unwrap();
            assert!(dir.join(CAPTURE_FREEZE).exists());
        }
        assert!(recover_pending(&dir, true, || Err("failed".into())).is_err());
        assert!(dir.join(CAPTURE_FREEZE).exists());
        let resumed = std::cell::Cell::new(false);
        recover_pending(&dir, true, || {
            resumed.set(true);
            Ok(())
        })
        .unwrap();
        assert!(resumed.get());
        assert!(!dir.join(CAPTURE_FREEZE).exists());
        allow_start("alpha").unwrap();
    }
    #[test]
    fn mismatched_or_invalid_capture_marker_never_resumes() {
        let _journal = Journal::new();
        let dir = directory("alpha").unwrap();
        save(
            "alpha",
            &Snapshot::parse("crash-1-0").unwrap(),
            false,
            false,
        )
        .unwrap();
        for marker in ["crash-2-0", "clean-1-0", "invalid"] {
            durable(&dir, CAPTURE_FREEZE, marker.as_bytes()).unwrap();
            assert!(recover_pending(&dir, true, || panic!("unsafe resume")).is_err());
            assert!(dir.join(CAPTURE_FREEZE).exists());
        }
    }

    #[test]
    fn half_a_snapshot_is_removed_and_the_workspace_starts_again() {
        let _journal = Journal::new();
        let dir = directory("alpha").unwrap();
        let deleted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = deleted.clone();
        let broken = std::rc::Rc::new(std::cell::Cell::new(true));
        let fails = broken.clone();
        // Incus made the first snapshot of the pair, not the second.
        incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |method, path| match method {
                "GET" => Ok(path.starts_with("/instances/").then(|| json!({}))),
                "DELETE" if fails.get() => Err("storage busy".into()),
                "DELETE" => {
                    seen.borrow_mut().push(path.to_owned());
                    Ok(None)
                }
                _ => panic!("{method} {path}"),
            }));
        });
        for kind in ["crash-1-0", "tenant-1-0", "change-1-0", "clean-1-0"] {
            let s = Snapshot::parse(kind).unwrap();
            save("alpha", &Snapshot::parse("crash-9-0").unwrap(), true, true).unwrap();
            save("alpha", &s, false, true).unwrap();
            broken.set(true);
            assert!(recover_stopped("alpha").is_err());
            assert_blocked("incomplete snapshot pair");
            broken.set(false);
            // An interrupted restore keeps everything as it is.
            fs::write(dir.join("restore.json"), b"{}").unwrap();
            recover_stopped("alpha").unwrap();
            assert_blocked("restore recovery");
            fs::remove_file(dir.join("restore.json")).unwrap();
            recover_stopped("alpha").unwrap();
            assert_eq!(
                deleted.borrow_mut().pop().unwrap(),
                format!("/instances/ws-alpha/snapshots/{kind}")
            );
            allow_start("alpha").unwrap();
            assert_eq!(rows("alpha").unwrap().len(), 1, "complete pairs stay");
        }
        // The VM can also still be frozen: the program died, not the machine.
        let s = Snapshot::parse("crash-1-0").unwrap();
        save("alpha", &s, false, true).unwrap();
        durable(&dir, CAPTURE_FREEZE, s.name.as_bytes()).unwrap();
        let resumed = std::cell::Cell::new(false);
        recover_pending(&dir, true, || {
            assert!(deleted.borrow().is_empty(), "resume first");
            resumed.set(true);
            Ok(())
        })
        .unwrap();
        assert!(resumed.get());
        allow_start("alpha").unwrap();
        incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    }
    #[test]
    fn failed_resume_keeps_record() {
        let _journal = Journal::new();
        let s = Snapshot::parse("crash-1-0").unwrap();
        let dir = directory("alpha").unwrap();
        durable(&dir, CAPTURE_FREEZE, s.name.as_bytes()).unwrap();
        save("alpha", &s, false, false).unwrap();
        assert!(
            recover_pending(&dir, true, || Err("resume failed".into()))
                .unwrap_err()
                .contains("SNAPSHOT-FROZEN")
        );
        assert_blocked("incomplete snapshot pair");
    }
    #[test]
    fn freeze_failure_retains_capture_ownership_for_tick() {
        let _journal = Journal::new();
        let pending = Snapshot::parse("crash-2-0").unwrap();
        save("alpha", &pending, false, false).unwrap();
        let dir = directory("alpha").unwrap();
        assert_eq!(
            freeze_for_capture(&dir, &pending.name, || {
                assert_eq!(
                    fs::read_to_string(dir.join(CAPTURE_FREEZE)).unwrap(),
                    pending.name
                );
                Err("freeze failed".into())
            }),
            Err("freeze failed".into())
        );
        assert!(dir.join(CAPTURE_FREEZE).exists());
        assert!(dir.join(format!("{}.json", pending.name)).exists());
        recover_pending(&dir, false, || panic!("VM is running")).unwrap();
        allow_start("alpha").unwrap();
    }
    #[test]
    fn expired_pairs_free_cap_slots_before_unexpired_pairs() {
        let rows = ["clean-0-1", "clean-1-1", "crash-2-1"].map(|n| Snapshot::parse(n).unwrap());
        assert_eq!(prunable(&rows, 86402, 2, &[]), vec!["crash-2-1"]);
        let tied = ["clean-0-99999999", "clean-0-100000000"].map(|n| Snapshot::parse(n).unwrap());
        assert_eq!(prunable(&tied, 700_000, 64, &[]), vec!["clean-0-99999999"]);
        assert!(prunable(&tied, 700_000, 0, &["clean-0-99999999"]).is_empty());
    }
    #[test]
    fn refused_or_unreadable_pool_skips_crash_capture() {
        let captured = std::cell::Cell::new(false);
        for admission in [
            Err("POOL-REFUSED: 85%".into()),
            Err("missing metrics".into()),
        ] {
            crash_if_admitted(admission, || {
                captured.set(true);
                Ok(())
            })
            .unwrap();
            assert!(!captured.get());
        }
        crash_if_admitted(Ok(()), || {
            captured.set(true);
            Ok(())
        })
        .unwrap();
        assert!(captured.get());
    }
    #[test]
    fn failed_pre_snapshot_cannot_change_either_disk() {
        let disks = std::cell::Cell::new(("root-current", "workspace-current"));
        let result = with_pre_snapshot(
            || Err("injected pre-snapshot failure".into()),
            |_: &Snapshot| {
                disks.set(("old", "old"));
                Ok(())
            },
        );
        assert!(result.unwrap_err().contains("pre-snapshot"));
        assert_eq!(disks.get(), ("root-current", "workspace-current"));
        with_pre_snapshot(
            || Snapshot::parse("clean-1-0"),
            |_| {
                disks.set(("restored", "restored"));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(disks.get(), ("restored", "restored"));
    }
    #[test]
    fn retention_protects_newest_clean_and_restore_target() {
        let rows = [
            "clean-0-1",
            "clean-1-1",
            "crash-1-1",
            "crash-2-1",
            "crash-3-1",
        ]
        .map(|n| Snapshot::parse(n).unwrap());
        assert_eq!(prunable(&rows, 86401, 64, &[]), vec!["crash-1-1"]);
        assert_eq!(
            prunable(&rows, 700_000, 64, &["clean-0-1"]),
            vec!["crash-1-1", "crash-2-1", "crash-3-1"]
        );
        assert_eq!(prunable(&rows, 0, 3, &[]), vec!["clean-0-1", "crash-1-1"]);
        // Future timestamps do not expire on clock rollback, equality expires.
        assert!(prunable(&rows[3..], 1, 64, &[]).is_empty());
        assert_eq!(prunable(&rows[3..], 86402, 64, &[]), vec!["crash-2-1"]);
        let edge = Snapshot::parse("crash-18446744073709551615-0").unwrap();
        assert!(prunable(&[edge], 100, 64, &[]).is_empty());
    }
    #[test]
    fn checkpoint_projection_and_recovery_use_only_tenant_metadata() {
        let _journal = Journal::new();
        let s = Snapshot::parse("tenant-10-1").unwrap();
        save("alpha", &s, true, true).unwrap();
        save("alpha", &Snapshot::parse("clean-20-1").unwrap(), true, true).unwrap();
        assert_eq!(
            latest_tenant("alpha").unwrap(),
            json!({"snapshot":"tenant-10-1","timestamp":10})
        );
        let dir = directory("alpha").unwrap();
        durable(&dir, CAPTURE_FREEZE, s.name.as_bytes()).unwrap();
        recover_pending(&dir, true, || Ok(())).unwrap();
        allow_start("alpha").unwrap();
    }
    #[test]
    fn admission_reads_do_not_create_snapshot_or_image_records() {
        let dir = tempfile::tempdir().unwrap();
        TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let instance = json!({"expanded_config":{"image.version":"test","volatile.base_image":"a".repeat(64)}});
        assert!(rows("demo").unwrap().is_empty());
        allow_start("demo").unwrap();
        guest_image_with_persistence("demo", &instance, false).unwrap();
        assert!(!dir.path().join("demo").exists());
        TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn repeated_changes_cannot_evict_owner_or_tenant_history() {
        let owner: Vec<_> = (0..64)
            .map(|n| {
                Snapshot::parse(&format!(
                    "{}-1-{n}",
                    if n % 2 == 0 { "clean" } else { "crash" }
                ))
                .unwrap()
            })
            .collect();
        let mut rows = owner.clone();
        rows.push(Snapshot::parse("tenant-1-0").unwrap());
        let mut captured = 0;
        for now in 1000..65000 {
            if scoped_budget(&rows, now, 600, Kind::Change).is_ok() {
                let pruned = scoped_prunable(&rows, now, 7, Kind::Change);
                assert!(pruned.iter().all(|n| n.starts_with("change-")));
                rows.retain(|s| !pruned.contains(&s.name));
                rows.push(Snapshot::parse(&format!("change-{now}-0")).unwrap());
                captured += 1;
            }
        }
        assert!(captured > 64);
        assert_eq!(rows.iter().filter(|s| s.kind == Kind::Change).count(), 8);
        assert!(owner.iter().all(|s| rows.iter().any(|r| r.name == s.name)));
        assert!(rows.iter().any(|s| s.name == "tenant-1-0"));
        assert!(prunable(&rows, 65000, CAP, &[]).is_empty());
        assert!(scoped_budget(&rows, 1, 600, Kind::Change).is_err());
    }
    #[test]
    fn change_checkpoint_freeze_recovery_uses_its_own_class() {
        let _journal = Journal::new();
        let s = Snapshot::parse("change-10-1").unwrap();
        save("alpha", &s, true, true).unwrap();
        let dir = directory("alpha").unwrap();
        durable(&dir, CAPTURE_FREEZE, s.name.as_bytes()).unwrap();
        recover_pending(&dir, true, || Ok(())).unwrap();
        allow_start("alpha").unwrap();
    }
    #[test]
    fn tenant_bursts_cannot_evict_owner_history() {
        let mut rows = vec![
            Snapshot::parse("clean-1-0").unwrap(),
            Snapshot::parse("crash-1-0").unwrap(),
        ];
        for now in 1000..1100 {
            if tenant_budget(&rows, now, 600).is_ok() {
                rows.push(Snapshot::parse(&format!("tenant-{now}-0")).unwrap());
            }
        }
        assert_eq!(rows.len(), 3);
        assert!(tenant_budget(&rows, 1599, 600).is_err());
        assert!(tenant_budget(&rows, 1600, 600).is_ok());
        assert!(tenant_budget(&rows, 1, 600).is_err());
        for now in 2..20 {
            rows.push(Snapshot::parse(&format!("tenant-{now}-0")).unwrap());
        }
        let prune = tenant_prunable(&rows, 0, 7);
        assert_eq!(prune.len(), rows.len() - 2 - 7);
        assert!(prune.iter().all(|name| name.starts_with("tenant-")));
        let owner = prunable(&rows, 0, 64, &[]);
        assert!(owner.is_empty());
    }
    #[test]
    fn tenant_expiry_preserves_owner_recent_and_future_snapshots() {
        let rows: Vec<_> = [
            "clean-0-0",
            "crash-0-0",
            "tenant-1-0",
            "tenant-2-0",
            "tenant-90000-0",
        ]
        .iter()
        .map(|name| Snapshot::parse(name).unwrap())
        .collect();
        assert!(tenant_prunable(&rows, 0, 8).is_empty());
        assert_eq!(tenant_prunable(&rows, 86401, 8), vec!["tenant-1-0"]);
        assert_eq!(
            tenant_prunable(&rows, 86402, 8),
            vec!["tenant-1-0", "tenant-2-0"]
        );
        assert_eq!(
            tenant_prunable(&rows, 86402, 1),
            vec!["tenant-1-0", "tenant-2-0"]
        );
    }
    #[test]
    fn names_bind_kind_and_creation_time() {
        let s = Snapshot::parse("clean-100-12").unwrap();
        assert_eq!(s.kind, Kind::Clean);
        assert_eq!(s.created, 100);
        assert_eq!(s.expires(), 604_900);
        assert_eq!(Snapshot::parse("crash-100-12").unwrap().expires(), 86500);
        for bad in [
            "../clean-1-2",
            "clean-01-2",
            "clean-1",
            "pre-1-2",
            "crash-1-2/x",
            "clean-1-1000000000",
        ] {
            assert!(Snapshot::parse(bad).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod approval_cli_tests {
    #[test]
    fn restore_requires_explicit_approval_or_local_recovery() {
        let args = |parts: &[&str]| parts.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(!super::accepts(&args(&["restore", "project", "clean-1-0"])));
        assert!(!super::accepts(&args(&[
            "restore",
            "project",
            "clean-1-0",
            "--unknown"
        ])));
        assert!(super::accepts(&args(&[
            "restore",
            "project",
            "clean-1-0",
            "--break-glass"
        ])));
        assert!(super::accepts(&args(&[
            "restore",
            "project",
            "clean-1-0",
            "--approval",
            "approval.json"
        ])));
    }
}
