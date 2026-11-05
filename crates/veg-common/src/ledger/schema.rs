use rusqlite::Connection;

// One ordered forward-only migration list. Every prefix is tested as an upgrade source.
pub(super) const MIGRATIONS: &[&str] = &[
    "CREATE TABLE records (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        timestamp_utc INTEGER NOT NULL CHECK(timestamp_utc >= 0),
        node TEXT NOT NULL CHECK(length(node) > 0),
        actor TEXT NOT NULL CHECK(length(actor) > 0),
        trust TEXT NOT NULL CHECK(trust IN ('trusted','untrusted')),
        kind TEXT NOT NULL CHECK(kind IN ('task','decision','reservation','approval','publish_binding','snapshot','vej_score')),
        payload TEXT NOT NULL CHECK(json_valid(payload) AND json_type(payload) = 'object'),
        corrects INTEGER REFERENCES records(id),
        CHECK(kind != 'vej_score' OR trust = 'untrusted')
    ) STRICT;
    CREATE TRIGGER records_no_update BEFORE UPDATE ON records BEGIN
        SELECT RAISE(ABORT, 'ledger records are append-only'); END;
    CREATE TRIGGER records_no_delete BEFORE DELETE ON records BEGIN
        SELECT RAISE(ABORT, 'ledger records are append-only'); END;
    CREATE TRIGGER records_no_replace BEFORE INSERT ON records
        WHEN EXISTS(SELECT 1 FROM records WHERE id = NEW.id) BEGIN
        SELECT RAISE(ABORT, 'ledger records cannot be replaced'); END;",
    "CREATE INDEX records_day ON records(timestamp_utc, id);
     CREATE INDEX records_kind ON records(kind, id);",
    // Version 3 changes payload schemas as well as removing the closed kind CHECK.
    // Rebuild once; future kinds only extend record_kinds in a migration.
    "DROP TRIGGER records_no_update;
     DROP TRIGGER records_no_delete;
     DROP TRIGGER records_no_replace;
     DROP INDEX records_day;
     DROP INDEX records_kind;
     ALTER TABLE records RENAME TO old_records;
     CREATE TABLE record_kinds (kind TEXT PRIMARY KEY) STRICT;
     INSERT INTO record_kinds VALUES ('task'),('decision'),('reservation'),('approval'),('publish_binding'),('snapshot'),('vej_score');
     CREATE TABLE records (
        id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id > 0),
        timestamp_utc INTEGER NOT NULL CHECK(timestamp_utc >= 0),
        node TEXT NOT NULL CHECK(length(node) > 0),
        actor TEXT NOT NULL CHECK(length(actor) > 0),
        trust TEXT NOT NULL CHECK(trust IN ('trusted','untrusted')),
        kind TEXT NOT NULL REFERENCES record_kinds(kind),
        payload TEXT NOT NULL CHECK(json_valid(payload) AND json_type(payload) = 'object'),
        corrects INTEGER REFERENCES records(id),
        CHECK(kind != 'vej_score' OR trust = 'untrusted'),
        CHECK(kind != 'approval' OR json_extract(payload,'$.state') NOT IN ('verified','consumed') OR trust = 'trusted')
     ) STRICT;
     INSERT INTO records SELECT id,timestamp_utc,node,actor,trust,kind,
        CASE kind
        WHEN 'decision' THEN json_set(json_remove(payload,'$.reason'), '$.rule','legacy_record', '$.detail',NULL, '$.reservation',NULL, '$.request','legacy-' || id, '$.operation_digest',NULL)
        WHEN 'reservation' THEN json_set(payload,'$.route','subscription')
        WHEN 'approval' THEN json_set(payload,'$.operation','legacy','$.expires_utc',0)
        ELSE payload END, corrects FROM old_records;
     DROP TABLE old_records;
     CREATE INDEX records_day ON records(timestamp_utc,id);
     CREATE INDEX records_kind ON records(kind,id);
     CREATE TRIGGER records_no_update BEFORE UPDATE ON records BEGIN
        SELECT RAISE(ABORT, 'ledger records are append-only'); END;
     CREATE TRIGGER records_no_delete BEFORE DELETE ON records BEGIN
        SELECT RAISE(ABORT, 'ledger records are append-only'); END;
     CREATE TRIGGER records_no_replace BEFORE INSERT ON records
        WHEN EXISTS(SELECT 1 FROM records WHERE id = NEW.id) BEGIN
        SELECT RAISE(ABORT, 'ledger records cannot be replaced'); END;
     CREATE TRIGGER records_correction BEFORE INSERT ON records
        WHEN NEW.corrects IS NOT NULL BEGIN
        SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM records WHERE id=NEW.corrects
            AND kind=NEW.kind AND (trust='untrusted' OR NEW.trust='trusted'))
            OR (NEW.id != -1 AND NEW.corrects >= NEW.id)
            OR EXISTS(SELECT 1 FROM records WHERE corrects=NEW.corrects)
        THEN RAISE(ABORT, 'invalid ledger correction') END; END;
     -- One correction per record, enforced and indexed (NULLs are not unique).
     CREATE UNIQUE INDEX records_one_correction ON records(corrects);",
    "CREATE INDEX records_publisher_request ON records(node, actor, trust, json_extract(payload,'$.request'));",
    // New closed Decision rule code, existing payload kind.
    "SELECT 1;",
    "INSERT INTO record_kinds VALUES ('tenant_request');",
    "INSERT INTO record_kinds VALUES ('shadow_observation'),('scoring_consent');",
    "INSERT INTO record_kinds VALUES ('attention_comparison'),('attention_outcome');",
    // Closed scoring payloads now carry provenance, latency and consent transitions.
    "SELECT 1;",
    // Comparison phase and host-local owner-view description.
    "SELECT 1;",
    "INSERT INTO record_kinds VALUES ('usage');",
    "INSERT INTO record_kinds VALUES ('work_prompt');",
];

pub(super) fn migrate(conn: &mut Connection) -> Result<(), super::OpenError> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let version: u32 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if u64::from(version) > MIGRATIONS.len() as u64 {
        return Err(super::OpenError::NewerSchema);
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        tx.execute_batch(sql).map_err(|e| e.to_string())?;
        tx.pragma_update(
            None,
            "user_version",
            u32::try_from(index + 1).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit()
        .map_err(|e| super::OpenError::Other(e.to_string()))
}

// Every payload schema change MUST bump user_version, even without DDL.
pub(super) fn check_version(conn: &Connection) -> Result<(), String> {
    let version: u32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if (version as usize) < MIGRATIONS.len() {
        return Err(super::MIGRATION_REQUIRED.into());
    }
    if version as usize > MIGRATIONS.len() {
        return Err("ledger schema is newer than this binary; refusing downgrade".into());
    }
    Ok(())
}
