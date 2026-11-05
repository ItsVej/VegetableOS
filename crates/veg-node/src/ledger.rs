//! Boot-time migration uses exactly the same serialized path as node writers.
use std::path::Path;
use veg_common::ledger::Ledger;

pub(crate) fn migrate(path: &Path, owner: (u32, u32)) -> Result<(), String> {
    match Ledger::open_owned_typed(path, owner) {
        Err(e @ veg_common::ledger::OpenError::NewerSchema) => {
            eprintln!("ledger migration skipped: {e}; readers will refuse this schema");
            Ok(())
        }
        result => result.map(drop).map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) fn old_ledger() -> (tempfile::TempDir, std::path::PathBuf, (u32, u32)) {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let m = dir.path().metadata().unwrap();
    let owner = (m.uid(), m.gid());
    let path = dir.path().join("private/ledger.sqlite");
    migrate(&path, owner).unwrap();
    // Exact v6 schema: v7/v8 add kinds, v9/v10 only change payload schemas.
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("DELETE FROM record_kinds WHERE kind IN ('shadow_observation','scoring_consent','attention_comparison','attention_outcome','usage','work_prompt'); PRAGMA user_version=6;").unwrap();
    (dir, path, owner)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn boot_migrates_v6_idempotently_with_an_open_writer() {
        let (_dir, path, owner) = old_ledger();
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(0,'node','test','trusted','task','{\"task\":\"t\",\"workspace\":\"w\",\"template\":\"rust\",\"state\":\"completed\"}');").unwrap();
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        let other_path = path.clone();
        let worker = std::thread::spawn(move || migrate(&other_path, owner));
        std::thread::sleep(std::time::Duration::from_millis(50));
        conn.execute_batch("COMMIT").unwrap();
        worker.join().unwrap().unwrap();
        migrate(&path, owner).unwrap();
        assert_eq!(
            Ledger::open_read_only_owned(&path, owner)
                .unwrap()
                .page(0, 10)
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn newer_schema_leaves_node_reachable_but_readers_refuse() {
    let (_dir, path, owner) = old_ledger();
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA user_version=999").unwrap();
    migrate(&path, owner).unwrap();
    assert!(Ledger::open_read_only_owned(&path, owner).is_err());
    assert_eq!(
        conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        999
    );
}
