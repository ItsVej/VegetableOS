//! Node authority for decision 60. Broker conveys capability-derived source; node
//! independently validates live instances, pinned incarnations and standing policy.
use ring::rand::SecureRandom;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use veg_common::{
    authz::Operation,
    workspace_access::{Policy, Run},
};
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
fn database() -> Result<rusqlite::Connection, String> {
    let path = std::path::PathBuf::from("/var/lib/vegetableos/workspace-access.sqlite3");
    #[cfg(test)]
    let path = crate::panic::test_root().map_or(path, |r| r.join("workspace-access.sqlite3"));
    let path = path.as_path();
    safe_path(path)?;
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    let db = rusqlite::Connection::open(path).map_err(|e| e.to_string())?;
    db.busy_timeout(Duration::from_secs(2))
        .map_err(|e| e.to_string())?;
    initialize(&db)?;
    Ok(db)
}
const SCHEMA_VERSION: i64 = 2;
fn initialize(db: &rusqlite::Connection) -> Result<(), String> {
    // WAL lets readers run beside apply's long transaction, so its commit after
    // consuming the approval cannot fail on a reader's shared lock.
    let mode: String = db
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if !mode.eq_ignore_ascii_case("wal") && !mode.eq_ignore_ascii_case("memory") {
        return Err("workspace access database journal unavailable".into());
    }
    db.execute_batch("PRAGMA synchronous=FULL;")
        .map_err(|e| e.to_string())?;
    let version = |db: &rusqlite::Connection| {
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())
    };
    // Steady-state opens are read-only; the schema migrates once per version.
    if version(db)? >= SCHEMA_VERSION {
        return Ok(());
    }
    db.execute_batch("BEGIN IMMEDIATE;")
        .map_err(|e| e.to_string())?;
    let migrated = (|| {
        if version(db)? >= SCHEMA_VERSION {
            return Ok(());
        }
        // Retention is by age only. A row cap would let a flooding guest evict
        // recent owner and command events; the per-source rate caps bound size.
        db.execute_batch(&format!("CREATE TABLE IF NOT EXISTS policy(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL); CREATE TABLE IF NOT EXISTS audit(id INTEGER PRIMARY KEY, time INTEGER NOT NULL, source TEXT NOT NULL, target TEXT NOT NULL, phase TEXT NOT NULL, data TEXT NOT NULL); CREATE INDEX IF NOT EXISTS audit_time ON audit(time); CREATE INDEX IF NOT EXISTS audit_source_rate ON audit(source,phase,time); CREATE INDEX IF NOT EXISTS audit_rate ON audit(source,target,phase,time); CREATE TRIGGER IF NOT EXISTS audit_no_update BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'append only'); END; DROP TRIGGER IF EXISTS audit_no_delete; CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit WHEN OLD.time >= unixepoch()-2592000 BEGIN SELECT RAISE(ABORT,'append only'); END; DROP TRIGGER IF EXISTS audit_retention; CREATE TRIGGER audit_retention AFTER INSERT ON audit BEGIN DELETE FROM audit WHERE time < unixepoch()-2592000; END; PRAGMA user_version={SCHEMA_VERSION};"))
            .map_err(|e| e.to_string())
    })();
    match migrated {
        Ok(()) => db.execute_batch("COMMIT;").map_err(|e| e.to_string()),
        Err(error) => {
            let _ = db.execute_batch("ROLLBACK;");
            Err(error)
        }
    }
}
fn read(db: &rusqlite::Connection) -> Result<Value, String> {
    use rusqlite::OptionalExtension;
    let value: Option<String> = db
        .query_row("SELECT value FROM policy WHERE id=1", [], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    value.map_or_else(
        || Ok(json!({"policy":{"pairs":[]},"bindings":{}})),
        |s| serde_json::from_str(&s).map_err(|e| e.to_string()),
    )
}
fn policy(value: &Value) -> Result<Policy, String> {
    let p: Policy = serde_json::from_value(value["policy"].clone()).map_err(|e| e.to_string())?;
    p.validate()?;
    Ok(p)
}
fn instance(name: &str, running: bool) -> Result<String, String> {
    if !veg_common::workspace_access::workspace(name) {
        return Err("workspace instance required".into());
    }
    let name = name.strip_prefix("ws-").ok_or("workspace required")?;
    let value = crate::workspace::get_instance(name)?.ok_or("workspace missing")?;
    crate::workspace::validate_instance(&value, name)?;
    require_running(&value, running)?;
    let uuid = value["expanded_config"]["volatile.uuid"]
        .as_str()
        .filter(|v| v.len() == 36 && v.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .ok_or("workspace UUID missing")?;
    let created = value["created_at"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("workspace incarnation missing")?;
    Ok(format!(
        "{created}:{uuid}:{}",
        crate::workspace::network_address(name)?
    ))
}
fn require_running(value: &Value, required: bool) -> Result<(), String> {
    if required && value["status_code"] != 103 {
        return Err("workspace must be Running".into());
    }
    Ok(())
}
fn check_binding(
    state: &Value,
    source: &str,
    target: &str,
    mut lookup: impl FnMut(&str) -> Result<String, String>,
) -> Result<veg_common::workspace_access::Pair, String> {
    let p = policy(state)?;
    let pair = p
        .peer(source, target)
        .ok_or("workspace pair not permitted")?
        .clone();
    for name in [source, target] {
        if state["bindings"][name].as_str() != Some(&lookup(name)?) {
            return Err("workspace policy incarnation drift".into());
        }
    }
    Ok(pair)
}
fn desired(p: &Policy) -> Result<Value, String> {
    p.validate()?;
    let mut bindings = BTreeMap::new();
    for pair in &p.pairs {
        for name in [&pair.source, &pair.target] {
            bindings.insert(name.clone(), instance(name, false)?);
        }
    }
    Ok(json!({"policy":p,"bindings":bindings}))
}
fn parameters(next: &Value, previous: &Value) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("policy".into(), next.to_string()),
        (
            "previous".into(),
            veg_common::identity::digest_hex(previous.to_string().as_bytes()),
        ),
    ])
}
// A limit reduction cannot silently authorize a new workspace incarnation.
fn narrows(next: &Value, previous: &Value) -> Result<bool, String> {
    let p = policy(next)?;
    Ok(p.narrows(&policy(previous)?)
        && p.pairs.iter().all(|pair| {
            [&pair.source, &pair.target].iter().all(|name| {
                next["bindings"][*name].is_string()
                    && next["bindings"][*name] == previous["bindings"][*name]
            })
        }))
}
fn gate(next: &Value, previous: &Value) -> Result<(), String> {
    if narrows(next, previous)? {
        Ok(())
    } else {
        crate::panic::allow_operations()
    }
}
pub(crate) fn prepare(body: &str) -> Result<Value, String> {
    let _lock = crate::workspace::operation_lock()?;
    let p: Policy = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let previous = read(&database()?)?;
    let next = desired(&p)?;
    gate(&next, &previous)?;
    let op = crate::approve::enrolled_store()?
        .issue(
            "workspace-access",
            "node",
            parameters(&next, &previous),
            veg_common::authz::DEFAULT_TTL,
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({"digest":veg_common::identity::hex(&op.digest()),"operation":op}))
}
pub(crate) fn apply(op: &Operation, assertion: Value) -> Result<Value, String> {
    let _lock = crate::workspace::operation_lock()?;
    apply_in(&mut database()?, op, desired, || {
        crate::approve::enrolled_store()?
            .consume(
                op,
                &serde_json::from_value(assertion).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())
    })
}
fn apply_in(
    db: &mut rusqlite::Connection,
    op: &Operation,
    live: impl FnOnce(&Policy) -> Result<Value, String>,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    let next: Value = serde_json::from_str(op.parameters.get("policy").ok_or("missing policy")?)
        .map_err(|e| e.to_string())?;
    let p = policy(&next)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let previous = read(&tx)?;
    gate(&next, &previous)?;
    if op.kind != "workspace-access"
        || op.target != "node"
        || next != live(&p)?
        || op.parameters != parameters(&next, &previous)
    {
        return Err("workspace access operation drift".into());
    }
    consume()?;
    tx.execute(
        "INSERT INTO policy VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value",
        [next.to_string()],
    )
    .map_err(|e| e.to_string())?;
    audit(
        &tx,
        "owner",
        "node",
        "policy-applied",
        &json!({"previous_digest":op.parameters["previous"],"pairs":p.pairs}),
    )?;
    tx.commit().map_err(|e| {
        eprintln!("workspace access policy commit failed after consume: {e}");
        "approval consumed but the policy was not saved; prepare the change again"
    })?;
    Ok(json!({"status":"applied"}))
}
/// Forget before deleting, so partial deletion also fails closed. Caller holds
/// the shared lifecycle lock; policy and audit change atomically.
pub(crate) fn forget(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    forget_in(&mut database()?, &format!("ws-{project}"))
}
fn forget_in(db: &mut rusqlite::Connection, name: &str) -> Result<(), String> {
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let mut state = read(&tx)?;
    let mut p = policy(&state)?;
    let before = p.pairs.len();
    p.pairs
        .retain(|pair| pair.source != name && pair.target != name);
    if p.pairs.len() != before {
        state["policy"] = json!(p);
        if let Some(bindings) = state["bindings"].as_object_mut() {
            bindings.retain(|key, _| p.pairs.iter().any(|p| p.source == *key || p.target == *key));
        }
        tx.execute("UPDATE policy SET value=?1 WHERE id=1", [state.to_string()])
            .map_err(|e| e.to_string())?;
        audit(
            &tx,
            name,
            name,
            "workspace-deleted-policy-forgotten",
            &json!({"workspace":name,"removed_pairs":before-p.pairs.len()}),
        )?;
    }
    tx.commit().map_err(|e| e.to_string())
}
pub(crate) fn status() -> Result<Value, String> {
    let db = database()?;
    let mut stmt = db
        .prepare("SELECT data FROM audit ORDER BY id DESC LIMIT 40")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut activity = Vec::new();
    for row in rows {
        activity.push(
            serde_json::from_str::<Value>(&row.map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(json!({"policy":policy(&read(&db)?)?,"activity":activity}))
}
fn audit(
    db: &rusqlite::Connection,
    source: &str,
    target: &str,
    phase: &str,
    data: &Value,
) -> Result<(), String> {
    let mut data = data.clone();
    data["phase"] = json!(phase);
    db.execute(
        "INSERT INTO audit(time,source,target,phase,data) VALUES(?1,?2,?3,?4,?5)",
        rusqlite::params![
            i64::try_from(now()).map_err(|_| "clock overflow")?,
            source,
            target,
            phase,
            data.to_string()
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
pub(crate) fn peers(source: &str) -> Result<Value, String> {
    crate::panic::allow_operations()?;
    instance(source, true)?;
    let state = read(&database()?)?;
    let p = policy(&state)?;
    Ok(
        json!({"peers":p.pairs.into_iter().filter(|p| p.source == source).collect::<Vec<_>>(),"trust":"untrusted"}),
    )
}
pub(crate) fn run(source: &str, request: &Run) -> Result<Value, String> {
    request.validate()?;
    let mut db = database()?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    // Invalid pairs and excess per-source requests produce no audit writes.
    policy(&read(&tx)?)?
        .peer(source, &request.target)
        .ok_or("workspace pair not permitted")?;
    let requests: u32 = tx
        .query_row(
            "SELECT count(*) FROM audit WHERE source=?1 AND phase='request' AND time>=?2",
            rusqlite::params![
                source,
                i64::try_from(now().saturating_sub(60)).map_err(|_| "clock overflow")?
            ],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if requests >= 30 {
        return Err("workspace source rate limit".into());
    }
    let start = Instant::now();
    let digest = veg_common::identity::digest_hex(request.command.as_bytes());
    let mut call_id = [0u8; 16];
    ring::rand::SystemRandom::new()
        .fill(&mut call_id)
        .map_err(|_| "audit id unavailable")?;
    let event = json!({"source":source,"target":request.target,"command_digest":digest,"call_id":veg_common::identity::hex(&call_id),"time":now()});
    audit(&tx, source, &request.target, "request", &event)?;
    tx.commit().map_err(|e| e.to_string())?;
    let result = (|| {
        // ponytail: one execution node-wide; use per-pair slots if throughput requires it.
        let slot = std::path::PathBuf::from("/var/lib/vegetableos/workspace-access.lock");
        #[cfg(test)]
        let slot = crate::panic::test_root().map_or(slot, |r| r.join("workspace-access.lock"));
        let _slot = crate::workspace::lock_file(&slot)?;
        // Released right after spawn; wait out short node operations instead of
        // refusing an agent call that merely collides with one.
        let waiting = Instant::now();
        let lifecycle = crate::workspace::operation_lock_within(Duration::from_secs(20))?;
        // Time spent waiting comes off the command budget, so the call still
        // fits the broker (920 s) and tenant unit (930 s) limits.
        // Retries sleep 200 ms, so a first-try lock deducts nothing.
        let waited = match waiting.elapsed() {
            d if d < Duration::from_millis(200) => 0,
            d => d.as_secs().saturating_add(1),
        };
        crate::panic::allow_operations()?;
        let state = read(&db)?;
        let pair = check_binding(&state, source, &request.target, |name| instance(name, true))?;
        for name in [source, &request.target] {
            let plain = name.strip_prefix("ws-").ok_or("workspace required")?;
            let snapshots = std::path::PathBuf::from("/var/lib/vegetableos/snapshots");
            #[cfg(test)]
            let snapshots = crate::panic::test_root().map_or(snapshots, |r| r.join("snapshots"));
            if snapshots
                .join(plain)
                .join("broker-refresh-required")
                .try_exists()
                .map_err(|e| e.to_string())?
            {
                return Err("workspace restore pending".into());
            }
        }
        // Only the 900 s policy ceiling shrinks by the wait: short commands keep
        // their full budget, and the worst case still fits the broker limit.
        let timeout = request
            .timeout_seconds
            .unwrap_or(60)
            .min(pair.timeout_seconds)
            .min(900_u64.saturating_sub(waited));
        check_rate(&db, source, &request.target, pair.calls_per_minute)?;
        audit(&db, source, &request.target, "admitted", &event)?;
        let mut command = exec_command(request, timeout);
        let child = command.spawn().map_err(|e| e.to_string())?;
        drop(lifecycle);
        collect(child, timeout, pair.output_bytes)
    })();
    let mut completed = event;
    completed["duration_ms"] = json!(start.elapsed().as_millis());
    match &result {
        Ok(value) => {
            completed["exit_code"] = value["exit_code"].clone();
            completed["truncated"] = value["truncated"].clone();
        }
        Err(error) => {
            completed["refusal"] = json!(error);
        }
    }
    audit(&db, source, &request.target, "completed", &completed)?;
    result
}
fn check_rate(
    db: &rusqlite::Connection,
    source: &str,
    target: &str,
    limit: u32,
) -> Result<(), String> {
    let count: u32 = db.query_row("SELECT count(*) FROM audit WHERE source=?1 AND target=?2 AND phase='admitted' AND time>=?3", rusqlite::params![source,target,i64::try_from(now().saturating_sub(60)).map_err(|_| "clock overflow")?], |r| r.get(0)).map_err(|e| e.to_string())?;
    if count >= limit {
        return Err("workspace command rate limit".into());
    }
    Ok(())
}
fn exec_command(request: &Run, timeout: u64) -> Command {
    let mut command = Command::new("/usr/bin/incus");
    command.env_clear().env("PATH", "/usr/bin:/bin");
    crate::workspace::incus_environment(&mut command);
    command.args([
        "exec",
        &request.target,
        "--user",
        "1000",
        "--group",
        "1000",
        "--cwd",
        request.cwd.as_deref().unwrap_or("/workspace"),
        "--",
        "/usr/bin/env",
        "-i",
        "HOME=/home/ubuntu",
        "USER=ubuntu",
        "LOGNAME=ubuntu",
        "PATH=/usr/local/bin:/usr/bin:/bin",
        "/usr/bin/timeout",
        "--signal=TERM",
        "--kill-after=2",
        &timeout.to_string(),
        "/bin/sh",
        "-c",
        &request.command,
    ]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}
fn bounded(mut input: impl Read, cap: usize) -> Result<(Vec<u8>, bool), String> {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut bytes = [0; 4096];
    loop {
        let n = input.read(&mut bytes).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let take = n.min(cap.saturating_sub(kept.len()));
        kept.extend_from_slice(&bytes[..take]);
        truncated |= take < n;
    }
    Ok((kept, truncated))
}
fn collect(mut child: std::process::Child, timeout: u64, cap: usize) -> Result<Value, String> {
    let stdout = child.stdout.take().ok_or("stdout missing")?;
    let stderr = child.stderr.take().ok_or("stderr missing")?;
    let out = std::thread::spawn(move || bounded(stdout, cap / 2));
    let err = std::thread::spawn(move || bounded(stderr, cap - cap / 2));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed().as_secs() > timeout + 5 {
            let _ = child.kill();
            break child.wait().map_err(|e| e.to_string())?;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (stdout, a) = out.join().map_err(|_| "stdout reader failed")??;
    let (stderr, b) = err.join().map_err(|_| "stderr reader failed")??;
    let (stdout, a) = output_text(&stdout, a, cap / 2);
    let (stderr, b) = output_text(&stderr, b, cap - cap / 2);
    Ok(
        json!({"exit_code":status.code().unwrap_or(137),"stdout":stdout,"stderr":stderr,"truncated":a||b,"trust":"untrusted"}),
    )
}
fn output_text(bytes: &[u8], truncated: bool, cap: usize) -> (String, bool) {
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    let truncated = truncated || text.len() > cap;
    if truncated {
        let marker = "\n[truncated]";
        let marker = &marker[..marker.len().min(cap)];
        let mut end = text.len().min(cap - marker.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(marker);
    }
    (text, truncated)
}

fn safe_path(path: &Path) -> Result<(), String> {
    #[cfg(test)]
    if crate::panic::test_root().is_some_and(|root| path.starts_with(root)) {
        return Ok(());
    }
    crate::init::safe_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> Value {
        json!({"policy":{"pairs":[{"source":"ws-a","target":"ws-b","timeout_seconds":60,"output_bytes":8192,"calls_per_minute":5,"concurrency":1}]},"bindings":{"ws-a":"a","ws-b":"b"}})
    }
    fn operation(next: &Value, previous: &Value) -> Operation {
        Operation {
            kind: "workspace-access".into(),
            target: "node".into(),
            node: "node".into(),
            parameters: parameters(next, previous),
            id: [0; 32],
            expires: now() + 300,
        }
    }
    #[test]
    fn apply_checks_drift_previous_panic_and_binding_changes_before_consuming() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        let path = root.path().join("policy-test.sqlite3");
        let mut db = rusqlite::Connection::open(&path).unwrap();
        initialize(&db).unwrap();
        let empty = read(&db).unwrap();
        let next = state();
        let op = operation(&next, &empty);
        let never = || -> Result<(), String> { panic!("must not consume approval") };
        assert!(
            apply_in(&mut db, &op, |_| Ok(empty.clone()), never)
                .unwrap_err()
                .contains("drift")
        );
        // A delete between prepare and apply changes the previous state. It cannot resurrect pairs.
        db.execute("INSERT INTO policy VALUES(1,?1)", [next.to_string()])
            .unwrap();
        let pending = operation(&next, &next);
        forget_in(&mut db, "ws-a").unwrap();
        assert!(
            apply_in(&mut db, &pending, |_| Ok(next.clone()), never)
                .unwrap_err()
                .contains("drift")
        );
        assert!(policy(&read(&db).unwrap()).unwrap().pairs.is_empty());
        std::fs::write(root.path().join("panic.json"), "{}").unwrap();
        assert!(
            apply_in(&mut db, &op, |_| Ok(next.clone()), never)
                .unwrap_err()
                .contains("panic")
        );
        db.execute("UPDATE policy SET value=?1", [next.to_string()])
            .unwrap();
        let mut rebound = next.clone();
        rebound["bindings"]["ws-a"] = json!("new incarnation");
        assert!(!narrows(&rebound, &next).unwrap());
        assert!(
            apply_in(
                &mut db,
                &operation(&rebound, &next),
                |_| Ok(rebound.clone()),
                never
            )
            .unwrap_err()
            .contains("panic")
        );
        assert!(narrows(&empty, &next).unwrap());
        std::fs::remove_file(root.path().join("panic.json")).unwrap();
        // Successful policy and its audit row commit together.
        apply_in(
            &mut db,
            &operation(&rebound, &next),
            |_| Ok(rebound.clone()),
            || {
                let mut other = rusqlite::Connection::open(&path).unwrap();
                other.busy_timeout(Duration::ZERO).unwrap();
                assert!(
                    forget_in(&mut other, "ws-a").is_err(),
                    "apply must hold the write transaction through consume"
                );
                Ok(())
            },
        )
        .unwrap();
        let data: String = db
            .query_row(
                "SELECT data FROM audit WHERE phase='policy-applied'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let event: Value = serde_json::from_str(&data).unwrap();
        assert_eq!(
            event["previous_digest"],
            parameters(&rebound, &next)["previous"]
        );
        assert_eq!(event["pairs"], rebound["policy"]["pairs"]);
        assert_eq!(read(&db).unwrap(), rebound);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn prepare_and_apply_take_lifecycle_lock_before_reading_or_consuming() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        let held = crate::workspace::operation_lock().unwrap();
        assert!(
            prepare(r#"{"pairs":[]}"#)
                .unwrap_err()
                .contains("operation already running")
        );
        assert!(
            apply(&operation(&state(), &state()), Value::Null)
                .unwrap_err()
                .contains("operation already running")
        );
        drop(held);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn retention_is_by_age_so_floods_cannot_evict_recent_rows() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        audit(&db, "owner", "node", "policy-applied", &json!({})).unwrap();
        // Far beyond any former row cap: ids jump, the owner's recent row survives.
        db.execute(
            "INSERT INTO audit VALUES(500000,unixepoch(),'ws-a','ws-b','request','{}')",
            [],
        )
        .unwrap();
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM audit WHERE phase='policy-applied'",
                [],
                |r| r.get::<_, u32>(0)
            )
            .unwrap(),
            1
        );
        // Opening again with the current schema version performs no migration write.
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        // A steady-state open returns early: a dropped trigger is not recreated.
        db.execute_batch("DROP TRIGGER audit_retention;").unwrap();
        initialize(&db).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='audit_retention'",
                [],
                |r| r.get::<_, u32>(0)
            )
            .unwrap(),
            0,
            "steady-state open must not migrate"
        );
    }
    #[test]
    fn steady_state_open_takes_no_write_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("access.sqlite3");
        let writer = rusqlite::Connection::open(&path).unwrap();
        initialize(&writer).unwrap();
        // While apply holds its long IMMEDIATE transaction, a reader still opens.
        writer.execute_batch("BEGIN IMMEDIATE;").unwrap();
        let reader = rusqlite::Connection::open(&path).unwrap();
        reader.busy_timeout(Duration::ZERO).unwrap();
        initialize(&reader).unwrap();
        writer.execute_batch("COMMIT;").unwrap();
    }
    #[test]
    fn retention_only_removes_expired_rows() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        db.execute("INSERT INTO audit VALUES(1,0,'a','b','completed','{}')", [])
            .unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            0
        );
        audit(&db, "a", "b", "completed", &json!({})).unwrap();
        assert!(db.execute("DELETE FROM audit", []).is_err());
        assert!(db.execute("UPDATE audit SET time=0", []).is_err());
        db.execute(
            "INSERT INTO audit VALUES(100002,unixepoch(),'a','b','completed','{}')",
            [],
        )
        .unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            2
        );
    }
    #[test]
    fn run_refuses_restore_marker_and_bounds_refusal_audits() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        let db = database().unwrap();
        let mut state = state();
        // Use real instance validation with a fake Incus response, never spawn a command.
        crate::incus::TEST_API.with(|f| {
            *f.borrow_mut() = Some(Box::new(|_, path| {
                let name = if path.contains("ws-a") { "a" } else { "b" };
                Ok(Some(crate::workspace::access_test_instance(name)))
            }));
        });
        for name in ["ws-a", "ws-b"] {
            state["bindings"][name] = json!(instance(name, true).unwrap());
        }
        db.execute("INSERT INTO policy VALUES(1,?1)", [state.to_string()])
            .unwrap();
        std::fs::create_dir_all(root.path().join("snapshots/a")).unwrap();
        std::fs::write(root.path().join("snapshots/a/broker-refresh-required"), "").unwrap();
        let request = Run {
            target: "ws-b".into(),
            command: "true".into(),
            cwd: None,
            timeout_seconds: None,
        };
        for _ in 0..30 {
            assert!(
                run("ws-a", &request)
                    .unwrap_err()
                    .contains("restore pending")
            );
        }
        assert!(run("ws-a", &request).unwrap_err().contains("source rate"));
        assert!(
            run("ws-unpaired", &request)
                .unwrap_err()
                .contains("pair not permitted")
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            60
        );
        crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn deletion_forgets_both_directions_and_audits_without_touching_other_pairs() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        let pair = |a: &str, b: &str| json!({"source":a,"target":b,"timeout_seconds":60,"output_bytes":8192,"calls_per_minute":5,"concurrency":1});
        let state = json!({"policy":{"pairs":[pair("ws-a","ws-b"),pair("ws-b","ws-a"),pair("ws-b","ws-c")]},"bindings":{"ws-a":"a","ws-b":"b","ws-c":"c"}});
        db.execute("INSERT INTO policy VALUES(1,?1)", [state.to_string()])
            .unwrap();
        forget_in(&mut db, "ws-a").unwrap();
        let next = read(&db).unwrap();
        assert_eq!(policy(&next).unwrap().pairs.len(), 1);
        assert!(next["bindings"]["ws-a"].is_null());
        assert_eq!(next["bindings"]["ws-b"], "b");
        let count: u32 = db
            .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
        forget_in(&mut db, "ws-a").unwrap();
        assert_eq!(next, read(&db).unwrap());
    }
    #[test]
    fn audit_is_append_only_and_rate_is_enforced_across_calls() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        assert!(check_rate(&db, "ws-a", "ws-b", 1).is_ok());
        audit(
            &db,
            "ws-a",
            "ws-b",
            "admitted",
            &json!({"command_digest":"abc"}),
        )
        .unwrap();
        assert!(check_rate(&db, "ws-a", "ws-b", 1).is_err());
        assert!(check_rate(&db, "ws-b", "ws-a", 1).is_ok());
        assert!(db.execute("DELETE FROM audit", []).is_err());
        assert!(db.execute("UPDATE audit SET data='{}'", []).is_err());
    }
    #[test]
    fn output_cap_includes_marker_and_replacement_characters() {
        for bytes in [vec![255; 100], b"hello world".to_vec()] {
            let (text, truncated) = output_text(&bytes, true, 16);
            assert!(truncated);
            assert!(text.len() <= 16);
            assert!(text.ends_with("[truncated]"));
        }
    }
    #[test]
    fn host_watchdog_bounds_a_hung_client() {
        let child = Command::new("/bin/sleep")
            .arg("30")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let result = collect(child, 0, 100).unwrap();
        assert_eq!(result["exit_code"], 137);
        assert!(start.elapsed() < Duration::from_secs(10));
    }
    #[test]
    fn every_call_rechecks_direction_policy_and_incarnation() {
        let pair = json!({"source":"ws-a","target":"ws-b","timeout_seconds":60,"output_bytes":8192,"calls_per_minute":5,"concurrency":1});
        let mut state =
            json!({"policy":{"pairs":[pair]},"bindings":{"ws-a":"first","ws-b":"second"}});
        let lookup = |name: &str| Ok(if name == "ws-a" { "first" } else { "second" }.into());
        assert!(check_binding(&state, "ws-a", "ws-b", lookup).is_ok());
        assert!(check_binding(&state, "ws-b", "ws-a", lookup).is_err());
        assert!(check_binding(&state, "ws-a", "ws-b", |_| Ok("recreated".into())).is_err());
        state["policy"]["pairs"] = json!([]);
        assert!(check_binding(&state, "ws-a", "ws-b", lookup).is_err());
        assert!(check_binding(&json!({}), "ws-a", "ws-b", lookup).is_err());
    }
    #[test]
    fn only_running_instances_are_admitted() {
        for status in [102, 104, 106, 107, 110] {
            assert!(require_running(&json!({"status_code":status}), true).is_err());
        }
        assert!(require_running(&json!({"status_code":103}), true).is_ok());
    }
    #[test]
    fn approval_digest_binds_exact_policy_and_previous_state() {
        let next = json!({"policy":{"pairs":[]},"bindings":{}});
        let params = parameters(&next, &next);
        assert_ne!(params, parameters(&json!({"policy":{"pairs":[1]}}), &next));
        assert_ne!(params, parameters(&next, &json!({"changed":true})));
    }
    #[test]
    fn command_has_fixed_identity_clean_environment_and_literal_shell_argument() {
        let run = Run {
            target: "ws-b".into(),
            command: "echo '$SECRET'; whoami".into(),
            cwd: None,
            timeout_seconds: None,
        };
        let command = exec_command(&run, 60);
        let args: Vec<_> = command.get_args().map(|s| s.to_str().unwrap()).collect();
        assert_eq!(
            &args[..7],
            ["exec", "ws-b", "--user", "1000", "--group", "1000", "--cwd"]
        );
        assert_eq!(args.last(), Some(&run.command.as_str()));
        assert!(args.windows(3).any(|s| s == ["--", "/usr/bin/env", "-i"]));
        assert_eq!(command.get_envs().filter(|(_, v)| v.is_some()).count(), 2);
    }
    #[test]
    fn output_is_drained_but_retention_is_bounded() {
        let (bytes, truncated) = bounded(&b"123456789"[..], 4).unwrap();
        assert_eq!(bytes, b"1234");
        assert!(truncated);
    }
    #[test]
    fn concurrency_slot_refuses_a_second_command_and_releases() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("slot");
        let first = crate::workspace::lock_file(&path).unwrap();
        assert!(crate::workspace::lock_file(&path).is_err());
        drop(first);
        assert!(crate::workspace::lock_file(&path).is_ok());
    }
    #[test]
    fn removal_is_available_during_panic() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        std::fs::write(root.path().join("panic.json"), "{}").unwrap();
        let old: Policy = serde_json::from_value(json!({"pairs":[{"source":"ws-a","target":"ws-b","timeout_seconds":60,"output_bytes":8192,"calls_per_minute":5,"concurrency":1}]})).unwrap();
        assert!(gate(&json!({"policy":Policy::default()}), &json!({"policy":old})).is_ok());
        assert!(gate(&json!({"policy":old}), &json!({"policy":Policy::default()})).is_err());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
}
