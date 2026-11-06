#![allow(clippy::unwrap_used)]
use super::*;
#[test]
fn append_round_trip() {
    let dir = secure_test_dir();
    let mut ledger =
        Ledger::open_owned(&dir.path().join("private/ledger.sqlite"), owner(&dir)).unwrap();
    let id = ledger
        .append(
            "node-1",
            "node",
            Trust::Trusted,
            Payload::Task {
                task: "task-1".into(),
                workspace: "project".into(),
                template: "rust".into(),
                state: TaskState::Started,
            },
            None,
        )
        .unwrap();
    let records = ledger.records_for_day(0).unwrap();
    assert!(records.is_empty());
    let records = ledger.records_for_day(now().unwrap() / 86400).unwrap();
    assert_eq!(records[0].id, id);
    assert_eq!(records[0].trust, Trust::Trusted);
}

fn database() -> (tempfile::TempDir, Ledger) {
    let dir = secure_test_dir();
    let owner = owner(&dir);
    let db = Ledger::open_owned(&dir.path().join("private/ledger.sqlite"), owner).unwrap();
    (dir, db)
}
fn task() -> Payload {
    Payload::Task {
        task: "task-1".into(),
        workspace: "project".into(),
        template: "rust".into(),
        state: TaskState::Started,
    }
}
#[test]
fn mutations_and_replacement_are_rejected_but_corrections_append() {
    let (_dir, mut db) = database();
    let id = db
        .append("node", "broker", Trust::Trusted, task(), None)
        .unwrap();
    for sql in [
        "UPDATE records SET actor='evil'",
        "DELETE FROM records",
        "INSERT OR REPLACE INTO records SELECT * FROM records",
    ] {
        assert!(db.conn.execute(sql, []).is_err(), "{sql}");
    }
    assert!(
        db.append("node", "broker", Trust::Trusted, task(), Some(999))
            .is_err()
    );
    let next = db
        .append("node", "broker", Trust::Trusted, task(), Some(id))
        .unwrap();
    assert!(next > id);
    let records = db.records_for_day(now().unwrap() / 86400).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].corrects, Some(id));
}
#[test]
fn trust_required_and_closed_payloads_validated() {
    let (_dir, mut db) = database();
    assert!(db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,kind,payload) VALUES(0,'n','b','task','{}')", []).is_err());
    assert!(db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(0,'n','b','model','task','{}')", []).is_err());
    let mut value = serde_json::to_value(task()).unwrap();
    value["payload"]["password"] = "forbidden".into();
    assert!(serde_json::from_value::<Payload>(value).is_err());
    for data in [
        Payload::Decision {
            task: "t".into(),
            outcome: DecisionOutcome::Deny,
            rule: RuleCode::PolicyDenied,
            detail: Some(String::new()),
            reservation: None,
            request: "request".into(),
            operation_digest: None,
        },
        Payload::Reservation {
            task: "t".into(),
            reservation: "r".into(),
            route: ReservationRoute::default(),
            utc_day: 0,
            state: ReservationState::Reserved,
            dollars_micros: u64::MAX,
            tokens: 1,
            requests: 1,
        },
        Payload::Approval {
            task: "t".into(),
            operation: OperationKind::Egress,
            expires_utc: 123,
            operation_digest: "not a digest".into(),
            state: ApprovalState::Pending,
        },
        Payload::PublishBinding {
            task: "t".into(),
            repo: "r".into(),
            branch: "b".into(),
            expected_head_sha: "wrong".into(),
            new_head: None,
            request: None,
            payload_digest: "a".repeat(64),
        },
        Payload::Snapshot {
            workspace: "w".into(),
            snapshot_kind: SnapshotKind::Clean,
            pair_name: "clean-1-0".into(),
            created_utc: 2,
            expires_utc: 1,
            event: SnapshotEvent::Created,
        },
    ] {
        assert!(
            db.append("node", "broker", Trust::Trusted, data, None)
                .is_err()
        );
    }
    for (score_basis_points, shadow_only) in [(Some(10001), true), (None, false)] {
        assert!(
            db.append(
                "node",
                "vej",
                Trust::Untrusted,
                Payload::VejScore {
                    task: "t".into(),
                    operation_digest: "a".repeat(64),
                    score_basis_points,
                    shadow_only
                },
                None
            )
            .is_err()
        );
    }
    let score = Payload::VejScore {
        task: "t".into(),
        operation_digest: "a".repeat(64),
        score_basis_points: Some(100),
        shadow_only: true,
    };
    assert!(
        db.append("node", "vej", Trust::Trusted, score.clone(), None)
            .is_err()
    );
    db.append("node", "vej", Trust::Untrusted, score, None)
        .unwrap();
}
#[test]
fn every_prior_schema_upgrades_without_losing_records_and_future_fails() {
    for version in 0..=schema::MIGRATIONS.len() {
        let mut conn = Connection::open_in_memory().unwrap();
        for sql in &schema::MIGRATIONS[..version] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", u32::try_from(version).unwrap())
            .unwrap();
        if version > 0 {
            conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(0,'n','b','trusted','task','{}')", []).unwrap();
        }
        schema::migrate(&mut conn).unwrap();
        assert_eq!(
            conn.pragma_query_value::<u32, _>(None, "user_version", |r| r.get(0))
                .unwrap(),
            u32::try_from(schema::MIGRATIONS.len()).unwrap()
        );
        if version > 0 {
            assert_eq!(
                conn.query_row("SELECT count(*) FROM records", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                1
            );
        }
        assert!(conn.execute("DELETE FROM records", []).is_err() || version == 0);
    }
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "user_version", 999).unwrap();
    assert!(schema::migrate(&mut conn).is_err());
}
#[test]
fn private_modes_and_unsafe_paths() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (dir, db) = database();
    let path = dir.path().join("private/ledger.sqlite");
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
    assert_eq!(
        path.parent().unwrap().metadata().unwrap().mode() & 0o777,
        0o700
    );
    for suffix in ["-wal", "-shm"] {
        assert_eq!(
            fs::metadata(format!("{}{suffix}", path.display()))
                .unwrap()
                .mode()
                & 0o777,
            0o600
        );
    }
    assert_eq!(
        db.conn
            .pragma_query_value::<String, _>(None, "journal_mode", |r| r.get(0))
            .unwrap(),
        "wal"
    );
    assert_eq!(
        db.conn
            .pragma_query_value::<u32, _>(None, "busy_timeout", |r| r.get(0))
            .unwrap(),
        60_000
    );
    drop(db);
    let owner = owner(&dir);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Ledger::open_owned(&path, owner).is_err());
    fs::remove_file(&path).unwrap();
    symlink("target", &path).unwrap();
    assert!(Ledger::open_owned(&path, owner).is_err());
    fs::remove_file(&path).unwrap();
    fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Ledger::open_owned(&path, owner).is_err());
}
#[test]
fn two_writers_append_without_loss() {
    let (dir, _db) = database();
    let path = dir.path().join("private/ledger.sqlite");
    let owner = owner(&dir);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let writers: Vec<_> = (0..2)
        .map(|_| {
            let path = path.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut db = Ledger::open_owned(&path, owner).unwrap();
                barrier.wait();
                for _ in 0..100 {
                    db.append("node", "broker", Trust::Trusted, task(), None)
                        .unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let db = Ledger::open_owned(&path, owner).unwrap();
    assert_eq!(
        db.records_for_day(now().unwrap() / 86400).unwrap().len(),
        200
    );
}

#[test]
fn all_kinds_round_trip_without_secret_fields() {
    let (_dir, mut db) = database();
    let mut payloads = vec![
        task(),
        Payload::Decision {
            task: "t".into(),
            outcome: DecisionOutcome::Allow,
            rule: RuleCode::WithinPolicy,
            detail: None,
            reservation: Some("r".into()),
            request: "request".into(),
            operation_digest: Some("a".repeat(64)),
        },
        Payload::Approval {
            task: "t".into(),
            operation: OperationKind::Egress,
            expires_utc: 123,
            operation_digest: "a".repeat(64),
            state: ApprovalState::Verified,
        },
        Payload::PublishBinding {
            task: "t".into(),
            repo: "owner/repo".into(),
            branch: "agent/task".into(),
            expected_head_sha: "a".repeat(40),
            new_head: None,
            request: None,
            payload_digest: "b".repeat(64),
        },
        Payload::Snapshot {
            workspace: "w".into(),
            snapshot_kind: SnapshotKind::Clean,
            pair_name: "clean-1-0".into(),
            created_utc: 1,
            expires_utc: 604_801,
            event: SnapshotEvent::Restored,
        },
        Payload::VejScore {
            task: "t".into(),
            operation_digest: "a".repeat(64),
            score_basis_points: None,
            shadow_only: true,
        },
    ];
    for state in [
        ReservationState::Reserved,
        ReservationState::Committed,
        ReservationState::Released,
    ] {
        payloads.push(Payload::Reservation {
            task: "t".into(),
            reservation: "r".into(),
            route: ReservationRoute::default(),
            utc_day: 100,
            state,
            dollars_micros: 1_250_000,
            tokens: 1000,
            requests: 1,
        });
    }
    for payload in &payloads {
        db.append(
            "node",
            "broker",
            if matches!(payload, Payload::VejScore { .. }) {
                Trust::Untrusted
            } else {
                Trust::Trusted
            },
            payload.clone(),
            None,
        )
        .unwrap();
    }
    let records = db.records_for_day(now().unwrap() / 86400).unwrap();
    for (record, payload) in records.iter().zip(payloads) {
        assert_eq!(record.data, payload);
        let value = serde_json::to_value(record).unwrap();
        check_keys(&value);
        assert_eq!(&serde_json::from_value::<Record>(value).unwrap(), record);
    }
    let mut columns = db.conn.prepare("PRAGMA table_info(records)").unwrap();
    for name in columns.query_map([], |r| r.get::<_, String>(1)).unwrap() {
        check_keys(&serde_json::json!({name.unwrap():null}));
    }
}

#[test]
fn utc_day_boundaries_and_order_are_stable() {
    let (_dir, db) = database();
    for timestamp in [172_800, 86399, 86400, 172_799] {
        db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(?1,'node','node','trusted','task',?2)", params![timestamp, serde_json::to_value(task()).unwrap()["payload"].to_string()]).unwrap();
    }
    let records = db.records_for_day(1).unwrap();
    assert_eq!(
        records.iter().map(|r| r.timestamp_utc).collect::<Vec<_>>(),
        [86400, 172_799]
    );
    assert_eq!(records.iter().map(|r| r.id).collect::<Vec<_>>(), [3, 4]);
    assert_eq!(db.records_for_day(1).unwrap(), records);
    assert!(db.records_for_day(u64::MAX).is_err());
}

fn owner(dir: &tempfile::TempDir) -> (u32, u32) {
    let m = dir.path().metadata().unwrap();
    (m.uid(), m.gid())
}

#[test]
fn correction_rules_hold_in_api_and_raw_sql() {
    let (_dir, mut db) = database();
    let id = db.append("n", "b", Trust::Trusted, task(), None).unwrap();
    assert!(
        db.append("n", "b", Trust::Untrusted, task(), Some(id))
            .is_err()
    );
    let other = Payload::VejScore {
        task: "t".into(),
        operation_digest: "a".repeat(64),
        score_basis_points: None,
        shadow_only: true,
    };
    assert!(
        db.append("n", "b", Trust::Untrusted, other, Some(id))
            .is_err()
    );
    for (new_id, trust, kind, target) in [
        (2, "untrusted", "task", id),
        (2, "trusted", "snapshot", id),
        (2, "trusted", "task", 2),
        (2, "trusted", "task", 3),
        (-1, "trusted", "task", 999),
    ] {
        assert!(db.conn.execute("INSERT INTO records(id,timestamp_utc,node,actor,trust,kind,payload,corrects) VALUES(?1,0,'n','b',?2,?3,'{}',?4)", params![new_id,trust,kind,target]).is_err());
    }
    let next = db
        .append("n", "b", Trust::Trusted, task(), Some(id))
        .unwrap();
    assert!(
        db.append("n", "b", Trust::Trusted, task(), Some(id))
            .is_err()
    );
    assert!(db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload,corrects) VALUES(0,'n','b','trusted','task','{}',?1)", [id]).is_err());
    // Further revisions must explicitly correct the last correction.
    db.append("n", "b", Trust::Trusted, task(), Some(next))
        .unwrap();
    let low = db.append("n", "b", Trust::Untrusted, task(), None).unwrap();
    db.append("n", "b", Trust::Trusted, task(), Some(low))
        .unwrap();
}

#[test]
fn approval_and_vej_trust_are_enforced_by_sql_and_api() {
    let (_dir, mut db) = database();
    assert!(db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(0,'n','b','trusted','vej_score','{}')", []).is_err());
    for state in [ApprovalState::Verified, ApprovalState::Consumed] {
        let p = Payload::Approval {
            task: "t".into(),
            operation: OperationKind::Publish,
            expires_utc: 123,
            operation_digest: "a".repeat(64),
            state,
        };
        assert!(
            db.append("n", "b", Trust::Untrusted, p.clone(), None)
                .is_err()
        );
        let value = serde_json::to_value(&p).unwrap();
        assert!(db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(0,'n','b','untrusted','approval',?1)", [value["payload"].to_string()]).is_err());
        db.append("n", "b", Trust::Trusted, p, None).unwrap();
    }
}

#[test]
fn payload_grammars_reject_free_text_and_noncanonical_digests() {
    for bad in [
        "",
        "token=secret",
        "Bearer abc",
        "https://x/?key=x",
        "é",
        "a\n",
        &"a".repeat(129),
    ] {
        let mut value = serde_json::to_value(task()).unwrap();
        for field in ["task", "workspace", "template"] {
            value["payload"][field] = bad.into();
            assert!(
                serde_json::from_value::<Payload>(value.clone())
                    .unwrap()
                    .validate(Trust::Trusted)
                    .is_err()
            );
            value = serde_json::to_value(task()).unwrap();
        }
        assert!(
            Payload::Decision {
                task: "t".into(),
                outcome: DecisionOutcome::Deny,
                rule: RuleCode::PolicyDenied,
                detail: Some(bad.into()),
                reservation: None,
                request: "r".into(),
                operation_digest: None
            }
            .validate(Trust::Trusted)
            .is_err()
        );
    }
    let binding = |repo: &str, branch: &str| Payload::PublishBinding {
        task: "t".into(),
        repo: repo.into(),
        branch: branch.into(),
        expected_head_sha: "a".repeat(40),
        new_head: None,
        request: None,
        payload_digest: "b".repeat(64),
    };
    for repo in ["owner", "a/b/c", "https://a/b", "../repo", "a/repo?key=x"] {
        assert!(
            binding(repo, "agent/task")
                .validate(Trust::Trusted)
                .is_err()
        );
    }
    for branch in [
        "", "@", "-b", "a..b", "a@{b", "a.lock", "a//b", ".a", "a/.b", "a/", "a.", "a b", "a?b",
        "a\\b", "a[b",
    ] {
        assert!(
            binding("owner/repo", branch)
                .validate(Trust::Trusted)
                .is_err(),
            "{branch}"
        );
    }
    binding("owner/repo", "agent/task-1")
        .validate(Trust::Trusted)
        .unwrap();
    for digest in ["A".repeat(64), "g".repeat(64), "a".repeat(63)] {
        assert!(
            Payload::Decision {
                task: "t".into(),
                outcome: DecisionOutcome::Deny,
                rule: RuleCode::WithinPolicy,
                detail: None,
                reservation: None,
                request: "r".into(),
                operation_digest: Some(digest)
            }
            .validate(Trust::Trusted)
            .is_err()
        );
    }
    assert!(serde_json::from_value::<RuleCode>(serde_json::json!("arbitrary reason")).is_err());
    assert_eq!(ReservationRoute::default(), ReservationRoute::Subscription);
}

#[test]
fn fresh_concurrent_opens_migrate_and_append() {
    for _ in 0..10 {
        let dir = secure_test_dir();
        let path = dir.path().join("private/ledger.sqlite");
        let owner = owner(&dir);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let writers: Vec<_> = (0..4)
            .map(|_| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    let mut db = Ledger::open_owned(&path, owner).unwrap();
                    db.append("n", "b", Trust::Trusted, task(), None).unwrap();
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let db = Ledger::open_owned(&path, owner).unwrap();
        assert_eq!(db.records_for_day(now().unwrap() / 86400).unwrap().len(), 4);
    }
}

#[test]
fn insecure_sidecars_and_ancestors_fail_closed() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, db) = database();
    let path = dir.path().join("private/ledger.sqlite");
    for suffix in ["-wal", "-shm"] {
        let sidecar = format!("{}{suffix}", path.display());
        fs::set_permissions(&sidecar, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Ledger::open_owned(&path, owner(&dir)).is_err());
        fs::set_permissions(&sidecar, fs::Permissions::from_mode(0o600)).unwrap();
    }
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o777)).unwrap();
    assert!(
        Ledger::open_owned(&path, owner(&dir))
            .unwrap_err()
            .contains("ancestor")
    );
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    drop(db);
}

#[test]
fn read_only_open_never_creates_or_migrates() {
    let (dir, mut db) = database();
    let path = dir.path().join("private/ledger.sqlite");
    db.append("n", "b", Trust::Trusted, task(), None).unwrap();
    let reader = Ledger::open_mode(&path, owner(&dir), true).unwrap();
    assert_eq!(
        reader
            .records_for_day(now().unwrap() / 86400)
            .unwrap()
            .len(),
        1
    );
    assert!(reader.conn.execute("DELETE FROM record_kinds", []).is_err());
    db.conn.pragma_update(None, "user_version", 2).unwrap();
    assert_eq!(
        Ledger::open_mode(&path, owner(&dir), true)
            .unwrap_err()
            .to_string(),
        MIGRATION_REQUIRED
    );
    assert_eq!(
        db.conn
            .pragma_query_value::<u32, _>(None, "user_version", |r| r.get(0))
            .unwrap(),
        2
    );
    let missing = dir.path().join("missing/ledger.sqlite");
    assert!(Ledger::open_mode(&missing, owner(&dir), true).is_err());
    assert!(!missing.parent().unwrap().exists());
}

#[test]
fn kind_extension_requires_no_record_table_rebuild() {
    let (_dir, mut db) = database();
    let before: String = db
        .conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name='records'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let tx = db.conn.transaction().unwrap();
    tx.execute("INSERT INTO record_kinds VALUES ('future_kind')", [])
        .unwrap();
    tx.pragma_update(
        None,
        "user_version",
        u32::try_from(schema::MIGRATIONS.len() + 1).unwrap(),
    )
    .unwrap();
    tx.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(0,'n','b','trusted','future_kind','{}')",[]).unwrap();
    tx.commit().unwrap();
    let after: String = db
        .conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name='records'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, after);
    assert!(schema::check_version(&db.conn).is_err());
    assert!(db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES(0,'n','b','trusted','unknown','{}')",[]).is_err());
}

#[test]
fn legacy_payloads_migrate_with_explicit_unknown_links() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")
        .unwrap();
    for sql in &schema::MIGRATIONS[..2] {
        conn.execute_batch(sql).unwrap();
    }
    conn.pragma_update(None, "user_version", 2).unwrap();
    for (kind, payload, corrects) in [
        (
            "decision",
            r#"{"task":"t","outcome":"deny","reason":"https://secret/?token=bad"}"#,
            None,
        ),
        (
            "reservation",
            r#"{"task":"t","reservation":"r","utc_day":0,"state":"reserved","dollars_micros":1,"tokens":1,"requests":1}"#,
            None,
        ),
        (
            "approval",
            &format!(
                r#"{{"task":"t","operation_digest":"{}","state":"pending"}}"#,
                "a".repeat(64)
            ),
            None,
        ),
        (
            "decision",
            r#"{"task":"t","outcome":"allow","reason":"old reason"}"#,
            Some(1),
        ),
    ] {
        conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload,corrects) VALUES(0,'n','b','trusted',?1,?2,?3)",params![kind,payload,corrects]).unwrap();
    }
    schema::migrate(&mut conn).unwrap();
    let db = Ledger { conn };
    let records = db.records_for_day(0).unwrap();
    assert_eq!(records.len(), 4);
    assert_eq!(records[3].corrects, Some(1));
    assert!(
        matches!(&records[0].data, Payload::Decision { rule: RuleCode::LegacyRecord, request, reservation: None, operation_digest: None, detail: None, .. } if request == "legacy-1")
    );
    assert!(matches!(
        records[1].data,
        Payload::Reservation {
            route: ReservationRoute::Subscription,
            ..
        }
    ));
    assert!(matches!(
        records[2].data,
        Payload::Approval {
            operation: OperationKind::Legacy,
            expires_utc: 0,
            ..
        }
    ));
    assert!(!serde_json::to_string(&records).unwrap().contains("secret"));
    assert!(db.conn.execute("DELETE FROM records", []).is_err());
}

fn check_keys(value: &serde_json::Value) {
    if let Some(object) = value.as_object() {
        for (key, value) in object {
            let key = key.to_lowercase();
            assert!(
                ![
                    "secret",
                    "password",
                    "credential",
                    "private_key",
                    "api_key",
                    "access_token",
                    "refresh_token",
                    "authorization",
                    "cookie",
                    "assertion"
                ]
                .iter()
                .any(|s| key.contains(s)),
                "{key}"
            );
            check_keys(value);
        }
    }
}

/// The ledger refuses group/world-writable ancestors, so tests need a base whose
/// ancestors are safe: the checkout if it qualifies (umask 022), else $HOME.
pub(super) fn secure_test_dir() -> tempfile::TempDir {
    use std::os::unix::fs::MetadataExt;
    let safe = |base: &Path| {
        // Same predicate as the ledger: real directories (no symlinks) owned by
        // this user or root, without group/world write.
        let uid = fs::metadata("/proc/self").map_or(u32::MAX, |m| m.uid());
        base.ancestors().all(|a| {
            fs::symlink_metadata(a).is_ok_and(|m| {
                m.is_dir() && (m.uid() == uid || m.uid() == 0) && m.mode() & 0o022 == 0
            })
        })
    };
    let candidates = [
        std::env::current_dir()
            .ok()
            .and_then(|d| fs::canonicalize(d).ok()),
        std::env::var_os("HOME").and_then(|h| fs::canonicalize(h).ok()),
    ];
    let base = candidates
        .into_iter()
        .flatten()
        .find(|base| safe(base))
        .expect("ledger tests need a checkout or $HOME without group/world-writable ancestors");
    tempfile::tempdir_in(base).unwrap()
}

#[test]
fn actor_replay_includes_future_timestamps_after_clock_correction() {
    let (_dir, mut db) = database();
    db.append("local", "node", Trust::Trusted, task(), None)
        .unwrap();
    db.conn.execute(
        "INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload,corrects) SELECT ?1,node,'broker',trust,kind,payload,NULL FROM records WHERE actor = 'node'",
        [i64::MAX - 86400],
    ).unwrap();
    assert!(
        db.records_for_day(now().unwrap() / 86400)
            .unwrap()
            .iter()
            .all(|r| r.actor != "broker")
    );
    let rows = db.records_for_actor("broker").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].actor, "broker");
}

#[test]
fn publisher_request_lookup_uses_v4_index() {
    let (_dir, db) = database();
    let version: u32 = db
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version as usize, schema::MIGRATIONS.len());
    let plan: String = db.conn.query_row("EXPLAIN QUERY PLAN SELECT 1 FROM records WHERE node='n' AND actor='publisher' AND trust='trusted' AND kind IN ('decision','publish_binding') AND json_extract(payload,'$.request')='r'", [], |r| r.get(3)).unwrap();
    assert!(plan.contains("records_publisher_request"), "{plan}");
}

#[test]
fn append_waits_out_a_write_lock_longer_than_five_seconds() {
    let (dir, mut db) = database();
    let path = dir.path().join("private/ledger.sqlite");
    let lock = Ledger::open_owned(&path, owner(&dir)).unwrap();
    lock.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (ready, waiting) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        ready.send(()).unwrap();
        db.append("node", "broker", Trust::Trusted, task(), None)
    });
    waiting.recv().unwrap();
    // Exceed the old timeout while holding the real SQLite write lock.
    std::thread::sleep(Duration::from_secs(6));
    lock.conn.execute_batch("ROLLBACK").unwrap();
    let id = writer.join().unwrap().unwrap();
    let rows = lock.records_for_actor("broker").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
}

#[test]
fn tenant_request_is_bounded_hex_and_can_never_be_trusted() {
    let mut row = Payload::TenantRequest {
        task: "task".into(),
        request_digest: "a".repeat(64),
        body_hex: "7b7d".into(),
        truncated: false,
    };
    assert!(row.validate(Trust::Untrusted).is_ok());
    assert!(row.validate(Trust::Trusted).is_err());
    for bad in ["a".into(), "xx".into(), "ab".repeat(1025)] {
        if let Payload::TenantRequest { body_hex, .. } = &mut row {
            *body_hex = bad;
        }
        assert!(row.validate(Trust::Untrusted).is_err());
    }
}

#[test]
fn fleet_pages_are_bounded_cursor_ordered_and_keep_trust_labels() {
    let (_dir, mut db) = database();
    let first = db
        .append("node", "guest", Trust::Untrusted, task(), None)
        .unwrap();
    db.append("node", "node", Trust::Trusted, task(), None)
        .unwrap();
    let page = db.page(0, 1).unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0]["trust"], "untrusted");
    assert_eq!(page[0]["id"], first);
    assert_eq!(db.page(first, 50).unwrap()[0]["trust"], "trusted");
    for (after, limit) in [(-1, 1), (0, 0), (0, 51)] {
        assert!(db.page(after, limit).is_err());
    }
}

#[test]
fn oversized_page_row_keeps_trust_and_advances_cursor() {
    let (_dir, mut db) = database();
    // Historical/externally produced rows can exceed the current typed payload limits.
    db.conn.execute("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) VALUES (1,'node','broker','untrusted','task',?1)", [serde_json::json!({"task":"x".repeat(60 * 1024)}).to_string()]).unwrap();
    let id = db.conn.last_insert_rowid();
    let next = db
        .append("node", "broker", Trust::Trusted, task(), None)
        .unwrap();
    let page = db.page(0, 1).unwrap();
    assert_eq!(page[0]["id"], id);
    assert_eq!(page[0]["trust"], "untrusted");
    assert_eq!(page[0]["truncated"], true);
    assert!(page[0].to_string().len() < 48 * 1024);
    assert_eq!(db.page(id, 1).unwrap()[0]["id"], next);
}

#[test]
fn live_read_only_wal_reader_does_not_block_concurrent_writer() {
    let (dir, mut writer) = database();
    let path = dir.path().join("private/ledger.sqlite");
    writer
        .append("n", "b", Trust::Trusted, task(), None)
        .unwrap();
    // A write transaction already holds the reserved lock while export opens.
    writer.conn.busy_timeout(Duration::ZERO).unwrap();
    writer.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    let reader = Ledger::open_read_only_owned(&path, owner(&dir)).unwrap();
    reader.conn.execute_batch("BEGIN").unwrap();
    assert_eq!(
        reader
            .records_for_day(now().unwrap() / 86400)
            .unwrap()
            .len(),
        1
    );
    writer.conn.execute_batch("INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) SELECT timestamp_utc,node,actor,trust,kind,payload FROM records; COMMIT").unwrap();
    // Snapshot stays stable while the concurrent WAL commit succeeds.
    assert_eq!(
        reader
            .records_for_day(now().unwrap() / 86400)
            .unwrap()
            .len(),
        1
    );
    reader.conn.execute_batch("COMMIT").unwrap();
    assert_eq!(
        reader
            .records_for_day(now().unwrap() / 86400)
            .unwrap()
            .len(),
        2
    );
    assert!(reader.conn.execute_batch(
        "INSERT INTO records(timestamp_utc,node,actor,trust,kind,payload) SELECT timestamp_utc,node,actor,trust,kind,payload FROM records"
    ).is_err());
}
