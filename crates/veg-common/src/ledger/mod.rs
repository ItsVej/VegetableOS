//! Host-only append-only journal. Trust describes provenance, never authority.
//! Root can change SQLite files or drop triggers: this is not tamper-proof storage.
mod schema;
pub mod spool;
mod types;
pub use types::*;

use rusqlite::{Connection, params};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Closed status for readers; only a host writer may advance the schema.
pub const MIGRATION_REQUIRED: &str =
    "ledger not yet migrated; run sudo veg-node ledger migrate on the ledger host";

pub const DEFAULT_PATH: &str = "/var/lib/vegetableos/ledger.sqlite";

/// Typed open failure for boot migration policy.
#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    NewerSchema,
    Other(String),
}
impl From<String> for OpenError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}
impl From<&str> for OpenError {
    fn from(message: &str) -> Self {
        Self::Other(message.into())
    }
}
impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NewerSchema => {
                f.write_str("ledger schema is newer than this binary; refusing downgrade")
            }
            Self::Other(message) => f.write_str(message),
        }
    }
}
#[derive(Debug)]
pub struct Ledger {
    conn: Connection,
}

fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|e| e.to_string())
}

/// Refuse links, wrong owners and permissive pre-existing state. Ancestors must
/// be host-owned and not writable by group/other. Never chmod an existing tree.
fn secure_path(path: &Path, owner: (u32, u32), mode: u32, directory: bool) -> Result<(), String> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if m.uid() != owner.0
        || m.gid() != owner.1
        || m.mode() & 0o777 != mode
        || (if directory {
            !m.is_dir()
        } else {
            !m.is_file() || m.nlink() != 1
        })
    {
        return Err(format!("insecure ledger path: {}", path.display()));
    }
    Ok(())
}

impl Ledger {
    /// Open root:root 0600 state in a root:root 0700 directory. Host components
    /// only: never expose this method or its path through a guest mount or API.
    /// # Errors
    /// Returns an error for insecure paths, permission failures or incompatible schema.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_owned(path, (0, 0))
    }

    /// Open an existing ledger without creating or migrating it.
    /// # Errors
    /// Rejects insecure paths and any schema version other than this binary's.
    pub fn open_read_only(path: &Path) -> Result<Self, String> {
        Self::open_read_only_owned(path, (0, 0))
    }

    /// Read an existing host-component ledger with an explicit owner.
    /// Uses normal SQLite read-only WAL handling, never immutable=1 on live files.
    /// # Errors
    /// Rejects unsafe paths, ownership, schema versions and database failures.
    pub fn open_read_only_owned(path: &Path, owner: (u32, u32)) -> Result<Self, String> {
        Self::open_mode(path, owner, true).map_err(|e| e.to_string())
    }

    /// Open host-only state owned by an explicit uid/gid (for host integrations
    /// and unprivileged tests). Production node state must use `open`.
    /// # Errors
    /// Rejects insecure paths, permission failures and incompatible schemas.
    pub fn open_owned(path: &Path, owner: (u32, u32)) -> Result<Self, String> {
        Self::open_owned_typed(path, owner).map_err(|e| e.to_string())
    }

    /// Open a writer with typed schema compatibility errors.
    /// # Errors
    /// Refuses insecure paths, incompatible schemas and database failures.
    pub fn open_owned_typed(path: &Path, owner: (u32, u32)) -> Result<Self, OpenError> {
        Self::open_mode(path, owner, false)
    }

    fn open_mode(path: &Path, owner: (u32, u32), read_only: bool) -> Result<Self, OpenError> {
        if !path.is_absolute() {
            return Err("ledger path must be absolute".into());
        }
        let parent = path.parent().ok_or("ledger requires a parent directory")?;
        for ancestor in parent.ancestors().skip(1) {
            let m = fs::symlink_metadata(ancestor).map_err(|e| e.to_string())?;
            if !m.is_dir() || m.uid() != owner.0 && m.uid() != 0 || m.mode() & 0o022 != 0 {
                return Err("insecure ledger ancestor".into());
            }
        }
        if !read_only {
            match fs::DirBuilder::new().mode(0o700).create(parent) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.to_string().into()),
            }
        }
        secure_path(parent, owner, 0o700, true)?;
        if !read_only {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
            {
                Ok(f) => f.sync_all().map_err(|e| e.to_string())?,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.to_string().into()),
            }
        }
        secure_path(path, owner, 0o600, false)?;
        for suffix in ["-wal", "-shm", "-journal"] {
            let sidecar = std::path::PathBuf::from(format!("{}{suffix}", path.display()));
            if fs::symlink_metadata(&sidecar).is_ok() {
                secure_path(&sidecar, owner, 0o600, false)?;
            }
        }
        let mut conn = Connection::open_with_flags(
            path,
            (if read_only {
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            } else {
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            }) | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|e| e.to_string())?;
        // FULL-synchronous writers can hold/reacquire the write lock for more
        // than five seconds on busy disks. SQLite's native bounded backoff also
        // covers append's BEGIN IMMEDIATE, without replaying a committed event.
        conn.busy_timeout(Duration::from_secs(60))
            .map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")
            .map_err(|e| e.to_string())?;
        // Concurrent first opens may race during WAL conversion; SQLite can
        // return BUSY without invoking its busy handler for this lock upgrade.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mode: String = loop {
            match conn.query_row(
                if read_only {
                    "PRAGMA journal_mode"
                } else {
                    "PRAGMA journal_mode=WAL"
                },
                [],
                |r| r.get(0),
            ) {
                Ok(mode) => break mode,
                Err(rusqlite::Error::SqliteFailure(e, _))
                    if matches!(
                        e.code,
                        rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                    ) && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e.to_string().into()),
            }
        };
        if mode != "wal" {
            return Err("ledger requires WAL journal mode".into());
        }
        if read_only {
            schema::check_version(&conn)?;
        } else {
            conn.execute_batch("PRAGMA synchronous=FULL;")
                .map_err(|e| e.to_string())?;
            schema::migrate(&mut conn)?;
        }
        Ok(Self { conn })
    }

    /// Append a validated typed event. Corrections retain the original record.
    /// Callers choose trust from the source, never from a guest/model claim.
    /// # Errors
    /// Rejects invalid payloads, identifiers, correction references and database failures.
    pub fn append(
        &mut self,
        node: &str,
        actor: &str,
        trust: Trust,
        data: Payload,
        corrects: Option<i64>,
    ) -> Result<i64, String> {
        data.validate(trust)?;
        if !identifier(node) || !identifier(actor) {
            return Err("invalid node or component identifier".into());
        }
        let value = serde_json::to_value(data).map_err(|e| e.to_string())?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        if let Some(id) = corrects {
            let valid: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM records r WHERE r.id=?1 AND r.kind=?2 AND (r.trust='untrusted' OR ?3='trusted') AND NOT EXISTS(SELECT 1 FROM records WHERE corrects=r.id))", params![id, value["kind"].as_str(), if trust == Trust::Trusted { "trusted" } else { "untrusted" }], |r| r.get(0)).map_err(|e| e.to_string())?;
            if !valid {
                return Err("invalid correction target, kind, trust or duplicate".into());
            }
        }
        tx.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload,corrects) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![i64::try_from(now()?).map_err(|e| e.to_string())?, node, actor, match trust { Trust::Trusted => "trusted", Trust::Untrusted => "untrusted" }, value["kind"].as_str(), value["payload"].to_string(), corrects]).map_err(|e| e.to_string())?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|e| e.to_string())?;
        Ok(id)
    }

    /// Read all records for an actor in stable id order, independent of the clock.
    /// # Errors
    /// Rejects corrupt records and database failures.
    pub fn records_for_actor(&self, actor: &str) -> Result<Vec<Record>, String> {
        let mut stmt = self.conn.prepare("SELECT id,timestamp_utc,node,actor,trust,kind,payload,corrects FROM records WHERE actor = ?1 ORDER BY id").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![actor], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.map(|row| {
            let (id, timestamp_utc, node, actor, trust, kind, payload, corrects) = row.map_err(|e| e.to_string())?;
            let trust = match trust.as_str() { "trusted" => Trust::Trusted, "untrusted" => Trust::Untrusted, _ => return Err("invalid trust tag".into()) };
            let data: Payload = serde_json::from_value(serde_json::json!({"kind": kind,"payload": serde_json::from_str::<serde_json::Value>(&payload).map_err(|e| e.to_string())?})).map_err(|e| e.to_string())?;
            data.validate(trust)?;
            Ok(Record { id,timestamp_utc: u64::try_from(timestamp_utc).map_err(|e| e.to_string())?,node,actor,trust,corrects,data })
        }).collect()
    }

    /// Atomically append a bounded batch of guest egress observations.
    /// The workspace is the actor; at most eight requests per rolling minute.
    /// # Errors
    /// Rejects unsafe identifiers, payloads, rate excess or database failures.
    pub fn append_egress(
        &mut self,
        node: &str,
        workspace: &str,
        data: &[Payload],
    ) -> Result<i64, String> {
        if !identifier(node) || !identifier(workspace) {
            return Err("invalid node or workspace".into());
        }
        let timestamp = i64::try_from(now()?).map_err(|e| e.to_string())?;
        for payload in data {
            payload.validate(Trust::Untrusted)?;
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let count: i64 = tx.query_row("SELECT count(*) FROM records WHERE node=?1 AND actor=?2 AND kind='approval' AND json_extract(payload,'$.operation')='egress' AND timestamp_utc>?3",
            params![node, workspace, timestamp - 60], |r| r.get(0)).map_err(|e| e.to_string())?;
        if count >= 8 {
            return Err("workspace egress request rate exceeded".into());
        }
        for payload in data {
            let value = serde_json::to_value(payload).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES (?1,?2,?3,'untrusted',?4,?5)",
                params![timestamp,node,workspace,value["kind"].as_str(),value["payload"].to_string()]).map_err(|e| e.to_string())?;
        }
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|e| e.to_string())?;
        Ok(id)
    }

    /// Trusted publisher request lookup across all days for durable replay rejection.
    /// # Errors
    /// Returns database errors; callers serialize check-and-append with their host lock.
    pub fn publisher_request_seen(&self, node: &str, request: &str) -> Result<bool, String> {
        self.conn.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE node=?1 AND actor='publisher' AND trust='trusted' AND kind IN ('decision','publish_binding') AND json_extract(payload,'$.request')=?2)", params![node, request], |r| r.get(0)).map_err(|e| e.to_string())
    }

    /// Read a bounded page by id, without accepting SQL or loading an entire day.
    /// # Errors
    /// Rejects invalid bounds, corrupt rows or database failures.
    pub fn page(&self, after: i64, limit: u32) -> Result<Vec<serde_json::Value>, String> {
        if after < 0 || !(1..=50).contains(&limit) {
            return Err("invalid ledger page bounds".into());
        }
        let mut stmt = self.conn.prepare("SELECT id,timestamp_utc,node,actor,trust,kind,payload FROM records WHERE id>?1 ORDER BY id LIMIT ?2").map_err(|e|e.to_string())?;
        let rows = stmt
            .query_map(params![after, limit], |r| {
                Ok(serde_json::json!({
                    "id":r.get::<_,i64>(0)?, "timestamp_utc":r.get::<_,i64>(1)?,
                    "node":r.get::<_,String>(2)?, "actor":r.get::<_,String>(3)?,
                    "trust":r.get::<_,String>(4)?, "kind":r.get::<_,String>(5)?,
                    "payload":r.get::<_,String>(6)?
                }))
            })
            .map_err(|e| e.to_string())?;
        let mut page = Vec::new();
        let mut bytes = 0;
        for row in rows {
            let mut row = row.map_err(|e| e.to_string())?;
            if row.to_string().len() > 48 * 1024 {
                // Preserve the cursor and trust, without allowing oversized metadata to defeat the cap.
                row = serde_json::json!({"id":row["id"],"trust":row["trust"],"truncated":true,"notice":"Oversized ledger row omitted"});
            }
            bytes += row.to_string().len();
            if bytes > 48 * 1024 {
                break;
            }
            page.push(row);
        }
        Ok(page)
    }

    /// Stable id order within a UTC day (days since the Unix epoch).
    /// # Errors
    /// Rejects out-of-range days, corrupt records and database failures.
    pub fn records_for_day(&self, utc_day: u64) -> Result<Vec<Record>, String> {
        let start = utc_day.checked_mul(86400).ok_or("day overflow")?;
        let end = start
            .checked_add(86400)
            .filter(|n| *n <= i64::MAX.cast_unsigned())
            .ok_or("day overflow")?;
        let mut stmt = self.conn.prepare("SELECT id,timestamp_utc,node,actor,trust,kind,payload,corrects FROM records WHERE timestamp_utc >= ?1 AND timestamp_utc < ?2 ORDER BY id").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(
                params![
                    i64::try_from(start).map_err(|e| e.to_string())?,
                    i64::try_from(end).map_err(|e| e.to_string())?
                ],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                    ))
                },
            )
            .map_err(|e| e.to_string())?;
        rows.map(|row| {
            let (id, timestamp_utc, node, actor, trust, kind, payload, corrects) = row.map_err(|e| e.to_string())?;
            let trust = match trust.as_str() { "trusted" => Trust::Trusted, "untrusted" => Trust::Untrusted, _ => return Err("invalid trust tag".into()) };
            let data: Payload = serde_json::from_value(serde_json::json!({"kind": kind,"payload": serde_json::from_str::<serde_json::Value>(&payload).map_err(|e| e.to_string())?})).map_err(|e| e.to_string())?;
            data.validate(trust)?;
            Ok(Record { id,timestamp_utc: u64::try_from(timestamp_utc).map_err(|e| e.to_string())?,node,actor,trust,corrects,data })
        }).collect()
    }
}

#[cfg(test)]
mod tests;
