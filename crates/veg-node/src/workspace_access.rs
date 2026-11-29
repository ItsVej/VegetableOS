//! Same-node command access (decisions 60 and 67). The node validates live instances.
use ring::rand::SecureRandom;
use serde_json::{Value, json};
use std::{
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use veg_common::workspace_access::Run;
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
const SCHEMA_VERSION: i64 = 3;
fn initialize(db: &rusqlite::Connection) -> Result<(), String> {
    // WAL lets audit readers run alongside short admission transactions.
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
    let mut removed_policy = false;
    let migrated = (|| {
        if version(db)? >= SCHEMA_VERSION {
            return Ok(());
        }
        let had_policy: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='policy')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        // Retention is by age only. A row cap would let a flooding guest evict
        // recent owner and command events; the per-source rate caps bound size.
        db.execute_batch(&format!("CREATE TABLE IF NOT EXISTS audit(id INTEGER PRIMARY KEY, time INTEGER NOT NULL, source TEXT NOT NULL, target TEXT NOT NULL, phase TEXT NOT NULL, data TEXT NOT NULL); CREATE INDEX IF NOT EXISTS audit_time ON audit(time); CREATE INDEX IF NOT EXISTS audit_source_rate ON audit(source,phase,time); CREATE INDEX IF NOT EXISTS audit_rate ON audit(source,target,phase,time); CREATE TRIGGER IF NOT EXISTS audit_no_update BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'append only'); END; DROP TRIGGER IF EXISTS audit_no_delete; CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit WHEN OLD.time >= unixepoch()-2592000 BEGIN SELECT RAISE(ABORT,'append only'); END; DROP TRIGGER IF EXISTS audit_retention; CREATE TRIGGER audit_retention AFTER INSERT ON audit BEGIN DELETE FROM audit WHERE time < unixepoch()-2592000; END; PRAGMA user_version={SCHEMA_VERSION};"))
            .map_err(|e| e.to_string())?;
        if had_policy {
            use rusqlite::OptionalExtension;
            let legacy: Option<String> = db
                .query_row("SELECT value FROM policy WHERE id=1", [], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            let digest = legacy
                .as_ref()
                .map(|raw| veg_common::identity::digest_hex(raw.as_bytes()));
            let count = legacy
                .as_ref()
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                .and_then(|value| value["policy"]["pairs"].as_array().map(Vec::len));
            audit(
                db,
                "node",
                "node",
                "pair-policy-removed",
                &json!({"decision":67,"previous_digest":digest,"pair_count":count}),
            )?;
            db.execute_batch("DROP TABLE policy;")
                .map_err(|e| e.to_string())?;
            removed_policy = true;
        }
        Ok(())
    })();
    match migrated {
        Ok(()) => {
            db.execute_batch("COMMIT;").map_err(|e| e.to_string())?;
            if removed_policy {
                eprintln!(
                    "decision 67: removed legacy workspace pair policy; same-node access is now default"
                );
            }
            Ok(())
        }
        Err(error) => {
            let _ = db.execute_batch("ROLLBACK;");
            Err(error)
        }
    }
}
fn instance(name: &str) -> Result<(), String> {
    if !veg_common::workspace_access::workspace(name) {
        return Err("workspace instance required".into());
    }
    let name = name.strip_prefix("ws-").ok_or("workspace required")?;
    let value = crate::workspace::get_instance(name)?.ok_or("workspace missing")?;
    crate::workspace::validate_instance(&value, name)?;
    require_running(&value)?;
    value["expanded_config"]["volatile.uuid"]
        .as_str()
        .filter(|v| v.len() == 36 && v.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .ok_or("workspace UUID missing")?;
    value["created_at"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("workspace incarnation missing")?;
    Ok(())
}
fn require_running(value: &Value) -> Result<(), String> {
    if value["status_code"] != 103 {
        return Err("workspace must be Running".into());
    }
    Ok(())
}

fn check_pair(source: &str, target: &str) -> Result<(), String> {
    if source == target {
        return Err("cannot target own workspace".into());
    }
    instance(source)?;
    instance(target)?;
    Ok(())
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
/// Local owner diagnostic; never exposed to the tenant or fleet MCP.
pub(crate) fn print_audit() -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("workspace access audit requires root".into());
    }
    println!("{}", activity(&database()?)?);
    Ok(())
}
fn activity(db: &rusqlite::Connection) -> Result<Value, String> {
    let mut stmt = db
        .prepare("SELECT time,source,target,phase,data FROM audit ORDER BY id DESC LIMIT 40")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut events = Vec::new();
    for row in rows {
        let (time, source, target, phase, data) = row.map_err(|e| e.to_string())?;
        let mut value: Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        value["time"] = json!(time);
        value["source"] = json!(source);
        value["target"] = json!(target);
        value["phase"] = json!(phase);
        events.push(value);
    }
    Ok(json!({"activity":events,"trust":"untrusted"}))
}
pub(crate) fn peers(source: &str) -> Result<Value, String> {
    crate::panic::allow_operations()?;
    instance(source)?;
    // Run the legacy-policy migration; fail closed if audit storage is unusable.
    let _db = database()?;
    let inventory = crate::incus::api("GET", "/instances?recursion=1", None, false)?
        .ok_or("workspace inventory missing")?;
    let mut peers = Vec::new();
    for value in inventory.as_array().ok_or("invalid workspace inventory")? {
        let Some(name) = value["name"].as_str() else {
            continue;
        };
        if name == source || !veg_common::workspace_access::workspace(name) {
            continue;
        }
        let plain = name.strip_prefix("ws-").ok_or("workspace required")?;
        if crate::workspace::validate_instance(value, plain).is_ok() {
            peers.push(json!({"name":plain,"running":value["status_code"] == 103}));
        }
    }
    peers.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"peers":peers,"trust":"untrusted"}))
}

pub(crate) fn run(source: &str, request: &Run) -> Result<Value, String> {
    request.validate()?;
    let request = &Run {
        target: format!("ws-{}", request.target),
        command: request.command.clone(),
        cwd: request.cwd.clone(),
        timeout_seconds: request.timeout_seconds,
    };
    check_pair(source, &request.target)?;
    let mut db = database()?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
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
        check_pair(source, &request.target)?;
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
        // Only the 900 s ceiling shrinks by the wait: short commands keep
        // their full budget, and the worst case still fits the broker limit.
        let timeout = request
            .timeout_seconds
            .unwrap_or(60)
            .min(900_u64.saturating_sub(waited));
        check_rate(&db, source, &request.target, 30)?;
        audit(&db, source, &request.target, "admitted", &event)?;
        #[cfg(test)]
        if let Some(result) = crate::panic::effect(
            "workspace-peer-run",
            json!({"target":request.target,"timeout":timeout}),
        ) {
            return result;
        }
        let mut command = exec_command(request, timeout);
        let child = command.spawn().map_err(|e| e.to_string())?;
        drop(lifecycle);
        collect(child, timeout, 8192)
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
pub(crate) fn exec_command(request: &Run, timeout: u64) -> Command {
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

/// Owner-only streaming operation. The callback sees bounded untrusted output;
/// audit contains only fixed phase names, never output or credentials.
pub(crate) fn managed_t3(
    workspace: &str,
    cancelled: &std::sync::atomic::AtomicBool,
    mut output: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    crate::workspace::validate_name(workspace)?;
    if crate::incus::api("GET", &format!("/instances/{workspace}"), None, true)?
        .is_some_and(|vm| crate::windows_workspace::is_pilot(&vm))
    {
        return managed_windows_t3(workspace, cancelled, output);
    }
    let target = format!("ws-{workspace}");
    let deadline = Instant::now() + Duration::from_secs(600);
    let db = database()?;
    audit(&db, "owner", &target, "t3-login-start", &json!({}))?;
    let result = (|| {
        // Device approval must not monopolize the tenant MCP's node-wide slot.
        let _slot = crate::workspace::lock_file(&t3_login_slot(workspace))?;
        for stage in ["login", "up"] {
            let lifecycle = crate::workspace::operation_lock_within(Duration::from_secs(20))?;
            crate::panic::allow_operations()?;
            instance(&target)?;
            if !crate::t3_connect::enabled(workspace) {
                return Err("T3 Connect must be enabled".into());
            }
            if crate::snapshot::directory(workspace)?
                .join("broker-refresh-required")
                .exists()
            {
                return Err("workspace restore pending".into());
            }
            if stage == "login" {
                check_rate(&db, "owner", &target, 5)?;
                audit(
                    &db,
                    "owner",
                    &target,
                    "admitted",
                    &json!({"operation":"t3-login"}),
                )?;
            }
            if cancelled.load(Ordering::Relaxed) {
                return Err("T3 login cancelled".into());
            }
            let lifecycle = if stage == "login" {
                drop(lifecycle);
                crate::t3_runtime::ensure(workspace, cancelled, deadline)?;
                let lifecycle = crate::workspace::operation_lock_within(Duration::from_secs(20))?;
                crate::panic::allow_operations()?;
                instance(&target)?;
                if !crate::t3_connect::enabled(workspace)
                    || crate::snapshot::directory(workspace)?
                        .join("broker-refresh-required")
                        .exists()
                {
                    return Err("T3 setup changed during runtime delivery; retry".into());
                }
                if cancelled.load(Ordering::Relaxed) {
                    return Err("T3 login cancelled".into());
                }
                lifecycle
            } else {
                lifecycle
            };
            let request = Run {
                target: target.clone(),
                cwd: None,
                timeout_seconds: Some(600),
                command: t3_command(stage),
            };
            #[cfg(test)]
            if let Some(result) = crate::panic::effect(
                "t3-login-exec",
                json!({"stage":stage,"command":request.command}),
            ) {
                result?;
                continue;
            }
            let mut command = exec_command(&request, 600);
            let child = command.spawn().map_err(|_| "T3 login unavailable")?;
            drop(lifecycle);
            stream_t3(
                child,
                Some(&request),
                cancelled,
                deadline,
                stage,
                &mut output,
            )?;
        }
        Ok(())
    })();
    audit(
        &db,
        "owner",
        &target,
        if result.is_ok() {
            "t3-login-success"
        } else {
            "t3-login-failure"
        },
        &json!({}),
    )?;
    result
}

fn t3_login_slot(workspace: &str) -> std::path::PathBuf {
    let slot = std::path::PathBuf::from(format!("/var/lib/vegetableos/t3-login-{workspace}.lock"));
    #[cfg(test)]
    let slot =
        crate::panic::test_root().map_or(slot, |r| r.join(format!("t3-login-{workspace}.lock")));
    slot
}

/// The guest script with the pinned tool list. The here-string ends only at `'@`.
fn windows_t3_script() -> Result<String, String> {
    const SCRIPT: &str = include_str!("../../../templates/windows-11/connect-t3.ps1");
    const TOOLS: &str = include_str!("../../../templates/windows-11/tools.json");
    const TOOL_PATH: &str = include_str!("../../../templates/windows-11/tool-path.ps1");
    if TOOLS.contains("'@") || !SCRIPT.is_ascii() || !TOOLS.is_ascii() || !TOOL_PATH.is_ascii() {
        return Err("invalid Windows T3 script".into());
    }
    Ok(SCRIPT
        .replacen("VEGETABLEOS_TOOLS", TOOLS.trim_end(), 1)
        .replacen("VEGETABLEOS_TOOL_PATH", TOOL_PATH.trim_end(), 1))
}

/// Windows T3 Connect sign-in over the workspace's own SSH service as `veg`.
/// Windows controls its own internet access, so no T3 Connect egress grant applies.
fn managed_windows_t3(
    workspace: &str,
    cancelled: &std::sync::atomic::AtomicBool,
    mut output: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    use std::{io::Write, sync::atomic::Ordering};
    let deadline = Instant::now() + Duration::from_secs(600);
    let db = database()?;
    audit(&db, "owner", workspace, "t3-login-start", &json!({}))?;
    let result = (|| {
        let script = windows_t3_script()?;
        let _slot = crate::workspace::lock_file(&t3_login_slot(workspace))?;
        for stage in ["login", "up"] {
            let lifecycle = crate::workspace::operation_lock_within(Duration::from_secs(20))?;
            crate::panic::allow_operations()?;
            #[cfg(test)]
            if let Some(result) =
                crate::panic::effect("t3-login-exec", json!({"stage":stage,"windows":true}))
            {
                result?;
                continue;
            }
            // Readiness first: attempts before Windows SSH exists do not use the rate limit.
            let (mut command, _hosts) = crate::browser_shell::windows_command(workspace)?;
            if stage == "login" {
                check_rate(&db, "owner", workspace, 5)?;
                audit(
                    &db,
                    "owner",
                    workspace,
                    "admitted",
                    &json!({"operation":"t3-login"}),
                )?;
            }
            if cancelled.load(Ordering::Relaxed) {
                return Err("T3 login cancelled".into());
            }
            // The default Windows shell passes this to PowerShell, which reads the script from stdin.
            command.args([
                "powershell.exe",
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("\"& ([scriptblock]::Create([Console]::In.ReadToEnd())) {stage}\""),
            ]);
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|_| "T3 login unavailable")?;
            drop(lifecycle);
            let sent = child
                .stdin
                .take()
                .ok_or("T3 login unavailable")
                .and_then(|mut stdin| {
                    stdin
                        .write_all(script.as_bytes())
                        .map_err(|_| "T3 login unavailable")
                });
            if sent.is_err() {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Windows SSH is not ready".into());
            }
            stream_t3(child, None, cancelled, deadline, stage, &mut output).map_err(|reason| {
                // OpenSSH exits 255 when it cannot connect or verify the workspace.
                if reason.starts_with(&format!("T3 {stage} exited with code 255")) {
                    "Windows SSH is not ready".into()
                } else {
                    reason
                }
            })?;
        }
        Ok(())
    })();
    audit(
        &db,
        "owner",
        workspace,
        if result.is_ok() {
            "t3-login-success"
        } else {
            "t3-login-failure"
        },
        &json!({}),
    )?;
    result
}

fn t3_command(stage: &str) -> String {
    format!(
        "{} -- {stage}",
        include_str!("../../../templates/ubuntu-26.04/t3-login.sh").trim_end()
    )
}

#[allow(clippy::too_many_lines)] // Keep bounded output, cancellation and child cleanup together.
/// `guest` names the Ubuntu exec whose guest unit must also stop on failure.
/// Windows sessions end with their SSH connection.
fn stream_t3(
    mut child: std::process::Child,
    guest: Option<&Run>,
    cancelled: &std::sync::atomic::AtomicBool,
    deadline: Instant,
    stage: &str,
    output: &mut impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    #[cfg(test)]
    let _ = guest;
    let mut stderr = child.stderr.take().ok_or("T3 error output unavailable")?;
    rustix::fs::fcntl_setfl(&stderr, rustix::fs::OFlags::NONBLOCK)
        .map_err(|_| "T3 error output unavailable")?;
    let tail = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let errors = tail.clone();
    let stop_errors = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped_errors = stop_errors.clone();
    let error_reader = std::thread::spawn(move || {
        let mut buffer = [0; 1024];
        loop {
            match stderr.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    let mut tail = errors
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    tail.extend_from_slice(&buffer[..n]);
                    if tail.len() > 2048 {
                        let excess = tail.len() - 2048;
                        tail.drain(..excess);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if stopped_errors.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });
    let mut stdout = child.stdout.take().ok_or("T3 output unavailable")?;
    rustix::fs::fcntl_setfl(&stdout, rustix::fs::OFlags::NONBLOCK)
        .map_err(|_| "T3 output unavailable")?;
    let (send, receive) = std::sync::mpsc::sync_channel::<Result<String, String>>(16);
    let stop_reader = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped = stop_reader.clone();
    let reader = std::thread::spawn(move || {
        let mut line = Vec::new();
        let mut total = 0;
        let mut buffer = [0; 1024];
        while !stopped.load(Ordering::Relaxed) {
            let n = match stdout.read(&mut buffer) {
                Ok(0) => {
                    if !line.is_empty() {
                        let _ = send
                            .send(String::from_utf8(line).map_err(|_| "Invalid T3 output".into()));
                    }
                    break;
                }
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                Err(_) => {
                    let _ = send.send(Err("T3 output unavailable".into()));
                    break;
                }
            };
            total += n;
            if total > 65536 {
                let _ = send.send(Err("T3 output too large".into()));
                break;
            }
            for byte in &buffer[..n] {
                line.push(*byte);
                if line.len() > 4096 {
                    let _ = send.send(Err("T3 output too large".into()));
                    return;
                }
                if *byte == b'\n'
                    && send
                        .send(
                            String::from_utf8(std::mem::take(&mut line))
                                .map_err(|_| "Invalid T3 output".into()),
                        )
                        .is_err()
                {
                    return;
                }
            }
        }
    });
    let result: Result<(), String> = (|| {
        loop {
            if cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
                return Err(if Instant::now() >= deadline {
                    "T3 sign-in timed out after 10 minutes"
                } else {
                    "T3 login cancelled"
                }
                .into());
            }
            match receive.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => output(&line?)?,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        loop {
            if cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
                return Err(if Instant::now() >= deadline {
                    "T3 sign-in timed out after 10 minutes"
                } else {
                    "T3 login cancelled"
                }
                .into());
            }
            if let Some(status) = child.try_wait().map_err(|_| "T3 login unavailable")? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!(
                        "T3 {stage} exited with code {}",
                        status.code().unwrap_or(137)
                    ))
                };
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    })();
    if result.is_err() {
        // Kill the guest cgroup, not merely the host Incus client.
        #[cfg(not(test))]
        if let Some(request) = guest {
            let stop = Run {
            command:
                "XDG_RUNTIME_DIR=/run/user/1000 systemctl --user stop vegetableos-t3-login.service"
                    .into(),
            target: request.target.clone(),
            cwd: None,
            timeout_seconds: Some(10),
        };
            let guest = exec_command(&stop, 10);
            let mut command = Command::new("/usr/bin/timeout");
            command
                .args(["--signal=KILL", "15", "/usr/bin/incus"])
                .args(guest.get_args())
                .env_clear()
                .env("PATH", "/usr/bin:/bin");
            crate::workspace::incus_environment(&mut command);
            let _ = command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
    }
    let _ = child.wait();
    stop_reader.store(true, Ordering::Relaxed);
    drop(receive);
    let _ = reader.join();
    stop_errors.store(true, Ordering::Relaxed);
    let _ = error_reader.join();
    result.map_err(|reason| {
        let bytes = tail
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if stage == "up"
            && reason.starts_with("T3 up exited with code ")
            && let Some(fixed) = t3_up_reason(&bytes)
        {
            return fixed.into();
        }
        let detail = sanitise_t3_tail(&bytes);
        if detail.is_empty() {
            reason
        } else {
            format!("{reason}: {detail}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_t3_stream_checks_exit_output_limits_and_deadlines() {
        use std::sync::atomic::AtomicBool;
        for (script, seconds, stage, ok) in [
            ("printf 'Code: BCDF-GHJK\\n'", 2, "login", true),
            (
                "echo 'Permission denied' >&2; echo 'token-secret' >&2; exit 7",
                2,
                "login",
                false,
            ),
            (
                "echo 'Relay managed tunnel limit reached: secret-token' >&2; exit 1",
                2,
                "up",
                false,
            ),
            ("echo 'unknown secret-token' >&2; exit 1", 2, "up", false),
            ("printf '%05000d' 0", 2, "login", false),
            ("exec sleep 30", 0, "login", false),
        ] {
            let child = Command::new("/bin/sh")
                .args(["-c", script])
                .stderr(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let request = Run {
                target: "invalid-unit-test-target".into(),
                command: String::new(),
                cwd: None,
                timeout_seconds: None,
            };
            let result = stream_t3(
                child,
                Some(&request),
                &AtomicBool::new(false),
                Instant::now() + Duration::from_secs(seconds),
                stage,
                &mut |_| Ok(()),
            );
            assert_eq!(result.is_ok(), ok);
            if stage == "up" {
                let reason = result.as_ref().unwrap_err();
                assert!(!reason.contains("secret-token"));
                if script.contains("limit reached") {
                    assert_eq!(reason, t3_up_reason(script.as_bytes()).unwrap());
                } else {
                    assert_eq!(reason, "T3 up exited with code 1");
                }
            }
            if script.contains("exit 7") {
                let reason = result.unwrap_err();
                assert!(
                    reason.contains("T3 login exited with code 7: Permission denied"),
                    "{reason}"
                );
                assert!(!reason.contains("token-secret"));
            }
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // Keep the admission matrix and its cleanup in one table-driven test.
    fn managed_t3_admission_stages_and_redacted_audit() {
        use std::sync::atomic::AtomicBool;
        for mode in [
            "success",
            "login-fail",
            "up-fail",
            "disabled",
            "restore",
            "panic",
            "rate",
            "stopped",
        ] {
            let root = tempfile::tempdir().unwrap();
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
            std::fs::create_dir(root.path().join("t3-connect")).unwrap();
            if mode != "disabled" {
                std::fs::write(
                    root.path().join("t3-connect/demo.json"),
                    r#"{"address":"10.231.2.3","install_until":0}"#,
                )
                .unwrap();
            }
            if mode == "restore" {
                std::fs::write(
                    crate::snapshot::directory("demo")
                        .unwrap()
                        .join("broker-refresh-required"),
                    "pending",
                )
                .unwrap();
            }
            if mode == "rate" {
                let db = database().unwrap();
                for _ in 0..5 {
                    audit(&db, "owner", "ws-demo", "admitted", &json!({})).unwrap();
                }
            }
            let stages = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
            let calls = stages.clone();
            crate::incus::TEST_API.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |_, _| {
                    let mut value = crate::workspace::access_test_instance("demo");
                    if mode == "stopped" {
                        value["status_code"] = json!(102);
                    }
                    Ok(Some(value))
                }));
            });
            crate::panic::EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |name, data| match name {
                    "panic_status" => Ok(json!(if mode == "panic" { "active" } else { "clear" })),
                    "drop-status" => Ok(json!(false)),
                    "t3-runtime-ready" => Ok(json!(true)),
                    "t3-login-exec" => {
                        let stage = data["stage"].as_str().unwrap();
                        assert!(
                            data["command"]
                                .as_str()
                                .unwrap()
                                .ends_with(&format!("-- {stage}"))
                        );
                        assert!(
                            data["command"]
                                .as_str()
                                .unwrap()
                                .contains("t3 up --connect --no-lan --yes")
                        );
                        calls.borrow_mut().push(stage.into());
                        if mode == format!("{stage}-fail") {
                            Err("SYNTHETIC-SECRET".into())
                        } else {
                            Ok(Value::Null)
                        }
                    }
                    _ => panic!("unexpected effect {name}"),
                }));
            });
            // A long-running tenant command must not exclude an owner device login.
            let _tenant =
                crate::workspace::lock_file(&root.path().join("workspace-access.lock")).unwrap();
            let result = managed_t3("demo", &AtomicBool::new(false), |_| Ok(()));
            assert_eq!(result.is_ok(), mode == "success", "{mode}: {result:?}");
            let expected = match mode {
                "success" | "up-fail" => vec!["login", "up"],
                "login-fail" => vec!["login"],
                _ => vec![],
            };
            assert_eq!(*stages.borrow(), expected, "{mode}");
            let db = database().unwrap();
            let rows = activity(&db).unwrap();
            assert!(!rows.to_string().contains("SYNTHETIC-SECRET"));
            assert_eq!(
                rows["activity"][0]["phase"],
                if mode == "success" {
                    "t3-login-success"
                } else {
                    "t3-login-failure"
                }
            );
            assert!(
                rows["activity"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["phase"] == "t3-login-start")
            );
            crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
            crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        }
    }
    #[test]
    fn windows_t3_signs_in_over_ssh_without_a_t3_connect_grant() {
        use std::sync::atomic::AtomicBool;
        for mode in ["success", "up-fail", "panic"] {
            let root = tempfile::tempdir().unwrap();
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
            let stages = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
            let calls = stages.clone();
            crate::incus::TEST_API.with(|f| {
                *f.borrow_mut() = Some(Box::new(|_, path| {
                    assert_eq!(path, "/instances/win-demo");
                    Ok(Some(json!({
                        "type":"virtual-machine",
                        "config":{"user.vegetableos.windows-pilot":"true"},
                        "expanded_config":{"image.os":"Windows"}
                    })))
                }));
            });
            crate::panic::EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |name, data| match name {
                    "panic_status" => Ok(json!(if mode == "panic" { "active" } else { "clear" })),
                    "drop-status" => Ok(json!(false)),
                    "t3-login-exec" => {
                        assert_eq!(data["windows"], true);
                        let stage = data["stage"].as_str().unwrap();
                        calls.borrow_mut().push(stage.into());
                        if mode == format!("{stage}-fail") {
                            Err("SYNTHETIC-SECRET".into())
                        } else {
                            Ok(Value::Null)
                        }
                    }
                    _ => panic!("unexpected effect {name}"),
                }));
            });
            let result = managed_t3("win-demo", &AtomicBool::new(false), |_| Ok(()));
            assert_eq!(result.is_ok(), mode == "success", "{mode}: {result:?}");
            let expected = match mode {
                "success" | "up-fail" => vec!["login", "up"],
                _ => vec![],
            };
            assert_eq!(*stages.borrow(), expected, "{mode}");
            let rows = activity(&database().unwrap()).unwrap();
            assert!(!rows.to_string().contains("SYNTHETIC-SECRET"));
            assert_eq!(rows["activity"][0]["target"], "win-demo");
            crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
            crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        }
    }

    #[test]
    fn windows_t3_script_embeds_the_pinned_tools_once() {
        let script = windows_t3_script().unwrap();
        assert!(script.starts_with('#'));
        assert!(!script.contains("VEGETABLEOS_TOOLS"));
        assert!(!script.contains("VEGETABLEOS_TOOL_PATH"));
        let tools: Value =
            serde_json::from_str(include_str!("../../../templates/windows-11/tools.json")).unwrap();
        let t3 = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "t3")
            .unwrap();
        assert_eq!(script.matches(t3["sha256"].as_str().unwrap()).count(), 1);
        // PowerShell takes the parameter block only as the script's first statement.
        let code = script
            .lines()
            .find(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .unwrap();
        assert!(code.starts_with("param("), "{code}");
    }

    #[test]
    fn default_run_audits_admission_and_completion_without_policy() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        crate::incus::TEST_API.with(|f| {
            *f.borrow_mut() = Some(Box::new(|_, path| {
                Ok(Some(crate::workspace::access_test_instance(
                    if path.ends_with("ws-a") { "a" } else { "b" },
                )))
            }));
        });
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = Some(Box::new(|name, data| {
            if name == "panic_status" { return Ok(json!("clear")); }
            if name == "drop-status" { return Ok(json!(false)); }
            assert_eq!(name, "workspace-peer-run");
            assert_eq!(data["target"], "ws-b");
            assert_eq!(data["timeout"], 900);
            Ok(json!({"exit_code":0,"stdout":"ok","stderr":"","truncated":false,"trust":"untrusted"}))
        })));
        let request = Run {
            target: "b".into(),
            command: "pwd".into(),
            cwd: None,
            timeout_seconds: Some(900),
        };
        assert_eq!(run("ws-a", &request).unwrap()["stdout"], "ok");
        let db = database().unwrap();
        let mut query = db
            .prepare("SELECT phase,data FROM audit ORDER BY id")
            .unwrap();
        let rows = query
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
            ["request", "admitted", "completed"]
        );
        let first: Value = serde_json::from_str(&rows[0].1).unwrap();
        let last: Value = serde_json::from_str(&rows[2].1).unwrap();
        assert_eq!(first["call_id"], last["call_id"]);
        assert_eq!(last["exit_code"], 0);
        assert_eq!(
            first["command_digest"],
            veg_common::identity::digest_hex(b"pwd")
        );
        assert!(last.get("stdout").is_none());
        crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn audit_reader_is_bounded_newest_first_and_has_no_policy() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        for index in 0..45 {
            audit(&db, "ws-a", "ws-b", "completed", &json!({"index":index})).unwrap();
        }
        let result = activity(&db).unwrap();
        assert!(result.get("policy").is_none());
        let rows = result["activity"].as_array().unwrap();
        assert_eq!(rows.len(), 40);
        assert_eq!(rows[0]["index"], 44);
        assert_eq!(rows[39]["index"], 5);
        assert_eq!(rows[0]["source"], "ws-a");
        assert_eq!(rows[0]["target"], "ws-b");
        assert_eq!(rows[0]["phase"], "completed");
        assert!(rows[0]["time"].as_u64().unwrap() > 0);
        if crate::init::effective_uid().unwrap() != "0" {
            assert_eq!(
                print_audit().unwrap_err(),
                "workspace access audit requires root"
            );
        }
    }
    #[test]
    fn migration_records_valid_legacy_pair_count_and_digest() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        let legacy = json!({"policy":{"pairs":[{"source":"ws-a","target":"ws-b"}]},"bindings":{}})
            .to_string();
        db.execute_batch("CREATE TABLE policy(id INTEGER PRIMARY KEY,value TEXT);")
            .unwrap();
        db.execute("INSERT INTO policy VALUES(1,?1)", [&legacy])
            .unwrap();
        initialize(&db).unwrap();
        let row = &activity(&db).unwrap()["activity"][0];
        assert_eq!(row["pair_count"], 1);
        assert_eq!(
            row["previous_digest"],
            veg_common::identity::digest_hex(legacy.as_bytes())
        );
    }
    #[test]
    fn migration_removes_legacy_policy_once_preserving_audit() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        audit(&db, "ws-a", "ws-b", "completed", &json!({"call_id":"old"})).unwrap();
        db.execute_batch("CREATE TABLE policy(id INTEGER PRIMARY KEY, value TEXT); INSERT INTO policy VALUES(1,'malformed legacy policy'); PRAGMA user_version=2;").unwrap();
        initialize(&db).unwrap();
        initialize(&db).unwrap();
        assert!(db.prepare("SELECT * FROM policy").is_err());
        let event = &activity(&db).unwrap()["activity"][0];
        assert_eq!(
            event["previous_digest"],
            veg_common::identity::digest_hex(b"malformed legacy policy")
        );
        assert!(event["pair_count"].is_null());
        assert_eq!(event["phase"], "pair-policy-removed");
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM audit WHERE phase='pair-policy-removed'",
                [],
                |r| r.get::<_, u32>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM audit WHERE phase='completed'",
                [],
                |r| r.get::<_, u32>(0)
            )
            .unwrap(),
            1
        );
    }
    #[test]
    fn default_pairs_discovery_and_cross_node_refusal() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        crate::incus::TEST_API.with(|f| *f.borrow_mut() = Some(Box::new(|_, path| {
            let a = crate::workspace::access_test_instance("a");
            let mut b = crate::workspace::access_test_instance("b");
            b["status_code"] = json!(102);
            Ok(match path {
                "/instances/ws-a" => Some(a.clone()),
                "/instances/ws-b" => Some(crate::workspace::access_test_instance("b")),
                "/instances?recursion=1" => Some(json!([b, a, {"name":"op-operator","status_code":103}, {"name":"ws-invalid","status_code":103}])),
                _ => None,
            })
        })));
        assert!(check_pair("ws-a", "ws-b").is_ok());
        assert!(check_pair("ws-b", "ws-a").is_ok());
        assert!(check_pair("ws-a", "ws-a").is_err());
        assert!(
            check_pair("ws-a", "ws-remote")
                .unwrap_err()
                .contains("missing")
        );
        assert!(check_pair("ws-a", "node/ws-b").is_err());
        assert!(check_pair("ws-a", "op-operator").is_err());
        assert_eq!(
            peers("ws-a").unwrap()["peers"],
            json!([{"name":"b","running":false}])
        );
        crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn retention_is_by_age_so_floods_cannot_evict_recent_rows() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        audit(&db, "owner", "node", "owner-event", &json!({})).unwrap();
        // Far beyond any former row cap: ids jump, the owner's recent row survives.
        db.execute(
            "INSERT INTO audit VALUES(500000,unixepoch(),'ws-a','ws-b','request','{}')",
            [],
        )
        .unwrap();
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM audit WHERE phase='owner-event'",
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
        // While admission holds an IMMEDIATE transaction, a reader still opens.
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
        // Use real instance validation with a fake Incus response, never spawn a command.
        crate::incus::TEST_API.with(|f| {
            *f.borrow_mut() = Some(Box::new(|_, path| {
                let name = if path.contains("ws-a") { "a" } else { "b" };
                Ok(Some(crate::workspace::access_test_instance(name)))
            }));
        });
        std::fs::create_dir_all(root.path().join("snapshots/a")).unwrap();
        std::fs::write(root.path().join("snapshots/a/broker-refresh-required"), "").unwrap();
        let request = Run {
            target: "b".into(),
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
        assert_eq!(
            db.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            60
        );
        crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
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
    fn only_running_instances_are_admitted() {
        for status in [102, 104, 106, 107, 110] {
            assert!(require_running(&json!({"status_code":status})).is_err());
        }
        assert!(require_running(&json!({"status_code":103})).is_ok());
    }
    #[test]
    fn command_has_fixed_identity_clean_environment_and_literal_shell_argument() {
        let run = Run {
            target: "b".into(),
            command: "echo '$SECRET'; whoami".into(),
            cwd: None,
            timeout_seconds: None,
        };
        let mut run = run;
        run.target = "ws-b".into();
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
}

/// Guest-controlled logs select a fixed explanation; no guest bytes are returned.
fn t3_up_reason(bytes: &[u8]) -> Option<&'static str> {
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    text.lines().rev().find_map(|line| {
        if line.contains("relay managed tunnel limit reached") {
            Some("Your T3 account already uses all its T3 Connect machines (3). Unlink an unused one in the T3 app, then try again.")
        } else if line.contains("failed to download cloudflared") || line.contains("cloudflared download failed") {
            Some("T3 couldn't get its relay client. Try again.")
        } else {
            None
        }
    })
}

#[test]
fn t3_up_reasons_are_fixed_and_unknown_text_is_never_echoed() {
    assert_eq!(
        t3_up_reason(b"Relay managed tunnel limit reached: secret-token"),
        Some(
            "Your T3 account already uses all its T3 Connect machines (3). Unlink an unused one in the T3 app, then try again."
        )
    );
    for text in [
        "Failed to download cloudflared: token=secret",
        "cloudflared download failed: secret",
    ] {
        assert_eq!(
            t3_up_reason(text.as_bytes()),
            Some("T3 couldn't get its relay client. Try again.")
        );
    }
    assert_eq!(
        t3_up_reason(
            b"Relay managed tunnel limit reached
Failed to download cloudflared"
        ),
        Some("T3 couldn't get its relay client. Try again.")
    );
    assert_eq!(
        t3_up_reason(b"secret-token arbitrary unknown failure"),
        None
    );
    assert_eq!(
        sanitise_t3_tail(b"secret-token arbitrary unknown failure"),
        ""
    );
}

/// Treat all free-form diagnostics as potential secrets. Only complete known
/// messages survive; even an unknown short ASCII word could be a bearer token.
pub(crate) fn sanitise_t3_tail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.lines()
        .filter_map(|line| match line.trim() {
            "T3 runtime missing" => Some("T3 runtime missing"),
        "T3 runtime install already locked; if no installation is running remove .0.1.11.install.lock and retry" => Some("T3 runtime install already locked; if no installation is running remove .0.1.11.install.lock and retry"),
        "T3 runtime requires Linux x86_64" => Some("T3 runtime requires Linux x86_64"),
            // Fixed Windows install failures from connect-t3.ps1.
            line @ ("Could not download git"
            | "Could not download t3"
            | "SHA-256 mismatch for git"
            | "SHA-256 mismatch for t3"
            | "Could not extract git"
            | "Could not extract t3"
            | "Missing git executable"
            | "Missing t3 executable"
            | "Incomplete git installation; remove it and retry"
            | "Incomplete t3 installation; remove it and retry"
            | "Unexpected T3 service task"
            | "T3 service could not run without a desktop sign-in") => Some(line),
            "Permission denied" => Some("Permission denied"),
            "Connection refused" => Some("Connection refused"),
            "Incomplete T3 runtime exists; move it aside and retry" => {
                Some("Incomplete T3 runtime exists; move it aside and retry")
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("; ")
        .chars()
        .take(2048)
        .collect()
}

#[test]
fn t3_error_tail_discards_secrets_urls_controls_and_long_lines() {
    assert_eq!(sanitise_t3_tail(b"Permission denied\nhttps://evil/?token=secret\nCode: ABCD-EFGH\nBearer token\n\x1b[31msecret\nConnection refused"), "Permission denied; Connection refused");
    assert_eq!(sanitise_t3_tail("secret".repeat(9000).as_bytes()), "");
    assert_eq!(sanitise_t3_tail(b"Permission denied secret"), "");
    assert_eq!(
        sanitise_t3_tail(b"SHA-256 mismatch for t3\r\nAt line:30 char:17\r\n+ C:\\Users\\veg\r\n"),
        "SHA-256 mismatch for t3"
    );
}
