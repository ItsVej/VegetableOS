//! Filtered immutable export segments. No guest strings or payloads are exported.
use super::Ledger;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: i64,
    pub action: Action,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    BudgetRaise,
    Restore,
    ChangeSet,
}
fn filtered(row: &serde_json::Value) -> Option<Event> {
    if row["trust"] != "trusted" {
        return None;
    }
    let payload: serde_json::Value = serde_json::from_str(row["payload"].as_str()?).ok()?;
    let action = match row["kind"].as_str()? {
        "approval" => match payload["operation"].as_str()? {
            "budget" => Action::BudgetRaise,
            "restore" => Action::Restore,
            _ => return None,
        },
        "snapshot" if payload["event"] == "restore_started" => Action::Restore,
        "decision" if row["actor"] == "change-set" => Action::ChangeSet,
        _ => return None,
    };
    Some(Event {
        id: row["id"].as_i64()?,
        action,
    })
}
/// Atomic durable replacement, including the containing directory.
/// # Errors
/// Returns filesystem failures. Caller owns the private directory and serializes writers.
pub fn checkpoint(path: &Path, bytes: &[u8]) -> Result<(), String> {
    checkpoint_mode(path, bytes, 0o600)
}
fn checkpoint_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        fs::File::open(
            path.parent()
                .ok_or_else(|| std::io::Error::other("no parent"))?,
        )?
        .sync_all()
    })();
    result.map_err(|e| e.to_string())
}
/// Prepare only missing WAL sidecars before systemd establishes file bind mounts.
/// Never opens the database or truncates an existing sidecar (including live WAL).
/// # Errors
/// Refuses unsafe source paths, sidecars and filesystem failures.
pub fn prepare_sidecars(source: &Path) -> Result<(), String> {
    prepare_sidecars_owned(source, (0, 0))
}
fn prepare_sidecars_owned(source: &Path, owner: (u32, u32)) -> Result<(), String> {
    match fs::symlink_metadata(source) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
        Ok(_) => {}
    }
    for ancestor in source.parent().ok_or("missing journal parent")?.ancestors() {
        let m = fs::symlink_metadata(ancestor).map_err(|e| e.to_string())?;
        if !m.is_dir() || m.uid() != owner.0 && m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("insecure journal ancestor".into());
        }
    }
    super::secure_path(source, owner, 0o600, false)?;
    for suffix in ["-wal", "-shm"] {
        let path = std::path::PathBuf::from(format!("{}{suffix}", source.display()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(file) => file.sync_all().map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
        super::secure_path(&path, owner, 0o600, false)?;
    }
    Ok(())
}
/// Publish up to 50 source rows per immutable segment; filenames are end cursors.
/// The root oneshot is serialized by systemd. Missing components are normal.
/// # Errors
/// Returns journal or spool errors, without modifying the source journal.
pub fn export(source: &Path, spool: &Path) -> Result<(), String> {
    export_owned(source, spool, (0, 0))
}
fn export_owned(source: &Path, spool: &Path, owner: (u32, u32)) -> Result<(), String> {
    if !source.exists() {
        return Ok(());
    }
    let ledger = match Ledger::open_read_only_owned(source, owner) {
        Ok(ledger) => ledger,
        Err(reason) if reason == super::MIGRATION_REQUIRED => {
            eprintln!("Vej exporter: skipping cycle: {reason}");
            return Ok(());
        }
        Err(reason) => return Err(reason),
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(spool)
        .map_err(|e| e.to_string())?;
    fs::set_permissions(spool, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    let cursor = spool.join("cursor");
    // Publication is durable before the cursor: recover from a crash even if
    // the source grew, before pruning any evidence of the published end.
    let paths = segments(spool)?;
    let saved = read_cursor(&cursor)?;
    let mut after = saved.max(paths.iter().map(|(end, _)| *end).max().unwrap_or(0));
    if after != saved {
        checkpoint(&cursor, after.to_string().as_bytes())?;
    }
    prune(&paths, std::time::SystemTime::now())?;
    loop {
        let rows = page(&ledger, after)?;
        if rows.is_empty() {
            break;
        }
        let mut bytes = Vec::new();
        for row in &rows {
            if let Some(event) = filtered(row) {
                serde_json::to_writer(&mut bytes, &event).map_err(|e| e.to_string())?;
                bytes.push(b'\n');
            }
            after = row["id"].as_i64().ok_or("invalid source cursor")?;
        }
        let segment = spool.join(format!("{after:020}.jsonl"));
        // Empty filtered batches only commit the source cursor.
        if !bytes.is_empty() && !segment.exists() {
            checkpoint_mode(&segment, &bytes, 0o644)?;
        }
        checkpoint(&cursor, after.to_string().as_bytes())?;
    }
    Ok(())
}
/// # Errors
/// Refuses damaged cursors instead of silently replaying observations.
pub fn read_cursor(path: &Path) -> Result<i64, String> {
    match fs::read_to_string(path) {
        Ok(s) => s
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .ok_or("invalid spool cursor".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e.to_string()),
    }
}
// Only load payloads for relevant trusted rows. Untrusted guest payloads and
// unrelated metadata never enter the exporter process.
fn page(ledger: &Ledger, after: i64) -> Result<Vec<serde_json::Value>, String> {
    let mut stmt = ledger.conn.prepare("SELECT id,trust,kind,CASE WHEN trust='trusted' AND kind='decision' AND actor='change-set' THEN 'change-set' ELSE '' END,CASE WHEN trust='trusted' AND kind IN ('approval','snapshot') AND length(payload)<=4096 THEN payload ELSE '{}' END FROM records WHERE id>?1 ORDER BY id LIMIT 50").map_err(|e| e.to_string())?;
    stmt.query_map([after], |r| {
        Ok(serde_json::json!({
            "id":r.get::<_,i64>(0)?, "trust":r.get::<_,String>(1)?,
            "kind":r.get::<_,String>(2)?, "actor":r.get::<_,String>(3)?,
            "payload":r.get::<_,String>(4)?
        }))
    })
    .map_err(|e| e.to_string())?
    .map(|r| r.map_err(|e| e.to_string()))
    .collect()
}
fn segments(spool: &Path) -> Result<Vec<(i64, std::path::PathBuf)>, String> {
    let entries = match fs::read_dir(spool) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "jsonl")
            && let Some(end) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<i64>().ok())
        {
            paths.push((end, path));
        }
    }
    paths.sort_by_key(|(end, _)| *end);
    Ok(paths)
}
const RETENTION: std::time::Duration = std::time::Duration::from_hours(168);
fn prune(paths: &[(i64, std::path::PathBuf)], now: std::time::SystemTime) -> Result<(), String> {
    for (_, path) in paths {
        let modified = fs::metadata(path)
            .and_then(|m| m.modified())
            .map_err(|e| e.to_string())?;
        if now
            .duration_since(modified)
            .is_ok_and(|age| age > RETENTION)
        {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
/// Caches the consumed end and listed segment generation. Always list names:
/// directory timestamps can alias two atomic publications in the same tick.
#[derive(Debug, Default)]
pub struct Reader {
    generation: Option<(i64, usize)>,
    last: i64,
}
impl Reader {
    /// # Errors
    /// Returns filesystem or segment errors.
    pub fn read(&mut self, spool: &Path, after: i64) -> Result<Vec<(i64, Vec<Event>)>, String> {
        let paths = segments(spool)?;
        let generation = (paths.last().map_or(0, |(end, _)| *end), paths.len());
        if Some(generation) == self.generation && after == self.last {
            return Ok(Vec::new());
        }
        let rows = read_paths(paths, after)?;
        if rows.len() < 4 {
            self.generation = Some(generation);
            self.last = rows.last().map_or(after, |(end, _)| *end);
        }
        Ok(rows)
    }
}
/// Read complete segments after a persisted cursor. Missing spool skips the cycle.
/// # Errors
/// Returns invalid segment or filesystem errors.
pub fn read(spool: &Path, after: i64) -> Result<Vec<(i64, Vec<Event>)>, String> {
    read_paths(segments(spool)?, after)
}
fn read_paths(
    paths: Vec<(i64, std::path::PathBuf)>,
    after: i64,
) -> Result<Vec<(i64, Vec<Event>)>, String> {
    paths
        .into_iter()
        .filter(|(end, _)| *end > after)
        .take(4)
        .map(|(end, p)| {
            let bytes = fs::read_to_string(p).map_err(|e| e.to_string())?;
            let events = bytes
                .lines()
                .map(|l| serde_json::from_str(l).map_err(|e| e.to_string()))
                .collect::<Result<Vec<Event>, String>>()?;
            Ok((end, events))
        })
        .collect()
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn exporter_skips_old_schema_then_exports_after_migration() {
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = d.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let source = d.path().join("journal/ledger.sqlite");
        let spool = d.path().join("spool");
        fs::create_dir(source.parent().unwrap()).unwrap();
        fs::set_permissions(source.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
        let conn = rusqlite::Connection::open(&source).unwrap();
        for sql in &super::super::schema::MIGRATIONS[..6] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 6).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        drop(conn);
        fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();
        export_owned(&source, &spool, owner).unwrap();
        assert!(!spool.exists());
        let conn = rusqlite::Connection::open(&source).unwrap();
        assert_eq!(
            conn.pragma_query_value::<u32, _>(None, "user_version", |r| r.get(0))
                .unwrap(),
            6
        );
        drop(conn);
        let mut ledger = Ledger::open_owned(&source, owner).unwrap();
        ledger
            .append(
                "n",
                "test",
                super::super::Trust::Trusted,
                super::super::Payload::Snapshot {
                    workspace: "w".into(),
                    snapshot_kind: super::super::SnapshotKind::Clean,
                    pair_name: "clean-1-0".into(),
                    created_utc: 1,
                    expires_utc: 2,
                    event: super::super::SnapshotEvent::Created,
                },
                None,
            )
            .unwrap();
        export_owned(&source, &spool, owner).unwrap();
        assert_eq!(read_cursor(&spool.join("cursor")).unwrap(), 1);
        ledger
            .conn
            .pragma_update(None, "user_version", 999)
            .unwrap();
        assert!(
            export_owned(&source, &spool, owner)
                .unwrap_err()
                .contains("newer")
        );
    }
    // Run the real reader in a user/mount namespace. The parent keeps the source
    // writable, exactly as node writers do outside the exporter's sandbox.
    #[test]
    fn vej_shadow_readonly_directory_sidecars() {
        use crate::ledger::{DecisionOutcome, Payload, RuleCode, Trust};
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let source = d.path().join("journal/ledger.sqlite");
        let m = d.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let append = |ledger: &mut Ledger| {
            ledger
                .append(
                    "node",
                    "change-set",
                    Trust::Trusted,
                    Payload::Decision {
                        task: "task".into(),
                        outcome: DecisionOutcome::Deny,
                        rule: RuleCode::PolicyDenied,
                        detail: None,
                        reservation: None,
                        request: "request".into(),
                        operation_digest: None,
                    },
                    None,
                )
                .unwrap()
        };
        let mut writer = Ledger::open_owned(&source, owner).unwrap();
        append(&mut writer);
        drop(writer);
        assert!(!source.with_extension("sqlite-wal").exists());
        let script = r#"
set -eu
mount -t tmpfs -o mode=0700 tmpfs "$R5_ROOT"
mkdir "$R5_ROOT/journal" "$R5_ROOT/sync"
mount --bind "$R5_SYNC" "$R5_ROOT/sync"
mount --bind "$R5_JOURNAL" "$R5_ROOT/journal"
mount -o remount,bind,ro "$R5_ROOT/journal"
if [ "$R5_PHASE" != missing ]; then
    # Production grants write access to -shm only; a read-only reader opens
    # the WAL read-only, so it stays on the read-only journal mount.
    mount --bind "$R5_SOURCE-shm" "$R5_ROOT/journal/ledger.sqlite-shm"
fi
exec "$R5_EXE" --exact ledger::spool::tests::vej_shadow_readonly_child --ignored --nocapture
"#;
        // Hosts that block unprivileged user namespaces (CI runners, containers)
        // cannot run this; say so where it is visible instead of failing.
        if !std::process::Command::new("unshare")
            .args(["-Urm", "true"])
            .status()
            .is_ok_and(|s| s.success())
        {
            eprintln!(
                "SKIPPED vej_shadow_readonly_directory_sidecars: user namespaces unavailable"
            );
            return;
        }
        fs::create_dir(d.path().join("root")).unwrap();
        let run = |phase: &str| {
            std::process::Command::new("unshare")
                .args(["-Urnm", "sh", "-c", script])
                .env("R5_JOURNAL", source.parent().unwrap())
                .env("R5_SOURCE", &source)
                .env("R5_SYNC", d.path())
                .env("R5_ROOT", d.path().join("root"))
                .env("R5_PHASE", phase)
                .env("R5_EXE", std::env::current_exe().unwrap())
                .status()
                .unwrap()
        };
        assert!(run("missing").success());
        prepare_sidecars_owned(&source, owner).unwrap();
        for suffix in ["-wal", "-shm"] {
            assert_eq!(
                fs::metadata(format!("{}{suffix}", source.display()))
                    .unwrap()
                    .len(),
                0
            );
        }
        assert!(run("prepared").success());
        let mut writer = Ledger::open_owned(&source, owner).unwrap();
        append(&mut writer);
        let before = fs::read(source.with_extension("sqlite-wal")).unwrap();
        prepare_sidecars_owned(&source, owner).unwrap();
        assert_eq!(
            fs::read(source.with_extension("sqlite-wal")).unwrap(),
            before
        );
        std::thread::scope(|scope| {
            let child = scope.spawn(|| run("concurrent"));
            wait_for(&d.path().join("ready"));
            append(&mut writer);
            fs::write(d.path().join("done"), b"").unwrap();
            assert!(child.join().unwrap().success());
        });
    }
    fn wait_for(path: &Path) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !path.exists() {
            assert!(std::time::Instant::now() < deadline, "handshake timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    #[test]
    #[ignore = "invoked inside the parent test's read-only mount namespace"]
    fn vej_shadow_readonly_child() {
        rustix::process::chroot(std::path::PathBuf::from(
            std::env::var_os("R5_ROOT").unwrap(),
        ))
        .unwrap();
        std::env::set_current_dir("/").unwrap();
        let source = std::path::PathBuf::from("/journal/ledger.sqlite");
        let phase = std::env::var("R5_PHASE").unwrap();
        if phase == "missing" {
            assert!(Ledger::open_read_only(&source).is_err());
            return;
        }
        let reader = Ledger::open_read_only(&source).unwrap();
        assert_eq!(
            page(&reader, 0).unwrap().len(),
            if phase == "concurrent" { 2 } else { 1 }
        );
        if phase == "concurrent" {
            let sync = std::path::PathBuf::from("/sync");
            fs::write(sync.join("ready"), b"").unwrap();
            wait_for(&sync.join("done"));
            assert_eq!(page(&reader, 0).unwrap().len(), 3);
        }
        assert!(fs::write(source.parent().unwrap().join("forbidden"), b"x").is_err());
    }
    #[test]
    fn vej_shadow_retention_empty_batches_and_idle_reader() {
        use crate::ledger::{DecisionOutcome, Payload, RuleCode, Trust};
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = d.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let source = d.path().join("journal/ledger.sqlite");
        let mut ledger = Ledger::open_owned(&source, owner).unwrap();
        ledger
            .append(
                "node",
                "change-set",
                Trust::Untrusted,
                Payload::Decision {
                    task: "SECRET".into(),
                    outcome: DecisionOutcome::Deny,
                    rule: RuleCode::PolicyDenied,
                    detail: None,
                    reservation: None,
                    request: "SECRET".into(),
                    operation_digest: None,
                },
                None,
            )
            .unwrap();
        let spool = d.path().join("spool");
        export_owned(&source, &spool, owner).unwrap();
        assert_eq!(read_cursor(&spool.join("cursor")).unwrap(), 1);
        assert!(segments(&spool).unwrap().is_empty());
        let generation = fs::metadata(&spool).unwrap().modified().unwrap();
        export_owned(&source, &spool, owner).unwrap();
        assert_eq!(
            fs::metadata(&spool).unwrap().modified().unwrap(),
            generation
        );
        let old = spool.join("00000000000000000001.jsonl");
        checkpoint_mode(&old, b"", 0o644).unwrap();
        let now = std::time::SystemTime::now();
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_times(
                fs::FileTimes::new().set_modified(
                    now.checked_sub(RETENTION + std::time::Duration::from_secs(1))
                        .unwrap(),
                ),
            )
            .unwrap();
        let recent = spool.join("00000000000000000002.jsonl");
        checkpoint_mode(&recent, b"", 0o644).unwrap();
        prune(&segments(&spool).unwrap(), now).unwrap();
        assert!(!old.exists());
        assert!(recent.exists());
        fs::write(spool.join("00000000000000000099.tmp"), b"invalid").unwrap();
        let mut reader = Reader::default();
        assert_eq!(reader.read(&spool, 0).unwrap().len(), 1);
        assert!(reader.read(&spool, 2).unwrap().is_empty());
        let tick = fs::metadata(&spool).unwrap().modified().unwrap();
        checkpoint_mode(&spool.join("00000000000000000003.jsonl"), b"", 0o644).unwrap();
        fs::File::open(&spool)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(tick))
            .unwrap();
        assert_eq!(reader.read(&spool, 2).unwrap().len(), 1);
        checkpoint_mode(&spool.join("00000000000000000004.jsonl"), b"", 0o644).unwrap();
        fs::File::open(&spool)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(tick))
            .unwrap();
        assert_eq!(reader.read(&spool, 3).unwrap().len(), 1);
    }
    #[test]
    fn vej_shadow_all_filter_branches() {
        for (kind, actor, payload, expected) in [
            (
                "snapshot",
                "node",
                r#"{"event":"restore_started"}"#,
                "restore",
            ),
            (
                "approval",
                "node",
                r#"{"operation":"budget"}"#,
                "budget_raise",
            ),
            ("decision", "change-set", "{}", "change_set"),
        ] {
            let mut row = serde_json::json!({"id":1,"trust":"trusted","kind":kind,"actor":actor,"payload":payload});
            assert_eq!(
                serde_json::to_value(filtered(&row).unwrap()).unwrap()["action"],
                expected
            );
            row["trust"] = "untrusted".into();
            assert!(filtered(&row).is_none());
        }
    }
    #[test]
    fn vej_shadow_export_rotates_real_journal_and_resumes() {
        use crate::ledger::{Payload, Trust};
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = d.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let source = d.path().join("source/ledger.sqlite");
        let mut ledger = Ledger::open_owned(&source, owner).unwrap();
        let spool = d.path().join("spool");
        for n in 0..101 {
            ledger
                .append(
                    "host",
                    "change-set",
                    Trust::Trusted,
                    Payload::Decision {
                        task: "SECRET".into(),
                        outcome: crate::ledger::DecisionOutcome::Deny,
                        rule: crate::ledger::RuleCode::PolicyDenied,
                        detail: Some("SECRET".into()),
                        reservation: None,
                        request: "SECRET".into(),
                        operation_digest: None,
                    },
                    None,
                )
                .unwrap();
            if n == 29 {
                export_owned(&source, &spool, owner).unwrap();
                // Crash after publishing end 30 but before cursor commit; source grows.
                fs::remove_file(spool.join("cursor")).unwrap();
            }
        }
        export_owned(&source, &spool, owner).unwrap();
        let pages = read(&spool, 0).unwrap();
        assert_eq!(pages.len(), 3);
        assert_eq!(pages.iter().map(|(_, e)| e.len()).sum::<usize>(), 101);
        export_owned(&source, &spool, owner).unwrap();
        assert_eq!(read(&spool, 0).unwrap().len(), 3);
        assert!(read(&spool, 101).unwrap().is_empty());
    }
    #[test]
    fn vej_shadow_spool_filter_rotation_and_cursor() {
        let d = tempfile::tempdir().unwrap();
        assert!(read(&d.path().join("absent"), 0).unwrap().is_empty());
        let guest = serde_json::json!({"id":1,"trust":"untrusted","kind":"tenant_request","payload":"SECRET"});
        assert!(filtered(&guest).is_none());
        let host = serde_json::json!({"id":2,"trust":"trusted","kind":"approval","node":"SECRET","actor":"SECRET","payload":r#"{"operation":"restore","task":"SECRET"}"#});
        let event = filtered(&host).unwrap();
        let bytes = serde_json::to_vec(&event).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("SECRET"));
        for end in [2, 52] {
            checkpoint(
                &d.path().join(format!("{end:020}.jsonl")),
                &[bytes.clone(), b"\n".to_vec()].concat(),
            )
            .unwrap();
        }
        assert_eq!(read(d.path(), 0).unwrap().len(), 2);
        let cursor = d.path().join("reader.cursor");
        checkpoint(&cursor, b"2").unwrap();
        assert_eq!(
            read(d.path(), read_cursor(&cursor).unwrap()).unwrap().len(),
            1
        );
        checkpoint(&cursor, b"52").unwrap();
        assert!(
            read(d.path(), read_cursor(&cursor).unwrap())
                .unwrap()
                .is_empty()
        );
        fs::write(cursor, b"broken").unwrap();
        assert!(read_cursor(&d.path().join("reader.cursor")).is_err());
    }
}
