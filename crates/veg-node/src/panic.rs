//! One-way node containment; widening operations consume a node-verified assertion.
use crate::workspace as ws;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{fs::OpenOptionsExt, net::UnixStream},
    path::Path,
};
use veg_common::authz::{Operation, Store};

const ROOT: &str = "/var/lib/vegetableos";
#[cfg(test)]
type TestEffect = Box<dyn FnMut(&str, Value) -> Result<Value, String>>;
#[cfg(test)]
thread_local! { pub(crate) static EFFECT: std::cell::RefCell<Option<TestEffect>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
pub(crate) fn effect(name: &str, value: Value) -> Option<Result<Value, String>> {
    EFFECT.with(|f| f.borrow_mut().as_mut().map(|f| f(name, value)))
}
#[cfg(test)]
pub(crate) fn test_root() -> Option<std::path::PathBuf> {
    TEST_ROOT.with(|p| p.borrow().clone())
}
fn safe_path(path: &Path) -> Result<(), String> {
    #[cfg(test)]
    if test_root().is_some_and(|r| path.starts_with(r)) {
        return Ok(());
    }
    crate::init::safe_path(path)
}
fn root() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(path) = TEST_ROOT.with(|p| p.borrow().clone()) {
        return path;
    }
    Path::new(ROOT).into()
}
#[cfg(test)]
thread_local! { pub(crate) static TEST_ROOT: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) }; }
fn marker() -> std::path::PathBuf {
    root().join("panic.json")
}
fn fallback() -> std::path::PathBuf {
    #[cfg(test)]
    if TEST_ROOT.with(|p| p.borrow().is_some()) {
        return root().join("panic-fallback");
    }
    Path::new("/run/vegetableos/panic-fallback").into()
}
fn barrier() -> Result<Value, String> {
    serde_json::from_slice(&fs::read(marker()).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
pub(crate) fn allow_narrowing() -> Result<(), String> {
    if fallback().try_exists().map_err(|e| e.to_string())?
        || marker().try_exists().map_err(|e| e.to_string())?
    {
        Err("node panic active; passkey thaw required".into())
    } else {
        Ok(())
    }
}
pub(crate) fn allow_operations() -> Result<(), String> {
    allow_narrowing()?;
    if broker_control("panic_status")? != "clear" || drop_tables_present()? {
        Err("node panic containment active; passkey thaw required".into())
    } else {
        Ok(())
    }
}
fn drop_tables_present() -> Result<bool, String> {
    #[cfg(test)]
    if let Some(result) = effect("drop-status", Value::Null) {
        return Ok(result?.as_bool().unwrap_or(false));
    }
    // Listing the ruleset (rather than probing a missing table) distinguishes
    // absence from a failed nft query. Query failures refuse operations.
    #[cfg(test)]
    if cfg!(test) {
        return Ok(false);
    }
    let rules = ws::command_status("/usr/sbin/nft", &["-j", "list", "ruleset"], None)?;
    let rules: Value = serde_json::from_str(&rules).map_err(|e| e.to_string())?;
    Ok(rules["nftables"]
        .as_array()
        .ok_or("invalid nft ruleset")?
        .iter()
        .any(|v| v["table"]["name"] == "veg_panic"))
}
pub(crate) fn broker_request(value: &Value) -> Result<String, String> {
    #[cfg(test)]
    if let Some(result) = effect("broker-request", value.clone()) {
        return result?
            .as_str()
            .map(str::to_owned)
            .ok_or("invalid broker response".into());
    }
    let config: Value = serde_json::from_slice(
        &fs::read("/etc/vegetableos/broker/config.json").map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let path =
        Path::new(config["state_dir"].as_str().ok_or("broker state_dir")?).join("control.sock");
    let mut socket = UnixStream::connect(path).map_err(|e| e.to_string())?;
    let timeout = std::time::Duration::from_secs(match value["command"].as_str() {
        Some("paused_tasks" | "pause_epoch") => 5,
        _ => 120,
    });
    // Ledger lock waits up to 5 s; rotation also fsyncs per task. A timeout
    // remains indeterminate under stalled I/O: restore keeps its barriers.
    socket
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    socket
        .set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    writeln!(socket, "{value}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(socket)
        .take(1024 * 1024)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let response: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    response["result"]
        .as_str()
        .map(str::to_owned)
        .ok_or("broker control failed".into())
}
fn broker_control(command: &str) -> Result<String, String> {
    #[cfg(test)]
    if let Some(result) = effect(command, Value::Null) {
        return Ok(result
            .map_err(|_| BROKER_UNAVAILABLE)?
            .as_str()
            .unwrap_or("clear")
            .into());
    }
    #[cfg(test)]
    if cfg!(test) {
        return Ok("clear".into());
    }
    broker_control_at(
        command,
        Path::new("/etc/vegetableos/broker/config.json"),
        Path::new("/etc/vegetableos/broker.json"),
    )
}
const BROKER_UNAVAILABLE: &str =
    "The configured model broker is unreachable. Start veg-broker.service before continuing.";
const BROKER_INVALID: &str =
    "The model broker configuration is malformed or unreadable. Repair it before continuing.";
const BROKER_LEGACY: &str =
    "Move /etc/vegetableos/broker.json to /etc/vegetableos/broker/config.json before continuing.";
pub(crate) fn broker_state() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = test_root() {
        return root.join("broker-state");
    }
    Path::new("/var/lib/vegetableos/broker").into()
}
fn broker_present(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(BROKER_INVALID.into()),
    }
}
fn broker_socket(config: &Path, legacy: &Path) -> Result<Option<std::path::PathBuf>, String> {
    if broker_present(config)? {
        let config: Value = fs::read(config)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or(BROKER_INVALID)?;
        return Ok(Some(
            Path::new(config["state_dir"].as_str().ok_or(BROKER_INVALID)?).join("control.sock"),
        ));
    }
    if broker_present(legacy)? {
        return Err(BROKER_LEGACY.into());
    }
    // State (including old tokens/frost) survives removal of config.json. Contact
    // the normal socket so panic/revoke/thaw still reach that broker, or refuse.
    let state = broker_state();
    let socket = state.join("control.sock");
    if broker_present(&state)? || broker_present(&socket)? {
        Ok(Some(socket))
    } else {
        Ok(None)
    }
}
fn broker_control_at(command: &str, config_path: &Path, legacy: &Path) -> Result<String, String> {
    let Some(path) = broker_socket(config_path, legacy)? else {
        return Ok("clear".into());
    };
    let request = || -> Result<String, String> {
        let mut socket = UnixStream::connect(path).map_err(|e| e.to_string())?;
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .map_err(|e| e.to_string())?;
        socket
            .set_write_timeout(Some(std::time::Duration::from_secs(3)))
            .map_err(|e| e.to_string())?;
        writeln!(socket, "{}", json!({"command":command})).map_err(|e| e.to_string())?;
        let mut line = String::new();
        BufReader::new(socket)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        let response: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        response["result"]
            .as_str()
            .map(str::to_owned)
            .ok_or("broker panic control failed".into())
    };
    request().map_err(|_| BROKER_UNAVAILABLE.to_owned())
}

fn save(path: &Path, value: &Value) -> Result<(), String> {
    safe_path(path)?;
    let directory =
        fs::File::open(path.parent().ok_or("missing parent")?).map_err(|e| e.to_string())?;
    // Serialize same-directory writers, including stale-temp recovery. A crashed
    // writer releases this lock; unlink never follows a stale temporary symlink.
    directory.lock().map_err(|e| e.to_string())?;
    let mut name = path.file_name().ok_or("missing filename")?.to_os_string();
    name.push(".tmp");
    let temporary = path.with_file_name(name);
    match fs::remove_file(&temporary) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)
        .map_err(|e| e.to_string())?;
    f.write_all(value.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    fs::rename(&temporary, path).map_err(|e| e.to_string())?;
    directory.sync_all().map_err(|e| e.to_string())?;
    Ok(())
}
fn write_barriers(record: &Value) -> Result<(), String> {
    let fallback = save(&fallback(), record);
    let durable = save(&marker(), record);
    if fallback.is_err() && durable.is_err() {
        return Err(format!(
            "CRITICAL: BOTH PANIC BARRIER WRITES FAILED; fallback: {fallback:?}; durable: {durable:?}; persistence depends on broker revocation"
        ));
    }
    fallback.and(durable)
}
fn identity() -> Result<String, String> {
    #[cfg(test)]
    if test_root().is_some() {
        return Ok("node-a".into());
    }
    let p = Path::new("/var/lib/vegetableos/tls/local.json");
    safe_path(p)?;
    let v: Value = serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let node = v["node_id"].as_str().ok_or("missing enrolled identity")?;
    if !veg_common::validation::valid_team(node) {
        return Err("invalid enrolled identity".into());
    }
    Ok(node.into())
}
fn store() -> Result<Store, String> {
    let p = root().join("authorization");
    safe_path(&p)?;
    Store::open(&p, &identity()?).map_err(|e| e.to_string())
}
fn instances() -> Result<Vec<(String, u64)>, String> {
    #[cfg(test)]
    if let Some(result) = effect("instances", Value::Null) {
        return serde_json::from_value(result?).map_err(|e| e.to_string());
    }
    let v = crate::incus::api("GET", "/instances?recursion=1", None, false)?
        .ok_or("missing instances")?;
    v.as_array()
        .ok_or("invalid instances")?
        .iter()
        .map(|v| {
            let name = v["name"].as_str().ok_or("missing name")?;
            ws::validate_name(name)?;
            Ok((
                name.into(),
                v["status_code"].as_u64().ok_or("missing status")?,
            ))
        })
        .collect()
}
fn state(name: &str, action: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = effect(action, json!(name)) {
        return result.map(|_| ());
    }
    crate::incus::api(
        "PUT",
        &format!("/instances/{name}/state"),
        Some(&json!({"action":action,"timeout":30,"force":action=="stop","stateful":false})),
        false,
    )?;
    Ok(())
}
// Panic precedes the workspace accepts and covers host-initiated SSH too.
fn fence_rules(family: &str) -> String {
    use std::fmt::Write;
    let mut rules = format!("add table {family} veg_panic\n");
    for (chain, interfaces) in [
        ("input", &["iifname"][..]),
        ("forward", &["iifname", "oifname"][..]),
        ("output", &["oifname"][..]),
    ] {
        let _ = writeln!(
            rules,
            "add chain {family} veg_panic {chain} {{ type filter hook {chain} priority -400; policy accept; }}"
        );
        for interface in interfaces {
            for pattern in ["ws-*", "vegbr-*"] {
                let _ = writeln!(
                    rules,
                    "add rule {family} veg_panic {chain} {interface} \"{pattern}\" drop"
                );
            }
        }
    }
    rules
}

fn fence(drop: bool) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = effect(if drop { "drop" } else { "unfence" }, Value::Null) {
        return result.map(|_| ());
    }
    let mut errors = Vec::new();
    for family in ["bridge", "inet"] {
        let result = (|| {
            let exists = ws::command_status(
                "/usr/sbin/nft",
                &["list", "table", family, "veg_panic"],
                None,
            )
            .is_ok();
            if drop && !exists {
                ws::command_status("/usr/sbin/nft", &["-f", "-"], Some(&fence_rules(family)))?;
            } else if !drop && exists {
                ws::command_status(
                    "/usr/sbin/nft",
                    &["delete", "table", family, "veg_panic"],
                    None,
                )?;
            }
            Ok::<(), String>(())
        })();
        if let Err(e) = result {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
fn revoke(workspace: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = effect("revoke", json!(workspace)) {
        return result.map(|_| ());
    }
    revoke_at(
        workspace,
        Path::new("/etc/vegetableos/broker/config.json"),
        Path::new("/etc/vegetableos/broker.json"),
    )
}
fn revoke_at(workspace: &str, config: &Path, legacy: &Path) -> Result<(), String> {
    let Some(path) = broker_socket(config, legacy)? else {
        return Ok(());
    };
    let request = || -> Result<(), String> {
        let mut socket = UnixStream::connect(path).map_err(|e| e.to_string())?;
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .map_err(|e| e.to_string())?;
        socket
            .set_write_timeout(Some(std::time::Duration::from_secs(3)))
            .map_err(|e| e.to_string())?;
        writeln!(
            socket,
            "{}",
            json!({"command":"invalidate_workspace","workspace":workspace})
        )
        .map_err(|e| e.to_string())?;
        let mut line = String::new();
        BufReader::new(socket)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if v["result"] != "ok" {
            return Err("broker revocation failed".into());
        }
        Ok(())
    };
    request().map_err(|_| BROKER_UNAVAILABLE.into())
}
// The broker persists panic state and revokes all tokens, including stopped or
// deleted workspaces, without depending on the node's token registry snapshot.
fn revoke_all() -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = effect("revoke-all", Value::Null) {
        return result.map(|_| ());
    }
    broker_control("panic_revoke").map(|_| ())
}
/// Attempt every containment step even after failure; never roll containment back.
fn contain(
    names: &[(String, u64)],
    mut freeze: impl FnMut(&str) -> Result<(), String>,
    mut drop_egress: impl FnMut() -> Result<(), String>,
    mut revoke_tokens: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for (name, status) in names {
        if !matches!(*status, 102 | 110)
            && let Err(e) = freeze(name)
        {
            errors.push(format!("freeze {name}: {e}"));
        }
    }
    if let Err(e) = drop_egress() {
        errors.push(format!("egress: {e}"));
    }
    for (name, _) in names {
        let workspace = name.strip_prefix("ws-").unwrap_or(name);
        if let Err(e) = revoke_tokens(workspace) {
            errors.push(format!("revoke {name}: {e}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "PANIC INCOMPLETE (containment retained): {}",
            errors.join("; ")
        ))
    }
}
// The /run marker backs up a failed durable write. If both fail, containment
// still runs and the error is reported; lifecycle also refuses an unreadable marker.
fn stop_all() -> Result<String, String> {
    #[cfg(test)]
    if let Some(result) = effect("stop-all", Value::Null) {
        return result.map(|_| String::new());
    }
    ws::command("/usr/bin/incus", &["stop", "--all", "--force"], None)
}
#[cfg(test)]
type TestLockWait = Box<dyn FnOnce() -> Result<ws::OperationLock, String>>;
#[cfg(test)]
thread_local! { static LOCK_WAIT: std::cell::RefCell<Option<TestLockWait>> = const { std::cell::RefCell::new(None) }; }
fn wait_for_operation_lock() -> Result<ws::OperationLock, String> {
    #[cfg(test)]
    if let Some(wait) = LOCK_WAIT.with(|f| f.borrow_mut().take()) {
        return wait();
    }
    let deadline = std::time::Instant::now()
        + std::time::Duration::from_millis(if cfg!(test) { 200 } else { 60_000 });
    loop {
        match ws::operation_lock() {
            Ok(lock) => return Ok(lock),
            Err(e) if std::time::Instant::now() >= deadline => return Err(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
}
pub(crate) fn panic_node() -> Result<Value, String> {
    let mut errors = Vec::new();
    let epoch = match veg_common::identity::random_hex(32) {
        Ok(epoch) => Some(epoch.to_string()),
        Err(e) => {
            errors.push(e.to_string());
            None
        }
    };
    let previous = barrier().ok();
    let mut frozen: Vec<String> = previous
        .as_ref()
        .and_then(|v| serde_json::from_value(v["frozen"].clone()).ok())
        .unwrap_or_default();
    let mut record = json!({"active":true,"epoch":epoch,"frozen":frozen});
    let _ = ws::runtime_directory();
    for result in [write_barriers(&record), fence(true), revoke_all()] {
        if let Err(e) = result {
            errors.push(e);
        }
    }
    // Only freeze must serialize with capture's resume. Ordinary operations try_lock.
    let lock = match wait_for_operation_lock() {
        Ok(lock) => Some(lock),
        Err(e) => {
            errors.push(format!(
                "workspace lock timed out: {e}; force-stop-all fallback"
            ));
            None
        }
    };
    if lock.is_none() {
        if let Err(e) = stop_all() {
            errors.push(e);
        }
    } else {
        match instances() {
            Ok(names) => {
                for (name, status) in &names {
                    if (!matches!(*status, 102 | 110)
                        || (*status == 110
                            && name
                                .strip_prefix("ws-")
                                .is_some_and(crate::snapshot::capture_owned)))
                        && !frozen.contains(name)
                    {
                        frozen.push(name.clone());
                    }
                }
                // Record intent before freezing: interruption must not lose ownership.
                record["frozen"] = json!(frozen);
                if let Err(e) = save(&marker(), &record) {
                    errors.push(e);
                }
                if let Err(e) = contain(
                    &names,
                    |name| {
                        state(name, "freeze").map_err(|e| {
                            let stopped = state(name, "stop");
                            format!("{e}; force-stop fallback: {stopped:?}")
                        })
                    },
                    || fence(true),
                    revoke,
                ) {
                    errors.push(e);
                }
            }
            Err(e) => {
                errors.push(e);
                if let Err(e) = stop_all() {
                    errors.push(e);
                }
            }
        }
    }
    // A thaw holding the lock may have removed containment while we waited.
    // Reassert every barrier on both the lock-acquired and timeout paths.
    for result in [write_barriers(&record), fence(true)] {
        if let Err(e) = result {
            errors.push(e);
        }
    }
    if let Err(e) = revoke_all() {
        errors.push(e);
        if let Err(e) = ws::command("/usr/bin/systemctl", &["stop", "veg-broker.service"], None) {
            errors.push(e);
        }
    }
    if !errors.is_empty() {
        return Err(format!(
            "PANIC INCOMPLETE (containment retained): {}",
            errors.join("; ")
        ));
    }
    Ok(json!({"status":"frozen","egress":"dropped","tokens":"revoked"}))
}
fn panic_locked(previous: &Value) -> Result<(), String> {
    let mut record = previous.clone();
    // Invalidate outstanding thaws even after a partial rollback.
    let mut errors = Vec::new();
    record["epoch"] = match veg_common::identity::random_hex(32) {
        Ok(epoch) => json!(epoch.to_string()),
        Err(e) => {
            errors.push(e.to_string());
            Value::Null
        }
    };
    for result in [write_barriers(&record), fence(true), revoke_all()] {
        if let Err(e) = result {
            errors.push(e);
        }
    }
    match instances() {
        Ok(names) => {
            if let Err(e) = contain(
                &names,
                |n| state(n, "freeze").or_else(|_| state(n, "stop")),
                || fence(true),
                revoke,
            ) {
                errors.push(e);
            }
        }
        Err(e) => {
            errors.push(e);
            if let Err(e) = stop_all() {
                errors.push(e);
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
#[derive(Deserialize)]
#[cfg_attr(test, derive(Clone))]
#[serde(deny_unknown_fields)]
struct Approval {
    operation: Operation,
    assertion: Value,
}
fn consume(op: &Operation, assertion: Value) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = effect("consume", json!(op)) {
        return result.map(|_| ());
    }
    store()?
        .consume(
            op,
            &serde_json::from_value(assertion).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
}
fn require_epoch(record: &Value) -> Result<(), String> {
    if barrier()?["epoch"] != record["epoch"] {
        return Err("panic epoch mismatch during thaw".into());
    }
    if fallback().try_exists().map_err(|e| e.to_string())? {
        let fallback: Value =
            serde_json::from_slice(&fs::read(fallback()).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if fallback["epoch"] != record["epoch"] {
            return Err("panic epoch mismatch during thaw".into());
        }
    }
    Ok(())
}
fn thaw(op: &Operation, assertion: Value) -> Result<Value, String> {
    let record = barrier()?;
    if record["epoch"].as_str().is_none()
        || op.parameters.len() != 1
        || op.parameters.get("epoch").map(String::as_str) != record["epoch"].as_str()
    {
        return Err("panic epoch mismatch".into());
    }
    require_epoch(&record)?;
    let owned: Vec<String> =
        serde_json::from_value(record["frozen"].clone()).map_err(|e| e.to_string())?;
    // Recover only proven capture ownership, without resuming. Restore barriers stay.
    let names = instances()?;
    for name in &owned {
        if let Some(project) = name.strip_prefix("ws-") {
            crate::snapshot::recover_for_thaw(project)?;
            crate::snapshot::allow_start(project)?;
        }
    }
    broker_control("panic_status")?;
    consume(op, assertion)?;
    for (name, status) in &names {
        if owned.contains(name)
            && *status == 110
            && let Err(e) = state(name, "unfreeze")
        {
            let _ = panic_locked(&record);
            return Err(e);
        }
    }
    if let Err(e) = require_epoch(&record).and_then(|()| fence(false)) {
        let _ = panic_locked(&record);
        return Err(e);
    }
    let cleanup = (|| {
        broker_control("panic_clear")?;
        // Keep the durable marker until the fallback has been removed.
        if fallback().try_exists().map_err(|e| e.to_string())? {
            require_epoch(&record)?;
            fs::remove_file(fallback()).map_err(|e| e.to_string())?;
            fs::File::open(fallback().parent().ok_or("missing fallback parent")?)
                .and_then(|d| d.sync_all())
                .map_err(|e| e.to_string())?;
        }
        require_epoch(&record)?;
        #[cfg(test)]
        if let Some(result) = effect("remove-marker", Value::Null) {
            result?;
        }
        fs::remove_file(marker()).map_err(|e| e.to_string())?;
        fs::File::open(root())
            .and_then(|d| d.sync_all())
            .map_err(|e| e.to_string())
    })();
    if let Err(e) = cleanup {
        let _ = panic_locked(&record);
        return Err(e);
    }
    Ok(json!({"status":"thawed","tokens":"revoked"}))
}
fn apply(a: Approval) -> Result<Value, String> {
    let op = &a.operation;
    if op.node != identity()? {
        return Err("wrong destination".into());
    }
    match op.kind.as_str() {
        "thaw" if op.target == "node" => thaw(op, a.assertion),
        "github-connect" => crate::github::apply(op, || consume(op, a.assertion)),
        "repository-bind" | "repository-unbind" => {
            crate::repository_binding::apply(op, || consume(op, a.assertion))
        }
        "model-route" => {
            crate::start_work::require_model_route(op, &crate::start_work::model_route()?)?;
            allow_operations()?;
            crate::start_work::check_model_containment()?;
            crate::start_work::check_model()?;
            crate::start_work::apply_model(op, || consume(op, a.assertion))
        }
        "workspace-create" => {
            let parameters = op
                .parameters
                .get("workspace")
                .ok_or("missing workspace request")?;
            let request: crate::start_work::Create =
                serde_json::from_str(parameters).map_err(|_| "invalid workspace request")?;
            if op.target != request.name || op.parameters != request.parameters()? {
                return Err("workspace request drift".into());
            }
            request.admit()?;
            consume(op, a.assertion)?;
            request.create()
        }
        "change-set" => crate::changes_runtime::apply(op, a.assertion),
        "t3-connect" => crate::t3_connect::apply(op, a.assertion),
        "workspace-delete" => crate::workspace_delete::apply(op, || consume(op, a.assertion)),
        "workspace-access" => crate::workspace_access::apply(op, a.assertion),
        "egress" | "publish" => {
            allow_operations()?;
            crate::approve::relay(op, &a.assertion)?;
            Ok(json!({"status":"applied"}))
        }
        "restore" => {
            allow_operations()?;
            ws::validate_name(&op.target)?;
            if op.parameters.len() != 1 {
                return Err("invalid restore parameters".into());
            }
            let snapshot = op.parameters.get("snapshot").ok_or("missing snapshot")?;
            let path = ws::runtime_directory()?.join(format!(
                "approval-{}.json",
                veg_common::identity::hex(&op.id)
            ));
            let value = json!({"id":op.id,"expires":op.expires,"assertion":a.assertion});
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .map_err(|e| e.to_string())?;
            file.write_all(value.to_string().as_bytes())
                .map_err(|e| e.to_string())?;
            let result = crate::snapshot::run(&[
                "restore".into(),
                op.target.clone(),
                snapshot.clone(),
                "--approval".into(),
                path.to_string_lossy().into_owned(),
            ]);
            let _ = fs::remove_file(path);
            result?;
            Ok(json!({"status":"restored","scope":"local disk only"}))
        }
        "clear-pause" => {
            allow_operations()?;
            validate_task(&op.target)?;
            if op.parameters.len() != 1 || !op.parameters.contains_key("pause") {
                return Err("invalid unpause parameters".into());
            }
            consume(op, a.assertion)?;
            broker_request(&json!({"command":"clear_pause","operation":op,"node_relayed":true}))?;
            Ok(json!({"status":"applied"}))
        }
        "template-edit" => apply_template_edit(op, a.assertion),
        _ => Err("unsupported operation; no authorization consumed".into()),
    }
}
fn apply_template_edit(op: &Operation, assertion: Value) -> Result<Value, String> {
    allow_operations()?;
    ws::validate_name(&op.target)?;
    if op.parameters.len() != 1 {
        return Err("invalid template parameters".into());
    }
    let template: Value =
        serde_json::from_str(op.parameters.get("template").ok_or("missing template")?)
            .map_err(|e| e.to_string())?;
    let ws_name = crate::fleet_mcp::resolve_template(template.clone())?;
    ws::checked_refresh_instance(&ws_name)?;
    consume(op, assertion)?;
    let p = root().join("task-templates.json");
    let mut templates = read_templates()?;
    templates.insert(op.target.clone(), template);
    save(&p, &json!(templates))?;
    Ok(json!({"status":"updated"}))
}
fn prepare_clear_pause(task: &str) -> Result<Value, String> {
    allow_operations()?;
    validate_task(task)?;
    let pause = broker_request(&json!({"command":"pause_epoch","task":task}))?;
    Ok(pending(
        &store()?
            .issue(
                "clear-pause",
                task,
                BTreeMap::from([("pause".into(), pause)]),
                300,
            )
            .map_err(|e| e.to_string())?,
    ))
}
pub(crate) fn validate_task(task: &str) -> Result<(), String> {
    if task.is_empty()
        || task.len() > 128
        || !task.bytes().any(|b| b != b'.')
        || !task
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("invalid task".into());
    }
    Ok(())
}
pub(crate) fn read_templates() -> Result<BTreeMap<String, Value>, String> {
    let p = root().join("task-templates.json");
    safe_path(&p)?;
    match fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e.to_string()),
    }
}
#[cfg(test)]
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    println!("{}", dispatch(args)?);
    Ok(())
}
pub(crate) fn dispatch(args: &[String]) -> Result<Value, String> {
    if !cfg!(test) && crate::init::effective_uid()? != "0" {
        return Err("control requires root".into());
    }
    if matches!(args, [action] if action == "panic") {
        return panic_node();
    }
    if args.first().is_some_and(|a| a == "fleet") {
        return crate::fleet_mcp::run(&args[1..]);
    }
    if matches!(args, [action] if action == "paused-tasks") {
        let value: Value =
            serde_json::from_str(&broker_request(&json!({"command":"paused_tasks"}))?)
                .map_err(|e| e.to_string())?;
        return Ok(value);
    }
    if matches!(args, [action] if action == "assistant-status") {
        return crate::assistant::status();
    }
    if matches!(args, [action] if action == "prepare-assistant") {
        return crate::changes_runtime::request(
            "install_recipe",
            r#"{"workspace":"assistant","recipe":"opencode-operator","skill":null}"#,
        );
    }
    if matches!(args, [action] if action == "start-work-status") {
        return crate::start_work::status();
    }
    if let [action, body] = args
        && action == "github-connect"
    {
        return crate::github::request(body);
    }
    let operation_guard = ws::operation_lock()?;
    let value=match args {
        [action,body] if action=="instructions-sync"=>crate::instructions::sync(body)?,
        [action] if action=="bot-status"=>veg_node::bot::status(&root())?,
        [action,body] if action=="request-bot"=>{
            let owner = serde_json::to_value(crate::approve::enrolled_store()?.export_owner().map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            let path = root().join("bot-domains.json");
            crate::init::safe_path(&path)?;
            let domains = serde_json::from_slice(&fs::read(path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "Rakazo domain policy not provisioned (Phase 6)".to_owned() } else { e.to_string() })?).map_err(|e|e.to_string())?;
            veg_node::bot::request(&root(),body,owner["rp"].as_str().ok_or("owner RP missing")?,&domains)?
        },
        [action,verb,owner] if action=="model-login"=>crate::model_login::request(verb,owner)?,
        [action,body] if action=="prepare-repository-binding"=>crate::repository_binding::prepare(body)?,
        [action] if action=="prepare-github-connect"=>pending(&store()?.issue("github-connect","node",crate::github::parameters()?,300).map_err(|e|e.to_string())?),
        [action] if action=="prepare-model-route"=>{
            crate::start_work::check_model()?;
            pending(&store()?.issue("model-route","node",crate::start_work::model_route()?,300).map_err(|e|e.to_string())?)
        },
        [action,body] if action=="prepare-workspace-delete"=>crate::workspace_delete::prepare(body)?,
        [action] if action=="workspace-access-status"=>crate::workspace_access::status()?,
        [action,body] if action=="prepare-workspace-access"=>{drop(operation_guard); crate::workspace_access::prepare(body)?},
        [action,body] if action=="prepare-t3-connect"=>crate::t3_connect::prepare(body)?,
        [action,body] if action=="prepare-workspace"=> {
            let prepared = (|| -> Result<Value, String> {
                let request: crate::start_work::Create=serde_json::from_str(body).map_err(|_| "invalid workspace request")?;
                request.admit()?;
                Ok(pending(&store()?.issue("workspace-create",&request.name,request.parameters()?,300).map_err(|e| e.to_string())?))
            })();
            prepared.map_err(|e| veg_common::validation::workspace_prepare_message(&e).to_owned())?
        }
        [action] if action=="templates"=>json!(read_templates()?),
        [action] if action=="prepare-thaw"=> {
            if !marker().try_exists().map_err(|e|e.to_string())? {return Err("node is not panicked".into());}
            pending(&store()?.issue("thaw","node",BTreeMap::from([("epoch".into(),barrier()?["epoch"].as_str().ok_or("invalid panic epoch")?.into())]),300).map_err(|e|e.to_string())?)
        }
        [action,task] if action=="prepare-clear-pause"=> {
            prepare_clear_pause(task)?
        }
        [action,name,template] if action=="prepare-template"=> {
            ws::validate_name(name)?;
            let template_val: Value = serde_json::from_str(template).map_err(|e| e.to_string())?;
            let ws_name = crate::fleet_mcp::resolve_template(template_val.clone())?;
            ws::checked_refresh_instance(&ws_name)?;
            pending(&store()?.issue("template-edit",name,BTreeMap::from([("template".into(),template_val.to_string())]),300).map_err(|e|e.to_string())?)
        }
        [action,body] if action=="apply"=> {
            let approval: Approval = serde_json::from_str(body).map_err(|_| "Invalid approval request")?;
            let kind = approval.operation.kind.clone();
            if kind == "workspace-access" { drop(operation_guard); }
            apply(approval).map_err(|e| {
                eprintln!("node apply {kind} failed: {e}");
                veg_common::validation::approval_message(&kind, &e)
            })?
        },
        _=>return Err("usage: veg-node control panic|templates|prepare-thaw|prepare-template <name> <json>|apply <json>".into())
    };
    Ok(value)
}
fn pending(op: &Operation) -> Value {
    json!({"digest":veg_common::identity::hex(&op.digest()),"operation":op})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::PermissionsExt, time::Duration};
    #[test]
    fn workspace_frost_admission_with_optional_broker() {
        for (configured, marker_present, drops, status) in [
            (false, false, false, "clear"),
            (false, true, false, "clear"),
            (false, false, true, "clear"),
            (true, false, false, "unreachable"),
            (true, false, false, "clear"),
            (true, false, false, "active"),
        ] {
            let fixture = Fixture::new();
            let config = fixture.0.path().join("broker.json");
            let legacy = fixture.0.path().join("legacy.json");
            let socket = fixture.0.path().join("control.sock");
            if configured {
                fs::write(&config, json!({"state_dir":fixture.0.path()}).to_string()).unwrap();
            }
            let server = if configured && status != "unreachable" {
                let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
                Some(std::thread::spawn(move || {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut line = String::new();
                    BufReader::new(stream.try_clone().unwrap())
                        .read_line(&mut line)
                        .unwrap();
                    assert_eq!(
                        serde_json::from_str::<Value>(&line).unwrap()["command"],
                        "panic_status"
                    );
                    writeln!(stream, "{}", json!({"result":status})).unwrap();
                }))
            } else {
                None
            };
            let broker = broker_control_at("panic_status", &config, &legacy);
            if let Some(server) = server {
                server.join().unwrap();
            }
            if status == "unreachable" {
                assert_eq!(broker.as_ref().unwrap_err(), BROKER_UNAVAILABLE);
            }
            if marker_present {
                fs::write(marker(), "{}").unwrap();
            }
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| match action {
                    "panic_status" => broker.clone().map(Value::String),
                    "drop-status" => Ok(json!(drops)),
                    _ => panic!("unexpected action: {action}"),
                }));
            });
            assert_eq!(
                allow_operations().is_ok(),
                !marker_present && !drops && status == "clear"
            );
        }
    }
    #[test]
    fn legacy_broker_and_invalid_config_fail_closed() {
        let fixture = Fixture::new();
        let config = fixture.0.path().join("broker.json");
        let legacy = fixture.0.path().join("legacy.json");
        fs::write(&legacy, "{}").unwrap();
        assert_eq!(
            broker_control_at("panic_status", &config, &legacy).unwrap_err(),
            BROKER_LEGACY
        );
        fs::write(&config, "invalid").unwrap();
        assert_eq!(
            broker_control_at("panic_status", &config, &legacy).unwrap_err(),
            BROKER_INVALID
        );
    }
    #[test]
    fn broker_state_survives_removed_config_and_revocation_never_skips_it() {
        let fixture = Fixture::new();
        let config = fixture.0.path().join("config.json");
        let legacy = fixture.0.path().join("legacy.json");
        // This is revoke's real skip branch, before any socket access.
        revoke_at("alpha", &config, &legacy).unwrap();
        fs::create_dir(broker_state()).unwrap();
        fs::write(broker_state().join("tokens.json"), "{}").unwrap();
        assert_eq!(
            broker_control_at("panic_clear", &config, &legacy).unwrap_err(),
            BROKER_UNAVAILABLE
        );
        assert_eq!(
            revoke_at("alpha", &config, &legacy).unwrap_err(),
            BROKER_UNAVAILABLE
        );
        let listener =
            std::os::unix::net::UnixListener::bind(broker_state().join("control.sock")).unwrap();
        let server = std::thread::spawn(move || {
            for expected in ["panic_revoke", "panic_clear", "invalidate_workspace"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                assert_eq!(
                    serde_json::from_str::<Value>(&line).unwrap()["command"],
                    expected
                );
                writeln!(stream, "{}", json!({"result":"ok"})).unwrap();
            }
        });
        for action in ["panic_revoke", "panic_clear"] {
            broker_control_at(action, &config, &legacy).unwrap();
        }
        revoke_at("alpha", &config, &legacy).unwrap();
        server.join().unwrap();
        // A reinstalled config still contacts the configured broker.
        fs::write(&config, json!({"state_dir":broker_state()}).to_string()).unwrap();
        assert!(broker_socket(&config, &legacy).unwrap().is_some());
    }
    #[test]
    fn broken_symlink_and_permission_errors_are_invalid_configuration() {
        let fixture = Fixture::new();
        let config = fixture.0.path().join("config.json");
        let legacy = fixture.0.path().join("legacy.json");
        std::os::unix::fs::symlink(fixture.0.path().join("missing"), &config).unwrap();
        assert_eq!(
            broker_control_at("panic_status", &config, &legacy).unwrap_err(),
            BROKER_INVALID
        );
        fs::remove_file(&config).unwrap();
        fs::write(&config, "{}").unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o0)).unwrap();
        // This suite runs as the unprivileged development user; do not silently
        // accept a test running as root that bypasses the permission error.
        assert_eq!(
            fs::read(&config).unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            broker_control_at("panic_status", &config, &legacy).unwrap_err(),
            BROKER_INVALID
        );
        fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[test]
    fn frost_during_model_approval_refuses_before_persist_or_activation() {
        let _fixture = Fixture::new();
        let parameters = BTreeMap::from([("broker_config".to_owned(), "{}".to_owned())]);
        let rebuilt = parameters.clone();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, _| match action {
                "model-rebuild" => Ok(json!(rebuilt)),
                "consume" => {
                    fs::write(marker(), "{}").unwrap();
                    Ok(Value::Null)
                }
                "model-replace" | "model-start" => panic!("activation after frost"),
                "panic_status" => Ok(json!("clear")),
                "drop-status" => Ok(json!(false)),
                _ => Ok(Value::Null),
            }));
        });
        let mut a = approval("");
        a.operation.kind = "model-route".into();
        a.operation.parameters = parameters;
        assert!(apply(a).unwrap_err().contains("passkey thaw required"));
    }
    #[test]
    fn frost_after_model_start_reaches_new_broker() {
        let _fixture = Fixture::new();
        let parameters = BTreeMap::from([("broker_config".to_owned(), "{}".to_owned())]);
        let rebuilt = parameters.clone();
        let started = std::rc::Rc::new(std::cell::Cell::new(false));
        let revoked = std::rc::Rc::new(std::cell::Cell::new(false));
        let (start_seen, revoke_seen) = (started.clone(), revoked.clone());
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, value| match action {
                "model-rebuild" => Ok(json!(rebuilt)),
                "model-start" => {
                    if value == json!(["start", "veg-broker.service"]) {
                        start_seen.set(true);
                    }
                    Ok(Value::Null)
                }
                "panic_revoke" | "revoke-all" => {
                    assert!(start_seen.get());
                    revoke_seen.set(true);
                    Ok(json!("ok"))
                }
                "instances" => Ok(json!([])),
                "panic_status" => Ok(json!("clear")),
                "drop-status" => Ok(json!(false)),
                _ => Ok(Value::Null),
            }));
        });
        let mut a = approval("");
        a.operation.kind = "model-route".into();
        a.operation.parameters = parameters;
        apply(a).unwrap();
        panic_node().unwrap();
        assert!(started.get() && revoked.get());
        assert!(allow_operations().is_err());
    }
    #[test]
    fn panic_without_broker_keeps_local_barriers_until_passkey_thaw() {
        let fixture = Fixture::new();
        let config = fixture.0.path().join("broker.json");
        let legacy = fixture.0.path().join("legacy.json");
        let fenced = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = fenced.clone();
        let frozen = std::rc::Rc::new(std::cell::Cell::new(false));
        let frozen_seen = frozen.clone();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, _| match action {
                "panic_status" | "panic_revoke" | "panic_clear" => {
                    broker_control_at(action, &config, &legacy).map(Value::String)
                }
                "revoke-all" | "revoke" => {
                    broker_control_at("panic_revoke", &config, &legacy).map(Value::String)
                }
                "freeze" => {
                    assert!(marker().exists());
                    assert!(seen.get());
                    frozen_seen.set(true);
                    Ok(Value::Null)
                }
                "instances" => Ok(json!([[
                    "ws-alpha",
                    if frozen_seen.get() { 110 } else { 103 }
                ]])),
                "drop" => {
                    seen.set(true);
                    Ok(Value::Null)
                }
                "unfence" => {
                    seen.set(false);
                    Ok(Value::Null)
                }
                "drop-status" => Ok(json!(seen.get())),
                _ => Ok(Value::Null),
            }));
        });
        panic_node().unwrap();
        assert!(marker().exists());
        assert!(frozen.get());
        assert!(fallback().exists());
        assert!(fenced.get());
        assert!(allow_operations().is_err());
        let epoch = barrier().unwrap()["epoch"].as_str().unwrap().to_owned();
        apply(approval(&epoch)).unwrap();
        assert!(!marker().exists());
        assert!(!fenced.get());
        allow_operations().unwrap();
    }
    #[test]
    fn panic_fences_both_directions_of_workspace_ssh() {
        for family in ["bridge", "inet"] {
            let rules = fence_rules(family);
            // No port/address/state exception: all SSH destinations and established
            // sessions are covered, before the workspace policy (-150 / 0).
            assert_eq!(rules.lines().count(), 12);
            for (chain, interface) in [
                ("input", "iifname"),
                ("output", "oifname"),
                ("forward", "iifname"),
                ("forward", "oifname"),
            ] {
                assert!(rules.contains(&format!(
                    "type filter hook {chain} priority -400; policy accept;"
                )));
                for pattern in ["ws-*", "vegbr-*"] {
                    assert!(rules.lines().any(|line| line
                        == format!(
                            "add rule {family} veg_panic {chain} {interface} \"{pattern}\" drop"
                        )));
                }
            }
        }
    }

    #[test]
    fn failures_never_skip_other_containment_steps() {
        for failure in 0..3 {
            let calls = std::cell::RefCell::new(Vec::new());
            let result = contain(
                &[("ws-alpha".into(), 103)],
                |_| {
                    calls.borrow_mut().push(0);
                    if failure == 0 {
                        Err("freeze".into())
                    } else {
                        Ok(())
                    }
                },
                || {
                    calls.borrow_mut().push(1);
                    if failure == 1 {
                        Err("nft".into())
                    } else {
                        Ok(())
                    }
                },
                |_| {
                    calls.borrow_mut().push(2);
                    if failure == 2 {
                        Err("broker".into())
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(result.is_err());
            assert_eq!(*calls.borrow(), vec![0, 1, 2]);
        }
    }
    #[test]
    fn save_replaces_complete_files_for_concurrent_readers_and_writers() {
        let fixture = Fixture::new();
        let path = fixture.0.path().join("task-templates.json");
        let old = json!({"payload":"a".repeat(128 * 1024)});
        let new = json!({"payload":"b".repeat(128 * 1024)});
        save(&path, &old).unwrap();
        let (ready, wait_ready) = std::sync::mpsc::channel();
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                ready.send(()).unwrap();
                let mut observations = 0;
                let deadline = std::time::Instant::now() + Duration::from_secs(30);
                loop {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "writer did not finish"
                    );
                    let value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                    assert!(value == old || value == new);
                    observations += 1;
                    if done.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                }
                observations
            });
            wait_ready.recv_timeout(Duration::from_secs(30)).unwrap();
            let writers: Vec<_> = [&old, &new]
                .into_iter()
                .map(|value| {
                    let path = &path;
                    scope.spawn(move || {
                        TEST_ROOT.with(|r| *r.borrow_mut() = Some(path.parent().unwrap().into()));
                        for _ in 0..20 {
                            save(path, value).unwrap();
                        }
                    })
                })
                .collect();
            for writer in writers {
                writer.join().unwrap();
            }
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            assert!(reader.join().unwrap() > 0);
        });
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    #[test]
    fn save_recovers_stale_temporary_files_without_following_symlinks() {
        let fixture = Fixture::new();
        let path = fixture.0.path().join("panic.json");
        let temporary = path.with_file_name("panic.json.tmp");
        let victim = fixture.0.path().join("untouched");
        fs::write(&victim, "keep").unwrap();
        for symlink in [false, true] {
            if symlink {
                std::os::unix::fs::symlink(&victim, &temporary).unwrap();
            } else {
                fs::write(&temporary, "partial JSON").unwrap();
            }
            save(&path, &json!({"epoch":"new"})).unwrap();
            assert_eq!(barrier().unwrap(), json!({"epoch":"new"}));
            assert!(temporary.symlink_metadata().is_err());
            assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        }
    }
    struct Fixture(tempfile::TempDir);
    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
            crate::snapshot::TEST_ROOT
                .with(|r| *r.borrow_mut() = Some(dir.path().join("snapshots")));
            fs::create_dir_all(dir.path().join("snapshots/alpha")).unwrap();
            Self(dir)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            EFFECT.with(|f| *f.borrow_mut() = None);
            LOCK_WAIT.with(|f| *f.borrow_mut() = None);
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
            TEST_ROOT.with(|r| *r.borrow_mut() = None);
        }
    }
    fn approval(epoch: &str) -> Approval {
        Approval {
            operation: Operation {
                kind: "thaw".into(),
                node: "node-a".into(),
                target: "node".into(),
                parameters: BTreeMap::from([("epoch".into(), epoch.into())]),
                id: [1; 32],
                expires: u64::MAX,
            },
            assertion: json!({}),
        }
    }
    #[test]
    fn workspace_approval_refuses_destination_target_and_parameter_drift() {
        let _fixture = Fixture::new();
        let request = crate::start_work::Create {
            name: "demo".into(),
            template: ws::TEMPLATE.into(),
            size_gib: 64,
            vcpu: 4,
            memory_gib: 8,
        };
        for variant in 0..3 {
            let mut a = approval("epoch");
            a.operation.kind = "workspace-create".into();
            a.operation.target = "demo".into();
            a.operation.parameters = request.parameters().unwrap();
            match variant {
                0 => a.operation.node = "other".into(),
                1 => a.operation.target = "other".into(),
                _ => {
                    a.operation
                        .parameters
                        .insert("approved".into(), "true".into());
                }
            }
            assert!(apply(a).is_err());
        }
        assert!(!root().join("runtime-profiles").exists());
    }
    #[test]
    fn panic_narrows_before_waiting_for_capture_resume() {
        let fixture = Fixture::new();
        let (resuming, resume_wait) = std::sync::mpsc::channel();
        let (release, release_wait) = std::sync::mpsc::channel();
        let shared = std::sync::Arc::new(std::sync::Mutex::new((true, Vec::<String>::new())));
        let capture_state = shared.clone();
        let capture_root = fixture.0.path().to_path_buf();
        let capture = std::thread::spawn(move || {
            TEST_ROOT.with(|r| *r.borrow_mut() = Some(capture_root.clone()));
            crate::snapshot::TEST_ROOT
                .with(|r| *r.borrow_mut() = Some(capture_root.join("snapshots")));
            let dir = capture_root.join("snapshots/alpha");
            fs::write(dir.join("frozen-by-capture"), "crash-1-0").unwrap();
            fs::write(dir.join("crash-1-0.json"), r#"{"snapshot":{"name":"crash-1-0","kind":"crash","created":1},"ready":false,"mutation_started":false}"#).unwrap();
            crate::snapshot::TICK_INSTANCE.with(|v|*v.borrow_mut()=Some(json!({"name":"ws-alpha","status_code":110,"expanded_config":{"user.vegetableos.project":"alpha"}})));
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| {
                    if matches!(action, "panic_status" | "drop-status") {
                        return Ok(Value::Null);
                    }
                    assert_eq!(action, "unfreeze");
                    resuming.send(()).unwrap();
                    release_wait.recv_timeout(Duration::from_secs(30)).unwrap();
                    let mut state = capture_state.lock().unwrap();
                    state.0 = false;
                    state.1.push("capture-resume".into());
                    Ok(Value::Null)
                }));
            });
            let lock = ws::operation_lock().unwrap();
            ws::allow_command(&["snapshot-tick".into()]).unwrap();
            crate::snapshot::run(&["snapshot-tick".into()]).unwrap();
            // Dropping the guard unlocks even if a concurrent child inherited the file.
            drop(lock);
        });
        resume_wait.recv_timeout(Duration::from_secs(30)).unwrap();
        let (waiting, wait_waiting) = std::sync::mpsc::channel();
        let (unlocked, wait_unlocked) = std::sync::mpsc::channel();
        let child = shared.clone();
        let root = fixture.0.path().to_path_buf();
        let worker = std::thread::spawn(move || {
            TEST_ROOT.with(|r| *r.borrow_mut() = Some(root));
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| {
                    let mut s = child.lock().unwrap();
                    s.1.push(action.into());
                    if action == "instances" {
                        return Ok(json!([["ws-alpha", 103]]));
                    }
                    if action == "freeze" {
                        s.0 = true;
                    }
                    Ok(Value::Null)
                }));
            });
            LOCK_WAIT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move || {
                    assert!(ws::operation_lock().is_err());
                    waiting.send(()).unwrap();
                    wait_unlocked.recv_timeout(Duration::from_secs(30)).unwrap();
                    ws::operation_lock()
                }));
            });
            run(&["panic".into()]).unwrap();
        });
        wait_waiting.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(allow_operations().is_err());
        release.send(()).unwrap();
        capture.join().unwrap();
        unlocked.send(()).unwrap();
        worker.join().unwrap();
        let state = shared.lock().unwrap();
        assert!(state.0);
        assert!(
            state.1.iter().position(|s| s == "capture-resume")
                < state.1.iter().position(|s| s == "freeze")
        );
        assert!(
            state.1.iter().position(|s| s == "drop") < state.1.iter().position(|s| s == "freeze")
        );
    }
    #[test]
    fn fleet_start_refuses_unknown_templates_and_panic() {
        let fixture = Fixture::new();
        fs::write(
            fixture.0.path().join("task-templates.json"),
            br#"{"demo":{"workspace":"alpha"}}"#,
        )
        .unwrap();
        assert!(
            crate::fleet_mcp::run(&["start_task".into(), "missing".into()])
                .unwrap_err()
                .contains("unknown owner-defined template")
        );
        save(&marker(), &json!({"active":true})).unwrap();
        assert!(
            crate::fleet_mcp::run(&["start_task".into(), "demo".into()])
                .unwrap_err()
                .contains("panic active")
        );
    }
    #[test]
    fn fleet_panic_reaches_containment() {
        let _fixture = Fixture::new();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, _| {
                if action == "instances" {
                    return Ok(json!([]));
                }
                Ok(Value::Null)
            }));
        });
        crate::fleet_mcp::run(&["panic".into()]).unwrap();
        assert_eq!(barrier().unwrap()["active"], true);
        assert!(allow_operations().is_err());
    }
    #[test]
    fn withheld_thaw_cannot_apply_after_repanic() {
        let _fixture = Fixture::new();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, _| {
                if action == "instances" {
                    return Ok(json!([["ws-alpha", 103]]));
                }
                assert_ne!(action, "consume");
                Ok(Value::Null)
            }));
        });
        panic_node().unwrap();
        let first = barrier().unwrap()["epoch"].as_str().unwrap().to_string();
        panic_node().unwrap();
        assert_ne!(barrier().unwrap()["epoch"], first);
        assert!(
            apply(approval(&first))
                .unwrap_err()
                .contains("epoch mismatch")
        );
    }
    #[test]
    fn thaw_consumption_failure_resumes_nothing() {
        let _fixture = Fixture::new();
        write_barriers(&json!({"epoch":"one","frozen":["ws-alpha"]})).unwrap();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, _| match action {
                "instances" => Ok(json!([["ws-alpha", 110]])),
                "consume" => Err("invalid passkey".into()),
                "unfreeze" | "unfence" | "panic_clear" | "remove-marker" => {
                    panic!("effect before consume: {action}")
                }
                _ => Ok(Value::Null),
            }));
        });
        assert_eq!(apply(approval("one")).unwrap_err(), "invalid passkey");
        assert!(marker().exists());
        assert!(fallback().exists());
    }
    #[test]
    fn thaw_epoch_and_ownership_and_failure_recontainment() {
        let _fixture = Fixture::new();
        for fail in ["", "unfreeze", "unfence"] {
            write_barriers(&json!({"epoch":"second","frozen":["ws-alpha"]})).unwrap();
            let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let copy = calls.clone();
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, value| {
                    copy.borrow_mut().push(format!("{action}:{value}"));
                    if action == "instances" {
                        return Ok(json!([["ws-alpha", 110], ["ws-paused", 110]]));
                    }
                    if action == fail {
                        return Err("injected".into());
                    }
                    Ok(Value::Null)
                }));
            });
            assert!(
                apply(approval("first"))
                    .unwrap_err()
                    .contains("epoch mismatch")
            );
            assert!(calls.borrow().is_empty());
            let result = apply(approval("second"));
            assert_eq!(result.is_ok(), fail.is_empty(), "{result:?}");
            let calls = calls.borrow();
            let consumed = calls
                .iter()
                .position(|s| s.starts_with("consume:"))
                .unwrap();
            let resumed = calls
                .iter()
                .position(|s| s == r#"unfreeze:"ws-alpha""#)
                .unwrap();
            assert!(consumed < resumed);
            assert!(!calls.iter().any(|s| s == r#"unfreeze:"ws-paused""#));
            if !fail.is_empty() {
                assert!(marker().exists());
                assert!(calls.iter().any(|s| s.starts_with("drop:")));
            }
        }
    }
    #[test]
    fn lock_timeout_and_barrier_write_failure_still_contain() {
        let fixture = Fixture::new();
        fs::create_dir(marker()).unwrap(); // injected durable barrier write failure
        let _lock = ws::lock_file(&fixture.0.path().join("workspace.lock")).unwrap();
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let copy = calls.clone();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, _| {
                copy.borrow_mut().push(action.to_string());
                Ok(Value::Null)
            }));
        });
        LOCK_WAIT.with(|f| *f.borrow_mut() = Some(Box::new(ws::operation_lock)));
        assert!(
            panic_node()
                .unwrap_err()
                .contains("force-stop-all fallback")
        );
        assert!(allow_operations().is_err());
        for action in ["drop", "revoke-all", "stop-all"] {
            assert!(calls.borrow().iter().any(|s| s == action));
        }
    }
    #[test]
    fn thaw_checks_recovery_before_consuming() {
        let fixture = Fixture::new();
        save(&marker(), &json!({"epoch":"one","frozen":["ws-alpha"]})).unwrap();
        fs::write(fixture.0.path().join("snapshots/alpha/restore.json"), "{}").unwrap();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, _| {
                assert_eq!(action, "instances");
                Ok(json!([["ws-alpha", 110]]))
            }));
        });
        assert!(
            apply(approval("one"))
                .unwrap_err()
                .contains("restore recovery required")
        );
    }
    #[test]
    fn thaw_cannot_remove_a_panic_started_during_unfreeze() {
        for timeout in [false, true] {
            let fixture = Fixture::new();
            save(&marker(), &json!({"epoch":"old","frozen":["ws-alpha"]})).unwrap();
            let (entered, wait_entered) = std::sync::mpsc::channel();
            let (release, wait_release) = std::sync::mpsc::channel();
            let (unlocked, wait_unlocked) = std::sync::mpsc::channel();
            let fenced = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
            let copy = fenced.clone();
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| {
                    match action {
                        "instances" => return Ok(json!([["ws-alpha", 110]])),
                        "unfreeze" => {
                            entered.send(()).unwrap();
                            wait_release.recv_timeout(Duration::from_secs(30)).unwrap();
                        }
                        "drop" => copy.store(true, std::sync::atomic::Ordering::SeqCst),
                        "unfence" => copy.store(false, std::sync::atomic::Ordering::SeqCst),
                        _ => (),
                    }
                    Ok(Value::Null)
                }));
            });
            let root = fixture.0.path().to_path_buf();
            let copy = fenced.clone();
            let worker = std::thread::spawn(move || {
                wait_entered.recv_timeout(Duration::from_secs(30)).unwrap();
                TEST_ROOT.with(|r| *r.borrow_mut() = Some(root));
                EFFECT.with(|f| {
                    *f.borrow_mut() = Some(Box::new(move |action, _| {
                        match action {
                            "instances" => return Ok(json!([["ws-alpha", 103]])),
                            "drop" => copy.store(true, std::sync::atomic::Ordering::SeqCst),
                            _ => (),
                        }
                        Ok(Value::Null)
                    }));
                });
                let release_thaw = release.clone();
                LOCK_WAIT.with(|f| {
                    *f.borrow_mut() = Some(Box::new(move || {
                        // Thaw still owns the real workspace lock in both branches.
                        let error = ws::operation_lock().unwrap_err();
                        if timeout {
                            return Err(error);
                        }
                        release_thaw.send(()).unwrap();
                        wait_unlocked.recv_timeout(Duration::from_secs(30)).unwrap();
                        ws::operation_lock()
                    }));
                });
                if timeout {
                    let result = panic_node();
                    // Do not race thaw's epoch read against panic's final barrier writes.
                    release.send(()).unwrap();
                    result
                } else {
                    panic_node()
                }
            });
            let lock = ws::operation_lock().unwrap();
            let error = apply(approval("old")).unwrap_err();
            assert!(
                error.contains("epoch mismatch"),
                "timeout={timeout}: {error}"
            );
            drop(lock);
            if !timeout {
                unlocked.send(()).unwrap();
            }
            let result = worker.join().unwrap();
            if timeout {
                assert!(result.unwrap_err().contains("force-stop-all fallback"));
            } else {
                result.unwrap();
            }
            assert!(marker().exists() && fallback().exists());
            assert!(fenced.load(std::sync::atomic::Ordering::SeqCst));
            assert!(allow_operations().is_err());
        }
    }
    #[test]
    fn thaw_cannot_remove_a_panic_started_during_unfreeze_after_last_epoch_check() {
        let fixture = Fixture::new();
        write_barriers(&json!({"epoch":"old","frozen":["ws-alpha"]})).unwrap();
        let (entered, wait_entered) = std::sync::mpsc::channel();
        let (remove, wait_remove) = std::sync::mpsc::channel();
        let (written, wait_written) = std::sync::mpsc::channel();
        let (unlocked, wait_unlocked) = std::sync::mpsc::channel();
        let fenced = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let copy = fenced.clone();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, _| {
                match action {
                    "instances" => return Ok(json!([["ws-alpha", 110]])),
                    "panic_clear" => entered.send(()).unwrap(),
                    "remove-marker" => {
                        // panic_clear precedes two epoch checks. Start panic only
                        // after the last check, while thaw still owns the lock.
                        remove.send(()).unwrap();
                        wait_written.recv_timeout(Duration::from_secs(30)).unwrap();
                    }
                    "drop" => copy.store(true, std::sync::atomic::Ordering::SeqCst),
                    "unfence" => copy.store(false, std::sync::atomic::Ordering::SeqCst),
                    _ => (),
                }
                Ok(Value::Null)
            }));
        });
        let root = fixture.0.path().to_path_buf();
        let copy = fenced.clone();
        let worker = std::thread::spawn(move || {
            wait_entered.recv_timeout(Duration::from_secs(30)).unwrap();
            wait_remove.recv_timeout(Duration::from_secs(30)).unwrap();
            TEST_ROOT.with(|r| *r.borrow_mut() = Some(root));
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| {
                    match action {
                        "instances" => return Ok(json!([["ws-alpha", 103]])),
                        "drop" => copy.store(true, std::sync::atomic::Ordering::SeqCst),
                        _ => (),
                    }
                    Ok(Value::Null)
                }));
            });
            LOCK_WAIT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move || {
                    let error = ws::operation_lock().unwrap_err();
                    written.send(()).unwrap();
                    wait_unlocked.recv_timeout(Duration::from_secs(30)).unwrap();
                    Err(error)
                }));
            });
            panic_node()
        });
        let lock = ws::operation_lock().unwrap();
        apply(approval("old")).unwrap();
        assert!(!marker().exists()); // Thaw really removed panic's first write.
        drop(lock);
        unlocked.send(()).unwrap();
        assert!(
            worker
                .join()
                .unwrap()
                .unwrap_err()
                .contains("force-stop-all fallback")
        );
        assert!(marker().exists() && fallback().exists());
        assert!(fenced.load(std::sync::atomic::Ordering::SeqCst));
        assert!(allow_operations().is_err());
    }
    #[test]
    fn lock_holder_cannot_start_or_resume_after_panic() {
        let _fixture = Fixture::new();
        let _lock = ws::operation_lock().unwrap();
        EFFECT.with(|f| *f.borrow_mut() = Some(Box::new(|_, _| Ok(Value::Null))));
        LOCK_WAIT.with(|f| *f.borrow_mut() = Some(Box::new(ws::operation_lock)));
        assert!(
            panic_node()
                .unwrap_err()
                .contains("force-stop-all fallback")
        );
        for action in ["start", "unfreeze"] {
            assert!(
                ws::lifecycle(action, "alpha")
                    .unwrap_err()
                    .contains("panic")
            );
            assert!(ws::state("alpha", action).unwrap_err().contains("panic"));
        }
    }
    #[test]
    fn newer_fallback_epoch_blocks_thaw_even_if_durable_write_failed() {
        let _fixture = Fixture::new();
        save(&marker(), &json!({"epoch":"old","frozen":[]})).unwrap();
        save(&fallback(), &json!({"epoch":"new","frozen":[]})).unwrap();
        assert!(
            apply(approval("old"))
                .unwrap_err()
                .contains("epoch mismatch")
        );
        assert_eq!(barrier().unwrap()["epoch"], "old");
        assert!(fallback().exists());
    }
    #[test]
    fn both_barrier_write_failures_are_reported_loudly() {
        let _fixture = Fixture::new();
        fs::create_dir(marker()).unwrap();
        fs::create_dir(fallback()).unwrap();
        assert!(
            write_barriers(&json!({"epoch":"one"}))
                .unwrap_err()
                .contains("CRITICAL: BOTH PANIC BARRIER WRITES FAILED")
        );
    }
    #[test]
    fn independent_containment_states_refuse_operations() {
        let _fixture = Fixture::new();
        for state in ["broker", "nft", "unavailable"] {
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| match action {
                    "panic_status" if state == "broker" => Ok(json!("active")),
                    "panic_status" if state == "unavailable" => Err("broker unavailable".into()),
                    "drop-status" => Ok(json!(state == "nft")),
                    _ => Ok(json!("clear")),
                }));
            });
            assert!(allow_operations().is_err());
        }
    }
    #[test]
    fn unavailable_broker_refuses_thaw_without_consumption_or_containment_changes() {
        let _fixture = Fixture::new();
        let record = json!({"epoch":"one","frozen":["ws-alpha"]});
        write_barriers(&record).unwrap();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, _| match action {
                "instances" => Ok(json!([["ws-alpha", 110]])),
                "panic_status" => Err("connection refused".into()),
                _ => panic!("unexpected effect before broker preflight: {action}"),
            }));
        });
        let error = apply(approval("one")).unwrap_err();
        assert_eq!(error, BROKER_UNAVAILABLE);
        assert_eq!(barrier().unwrap(), record);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(fallback()).unwrap()).unwrap(),
            record
        );
    }
    #[test]
    fn crash_capture_never_freezes_when_resume_would_be_refused() {
        let _fixture = Fixture::new();
        for failure in ["panic_status", "drop-status"] {
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| match action {
                    a if a == failure => Err("unavailable".into()),
                    "panic_status" => Ok(json!("clear")),
                    "drop-status" => Ok(json!(false)),
                    _ => panic!("crash capture reached {action} with panic state unverifiable"),
                }));
            });
            assert!(
                crate::snapshot::capture("alpha", crate::snapshot::Kind::Crash, &[])
                    .unwrap()
                    .is_none()
            );
        }
    }
    #[test]
    fn tenant_checkpoint_refuses_every_panic_barrier_before_capture() {
        let fixture = Fixture::new();
        let args = ["tenant-checkpoint".into(), "alpha".into()];
        for path in [marker(), fallback()] {
            fs::write(&path, "active").unwrap();
            assert!(ws::run(&args).unwrap_err().contains("panic"));
            fs::remove_file(path).unwrap();
        }
        for state in [
            "clear",
            "broker",
            "nft",
            "broker-unavailable",
            "nft-unavailable",
        ] {
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| match action {
                    "panic_status" if state == "broker" => Ok(json!("active")),
                    "panic_status" if state == "broker-unavailable" => Err("unavailable".into()),
                    "panic_status" => Ok(json!("clear")),
                    "drop-status" if state == "nft-unavailable" => Err("unavailable".into()),
                    "drop-status" => Ok(json!(state == "nft")),
                    _ => panic!("tenant checkpoint reached capture effect {action}"),
                }));
            });
            let expected = match state {
                "broker" | "nft" => Some("node panic containment active; passkey thaw required"),
                "broker-unavailable" => Some(BROKER_UNAVAILABLE),
                "nft-unavailable" => Some("unavailable"),
                _ => None,
            };
            let error =
                crate::snapshot::capture("alpha", crate::snapshot::Kind::Tenant, &[]).unwrap_err();
            if let Some(expected) = expected {
                // Refused by the tenant guard itself, not by a later Incus failure.
                assert_eq!(error, expected, "{state}");
                assert_eq!(ws::run(&args).unwrap_err(), expected, "{state}");
            } else {
                // Positive control: with every panic state clear the guard lets the call through,
                // and it only fails later because no Incus instance exists in a unit test.
                assert!(
                    !error.contains("panic containment") && error != "unavailable",
                    "{error}"
                );
            }
        }
        assert_eq!(
            fs::read_dir(fixture.0.path().join("snapshots/alpha"))
                .unwrap()
                .count(),
            0
        );
    }
    #[test]
    fn narrowing_checks_only_files_while_widening_requires_broker_and_nft() {
        let _fixture = Fixture::new();
        let narrowing = [
            vec!["stop", "alpha"],
            vec!["delete", "alpha"],
            vec!["snapshot-tick"],
            vec!["snapshots", "alpha"],
            vec!["verify", "alpha"],
            vec!["snapshot", "alpha"],
            vec!["restore", "alpha", "clean-1-0", "--prepare"],
            vec!["restore", "alpha", "clean-1-0", "--break-glass"],
        ];
        let widening = [
            vec!["create", "alpha"],
            vec!["start", "alpha"],
            vec!["snapshot", "alpha", "--stop"],
            vec![
                "restore",
                "alpha",
                "clean-1-0",
                "--approval",
                "approval.json",
            ],
        ];
        for failure in ["panic_status", "drop-status"] {
            for args in &narrowing {
                // No broker or nft query is needed to admit a narrowing command.
                EFFECT.with(|f| {
                    *f.borrow_mut() =
                        Some(Box::new(|action, _| panic!("narrowing queried {action}")));
                });
                ws::allow_command(&args.iter().map(ToString::to_string).collect::<Vec<_>>())
                    .unwrap();
            }
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, _| {
                    if action == failure {
                        Err("unavailable".into())
                    } else {
                        Ok(json!("clear"))
                    }
                }));
            });
            for args in &widening {
                assert!(
                    ws::allow_command(&args.iter().map(ToString::to_string).collect::<Vec<_>>())
                        .is_err()
                );
            }
            for action in ["create", "start", "unfreeze"] {
                assert!(ws::lifecycle(action, "alpha").is_err());
            }
            for kind in ["egress", "publish", "template-edit", "restore"] {
                let mut a = approval("unused");
                a.operation.kind = kind.into();
                assert_eq!(
                    apply(a).unwrap_err(),
                    if failure == "panic_status" {
                        BROKER_UNAVAILABLE
                    } else {
                        "unavailable"
                    }
                );
            }
        }
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, _| panic!("barrier queried {action}")));
        });
        for path in [marker(), fallback()] {
            fs::write(&path, "active").unwrap();
            for args in narrowing.iter().chain(&widening) {
                assert!(
                    ws::allow_command(&args.iter().map(ToString::to_string).collect::<Vec<_>>())
                        .is_err()
                );
            }
            fs::remove_file(path).unwrap();
        }
    }
    fn relay_apply(kind: &'static str) {
        let fixture = Fixture::new();
        let mut a = approval("unused");
        a.operation.kind = kind.into();
        a.operation.target = "alpha".into();
        a.operation.parameters = BTreeMap::from([
            ("request".into(), "request-1".into()),
            ("repo".into(), "owner/repo".into()),
            ("branch".into(), "main".into()),
            ("expected_head".into(), "old".into()),
            ("new_head".into(), "new".into()),
            ("operation_digest".into(), "digest".into()),
        ]);
        a.assertion = json!({"signature":"transport-only"});
        let expected =
            json!({"id":a.operation.id,"expires":a.operation.expires,"assertion":a.assertion});
        let called = std::rc::Rc::new(std::cell::Cell::new(false));
        let copy = called.clone();
        EFFECT.with(|f| *f.borrow_mut() = Some(Box::new(move |action, value| {
            if matches!(action, "panic_status" | "drop-status") { return Ok(Value::Null); }
            assert_eq!(action, format!("relay-{kind}"));
            assert_eq!(value["args"][0], "--approval");
            let path = Path::new(value["args"][1].as_str().unwrap());
            assert_eq!(path.file_name().unwrap(), format!("relay-{}.json", "01".repeat(32)).as_str());
            let read = |p: &Path| -> Value { serde_json::from_slice(&fs::read(p).unwrap()).unwrap() };
            assert_eq!(read(path), expected);
            if kind == "egress" {
                assert_eq!(value["workspace"], "alpha");
                assert_eq!(value["request"], "request-1");
            } else {
                assert_eq!(value["config"], "/etc/vegetableos/publisher/alpha.json");
                let binding = Path::new(value["binding"].as_str().unwrap());
                assert_eq!(binding, path.with_extension("binding.json"));
                assert_eq!(read(binding), json!({"id":"request-1","repo":"owner/repo","branch":"main","expected_head":"old","new_head":"new","payload_digest":"digest"}));
            }
            copy.set(true);
            Ok(Value::Null)
        })));
        apply(a).unwrap();
        assert!(called.get());
        assert!(
            !fixture
                .0
                .path()
                .join(format!("relay-{}.json", "01".repeat(32)))
                .exists()
        );
    }
    #[test]
    fn apply_relays_egress_binding_and_approval() {
        relay_apply("egress");
    }
    #[test]
    fn apply_relays_publish_binding_and_approval() {
        relay_apply("publish");
    }
    #[test]
    fn start_work_poll_does_not_take_operation_lock() {
        let _fixture = Fixture::new();
        let _lock = ws::operation_lock().unwrap();
        let result = dispatch(&["start-work-status".into()]);
        assert!(result.is_ok(), "{result:?}");
    }
    #[test]
    fn paused_tasks_does_not_take_operation_lock() {
        let _fixture = Fixture::new();
        let lock = ws::operation_lock().unwrap();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, value| {
                assert_eq!(action, "broker-request");
                assert_eq!(value, json!({"command":"paused_tasks"}));
                Ok(json!("[]"))
            }));
        });
        run(&["paused-tasks".into()]).unwrap();
        drop(lock);
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|_, _| {
                let _lock = ws::operation_lock().expect("poll must not hold the lock");
                Ok(json!("[]"))
            }));
        });
        run(&["paused-tasks".into()]).unwrap();
    }
    #[test]
    fn prepare_clear_pause_requires_active_pause_and_binds_record() {
        let _fixture = Fixture::new();
        let task = ".Task_".to_owned() + &"x".repeat(120);
        validate_task(&task).unwrap();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, value| {
                if action == "broker-request" {
                    assert_eq!(value["command"], "pause_epoch");
                    return Err("task is not paused".into());
                }
                Ok(Value::Null)
            }));
        });
        assert_eq!(
            run(&["prepare-clear-pause".into(), task.clone()]).unwrap_err(),
            "task is not paused"
        );
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, value| {
                if action == "broker-request" {
                    assert_eq!(value["command"], "pause_epoch");
                    return Ok(json!("pause-1"));
                }
                Ok(Value::Null)
            }));
        });
        let prepared = prepare_clear_pause(&task).unwrap();
        assert_eq!(
            prepared["operation"]["parameters"],
            json!({"pause":"pause-1"})
        );
        assert_eq!(prepared["operation"]["target"], task);
        assert_eq!(prepared["operation"]["node"], "node-a");
        assert_eq!(prepared["operation"]["kind"], "clear-pause");
    }
    #[test]
    fn clear_pause_consumes_before_exact_root_relay_and_rejects_wrong_scope() {
        let _fixture = Fixture::new();
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed = calls.clone();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, value| {
                observed.borrow_mut().push((action.to_owned(), value));
                Ok(json!(if action == "panic_status" {
                    "clear"
                } else {
                    "ok"
                }))
            }));
        });
        let mut a = approval("unused");
        a.operation.kind = "clear-pause".into();
        a.operation.target = ".Task_1".into();
        a.operation.parameters = BTreeMap::from([("pause".into(), "pause-1".into())]);
        a.operation.node = "wrong-node".into();
        assert_eq!(apply(a.clone()).unwrap_err(), "wrong destination");
        a.operation.node = "node-a".into();
        a.operation.parameters.insert("extra".into(), "x".into());
        assert_eq!(apply(a.clone()).unwrap_err(), "invalid unpause parameters");
        a.operation.parameters.remove("extra");
        a.operation.parameters.clear();
        assert_eq!(apply(a.clone()).unwrap_err(), "invalid unpause parameters");
        a.operation
            .parameters
            .insert("pause".into(), "pause-1".into());
        calls.borrow_mut().clear();
        apply(a.clone()).unwrap();
        let calls = calls.borrow();
        let consume = calls
            .iter()
            .position(|(name, _)| name == "consume")
            .unwrap();
        let relay = calls
            .iter()
            .position(|(name, _)| name == "broker-request")
            .unwrap();
        assert!(consume < relay);
        assert_eq!(
            calls[relay].1,
            json!({"command":"clear_pause","operation":a.operation,"node_relayed":true})
        );
    }
    #[test]
    fn apply_dispatch_closes_real_verifier_errors() {
        for (raw, reason) in [
            ("approval expired", "the approval expired. Create it again."),
            (
                "approval already consumed",
                "the approval was already used. Check the machine’s state.",
            ),
        ] {
            let fixture = Fixture::new();
            let dir = fixture.0.path().join("verifier");
            let mut verifier = Store::open(&dir, "node-a").unwrap();
            if raw == "approval already consumed" {
                rusqlite::Connection::open(dir.join("owner.sqlite3"))
                    .unwrap()
                    .execute(
                        "INSERT INTO consumed(id) VALUES (?1)",
                        [[1_u8; 32].as_slice()],
                    )
                    .unwrap();
            }
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, value| {
                    if action == "consume" {
                        let op: Operation = serde_json::from_value(value).unwrap();
                        let assertion = serde_json::from_value(json!({"id":"AQ","rawId":"AQ","type":"public-key","response":{"clientDataJSON":"AQ","authenticatorData":"AQ","signature":"AQ"},"extensions":{}})).unwrap();
                        let error = verifier.consume(&op, &assertion).unwrap_err().to_string();
                        assert_eq!(error, raw);
                        Err(error)
                    } else {
                        Ok(json!({}))
                    }
                }));
            });
            let mut a = approval("");
            if raw == "approval already consumed" {
                a.operation.expires = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
                    + 300;
            }
            a.operation.kind = "workspace-create".into();
            a.operation.target = "demo".into();
            a.operation.parameters = crate::start_work::Create {
                name: "demo".into(),
                template: ws::TEMPLATE.into(),
                size_gib: 64,
                vcpu: 4,
                memory_gib: 8,
            }
            .parameters()
            .unwrap();
            assert_eq!(
                dispatch(&[
                    "apply".into(),
                    json!({"operation": a.operation, "assertion": a.assertion}).to_string()
                ])
                .unwrap_err(),
                format!("The workspace could not be created: {reason}")
            );
        }
    }
    #[test]
    fn workspace_create_hub_wire_grammar_reaches_apply_dispatch() {
        let _fixture = Fixture::new();
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let calls = seen.clone();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, _| {
                calls.borrow_mut().push(action.to_owned());
                Ok(json!({"created":true}))
            }));
        });
        let request = crate::start_work::Create {
            name: "demo".into(),
            template: ws::TEMPLATE.into(),
            size_gib: 64,
            vcpu: 4,
            memory_gib: 8,
        };
        let mut a = approval("");
        a.operation.kind = "workspace-create".into();
        a.operation.target = "demo".into();
        a.operation.parameters = request.parameters().unwrap();
        let wire = json!({"operation":a.operation,"assertion":a.assertion}).to_string();
        crate::control::validate(&["apply".into(), wire.clone()]).unwrap();
        apply(serde_json::from_str(&wire).unwrap()).unwrap();
        assert_eq!(
            *seen.borrow(),
            ["workspace-admit", "consume", "workspace-create"]
        );
    }
    #[test]
    fn model_route_apply_orders_all_checks_and_stops_on_every_refusal() {
        use std::{cell::RefCell, rc::Rc};
        let expected = [
            "model-rebuild",
            "panic_status",
            "drop-status",
            "network-check",
            "model-store",
            "model-stage",
            "model-rebuild",
            "consume",
            "panic_status",
            "drop-status",
            "model-replace",
            "model-start",
            "model-start",
            "model-start",
            "model-start",
        ];
        for refusal in 0..=expected.len() {
            let _fixture = Fixture::new();
            let calls = Rc::new(RefCell::new(Vec::new()));
            let seen = calls.clone();
            let parameters = BTreeMap::from([("broker_config".to_owned(), "{}".to_owned())]);
            let rebuilt = parameters.clone();
            EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |action, value| {
                    seen.borrow_mut().push(action.to_owned());
                    if seen.borrow().len() == refusal + 1 {
                        return Err("refused".into());
                    }
                    if action == "model-start" {
                        let index = seen.borrow().len() - 12;
                        assert_eq!(
                            value,
                            json!(
                                [
                                    vec!["daemon-reload"],
                                    vec!["start", "cliproxyapi.service"],
                                    vec!["start", "veg-broker.service"],
                                    vec!["restart", "veg-broker.service"]
                                ][index]
                            )
                        );
                    }
                    Ok(match action {
                        "model-rebuild" => json!(rebuilt),
                        "panic_status" => json!("clear"),
                        "drop-status" => json!(false),
                        _ => Value::Null,
                    })
                }));
            });
            let mut a = approval("");
            a.operation.kind = "model-route".into();
            a.operation.parameters = parameters;
            let body = json!({"operation":a.operation,"assertion":a.assertion}).to_string();
            crate::control::validate(&["apply".into(), body]).unwrap();
            assert_eq!(apply(a).is_ok(), refusal == expected.len());
            assert_eq!(
                *calls.borrow(),
                expected[..(refusal + 1).min(expected.len())]
            );
        }
    }
    #[test]
    fn template_apply_consumes_before_write() {
        let fixture = Fixture::new();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|action, _| {
                assert!(matches!(action, "consume" | "panic_status" | "drop-status"));
                Ok(Value::Null)
            }));
        });
        let instance = ws::desired("ws-build");
        let ws_exists = std::rc::Rc::new(std::cell::Cell::new(true));
        let incus_fails = std::rc::Rc::new(std::cell::Cell::new(false));
        let exists_flag = ws_exists.clone();
        let fails_flag = incus_fails.clone();
        let current_instance = instance.clone();
        crate::incus::TEST_API.with(|api| {
            *api.borrow_mut() = Some(Box::new(move |method, path| {
                assert_eq!(method, "GET");
                if fails_flag.get() {
                    return Err("Incus connection failure".into());
                }
                if !exists_flag.get() {
                    return Ok(None);
                }
                if path == "/instances/ws-ws-build" {
                    Ok(Some(current_instance.clone()))
                } else if path.starts_with("/storage-pools/workspaces/volumes/custom/ws-ws-build") {
                    Ok(Some(json!({
                        "name": "ws-ws-build",
                        "type": "custom",
                        "content_type": "block",
                        "config": crate::workspace::volume_config("ws-build")
                    })))
                } else {
                    Ok(None)
                }
            }));
        });

        // Extra or malformed fields are rejected before consume/apply
        let mut invalid = approval("x");
        invalid.operation.kind = "template-edit".into();
        invalid.operation.target = "build".into();
        invalid.operation.parameters =
            BTreeMap::from([("template".into(), "{\"command\":\"test\"}".into())]);
        assert!(apply(invalid).is_err());

        // Nonexistent workspace is rejected before consume/apply
        ws_exists.set(false);
        let mut a = approval("x");
        a.operation.kind = "template-edit".into();
        a.operation.target = "build".into();
        a.operation.parameters =
            BTreeMap::from([("template".into(), "{\"workspace\":\"ws-build\"}".into())]);
        let err = apply(a.clone()).unwrap_err();
        assert!(err.contains("workspace does not exist"));

        // Unavailable Incus listing fails closed before consume/apply
        incus_fails.set(true);
        let err = apply(a.clone()).unwrap_err();
        assert!(err.contains("Incus connection failure"));
        incus_fails.set(false);

        // Valid existing workspace succeeds and writes template
        ws_exists.set(true);
        apply(a).unwrap();
        assert_eq!(read_templates().unwrap()["build"]["workspace"], "ws-build");
        assert!(fixture.0.path().join("task-templates.json").exists());

        crate::incus::TEST_API.with(|api| *api.borrow_mut() = None);
    }

    #[test]
    fn template_prepare_validates_existence_and_schema() {
        let _fixture = Fixture::new();
        let instance = ws::desired("ws-build");
        let ws_exists = std::rc::Rc::new(std::cell::Cell::new(true));
        let incus_fails = std::rc::Rc::new(std::cell::Cell::new(false));
        let exists_flag = ws_exists.clone();
        let fails_flag = incus_fails.clone();
        let current_instance = instance.clone();
        crate::incus::TEST_API.with(|api| {
            *api.borrow_mut() = Some(Box::new(move |method, path| {
                assert_eq!(method, "GET");
                if fails_flag.get() {
                    return Err("Incus connection failure".into());
                }
                if !exists_flag.get() {
                    return Ok(None);
                }
                if path == "/instances/ws-ws-build" {
                    Ok(Some(current_instance.clone()))
                } else if path.starts_with("/storage-pools/workspaces/volumes/custom/ws-ws-build") {
                    Ok(Some(json!({
                        "name": "ws-ws-build",
                        "type": "custom",
                        "content_type": "block",
                        "config": crate::workspace::volume_config("ws-build")
                    })))
                } else {
                    Ok(None)
                }
            }));
        });

        // 1. Invalid template name fails
        let err = dispatch(&[
            "prepare-template".into(),
            "INVALID_NAME!".into(),
            "{\"workspace\":\"ws-build\"}".into(),
        ])
        .unwrap_err();
        assert!(err.contains("project must be") || err.contains("invalid"));

        // 2. Extra/malformed fields fail
        let err = dispatch(&[
            "prepare-template".into(),
            "build".into(),
            "{\"workspace\":\"ws-build\",\"extra\":true}".into(),
        ])
        .unwrap_err();
        assert!(err.contains("unsupported task template") || err.contains("invalid"));

        // 3. Nonexistent workspace fails
        ws_exists.set(false);
        let err = dispatch(&[
            "prepare-template".into(),
            "build".into(),
            "{\"workspace\":\"ws-build\"}".into(),
        ])
        .unwrap_err();
        assert!(err.contains("workspace does not exist"));

        // 4. Unavailable Incus listing fails closed
        incus_fails.set(true);
        let err = dispatch(&[
            "prepare-template".into(),
            "build".into(),
            "{\"workspace\":\"ws-build\"}".into(),
        ])
        .unwrap_err();
        assert!(err.contains("Incus connection failure"));
        incus_fails.set(false);

        // 5. Existing workspace succeeds and produces pending template-edit approval
        ws_exists.set(true);
        let pending = dispatch(&[
            "prepare-template".into(),
            "build".into(),
            "{\"workspace\":\"ws-build\"}".into(),
        ])
        .unwrap();
        assert_eq!(pending["operation"]["kind"], "template-edit");
        assert_eq!(pending["operation"]["target"], "build");

        crate::incus::TEST_API.with(|api| *api.borrow_mut() = None);
    }

    #[test]
    fn template_deleted_between_prepare_and_apply_fails_closed_without_consuming() {
        let _fixture = Fixture::new();
        let consume_called = std::rc::Rc::new(std::cell::Cell::new(false));
        let consume_flag = consume_called.clone();
        EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |action, _| {
                if action == "consume" {
                    consume_flag.set(true);
                }
                Ok(Value::Null)
            }));
        });
        let instance = ws::desired("ws-build");
        let ws_exists = std::rc::Rc::new(std::cell::Cell::new(true));
        let exists_flag = ws_exists.clone();
        let current_instance = instance.clone();
        crate::incus::TEST_API.with(|api| {
            *api.borrow_mut() = Some(Box::new(move |method, path| {
                assert_eq!(method, "GET");
                if !exists_flag.get() {
                    return Ok(None);
                }
                if path == "/instances/ws-ws-build" {
                    Ok(Some(current_instance.clone()))
                } else if path.starts_with("/storage-pools/workspaces/volumes/custom/ws-ws-build") {
                    Ok(Some(json!({
                        "name": "ws-ws-build",
                        "type": "custom",
                        "content_type": "block",
                        "config": crate::workspace::volume_config("ws-build")
                    })))
                } else {
                    Ok(None)
                }
            }));
        });

        // 1. Prepare succeeds while workspace exists
        let pending = dispatch(&[
            "prepare-template".into(),
            "build".into(),
            "{\"workspace\":\"ws-build\"}".into(),
        ])
        .unwrap();
        assert_eq!(pending["operation"]["kind"], "template-edit");

        // 2. Workspace deleted before apply
        ws_exists.set(false);

        let mut a = approval("x");
        a.operation.kind = "template-edit".into();
        a.operation.target = "build".into();
        a.operation.parameters =
            BTreeMap::from([("template".into(), "{\"workspace\":\"ws-build\"}".into())]);

        let err = apply(a).unwrap_err();
        assert!(err.contains("workspace does not exist"));
        assert!(
            !consume_called.get(),
            "authorization must not be consumed when workspace was deleted"
        );

        crate::incus::TEST_API.with(|api| *api.borrow_mut() = None);
    }
}
