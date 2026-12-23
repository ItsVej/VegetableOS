//! The hub has a fresh recovery copy of itself locked every hour, and at once when a machine
//! joins or leaves or the passkey changes. Members fetch it.
//! See `veg_common::recovery` for what it holds and who can open it.
use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use veg_common::recovery::{KEY, MAX_STATE, STATE, encode};
use zeroize::Zeroizing;

const EVERY: Duration = Duration::from_hours(1);
/// Without a code yet, or after a failure.
const SOON: Duration = Duration::from_mins(5);

#[derive(Debug, Default)]
pub struct Recovery(Mutex<Now>);
#[derive(Debug, Default)]
struct Now {
    copy: Option<Copy>,
    /// Members take up to a minute to fetch a new copy, and the one before is as good.
    previous: Option<String>,
    problem: Option<String>,
    /// Which copy each member said it has.
    holders: BTreeMap<String, String>,
}
#[derive(Clone, Debug)]
struct Copy {
    bytes: Arc<[u8]>,
    digest: String,
    made: u64,
}
impl Recovery {
    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// Note what a member has, and tell it what is current.
    pub fn compare(&self, node: &str, has: Option<String>) -> Option<String> {
        let mut now = self.now();
        if let Some(has) = has.filter(|h| veg_common::install_config::fleet::valid_hex(h, 32)) {
            now.holders.insert(node.to_owned(), has);
        }
        now.copy.as_ref().map(|c| c.digest.clone())
    }
    pub fn forget(&self, node: &str) {
        self.now().holders.remove(node);
    }
    /// For a member to keep.
    pub fn current(&self) -> Option<Value> {
        self.now()
            .copy
            .as_ref()
            .map(|c| json!({"copy": encode(&c.bytes)}))
    }
    fn made(&self, result: Result<Option<Vec<u8>>, String>, time: u64) -> Duration {
        let mut now = self.now();
        match result {
            Ok(Some(bytes)) => {
                now.previous = now.copy.take().map(|c| c.digest);
                now.copy = Some(Copy {
                    digest: veg_common::identity::digest_hex(&bytes),
                    bytes: bytes.into(),
                    made: time,
                });
                now.problem = None;
                return EVERY;
            }
            Ok(None) => {
                now.copy = None;
                now.problem = None;
            }
            // The last good copy stays: it is old, not wrong.
            Err(error) => {
                eprintln!("recovery copy: {error}");
                now.problem = Some(error);
            }
        }
        SOON
    }
    /// What the owner needs to know.
    fn status(&self) -> Value {
        let now = self.now();
        let held_by: Vec<_> = now
            .copy
            .iter()
            .flat_map(|copy| {
                now.holders
                    .iter()
                    .filter(|(_, digest)| {
                        **digest == copy.digest || now.previous.as_ref() == Some(digest)
                    })
                    .map(|(node, _)| node.as_str())
            })
            .collect();
        json!({
            "saved_at": now.copy.as_ref().map(|c| c.made),
            "held_by": held_by,
            "problem": now.problem,
        })
    }
}

/// Copy this hub's own files. The adoption database is live, so `SQLite` writes a clean one.
fn state(dir: &Path) -> Result<BTreeMap<&'static str, Zeroizing<String>>, String> {
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut state = BTreeMap::new();
    let mut size = 0;
    for name in STATE {
        let mut path = dir.join(name);
        // Without its list of machines a copy is worse than the one before it.
        if name != STATE[0] && !path.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        if path.extension().is_some_and(|e| e == "sqlite") {
            let clean = scratch.path().join(name);
            rusqlite::Connection::open_with_flags(
                &path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
            )
            .and_then(|db| {
                db.busy_timeout(Duration::from_secs(5))?;
                db.execute("VACUUM INTO ?1", [clean.to_string_lossy()])?;
                // A stick revoked after this copy was made must not work again after a restore.
                rusqlite::Connection::open(&clean)?.execute("DELETE FROM credentials", [])
            })
            .map_err(|e| format!("{name}: {e}"))?;
            path = clean;
        }
        let bytes = Zeroizing::new(std::fs::read(&path).map_err(|e| format!("{name}: {e}"))?);
        if size + bytes.len() > MAX_STATE {
            if name == STATE[0] {
                return Err("this fleet is too large for a recovery copy".into());
            }
            // Better a copy without it than none at all.
            eprintln!("recovery copy: no room for {name}");
            continue;
        }
        size += bytes.len();
        state.insert(name, Zeroizing::new(encode(&bytes)));
    }
    Ok(state)
}
fn make(dir: &Path) -> Result<Option<Vec<u8>>, String> {
    let state: BTreeMap<_, _> = state(dir)?
        .into_iter()
        .map(|(name, content)| (name, content.to_string()))
        .collect();
    let answer = crate::privilege::control("recovery-copy", &json!({"state": state}))?;
    let Some(copy) = answer["copy"].as_str() else {
        return Ok(None);
    };
    veg_common::recovery::decode(copy)
        .map(|bytes| Some(bytes.to_vec()))
        .map_err(str::to_owned)
}
/// Which machines belong to the fleet. A copy without one of them would lock it out.
fn machines(dir: &Path) -> rusqlite::Result<String> {
    let db = rusqlite::Connection::open_with_flags(
        dir.join("adoption.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.query_row(
        "SELECT ifnull(group_concat(fingerprint), '') FROM
         (SELECT fingerprint FROM machines WHERE client IS NOT NULL ORDER BY fingerprint)",
        [],
        |row| row.get(0),
    )
}
pub async fn keep(recovery: Arc<Recovery>, dir: &'static Path) {
    // Only root reads the key; anyone may see that the owner changed it.
    let modified = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|file| file.modified())
            .ok()
    };
    let changed = || modified(&Path::new("/").join(KEY));
    let fleet = || (modified(Path::new(crate::owner::PIN)), machines(dir).ok());
    loop {
        let (key, before) = (changed(), fleet());
        let result = tokio::task::spawn_blocking(move || make(dir))
            .await
            .unwrap_or_else(|_| Err("stopped".into()));
        let mut wait = recovery.made(result, crate::rollup::now().unsigned_abs());
        while !wait.is_zero() {
            let pause = wait.min(Duration::from_mins(1));
            tokio::time::sleep(pause).await;
            wait -= pause;
            if changed() != key {
                // The new code opens none of the copies so far.
                *recovery.now() = Now::default();
                break;
            }
            if fleet() != before {
                break;
            }
        }
    }
}
pub fn router(recovery: Arc<Recovery>) -> Router {
    Router::new()
        .route("/owner/recovery", get(status))
        .route("/owner/recovery/copy", get(download))
        .with_state(recovery)
}
async fn status(State(recovery): State<Arc<Recovery>>) -> Json<Value> {
    Json(recovery.status())
}
/// Safe to hand out: without the owner's recovery code it is noise.
async fn download(State(recovery): State<Arc<Recovery>>) -> axum::response::Response {
    let Some(copy) = recovery.now().copy.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"vegetableos-hub.recovery\"",
            ),
        ],
        copy.bytes.to_vec(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_new_member_calls_for_a_new_copy_but_a_report_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("adoption.sqlite")).unwrap();
        let change = |sql: &str| {
            db.execute_batch(sql).unwrap();
            machines(dir.path()).unwrap()
        };
        let one = change(
            "CREATE TABLE machines(fingerprint, client, last_seen);
             INSERT INTO machines VALUES('a', x'01', 1), ('asks', NULL, NULL);",
        );
        assert_eq!(change("UPDATE machines SET last_seen=2"), one);
        assert_ne!(
            change("UPDATE machines SET client=x'02' WHERE client IS NULL"),
            one
        );
        assert_eq!(change("DELETE FROM machines WHERE fingerprint='asks'"), one);
    }
    #[test]
    fn a_running_hub_can_be_copied_and_only_known_files_are() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("adoption.sqlite")).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE t(x); INSERT INTO t VALUES(7);
             CREATE TABLE credentials(id); INSERT INTO credentials VALUES('stick');",
        )
        .unwrap();
        std::fs::create_dir(dir.path().join("push")).unwrap();
        std::fs::write(dir.path().join("push/vapid.pk8"), b"key").unwrap();
        std::fs::write(dir.path().join("monitoring.sqlite"), b"history").unwrap();
        let state = state(dir.path()).unwrap();
        assert_eq!(
            state.keys().copied().collect::<Vec<_>>(),
            ["adoption.sqlite", "push/vapid.pk8"]
        );
        // The copy holds what the write-ahead log still had.
        let copy = dir.path().join("copy");
        std::fs::write(
            &copy,
            veg_common::recovery::decode(&state["adoption.sqlite"]).unwrap(),
        )
        .unwrap();
        let (x, sticks): (i64, i64) = rusqlite::Connection::open(copy)
            .unwrap()
            .query_row(
                "SELECT x, (SELECT count(*) FROM credentials) FROM t",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((x, sticks), (7, 0));
        assert!(super::state(dir.path().join("push").as_path()).is_err());
        std::fs::write(dir.path().join("instructions.json"), vec![0; MAX_STATE]).unwrap();
        let state = super::state(dir.path()).unwrap();
        assert_eq!(
            state.keys().copied().collect::<Vec<_>>(),
            ["adoption.sqlite", "push/vapid.pk8"]
        );
    }
    #[test]
    fn the_owner_sees_who_holds_the_current_copy() {
        let recovery = Recovery::default();
        assert_eq!(recovery.compare("pumpkin", None), None);
        assert_eq!(recovery.made(Ok(None), 1), SOON);
        assert_eq!(recovery.status()["saved_at"], Value::Null);
        assert_eq!(recovery.made(Ok(Some(b"one".to_vec())), 2), EVERY);
        let current = recovery.compare("pumpkin", None).unwrap();
        assert_eq!(recovery.status()["held_by"], json!([]));
        recovery.compare("pumpkin", Some(current.clone()));
        recovery.compare("garlic", Some("0".repeat(64)));
        assert_eq!(recovery.status()["held_by"], json!(["pumpkin"]));
        // Everybody still has the last one while they fetch the next.
        assert_eq!(recovery.made(Ok(Some(b"two".to_vec())), 2), EVERY);
        assert_eq!(recovery.status()["held_by"], json!(["pumpkin"]));
        let current = recovery.compare("pumpkin", None).unwrap();
        // A failure keeps the old copy and says so.
        assert_eq!(recovery.made(Err("disk".into()), 3), SOON);
        assert_eq!(recovery.status()["problem"], "disk");
        assert_eq!(recovery.status()["saved_at"], 2);
        assert_eq!(recovery.compare("pumpkin", None), Some(current));
    }
}
