//! Owner-only update orchestration. The MCP router exposes none of these mutations.
//!
//! The rollout record is the owner's progress view: a small, persisted list of
//! server-observed phases per machine. It holds IDs, digests, times and fixed
//! reasons only, never an assertion.
use super::{Approval, Result, Shared, error, node, nodes};
use axum::{Json, extract::State, http::StatusCode};
use serde_json::{Value, json};

const RECORD: &str = "/var/lib/vegetableos-hub/update-rollout.json";
const TERMINAL: [&str; 4] = ["applied", "failed", "consume_refused", "interrupted"];
fn local() -> std::result::Result<String, (StatusCode, String)> {
    let bytes = std::fs::read("/var/lib/vegetableos-hub-public/identity.json").map_err(error)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(error)?;
    value["node_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| error("hub identity unavailable"))
}
fn conflict(message: impl Into<String>) -> (StatusCode, String) {
    (StatusCode::CONFLICT, message.into())
}
fn running(record: &Value) -> bool {
    record["state"]
        .as_str()
        .is_some_and(|state| !TERMINAL.contains(&state))
}
pub(super) async fn plan(State(s): State<Shared>) -> Result<Value> {
    let machines = nodes(State(s.clone())).await?.0;
    let machines = machines
        .as_array()
        .ok_or_else(|| error("invalid node inventory"))?
        .clone();
    // A machine runs relay commands one at a time; never let one busy machine
    // serialise every other check behind it.
    let mut checks = tokio::task::JoinSet::new();
    for (index, machine) in machines.iter().enumerate() {
        let id = machine["node"]
            .as_str()
            .ok_or_else(|| error("missing node"))?
            .to_owned();
        let shared = s.clone();
        checks.spawn(async move { (index, node(shared, id, vec!["update-check".into()]).await) });
    }
    let mut results = vec![None; machines.len()];
    while let Some(Ok((index, result))) = checks.join_next().await {
        results[index] = Some(result);
    }
    let rollout = s.lock().await.update_rollout.clone();
    let mut rows = Vec::new();
    for (machine, result) in machines.iter().zip(results) {
        let id = &machine["node"];
        match result {
            Some(Ok(mut v)) => {
                v.0["rollout"] = rollout.clone();
                rows.push(json!({"node":id,"name":machine["name"],"result":v.0}));
            }
            Some(Err((_, message))) => {
                rows.push(json!({"node":id,"name":machine["name"],"error":message,"rollout":rollout}));
            }
            None => rows.push(
                json!({"node":id,"name":machine["name"],"error":"update check failed","rollout":rollout}),
            ),
        }
    }
    Ok(Json(json!(rows)))
}
/// Cheap progress for polling: never sends anything to a machine, except one
/// rate-limited local status read while the hub itself is restarting.
pub(super) async fn progress(State(s): State<Shared>) -> Result<Value> {
    reconcile_hub(&s).await;
    let mut inbox = s.lock().await;
    prune(&mut inbox);
    let pending = inbox
        .requests
        .iter()
        .any(|(_, v)| is_batch(&v["operation"]));
    Ok(Json(
        json!({"rollout":inbox.update_rollout,"pending":pending,"now":crate::rollup::now()}),
    ))
}
/// While the hub restarts itself, read its local outcome at most every few seconds.
async fn reconcile_hub(s: &Shared) {
    let now = crate::rollup::now();
    let hub = {
        let mut inbox = s.lock().await;
        let record = &mut inbox.update_rollout;
        // Before the reboot the hub reports "restarting"; a refused apply reports
        // "failed" without rebooting and must not pin the rollout open.
        if record["state"] != "restarting_hub"
            || record["checked_at"].as_i64().is_some_and(|t| now - t < 5)
        {
            return;
        }
        record["checked_at"] = json!(now);
        record["hub"].as_str().unwrap_or_default().to_owned()
    };
    // Sample before the read: with no task holding the guard now, nothing can send
    // the hub's restart while we read (prepare refuses during a rollout).
    let orphaned = ROLLOUT.try_lock().is_ok();
    let status = node(s.clone(), hub.clone(), vec!["update-status".into()])
        .await
        .map_or(Value::Null, |v| v.0); // An unreadable status still meets the deadline.
    let since = s.lock().await.update_rollout["nodes"]
        .as_array()
        .and_then(|nodes| nodes.iter().find(|n| n["node"] == hub.as_str()))
        .and_then(|n| n["since"].as_i64())
        .unwrap_or(now);
    let outcome: std::result::Result<(), (&str, String)> = match status["state"].as_str() {
        Some("healthy") => Ok(()),
        Some("rolled_back") => Err(("rolled_back", ROLLED_BACK.into())),
        Some("failed") => Err(("failed", stage_reason(last_error(&status)).into())),
        Some("staged") if orphaned => Err(("failed", NOT_STARTED.into())),
        _ if now - since > HUB_RESTART_LIMIT => Err((
            "failed",
            "The hub did not finish restarting within 40 minutes. Check the machine itself.".into(),
        )),
        _ => return, // Still restarting or rolling back.
    };
    update(s, |r| {
        match outcome {
            Ok(()) => {
                set_phase(r, &hub, "healthy", None);
                r["state"] = json!("applied");
            }
            Err((phase, reason)) => {
                fail(r, &hub, phase, "restarting", &reason);
                r["state"] = json!("failed");
                r["error"] = json!(format!("{hub}: {reason}"));
            }
        }
        r["finished_at"] = json!(crate::rollup::now());
        r["current"] = Value::Null;
    })
    .await;
}
const NOT_STARTED: &str =
    "The restart was not started on this machine. Approve the update again to finish it.";
/// Like a member's: long enough to fail the health check and return to the previous version.
const HUB_RESTART_LIMIT: i64 = 40 * 60;
const ROLLED_BACK: &str = "This machine did not start cleanly on the new version, so it went back to the previous one by itself.";
/// Names are owner-chosen; keep log-safe single-line text in messages.
fn visible(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(64).collect()
}
/// Load the persisted record at startup. A rollout cut short by a hub service
/// restart is reported, not silently forgotten.
pub(crate) fn load() -> Value {
    load_from(std::path::Path::new(RECORD))
}
fn load_from(path: &std::path::Path) -> Value {
    let Ok(bytes) = std::fs::read(path) else {
        return Value::Null;
    };
    let Ok(mut record) = serde_json::from_slice::<Value>(&bytes) else {
        return Value::Null;
    };
    if record["state"] == "restarting_hub" {
        record["restored"] = json!(true);
    } else if running(&record) {
        record["state"] = json!("interrupted");
        record["error"] = json!("The hub restarted during the update; check each machine.");
        record["finished_at"] = json!(crate::rollup::now());
        record["current"] = Value::Null;
        persist(&record);
    }
    record
}
fn persist(record: &Value) {
    #[cfg(not(test))]
    if let Err(e) = (|| -> std::result::Result<(), String> {
        use std::os::unix::fs::PermissionsExt;
        let path = std::path::Path::new(RECORD);
        let parent = path.parent().ok_or("record parent")?;
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut file, record.to_string().as_bytes())
            .map_err(|e| e.to_string())?;
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        file.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    })() {
        eprintln!("update progress not saved: {e}");
    }
    #[cfg(test)]
    let _ = record;
}
/// Change the record under the lock, then save it off the async runtime.
async fn update(s: &Shared, change: impl FnOnce(&mut Value)) {
    let record = {
        let mut inbox = s.lock().await;
        change(&mut inbox.update_rollout);
        inbox.update_rollout["updated_at"] = json!(crate::rollup::now());
        inbox.update_rollout.clone()
    };
    let _ = tokio::task::spawn_blocking(move || persist(&record)).await;
}
/// A machine that hangs on the new version restarts after half an hour, into the old one.
const HEALTH_WAIT: std::time::Duration = std::time::Duration::from_mins(40);
/// Some gigabytes over a slow connection.
const DOWNLOAD_WAIT: std::time::Duration = std::time::Duration::from_hours(5);
const APPLY_REPLY: std::time::Duration = std::time::Duration::from_secs(90);
const ACTIVE: [&str; 3] = ["verifying", "downloading", "restarting"];
fn fresh(order: &[String], hub: &str, op: &veg_common::authz::Operation) -> Value {
    let t = crate::rollup::now();
    json!({
        "state":"consuming",
        "target":{"version":op.parameters.get("version"),"image_digest":op.parameters.get("image_digest")},
        "operation_digest":veg_common::identity::hex(&op.digest()),
        "hub":hub, "started_at":t, "updated_at":t, "finished_at":null, "current":null, "failure":null,
        "nodes":order.iter().map(|n| json!({
            "node":n, "phase":"verifying", "since":t, "reason":null,
            "phases":{"verifying":{"started_at":t,"finished_at":null}}
        })).collect::<Vec<_>>(),
    })
}
fn set_phase(r: &mut Value, id: &str, phase: &str, reason: Option<&str>) {
    let t = crate::rollup::now();
    let Some(n) = r["nodes"]
        .as_array_mut()
        .and_then(|nodes| nodes.iter_mut().find(|n| n["node"] == id))
    else {
        return;
    };
    let previous = n["phase"].as_str().unwrap_or_default().to_owned();
    if ACTIVE.contains(&previous.as_str()) && n["phases"][&previous]["finished_at"].is_null() {
        n["phases"][&previous]["finished_at"] = json!(t);
    }
    n["phase"] = json!(phase);
    n["since"] = json!(t);
    if ACTIVE.contains(&phase) {
        n["phases"][phase] = json!({"started_at":t,"finished_at":null});
    }
    if let Some(reason) = reason {
        n["reason"] = json!(reason);
    }
    if matches!(phase, "downloading" | "restarting") {
        r["current"] = json!(id);
    }
}
fn fail(r: &mut Value, id: &str, phase: &str, step: &str, reason: &str) {
    set_phase(r, id, phase, Some(reason));
    r["failure"] = json!({"node":id,"step":step,"reason":reason});
}
/// The real reason a stage or undo stopped lives in the node's update record.
async fn node_reason(s: &Shared, id: &str, fallback: &str) -> String {
    match tokio::time::timeout(
        std::time::Duration::from_secs(15),
        node(s.clone(), id.into(), vec!["update-status".into()]),
    )
    .await
    {
        Ok(Ok(v)) if !last_error(&v.0).is_empty() => stage_reason(last_error(&v.0)).into(),
        _ => fallback.into(),
    }
}
/// Status replies carry the failure as `last_error`; the hub's own local
/// transport may still return an older record shape.
fn last_error(status: &Value) -> &str {
    status["last_error"]
        .as_str()
        .or_else(|| status["error"].as_str())
        .unwrap_or_default()
}
fn stage_reason(message: &str) -> &str {
    match message {
        "update command failed: /usr/bin/bootc" => {
            "Downloading the new system image failed. Check this machine's network and free disk space, then try again."
        }
        other => crate::aggregate::update_reason(other),
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    nodes: Vec<String>,
}
fn same_release(a: &Value, b: &Value) -> bool {
    ["version", "manifest_digest", "image_digest"]
        .iter()
        .all(|key| {
            a[key]
                .as_str()
                .is_some_and(|s| !s.is_empty() && b[key].as_str() == Some(s))
        })
}
#[test]
fn release_identity_supports_nodes_without_created() {
    let old = json!({"version":"v1.0.0", "manifest_digest":"a", "image_digest":"b"});
    let mut new = old.clone();
    new["created"] = json!("2026-11-05T00:00:00Z");
    assert!(same_release(&old, &new));
    for key in ["version", "manifest_digest", "image_digest"] {
        let mut changed = new.clone();
        changed[key] = json!("different");
        assert!(!same_release(&old, &changed));
        changed[key] = Value::Null;
        assert!(!same_release(&old, &changed));
    }
    assert!(!same_release(&Value::Null, &Value::Null));
}
/// Fixed owner-facing text for an advisory preflight blocker.
fn blocker_message(blocker: &Value) -> String {
    let workspace = visible(blocker["workspace"].as_str().unwrap_or("a workspace"));
    match blocker["code"].as_str() {
        Some("workspace_frozen") => format!("workspace {workspace} is frozen; thaw it first"),
        Some("frost") => "this machine is frozen by the safety switch; thaw it first".into(),
        Some("windows_busy") => {
            "a Windows workspace is starting or stopping; try again in a minute".into()
        }
        _ => format!("workspace {workspace} is starting or stopping; try again in a minute"),
    }
}
pub(super) async fn prepare(
    State(s): State<Shared>,
    Json(mut selection): Json<Selection>,
) -> Result<Value> {
    selection.nodes.sort();
    if selection.nodes.is_empty()
        || selection.nodes.len() > 64
        || selection.nodes.windows(2).any(|w| w[0] == w[1])
    {
        return Err(error("select distinct nodes"));
    }
    reconcile_hub(&s).await;
    if running(&s.lock().await.update_rollout) {
        return Err(conflict("an update is already running"));
    }
    let names = nodes(State(s.clone()))
        .await
        .map(|v| v.0)
        .unwrap_or_default();
    let name = |id: &str| {
        names
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["node"] == id))
            .and_then(|row| row["name"].as_str())
            .map_or_else(|| id.to_owned(), visible)
    };
    // Every chosen node must independently resolve the same authenticated manifest.
    let mut checks = tokio::task::JoinSet::new();
    for id in &selection.nodes {
        let (shared, id) = (s.clone(), id.clone());
        checks.spawn(async move {
            let result = node(shared, id.clone(), vec!["update-check".into()]).await;
            (id, result)
        });
    }
    let mut results = Vec::new();
    while let Some(joined) = checks.join_next().await {
        results.push(joined.map_err(error)?);
    }
    results.sort_by(|a, b| a.0.cmp(&b.0));
    let mut target: Option<Value> = None;
    for (id, result) in results {
        let v = result
            .map_err(|(_, message)| conflict(format!("{}: {message}", name(&id))))?
            .0;
        if v["available"] != true || v["target"].is_null() {
            let reason = v["reason"].as_str().unwrap_or("no update available");
            return Err(conflict(format!(
                "{}: {}",
                name(&id),
                crate::aggregate::update_reason(reason)
            )));
        }
        if let Some(blocker) = v["preflight"]["blockers"]
            .as_array()
            .and_then(|b| b.first())
        {
            return Err(conflict(format!(
                "{}: {}",
                name(&id),
                blocker_message(blocker)
            )));
        }
        if target
            .as_ref()
            .is_some_and(|t| !same_release(t, &v["target"]))
        {
            return Err(conflict(
                "selected machines do not agree on the signed release",
            ));
        }
        target = Some(v["target"].clone());
    }
    let pending = node(
        s.clone(),
        local()?,
        vec!["update-prepare".into(), json!(selection.nodes).to_string()],
    )
    .await?;
    enqueue(&mut *s.lock().await, pending.0.clone())?;
    Ok(pending)
}
/// A newer request replaces an unsigned one: an abandoned passkey prompt must
/// never block the next attempt, and its stale signature can no longer apply.
fn enqueue(
    inbox: &mut crate::nodeapi::Inbox,
    pending: Value,
) -> std::result::Result<(), (StatusCode, String)> {
    prune(inbox);
    inbox.requests.retain(|(_, v)| !is_batch(&v["operation"]));
    if inbox.requests.len() >= 128 {
        return Err(error("approval queue full"));
    }
    inbox.requests.push(("batch".into(), pending));
    Ok(())
}
/// Held by the one task that runs a rollout, for its whole life.
static ROLLOUT: std::sync::LazyLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
    std::sync::LazyLock::new(|| std::sync::Arc::new(tokio::sync::Mutex::new(())));
pub(super) async fn approve(s: Shared, a: Approval) -> Result<Value> {
    let guard = ROLLOUT
        .clone()
        .try_lock_owned()
        .map_err(|_| conflict("an update is already running"))?;
    // A request queued just before another rollout began must not overwrite it.
    if running(&s.lock().await.update_rollout) {
        return Err(conflict("an update is already running"));
    }
    let hub = local()?;
    approve_batch(s, a, hub, guard).await
}
async fn approve_batch(
    s: Shared,
    a: Approval,
    hub: String,
    guard: tokio::sync::OwnedMutexGuard<()>,
) -> Result<Value> {
    // A spent or failed assertion must not pin the inbox forever.
    s.lock()
        .await
        .requests
        .retain(|(_, v)| v["operation"] != json!(a.operation));
    let selected: Vec<String> = serde_json::from_str(
        a.operation
            .parameters
            .get("nodes")
            .ok_or_else(|| error("missing selection"))?,
    )
    .map_err(error)?;
    let order = rolling_order(selected, &hub);
    let record = fresh(&order, &hub, &a.operation);
    update(&s, |r| *r = record).await;
    let body = json!({"operation":a.operation,"assertion":a.assertion}).to_string();
    // Verification is parallel and never waits for an image pull. Expiry is checked
    // independently by every node before the staging phase can begin.
    let mut consumers = tokio::task::JoinSet::new();
    for id in &order {
        let (shared, id, body) = (s.clone(), id.clone(), body.clone());
        consumers.spawn(async move {
            let result = node(shared, id.clone(), vec!["update-consume".into(), body]).await;
            (id, result)
        });
    }
    let mut refused = Vec::new();
    let mut consumed = Vec::new();
    while let Some(result) = consumers.join_next().await {
        match result {
            Ok((id, Err((_, e)))) => {
                let reason = crate::aggregate::update_reason(&e).to_owned();
                update(&s, |r| fail(r, &id, "failed", "verifying", &reason)).await;
                refused.push(format!("{id}: {e}"));
            }
            Err(e) => refused.push(e.to_string()),
            Ok((id, Ok(_))) => {
                update(&s, |r| set_phase(r, &id, "waiting", None)).await;
                consumed.push(id);
            }
        }
    }
    if !refused.is_empty() {
        let message = refused.join("; ");
        update(&s, |r| {
            r["state"] = json!("consume_refused");
            r["error"] = json!(message);
        })
        .await;
        consumed.sort_by_key(|id| order.iter().position(|n| n == id));
        let failures = undo_nodes(&s, &consumed).await;
        update(&s, |r| r["finished_at"] = json!(crate::rollup::now())).await;
        return Err(error(format!(
            "update-consume failed: {}; {}",
            refused.join("; "),
            failures.join("; ")
        )));
    }
    update(&s, |r| r["state"] = json!("staging")).await;
    tokio::spawn(async move {
        let _guard = guard;
        let result = rollout(&s, &order, &hub).await;
        update(&s, |r| {
            // A progress poll may already have recorded the hub's own outcome.
            if result.is_ok() && TERMINAL.contains(&r["state"].as_str().unwrap_or_default()) {
                return;
            }
            match result {
                Ok(()) if r["state"] == "restarting_hub" => return,
                Ok(()) => r["state"] = json!("applied"),
                Err(e) => {
                    eprintln!("UPDATE ROLLOUT STOPPED: {e}");
                    r["state"] = json!("failed");
                    r["error"] = json!(e);
                }
            }
            r["current"] = Value::Null;
            r["finished_at"] = json!(crate::rollup::now());
        })
        .await;
    });
    Ok(Json(json!({"state":"staging","approval":"consumed"})))
}
async fn undo_nodes(s: &Shared, nodes: &[String]) -> Vec<String> {
    let mut failures = Vec::new();
    for id in nodes.iter().rev() {
        if let Err((_, e)) = node(s.clone(), id.clone(), vec!["update-undo".into()]).await {
            eprintln!("UPDATE UNDO FAILED on {id}: {e}; health tracking retained");
            failures.push(format!("UNDO FAILED on {id}: {e}"));
            update(s, |r| {
                let reason = "The downloaded version could not be removed. It may start at the next restart.";
                set_phase(r, id, "undo_failed", Some(reason));
                r["undo_failures"] = json!(failures);
            })
            .await;
        } else {
            update(s, |r| set_phase(r, id, "undone", None)).await;
        }
    }
    failures
}
async fn rollout(s: &Shared, order: &[String], hub: &str) -> std::result::Result<(), String> {
    for (index, id) in order.iter().enumerate() {
        update(s, |r| {
            r["state"] = json!("staging");
            set_phase(r, id, "downloading", None);
        })
        .await;
        if let Err(message) = download(s, id).await {
            let reason = node_reason(s, id, crate::aggregate::update_reason(&message)).await;
            // Include the failing node: a transport failure can hide successful staging.
            let error = format!("update-stage failed on {id}: {message}");
            update(s, |r| {
                fail(r, id, "failed", "downloading", &reason);
                r["state"] = json!("undoing");
                r["error"] = json!(error);
            })
            .await;
            let failures = undo_nodes(s, &order[..=index]).await;
            return Err(format!("{error}; {}", failures.join("; ")));
        }
        update(s, |r| set_phase(r, id, "downloaded", None)).await;
    }
    for (index, id) in order.iter().enumerate() {
        // Save the hub's restart before asking for it: the reboot may follow at once.
        let state = if id == hub {
            "restarting_hub"
        } else {
            "applying"
        };
        update(s, |r| {
            r["state"] = json!(state);
            set_phase(r, id, "restarting", None);
        })
        .await;
        // Apply only starts the restart. The reboot can swallow the reply after
        // delivery, so a missing or unknown reply hands over to health polling
        // instead of holding the rollout for the relay's 15-minute timeout.
        let applied = tokio::time::timeout(
            APPLY_REPLY,
            node(s.clone(), id.clone(), vec!["update-apply".into()]),
        )
        .await;
        let result = match applied {
            Ok(Err((status, e))) if status != StatusCode::GATEWAY_TIMEOUT => Err((
                "failed",
                crate::aggregate::update_reason(&e).to_owned(),
                format!("update-apply failed on {id}: {e}"),
            )),
            _ if id == hub => return Ok(()), // Hub is last; local health records its outcome.
            _ => wait_healthy(s, id).await,
        };
        match result {
            Ok(()) => update(s, |r| set_phase(r, id, "healthy", None)).await,
            Err((phase, reason, message)) => {
                // Never undo the node whose apply was attempted: its reboot may be in flight.
                update(s, |r| {
                    fail(r, id, phase, "restarting", &reason);
                    r["state"] = json!("undoing");
                    r["error"] = json!(message);
                })
                .await;
                let failures = undo_nodes(s, &order[index + 1..]).await;
                return Err(format!("{message}; {}", failures.join("; ")));
            }
        }
    }
    Ok(())
}
/// Ask a machine to download the update, and wait for that. The connection to it may come and go,
/// but one that was switched off must not hold up the others all day.
async fn download(s: &Shared, id: &str) -> std::result::Result<(), String> {
    let deadline = tokio::time::Instant::now() + DOWNLOAD_WAIT;
    let mut heard = tokio::time::Instant::now();
    let mut reply = node(s.clone(), id.into(), vec!["update-stage".into()]).await;
    if let Err((StatusCode::SERVICE_UNAVAILABLE, e)) = reply {
        return Err(e);
    }
    loop {
        let mut next = "update-status";
        if reply.is_ok() {
            heard = tokio::time::Instant::now();
        }
        match reply {
            Ok(v) => match v.0["state"].as_str() {
                Some("staged") => return Ok(()),
                // The request itself was lost.
                Some("approved") if v.0["pending_health"] != true => next = "update-stage",
                Some("approved") => {}
                _ if last_error(&v.0).is_empty() => {
                    return Err("The download was interrupted. Try again.".into());
                }
                _ => return Err(last_error(&v.0).into()),
            },
            Err((StatusCode::GATEWAY_TIMEOUT | StatusCode::SERVICE_UNAVAILABLE, _)) => {
                if heard.elapsed() >= HEALTH_WAIT {
                    return Err("This machine stopped answering during the download.".into());
                }
            }
            Err((_, e)) => return Err(e),
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("The download took longer than five hours.".into());
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        reply = node(s.clone(), id.into(), vec![next.into()]).await;
    }
}
/// Ok, or the node's final phase, an owner-facing reason and the log message.
async fn wait_healthy(
    s: &Shared,
    id: &str,
) -> std::result::Result<(), (&'static str, String, String)> {
    let started = tokio::time::Instant::now();
    let deadline = started + HEALTH_WAIT;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        // A reboot can lose a status response after delivery. Give each read
        // its own deadline so it cannot consume the entire rollout window.
        let attempt =
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(15));
        let status = tokio::time::timeout_at(
            attempt,
            node(s.clone(), id.into(), vec!["update-status".into()]),
        )
        .await;
        if let Ok(Err((StatusCode::NOT_FOUND, _))) = status {
            return Err((
                "failed",
                "This machine was removed from the fleet.".into(),
                format!("{id}: removed during the update"),
            ));
        }
        if let Ok(Ok(v)) = status {
            // Still staged well after the apply window: the restart never reached it.
            if v.0["state"] == "staged" && started.elapsed() > std::time::Duration::from_secs(60) {
                let log = format!("{id}: restart not started");
                return Err(("failed", NOT_STARTED.into(), log));
            }
            match continue_rollout(&v.0) {
                Ok(true) => return Ok(()),
                Err(e) => {
                    let state = v.0["state"].as_str().unwrap_or("unknown");
                    let detail = Some(last_error(&v.0))
                        .filter(|e| !e.is_empty())
                        .unwrap_or(state);
                    let (phase, reason) = if matches!(state, "rolled_back" | "rollback_requested") {
                        ("rolled_back", ROLLED_BACK.to_owned())
                    } else {
                        ("failed", stage_reason(detail).to_owned())
                    };
                    let log = format!("{id}: {e}: {state}: {}", stage_reason(detail));
                    return Err((phase, reason, log));
                }
                Ok(false) => {}
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err((
                "failed",
                "This machine did not come back within 40 minutes. Check that it is powered on and connected.".into(),
                format!("health wait timed out on {id}"),
            ));
        }
    }
}
pub(super) fn is_batch(op: &Value) -> bool {
    op["kind"] == "os-update" && op["node"] == "batch" && op["target"] == "fleet"
}
pub(super) fn prune(inbox: &mut crate::nodeapi::Inbox) {
    let now = crate::rollup::now();
    inbox.requests.retain(|(_, v)| {
        v["operation"]["kind"] != "os-update"
            || v["operation"]["expires"].as_i64().is_some_and(|e| e > now)
    });
}
fn continue_rollout(status: &Value) -> std::result::Result<bool, String> {
    match status["state"].as_str() {
        Some("healthy") => Ok(true),
        Some("failed" | "rolled_back" | "rollback_requested") => Err("rollout stopped".into()),
        _ => Ok(false),
    }
}
fn rolling_order(mut nodes: Vec<String>, hub: &str) -> Vec<String> {
    nodes.sort_by_key(|n| (n == hub, n.clone()));
    nodes
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackageSelection {
    node: String,
    #[serde(default)]
    workspace: Option<String>,
    #[serde(default)]
    force: bool,
}
pub(super) async fn packages(
    State(s): State<Shared>,
    Json(v): Json<PackageSelection>,
) -> Result<Value> {
    let args = match v.workspace {
        Some(workspace) => vec!["update-packages".into(), workspace, v.force.to_string()],
        None => vec!["update-packages-all".into(), v.force.to_string()],
    };
    node(s, v.node, args).await
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn lost_health_reply_during_reboot_does_not_hold_the_rollout() {
        let inbox: Shared = std::sync::Arc::default();
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert("a".into(), crate::rollup::now());
        let state = inbox.clone();
        let task = tokio::spawn(async move { wait_healthy(&state, "a").await });
        let mut attempts = 0;
        for _ in 0..40 {
            tokio::time::advance(std::time::Duration::from_secs(1)).await;
            let mut state = inbox.lock().await;
            let cmd = crate::aggregate::exchange(&mut state, "a", &Value::Null);
            if cmd.is_null() {
                continue;
            }
            assert_eq!(cmd["args"], json!(["update-status"]));
            attempts += 1;
            if attempts == 2 {
                crate::aggregate::exchange(
                    &mut state,
                    "a",
                    &json!({
                        "id":cmd["id"], "result":{"state":"healthy"}
                    }),
                );
                break;
            }
            // The node reboots after receiving the first poll, before replying.
        }
        assert_eq!(attempts, 2);
        assert!(task.await.unwrap().is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn removed_machine_ends_the_wait_at_once() {
        let started = tokio::time::Instant::now();
        let (phase, reason, _) = wait_healthy(&Shared::default(), "a").await.unwrap_err();
        assert_eq!(phase, "failed");
        assert!(reason.contains("removed"), "{reason}");
        assert!(started.elapsed() < std::time::Duration::from_secs(60));
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_switched_off_during_its_download_does_not_block_the_others_for_hours() {
        let shared = Shared::default();
        let seen = crate::rollup::now();
        shared.lock().await.relay.seen.insert("a".into(), seen);
        let started = tokio::time::Instant::now();
        let error = download(&shared, "a").await.unwrap_err();
        assert!(error.contains("stopped answering"), "{error}");
        assert_eq!(crate::aggregate::update_reason(&error), error);
        assert!(started.elapsed() < std::time::Duration::from_hours(1));
    }

    async fn orchestration(
        failure: Option<(&str, &str)>,
        undo_fails: bool,
    ) -> (
        Vec<(String, String)>,
        std::result::Result<Value, String>,
        Value,
    ) {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        let op: veg_common::authz::Operation = serde_json::from_value(json!({
            "kind":"os-update", "node":"batch", "target":"fleet", "id":vec![0;32],
            "expires":crate::rollup::now()+900, "parameters":{"nodes":"[\"a\",\"b\",\"hub\"]","version":"v1"}
        }))
        .unwrap();
        {
            let mut i = inbox.lock().await;
            i.update_rollout = json!({"state":"applied","error":"previous rollout","undo_failures":["old failure"]});
            i.requests.push(("batch".into(), json!({"operation":op})));
            for id in ["a", "b", "hub"] {
                i.relay.seen.insert(id.into(), crate::rollup::now());
            }
        }
        let mutex = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let guard = mutex.clone().lock_owned().await;
        let shared = inbox.clone();
        let request = tokio::spawn(async move {
            approve_batch(
                shared,
                Approval {
                    operation: op,
                    assertion: Value::Null,
                },
                "hub".into(),
                guard,
            )
            .await
        });
        let mut calls = Vec::new();
        let mut downloading = std::collections::BTreeSet::new();
        for _ in 0..40000 {
            for id in ["a", "b", "hub"] {
                let cmd = crate::aggregate::exchange(&mut *inbox.lock().await, id, &Value::Null);
                if cmd.is_null() {
                    continue;
                }
                let action = cmd["args"][0].as_str().unwrap();
                calls.push((id.to_owned(), action.to_owned()));
                if action == "update-apply" && failure == Some((id, "lost-apply-reply")) {
                    continue; // The machine rebooted before replying.
                }
                if action == "update-stage" {
                    tokio::task::yield_now().await;
                    assert!(
                        request.is_finished(),
                        "HTTP approval must return before staging finishes"
                    );
                }
                let result = if action == "update-status"
                    && !downloading.contains(id)
                    && failure.is_some_and(|(n, f)| n == id && f != "lost-apply-reply")
                {
                    json!({"state":failure.unwrap().1})
                } else if failure == Some((id, action)) || (undo_fails && action == "update-undo") {
                    json!({"error":"refused (approval expired or command failed)"})
                } else if action == "update-stage" {
                    // Longer than one reply can wait; the outcome shows in the status.
                    downloading.insert(id);
                    json!({"state":"approved","pending_health":true})
                } else if action == "update-status" && downloading.remove(id) {
                    json!({"state":"staged","pending_health":true})
                } else {
                    json!({"state":"healthy"})
                };
                crate::aggregate::exchange(
                    &mut *inbox.lock().await,
                    id,
                    &json!({"id":cmd["id"],"result":result}),
                );
            }
            tokio::task::yield_now().await;
            if request.is_finished() && mutex.try_lock().is_ok() {
                break;
            }
            tokio::time::advance(std::time::Duration::from_millis(100)).await;
        }
        assert!(mutex.try_lock().is_ok(), "rollout did not finish");
        assert!(inbox.lock().await.requests.is_empty());
        let result = request.await.unwrap().map(|v| v.0).map_err(|(_, e)| e);
        let progress = inbox.lock().await.update_rollout.clone();
        (calls, result, progress)
    }
    fn phase<'a>(progress: &'a Value, node: &str) -> &'a str {
        progress["nodes"]
            .as_array()
            .and_then(|nodes| nodes.iter().find(|n| n["node"] == node))
            .and_then(|n| n["phase"].as_str())
            .unwrap_or("missing")
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_consume_then_stage_and_apply_failure_stops() {
        let (calls, result, progress) = orchestration(Some(("a", "update-apply")), false).await;
        assert_eq!(result.unwrap()["state"], "staging");
        assert_eq!(progress["target"]["version"], "v1");
        assert_eq!(progress["hub"], "hub");
        assert_eq!(
            progress["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n["node"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["a", "b", "hub"]
        );
        assert_eq!(phase(&progress, "a"), "failed");
        assert_eq!(phase(&progress, "b"), "undone");
        assert_eq!(phase(&progress, "hub"), "undone");
        assert_eq!(
            progress["failure"]["reason"],
            "Update stopped on this machine; check it before retrying."
        );
        assert!(
            progress["error"]
                .as_str()
                .unwrap()
                .contains("update-apply failed")
        );
        let mut calls: Vec<_> = calls
            .into_iter()
            .filter(|(_, a)| a != "update-status")
            .collect();
        calls[..3].sort();
        assert_eq!(
            calls,
            [
                ("a", "update-consume"),
                ("b", "update-consume"),
                ("hub", "update-consume"),
                ("a", "update-stage"),
                ("b", "update-stage"),
                ("hub", "update-stage"),
                ("a", "update-apply"),
                ("hub", "update-undo"),
                ("b", "update-undo")
            ]
            .map(|(n, a)| (n.into(), a.into()))
        );
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_expiry_mid_batch_and_node_refusal_never_stage() {
        for id in ["b", "hub"] {
            let (calls, result, progress) =
                orchestration(Some((id, "update-consume")), false).await;
            assert_eq!(progress["state"], "consume_refused");
            assert!(progress["error"].as_str().unwrap().contains(id));
            assert!(progress.get("undo_failures").is_none());
            assert_eq!(progress["failure"]["node"], id);
            assert_eq!(progress["failure"]["step"], "verifying");
            assert_eq!(phase(&progress, id), "failed");
            assert!(result.is_err());
            assert!(
                calls
                    .iter()
                    .all(|(_, a)| a == "update-consume" || a == "update-undo")
            );
            assert_eq!(calls.iter().filter(|(_, a)| a == "update-undo").count(), 2);
            assert!(!calls.iter().any(|(n, a)| n == id && a == "update-undo"));
        }
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_consume_refusal_records_fresh_undo_failures() {
        let (_, result, progress) = orchestration(Some(("b", "update-consume")), true).await;
        assert!(result.is_err());
        assert_eq!(progress["state"], "consume_refused");
        let failures = progress["undo_failures"].as_array().unwrap();
        assert_eq!(failures.len(), 2);
        assert!(
            failures
                .iter()
                .all(|f| f.as_str().unwrap().starts_with("UNDO FAILED"))
        );
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_partial_stage_failure_undoes_and_records_undo_failure() {
        for undo_fails in [false, true] {
            let (calls, result, progress) =
                orchestration(Some(("b", "update-stage")), undo_fails).await;
            // Reason reads are not lifecycle steps.
            let calls: Vec<_> = calls
                .into_iter()
                .filter(|(_, a)| a != "update-status")
                .collect();
            result.unwrap();
            assert_eq!(progress["failure"]["node"], "b");
            assert_eq!(progress["failure"]["step"], "downloading");
            assert_eq!(
                phase(&progress, "b"),
                if undo_fails { "undo_failed" } else { "undone" }
            );
            assert_eq!(
                phase(&progress, "a"),
                if undo_fails { "undo_failed" } else { "undone" }
            );
            assert_eq!(phase(&progress, "hub"), "waiting");
            assert!(progress["finished_at"].is_i64());
            let e = progress["error"].as_str().unwrap();
            assert_eq!(e.contains("UNDO FAILED"), undo_fails);
            assert_eq!(
                &calls[calls.len() - 2..],
                [
                    ("b".into(), "update-undo".into()),
                    ("a".into(), "update-undo".into())
                ]
            );
            assert!(
                !calls
                    .iter()
                    .any(|(n, a)| a == "update-apply" || (n == "hub" && a == "update-stage"))
            );
        }
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_status_failure_and_timeout_undo_remaining_nodes() {
        for state in ["failed", "rolled_back", "rollback_requested", "restarting"] {
            for undo_fails in [false, true] {
                let (calls, result, progress) = orchestration(Some(("a", state)), undo_fails).await;
                let calls: Vec<_> = calls
                    .into_iter()
                    .filter(|(_, a)| a != "update-status")
                    .collect();
                result.unwrap();
                assert_eq!(progress["state"], "failed");
                assert_eq!(progress["failure"]["node"], "a");
                assert_eq!(progress["failure"]["step"], "restarting");
                assert_eq!(
                    phase(&progress, "a"),
                    if matches!(state, "rolled_back" | "rollback_requested") {
                        "rolled_back"
                    } else {
                        "failed"
                    }
                );
                assert!(progress["nodes"][0]["phases"]["downloading"]["finished_at"].is_i64());
                let message = progress["error"].as_str().unwrap();
                assert_eq!(message.contains("timed out"), state == "restarting");
                assert_eq!(message.contains("UNDO FAILED"), undo_fails);
                assert_eq!(
                    &calls[calls.len() - 2..],
                    [
                        ("hub".into(), "update-undo".into()),
                        ("b".into(), "update-undo".into())
                    ]
                );
                assert!(!calls.iter().any(|(n, a)| n != "a" && a == "update-apply"));
            }
        }
    }
    #[tokio::test]
    async fn fleet_update_prepare_refuses_unavailable_node() {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert("a".into(), crate::rollup::now());
        let shared = inbox.clone();
        let request = tokio::spawn(async move {
            prepare(
                State(shared),
                Json(Selection {
                    nodes: vec!["a".into()],
                }),
            )
            .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let command = crate::aggregate::exchange(&mut *inbox.lock().await, "a", &Value::Null);
                if !command.is_null() {
                    assert_eq!(command["args"], json!(["update-check"]));
                    crate::aggregate::exchange(&mut *inbox.lock().await, "a",
                        &json!({"id":command["id"],"result":{"available":false,"target":{"version":"v1"}}}));
                    break;
                }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert!(request.await.unwrap().is_err());
        assert!(inbox.lock().await.requests.is_empty());
    }
    #[test]
    fn fleet_update_new_request_replaces_an_unsigned_batch_only() {
        let mut inbox = crate::nodeapi::Inbox::default();
        let batch = |n: i64| json!({"operation":{"kind":"os-update","node":"batch","target":"fleet","expires":i64::MAX,"n":n}});
        inbox.requests.push(("batch".into(), batch(1)));
        inbox
            .requests
            .push(("a".into(), json!({"operation":{"kind":"thaw","node":"a"}})));
        enqueue(&mut inbox, batch(2)).unwrap();
        assert_eq!(inbox.requests.len(), 2);
        assert_eq!(inbox.requests[0].1["operation"]["kind"], "thaw");
        assert_eq!(inbox.requests[1].1["operation"]["n"], 2);
    }
    #[test]
    fn fleet_update_inbox_expiry_and_node_requests_are_not_batches() {
        let mut inbox = crate::nodeapi::Inbox::default();
        for (node, target, expires) in [
            ("batch", "fleet", 0),
            ("a", "fleet", i64::MAX),
            ("batch", "a", i64::MAX),
        ] {
            inbox.requests.push((node.into(), json!({"operation":{"kind":"os-update","node":node,"target":target,"expires":expires}})));
        }
        prune(&mut inbox);
        assert_eq!(inbox.requests.len(), 2);
        assert!(
            inbox
                .requests
                .iter()
                .all(|(_, v)| !is_batch(&v["operation"]))
        );
        assert!(is_batch(
            &json!({"kind":"os-update","node":"batch","target":"fleet"})
        ));
        assert!(!is_batch(
            &json!({"kind":"thaw","node":"batch","target":"fleet"})
        ));
    }
    #[tokio::test]
    async fn fleet_update_inprocess_plan_uses_verified_fake_release_and_node_bound_transport() {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        inbox.lock().await.update_rollout =
            json!({"state":"failed","error":"UNDO FAILED on node-b"});
        for id in ["node-a", "node-b"] {
            inbox
                .lock()
                .await
                .relay
                .seen
                .insert(id.into(), crate::rollup::now());
        }
        let keys: Vec<veg_common::release::ReleaseKey> =
            serde_json::from_str(include_str!("../../../../fixtures/releases/keys.json")).unwrap();
        let target = veg_common::updates::Target::verified(
            &keys,
            include_bytes!("../../../../fixtures/releases/good.json"),
            include_str!("../../../../fixtures/releases/good.sig"),
        )
        .unwrap();
        let shared = inbox.clone();
        let request = tokio::spawn(async move { plan(State(shared)).await.unwrap().0 });
        for id in ["node-a", "node-b"] {
            let command = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    let command =
                        crate::aggregate::exchange(&mut *inbox.lock().await, id, &Value::Null);
                    if !command.is_null() {
                        break command;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert_eq!(command["args"], json!(["update-check"]));
            let response = json!({"id":command["id"],"result":{"available":true,"target":target,"progress":{"state":"available"}}});
            crate::aggregate::exchange(&mut *inbox.lock().await, id, &response);
        }
        let result = request.await.unwrap();
        assert_eq!(result.as_array().unwrap().len(), 2);
        assert_eq!(result[0]["result"]["target"]["image"], target.image);
        assert_eq!(
            result[0]["result"]["rollout"]["error"],
            "UNDO FAILED on node-b"
        );
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_success_leaves_the_hub_restarting_last() {
        let (calls, result, progress) = orchestration(None, false).await;
        assert_eq!(result.unwrap()["state"], "staging");
        assert_eq!(progress["state"], "restarting_hub");
        assert_eq!(progress["current"], "hub");
        assert_eq!(phase(&progress, "a"), "healthy");
        assert_eq!(phase(&progress, "b"), "healthy");
        assert_eq!(phase(&progress, "hub"), "restarting");
        assert!(progress["failure"].is_null());
        assert!(progress["finished_at"].is_null());
        assert_eq!(
            calls.last().unwrap(),
            &("hub".into(), "update-apply".into())
        );
    }
    #[tokio::test]
    async fn fleet_update_hub_restart_reconciles_a_refused_apply() {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        {
            let mut i = inbox.lock().await;
            i.update_rollout = json!({"state":"restarting_hub","hub":"hub","current":"hub",
                "nodes":[{"node":"hub","phase":"restarting","since":1,"phases":{"restarting":{"started_at":1,"finished_at":null}}}]});
            i.relay.seen.insert("hub".into(), crate::rollup::now());
        }
        let shared = inbox.clone();
        let request = tokio::spawn(async move { progress(State(shared)).await.unwrap().0 });
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let command = crate::aggregate::exchange(&mut *inbox.lock().await, "hub", &Value::Null);
                if !command.is_null() {
                    assert_eq!(command["args"], json!(["update-status"]));
                    crate::aggregate::exchange(&mut *inbox.lock().await, "hub",
                        &json!({"id":command["id"],"result":{"state":"failed","last_error":"workspace is frozen; thaw it first"}}));
                    break;
                }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        let progress = request.await.unwrap();
        assert_eq!(progress["rollout"]["state"], "failed");
        assert_eq!(phase(&progress["rollout"], "hub"), "failed");
        assert_eq!(
            progress["rollout"]["failure"]["reason"],
            "workspace is frozen; thaw it first"
        );
        assert!(progress["rollout"]["current"].is_null());
        assert!(progress["rollout"]["nodes"][0]["phases"]["restarting"]["finished_at"].is_i64());
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_lost_apply_reply_hands_over_to_health_polling() {
        let (calls, result, progress) = orchestration(Some(("a", "lost-apply-reply")), false).await;
        assert_eq!(result.unwrap()["state"], "staging");
        assert_eq!(progress["state"], "restarting_hub");
        assert_eq!(phase(&progress, "a"), "healthy");
        let apply = calls
            .iter()
            .position(|c| *c == ("a".into(), "update-apply".into()))
            .unwrap();
        assert_eq!(calls[apply + 1], ("a".into(), "update-status".into()));
        assert!(!calls.iter().any(|(_, a)| a == "update-undo"));
    }
    async fn reconcile_with(status: Value, since: i64) -> Value {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        {
            let mut i = inbox.lock().await;
            i.update_rollout = json!({"state":"restarting_hub","hub":"hub","current":"hub",
                "nodes":[{"node":"hub","phase":"restarting","since":since}]});
            i.relay.seen.insert("hub".into(), crate::rollup::now());
        }
        let shared = inbox.clone();
        let request = tokio::spawn(async move { progress(State(shared)).await.unwrap().0 });
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let command =
                    crate::aggregate::exchange(&mut *inbox.lock().await, "hub", &Value::Null);
                if !command.is_null() {
                    crate::aggregate::exchange(
                        &mut *inbox.lock().await,
                        "hub",
                        &json!({"id":command["id"],"result":status}),
                    );
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        request.await.unwrap()["rollout"].clone()
    }
    #[tokio::test]
    async fn fleet_update_hub_restart_never_stays_open_forever() {
        let now = crate::rollup::now();
        // Still restarting, recently: keep waiting.
        let record = reconcile_with(json!({"state":"restarting"}), now).await;
        assert_eq!(record["state"], "restarting_hub");
        // A rollback reboot is still in flight.
        let record = reconcile_with(json!({"state":"rollback_requested"}), now).await;
        assert_eq!(record["state"], "restarting_hub");
        // Healthy after the reboot.
        let record = reconcile_with(json!({"state":"healthy"}), now).await;
        assert_eq!(record["state"], "applied");
        assert_eq!(phase(&record, "hub"), "healthy");
        // The restart was never started and no rollout task remains.
        let record = reconcile_with(json!({"state":"staged"}), now).await;
        assert_eq!(record["state"], "failed");
        assert_eq!(record["failure"]["reason"], NOT_STARTED);
        // Restarting for longer than the limit.
        let record =
            reconcile_with(json!({"state":"restarting"}), now - HUB_RESTART_LIMIT - 1).await;
        assert_eq!(record["state"], "failed");
        assert_eq!(phase(&record, "hub"), "failed");
        // An unreadable status (the reply is a refusal) still meets the deadline.
        let late = now - HUB_RESTART_LIMIT - 1;
        let record = reconcile_with(json!({"error":"no transport"}), late).await;
        assert_eq!(record["state"], "failed");
        let record = reconcile_with(json!({"error":"no transport"}), now).await;
        assert_eq!(record["state"], "restarting_hub");
        // A running rollout task may still send the restart: staged is not final.
        let guard = ROLLOUT.clone().try_lock_owned().unwrap();
        let record = reconcile_with(json!({"state":"staged"}), now).await;
        assert_eq!(record["state"], "restarting_hub");
        drop(guard);
    }
    #[test]
    fn fleet_update_restored_record_marks_interrupted_or_waits_for_hub() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-rollout.json");
        assert!(load_from(&path).is_null());
        std::fs::write(&path, json!({"state":"staging","current":"a"}).to_string()).unwrap();
        let record = load_from(&path);
        assert_eq!(record["state"], "interrupted");
        assert!(record["current"].is_null());
        assert!(record["finished_at"].is_i64());
        std::fs::write(
            &path,
            json!({"state":"restarting_hub","hub":"hub"}).to_string(),
        )
        .unwrap();
        let record = load_from(&path);
        assert_eq!(record["state"], "restarting_hub");
        assert_eq!(record["restored"], true);
        std::fs::write(&path, json!({"state":"applied"}).to_string()).unwrap();
        assert_eq!(load_from(&path)["state"], "applied");
        std::fs::write(&path, "not json").unwrap();
        assert!(load_from(&path).is_null());
    }
    #[tokio::test]
    async fn fleet_update_prepare_refuses_running_rollout_and_preflight_blockers() {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        inbox.lock().await.update_rollout = json!({"state":"applying"});
        let selection = || {
            Json(Selection {
                nodes: vec!["a".into()],
            })
        };
        let refused = prepare(State(inbox.clone()), selection())
            .await
            .unwrap_err();
        assert_eq!(
            refused,
            (StatusCode::CONFLICT, "an update is already running".into())
        );
        let progress = progress(State(inbox.clone())).await.unwrap().0;
        assert_eq!(progress["rollout"]["state"], "applying");
        assert_eq!(progress["pending"], false);
        assert!(progress["now"].is_i64());
        {
            let mut i = inbox.lock().await;
            i.update_rollout = json!({"state":"applied"});
            i.relay.seen.insert("a".into(), crate::rollup::now());
        }
        let shared = inbox.clone();
        let request = tokio::spawn(async move { prepare(State(shared), selection()).await });
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let command = crate::aggregate::exchange(&mut *inbox.lock().await, "a", &Value::Null);
                if !command.is_null() {
                    crate::aggregate::exchange(&mut *inbox.lock().await, "a",
                        &json!({"id":command["id"],"result":{"available":true,"target":{"version":"v1","manifest_digest":"m","image_digest":"i"},
                            "preflight":{"blockers":[{"code":"workspace_frozen","workspace":"demo"}],"will_stop":[]}}}));
                    break;
                }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert_eq!(
            request.await.unwrap().unwrap_err(),
            (
                StatusCode::CONFLICT,
                "a: workspace demo is frozen; thaw it first".into()
            )
        );
        assert!(inbox.lock().await.requests.is_empty());
    }
    #[test]
    fn fleet_update_rollback_stops_rollout() {
        assert!(continue_rollout(&json!({"state":"rolled_back"})).is_err());
        assert!(continue_rollout(&json!({"state":"failed"})).is_err());
        assert!(!continue_rollout(&json!({"state":"restarting"})).unwrap());
        assert!(continue_rollout(&json!({"state":"healthy"})).unwrap());
    }
    #[test]
    fn fleet_update_hub_is_last() {
        assert_eq!(
            rolling_order(vec!["hub".into(), "b".into(), "a".into()], "hub"),
            ["a", "b", "hub"]
        );
        assert!(matches!(
            super::super::classify("POST", "/owner/updates"),
            crate::authz::Route::PrepareOperation
        ));
    }
}
