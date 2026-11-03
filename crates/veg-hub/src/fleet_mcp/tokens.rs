//! Root-local issuance; SQLite transactions make revocation and rate budgets durable.
use super::{fail, identifier};
use axum::http::StatusCode;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
};
pub(super) fn secure(path: &Path, directory: bool) -> Result<(), std::io::Error> {
    let m = fs::symlink_metadata(path)?;
    if m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o077 != 0
        || m.is_symlink()
        || if directory {
            !m.is_dir()
        } else {
            !m.is_file() || m.nlink() != 1
        }
    {
        return Err(std::io::Error::other("unsafe fleet MCP state"));
    }
    Ok(())
}
pub(super) fn open(root: &Path) -> Result<Connection, Box<dyn std::error::Error>> {
    match fs::DirBuilder::new().mode(0o700).create(root) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    secure(root, true)?;
    for ancestor in root.ancestors().skip(1) {
        let m = fs::symlink_metadata(ancestor)?;
        if !m.is_dir()
            || m.mode() & 0o022 != 0
            || (m.uid() != 0 && m.uid() != rustix::process::geteuid().as_raw())
        {
            return Err("unsafe fleet MCP ancestor".into());
        }
    }
    let path = root.join("clients.sqlite");
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(f) => f.sync_all()?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    secure(&path, false)?;
    let c = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    c.busy_timeout(std::time::Duration::from_secs(2))?;
    c.execute_batch("PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS clients(name TEXT PRIMARY KEY, hash TEXT NOT NULL UNIQUE, revoked INTEGER NOT NULL DEFAULT 0, window INTEGER NOT NULL DEFAULT 0, used INTEGER NOT NULL DEFAULT 0); CREATE TABLE IF NOT EXISTS budgets(name TEXT NOT NULL, panic INTEGER NOT NULL, window INTEGER NOT NULL, used INTEGER NOT NULL, PRIMARY KEY(name,panic)); CREATE TABLE IF NOT EXISTS denied(identity TEXT PRIMARY KEY, window INTEGER NOT NULL, suppressed INTEGER NOT NULL);")?;
    Ok(c)
}
pub(super) fn issue(root: &Path, name: &str) -> Result<String, Box<dyn std::error::Error>> {
    if !identifier(name) {
        return Err("invalid client name".into());
    }
    let c = open(root)?;
    if c.query_row("SELECT count(*) FROM clients", [], |r| r.get::<_, i64>(0))? >= 128 {
        return Err("client capacity reached".into());
    }
    let token = veg_common::identity::random_hex(32)?;
    c.execute(
        "INSERT INTO clients(name,hash) VALUES (?1,?2)",
        params![name, veg_common::identity::digest_hex(token.as_bytes())],
    )?;
    Ok(token.to_string())
}
pub(super) fn revoke(root: &Path, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    let c = open(root)?;
    if c.execute(
        "UPDATE clients SET revoked=1 WHERE name=?1 AND revoked=0",
        [name],
    )? != 1
    {
        return Err("unknown or already revoked client".into());
    }
    Ok(())
}
pub(super) fn authorize(root: &Path, token: &str) -> Result<String, StatusCode> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StatusCode::FORBIDDEN);
    }
    open(root)
        .map_err(fail)?
        .query_row(
            "SELECT name FROM clients WHERE hash=?1 AND revoked=0",
            [veg_common::identity::digest_hex(token.as_bytes())],
            |r| r.get(0),
        )
        .map_err(|_| StatusCode::FORBIDDEN)
}
pub(super) fn minute() -> Result<i64, StatusCode> {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(fail)?
            .as_secs()
            / 60,
    )
    .map_err(fail)
}
pub(super) fn budget(root: &Path, name: &str, panic: bool, now: i64) -> Result<(), StatusCode> {
    let mut c = open(root).map_err(fail)?;
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(fail)?;
    let changed = tx.execute("INSERT INTO budgets(name,panic,window,used) VALUES (?1,?2,?3,1) ON CONFLICT(name,panic) DO UPDATE SET window=?3,used=CASE WHEN window=?3 THEN used+1 ELSE 1 END WHERE window<>?3 OR used<?4", params![name,panic,now,if panic {600} else {60}]).map_err(fail)?;
    tx.commit().map_err(fail)?;
    if changed == 1 {
        Ok(())
    } else {
        Err(StatusCode::TOO_MANY_REQUESTS)
    }
}
// One immediate row per identity/minute; the next window reports suppressed attempts.
pub(super) fn denied(root: &Path, identity: &str, now: i64) -> Result<Option<String>, StatusCode> {
    let mut c = open(root).map_err(fail)?;
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(fail)?;
    let previous = tx
        .query_row(
            "SELECT window,suppressed FROM denied WHERE identity=?1",
            [identity],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(fail)?;
    let detail = match previous {
        Some((window, _)) if window == now => {
            tx.execute(
                "UPDATE denied SET suppressed=suppressed+1 WHERE identity=?1",
                [identity],
            )
            .map_err(fail)?;
            None
        }
        previous => {
            let suppressed = previous.map_or(0, |(_, n)| n);
            tx.execute("INSERT INTO denied VALUES (?1,?2,0) ON CONFLICT(identity) DO UPDATE SET window=?2,suppressed=0", params![identity,now]).map_err(fail)?;
            Some(format!(
                "authentication.suppressed_previous_minute.{suppressed}"
            ))
        }
    };
    tx.commit().map_err(fail)?;
    Ok(detail)
}

// Only this fixed first-party identity may be rotated; the closed TOOLS surface
// except panic is its full scope, with no owner session, approval or arbitrary command authority.
pub(super) fn rotate_operator(root: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let c = open(root)?;
    let token = veg_common::identity::random_hex(32)?;
    c.execute("INSERT INTO clients(name,hash) VALUES ('operator',?1) ON CONFLICT(name) DO UPDATE SET hash=?1,revoked=0", [veg_common::identity::digest_hex(token.as_bytes())])?;
    Ok(token.to_string())
}
