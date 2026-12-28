//! Loopback owner plane; sessions transport assertions, never authorize nodes.
use crate::{
    authz::{self, Listener, Principal, Route},
    nodeapi::Inbox,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::Arc;
use tokio::sync::Mutex;

mod lifecycle;
pub(crate) mod machines;
mod passkey;
pub(crate) mod updates;

pub const ROUTES: &[(&str, &str)] = &[
    ("get", "/owner/models"),
    ("get", "/owner/workspace-ssh-key"),
    ("post", "/owner/models/remove"),
    ("post", "/owner/models/routing"),
    ("post", "/owner/nodes/{node}/model-key"),
    ("get", "/owner/instructions"),
    ("get", "/owner/nodes/{node}/workspaces/{name}/skills"),
    ("post", "/owner/instructions"),
    ("get", "/owner/nodes/{node}/workspaces/{name}/t3-login"),
    ("post", "/owner/nodes/{node}/workspaces/{name}/t3-login"),
    (
        "post",
        "/owner/nodes/{node}/workspaces/{name}/t3-login/cancel",
    ),
    ("get", "/owner/nodes/{node}/model-login"),
    ("post", "/owner/nodes/{node}/model-login"),
    ("post", "/owner/nodes/{node}/model-login/cancel"),
    ("post", "/owner/nodes/{node}/model-login/callback"),
    ("post", "/owner/nodes/{node}/model-route"),
    ("get", "/owner/status"),
    ("get", "/owner/nodes/{node}/start-work"),
    ("post", "/owner/nodes/{node}/t3-connect"),
    ("get", "/owner/nodes/{node}/workspaces/{name}/network"),
    (
        "get",
        "/owner/nodes/{node}/workspaces/{name}/windows-initial-password",
    ),
    ("post", "/owner/nodes/{node}/workspaces/{name}/network"),
    ("post", "/owner/nodes/{node}/workspace-delete"),
    ("post", "/owner/nodes/{node}/workspaces"),
    ("post", "/owner/nodes/{node}/workspaces/{name}/shell"),
    ("get", "/owner/nodes/{node}/workspaces/{name}/desktop"),
    ("post", "/owner/nodes/{node}/workspaces/{name}/desktop"),
    ("post", "/owner/nodes/{node}/workspaces/{name}/start"),
    ("post", "/owner/nodes/{node}/workspaces/{name}/stop"),
    ("get", "/owner/nodes/{node}/workspaces/{name}/snapshots"),
    ("post", "/owner/nodes/{node}/workspaces/{name}/checkpoint"),
    ("post", "/owner/nodes/{node}/workspaces/{name}/restore"),
    ("post", "/owner/passkey"),
    ("get", "/owner/updates"),
    ("get", "/owner/updates/progress"),
    ("post", "/owner/updates"),
    ("post", "/owner/updates/packages"),
    ("get", "/owner/nodes"),
    ("get", "/owner/ledgers"),
    ("get", "/owner/metrics"),
    ("get", "/owner/nodes/{node}/metrics"),
    ("get", "/owner/nodes/{node}/workspaces/{workspace}/metrics"),
    ("get", "/owner/approvals"),
    ("post", "/owner/approvals"),
    ("post", "/owner/approvals/dismiss"),
    ("get", "/owner/tasks"),
    ("get", "/owner/nodes/{node}/paused-tasks"),
    ("get", "/owner/completions"),
    ("post", "/owner/nodes/{node}/panic"),
    ("post", "/owner/panic"),
    ("post", "/owner/nodes/{node}/thaw"),
    ("post", "/owner/nodes/{node}/remove"),
    ("post", "/owner/nodes/{node}/return"),
    ("post", "/owner/nodes/{node}/tasks/{task}/clear-pause"),
    ("get", "/owner/openapi.json"),
];
pub(crate) type Shared = Arc<Mutex<Inbox>>;
type Result<T> = std::result::Result<Json<T>, (StatusCode, String)>;
/// Local node commands, panic included, keep their full budget. The fleet panic response is
/// bounded by its own short wait; the unit keeps running so `panic_node` can wait out the
/// 60 s workspace lock and then freeze or force-stop every VM.
const NODE_COMMAND_RUNTIME_SECS: u64 = 900;
#[allow(clippy::needless_pass_by_value)] // map_err consumes errors.
fn error(e: impl ToString) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e.to_string())
}
pub fn router(inbox: Shared) -> Router {
    routes(inbox)
}
fn routes(inbox: Shared) -> Router {
    let mut router = Router::new();
    // ROUTES is also the router's source of truth: undocumented routes cannot be mounted.
    for (method, path) in ROUTES {
        let handler = match (*method, *path) {
            ("get", "/owner/models") => get(models),
            ("get", "/owner/workspace-ssh-key") => get(crate::workspace_ssh::public),
            ("post", "/owner/models/remove") => post(models_remove),
            ("post", "/owner/models/routing") => post(model_routing),
            ("post", "/owner/nodes/{node}/model-key") => post(model_key),
            ("get", "/owner/instructions") => get(crate::instructions::read),
            ("get", "/owner/nodes/{node}/workspaces/{name}/skills") => get(workspace_skills),
            ("get", "/owner/nodes/{node}/workspaces/{name}/windows-initial-password") => {
                get(windows_initial_password)
            }
            ("post", "/owner/instructions") => {
                post(crate::instructions::edit).layer(DefaultBodyLimit::max(1024 * 1024))
            }
            ("get", "/owner/nodes/{node}/workspaces/{name}/t3-login") => get(t3_login_poll),
            ("post", "/owner/nodes/{node}/workspaces/{name}/t3-login") => post(t3_login_start),
            ("post", "/owner/nodes/{node}/workspaces/{name}/t3-login/cancel") => {
                post(t3_login_cancel)
            }
            ("get", "/owner/nodes/{node}/model-login") => get(model_login_poll),
            ("post", "/owner/nodes/{node}/model-login") => post(model_login_start),
            ("post", "/owner/nodes/{node}/model-login/cancel") => post(model_login_cancel),
            ("post", "/owner/nodes/{node}/model-login/callback") => post(model_login_callback),
            ("post", "/owner/nodes/{node}/model-route") => post(model_route),
            ("get", "/owner/nodes/{node}/start-work") => get(start_work),
            ("post", "/owner/nodes/{node}/t3-connect") => post(t3_connect),
            ("get", "/owner/nodes/{node}/workspaces/{name}/network") => get(workspace_network_show),
            ("post", "/owner/nodes/{node}/workspaces/{name}/network") => {
                post(workspace_network_set)
            }
            ("post", "/owner/nodes/{node}/workspace-delete") => post(delete_workspace),
            ("post", "/owner/nodes/{node}/workspaces") => post(create_workspace),
            ("post", "/owner/nodes/{node}/workspaces/{name}/shell") => post(crate::shell::owner),
            ("get", "/owner/nodes/{node}/workspaces/{name}/desktop") => {
                get(crate::desktop::connect)
            }
            ("post", "/owner/nodes/{node}/workspaces/{name}/desktop") => post(crate::desktop::open),
            ("post", "/owner/nodes/{node}/workspaces/{name}/start") => post(start_workspace),
            ("post", "/owner/nodes/{node}/workspaces/{name}/stop") => post(stop_workspace),
            ("get", "/owner/nodes/{node}/workspaces/{name}/snapshots") => get(workspace_snapshots),
            ("post", "/owner/nodes/{node}/workspaces/{name}/checkpoint") => {
                post(workspace_checkpoint)
            }
            ("post", "/owner/nodes/{node}/workspaces/{name}/restore") => post(workspace_restore),
            ("post", "/owner/passkey") => post(passkey::action),
            ("get", "/owner/updates") => get(updates::plan),
            ("get", "/owner/updates/progress") => get(updates::progress),
            ("post", "/owner/updates") => post(updates::prepare),
            ("post", "/owner/updates/packages") => post(updates::packages),
            ("get", "/owner/status") => get(|| async { Json(json!({"status":"ok"})) }),
            ("get", "/owner/nodes") => get(nodes),
            ("get", "/owner/ledgers") => get(ledgers),
            ("get", "/owner/metrics") => get(metric_nodes),
            ("get", "/owner/nodes/{node}/metrics") => get(node_metrics),
            ("get", "/owner/nodes/{node}/workspaces/{workspace}/metrics") => get(workspace_metrics),
            ("get", "/owner/approvals") => get(approvals),
            ("post", "/owner/approvals") => post(approve),
            ("post", "/owner/approvals/dismiss") => post(dismiss_approval),
            ("get", "/owner/tasks") => get(tasks),
            ("get", "/owner/nodes/{node}/paused-tasks") => get(paused_tasks),
            ("get", "/owner/completions") => get(completions),
            ("post", "/owner/nodes/{node}/panic") => post(panic_node),
            ("post", "/owner/panic") => post(panic_fleet),
            ("post", "/owner/nodes/{node}/thaw") => post(thaw),
            ("post", "/owner/nodes/{node}/remove") => post(machines::prepare_remove),
            ("post", "/owner/nodes/{node}/return") => post(machines::prepare_return),
            ("post", "/owner/nodes/{node}/tasks/{task}/clear-pause") => post(clear_pause),
            ("get", "/owner/openapi.json") => get(|| async { Json(crate::openapi::spec()) }),
            _ => unreachable!("route without a handler"),
        };
        router = router.route(path, handler);
    }
    router
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(
            |request: Request, next: Next| async move {
                use axum::response::IntoResponse;
                let route = request
                    .extensions()
                    .get::<axum::extract::MatchedPath>()
                    .map_or(Route::Unknown, |p| {
                        classify(request.method().as_str(), p.as_str())
                    });
                if !authz::permitted(Listener::Owner, &Principal::Owner, route) {
                    return StatusCode::FORBIDDEN.into_response();
                }
                let mut response = next.run(request).await;
                response.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
        .with_state(inbox)
}
fn hub_name<'a>(
    id: &'a str,
    adopted: Option<&'a str>,
    identity: Option<&'a str>,
    hostname: &'a str,
) -> &'a str {
    [adopted, identity, Some(hostname)]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .unwrap_or(id)
}

fn hub_row(id: &str, adopted: Option<&str>, identity: Option<&str>, hostname: &str) -> Value {
    json!({"node":id,"name":hub_name(id, adopted, identity, hostname),"role":"hub","state":"Ready"})
}

#[cfg(test)]
mod hub_name_tests {
    use super::*;
    #[test]
    fn fallback_skips_each_blank_candidate_and_keeps_role_separate() {
        for (adopted, identity, hostname, expected) in [
            (Some("Carrot"), Some("Broccoli"), "host", "Carrot"),
            (Some("  "), Some("Broccoli"), "host", "Broccoli"),
            (None, Some("Broccoli"), "host", "Broccoli"),
            (Some(""), Some("  "), "host\n", "host"),
            (None, None, "host", "host"),
            (Some(" "), Some(""), " \n", "node-id"),
        ] {
            assert_eq!(hub_name("node-id", adopted, identity, hostname), expected);
            let row = hub_row("node-id", adopted, identity, hostname);
            assert_eq!(row["name"], expected);
            assert_eq!(row["role"], "hub");
        }
    }
}

async fn nodes(State(s): State<Shared>) -> Result<Value> {
    fleet_nodes(&s).await
}

// Shared owner/API discovery: only public identity, adoption state and heartbeat data.
pub(crate) async fn fleet_nodes(s: &Shared) -> Result<Value> {
    let inbox = s.lock().await;
    let mut rows = std::collections::BTreeMap::new();
    if let Some(hub) = &inbox.adoption {
        let hub = hub.lock().map_err(error)?;
        let enrolled = hub.enrolled().map_err(error)?;
        for machine in hub.list().map_err(error)? {
            let id = format!("node-{}", &machine.fingerprint[..58]);
            rows.insert(
                id.clone(),
                json!({"node":id,"name":machine.name,"role":"node","member":enrolled.contains(&id),"state":if enrolled.contains(&id) && !matches!(machine.state.as_str(), "Ready" | "Offline") { "Offline" } else { machine.state.as_str() }}),
            );
        }
    }
    if let Ok(bytes) = std::fs::read(local_paths().0)
        && let Ok(identity) = serde_json::from_slice::<Value>(&bytes)
        && let Some(id) = identity["node_id"].as_str()
    {
        let hostname = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        let adopted = rows.get(id).and_then(|r| r["name"].as_str());
        rows.insert(
            id.into(),
            hub_row(id, adopted, identity["name"].as_str(), &hostname),
        );
    }
    for (id, seen) in &inbox.relay.seen {
        let row = rows
            .entry(id.clone())
            .or_insert_with(|| json!({"node":id,"name":id,"role":"node"}));
        row["last_seen"] = json!(seen);
        row["state"] = json!(if crate::rollup::now().saturating_sub(*seen) >= 120 {
            "Offline"
        } else {
            "Ready"
        });
    }
    if let Some(hub) = &inbox.adoption {
        for (id, name) in hub.lock().map_err(error)?.returning() {
            let row = rows
                .entry(id.to_owned())
                .or_insert_with(|| json!({"node":id,"name":name,"role":"node"}));
            row["state"] = json!("Wants to come back");
        }
    }
    Ok(Json(json!(rows.into_values().collect::<Vec<_>>())))
}
async fn ledgers(State(s): State<Shared>) -> Result<Value> {
    crate::rollup::run(&s, |store| store.ledgers())
        .await
        .map(Json)
        .map_err(error)
}
async fn metric_nodes(State(s): State<Shared>) -> Result<Value> {
    crate::rollup::run(&s, |store| store.nodes())
        .await
        .map(Json)
        .map_err(error)
}
async fn node_metrics(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    metrics_query(s, n, None).await
}
async fn workspace_metrics(
    State(s): State<Shared>,
    Path((n, w)): Path<(String, String)>,
) -> Result<Value> {
    metrics_query(s, n, Some(w)).await
}
async fn metrics_query(s: Shared, n: String, w: Option<String>) -> Result<Value> {
    crate::rollup::run(&s, move |store| store.query(&n, w.as_deref()))
        .await
        .map(Json)
        .map_err(error)
}

#[cfg(test)]
fn router_session(inbox: Shared, _path: std::path::PathBuf, _uid: u32) -> Router {
    let auth = crate::owner::test_session();
    routes(inbox)
        .layer(middleware::from_fn_with_state(auth, crate::owner::session))
        .layer(axum::Extension(crate::owner::test_identity()))
}
fn classify(method: &str, path: &str) -> Route<'static> {
    match (method, path) {
        ("GET", "/owner/status") => Route::OwnerStatus,
        (
            "GET",
            "/owner/models"
            | "/owner/workspace-ssh-key"
            | "/owner/instructions"
            | "/owner/nodes/{node}/workspaces/{name}/skills"
            | "/owner/nodes/{node}/workspaces/{name}/t3-login"
            | "/owner/nodes/{node}/model-login"
            | "/owner/nodes/{node}/start-work"
            | "/owner/updates"
            | "/owner/updates/progress"
            | "/owner/approvals"
            | "/owner/nodes"
            | "/owner/ledgers"
            | "/owner/metrics"
            | "/owner/nodes/{node}/workspaces/{name}/network"
            | "/owner/nodes/{node}/workspaces/{name}/windows-initial-password"
            | "/owner/nodes/{node}/workspaces/{name}/snapshots"
            | "/owner/nodes/{node}/metrics"
            | "/owner/nodes/{node}/workspaces/{workspace}/metrics"
            | "/owner/tasks"
            | "/owner/nodes/{node}/paused-tasks"
            | "/owner/completions"
            | "/owner/openapi.json",
        ) => Route::OwnerRead,
        ("POST", "/owner/passkey" | "/owner/approvals") => Route::RelayAssertion,
        ("POST", "/owner/approvals/dismiss") => Route::DismissApproval,
        (
            "POST",
            "/owner/models/remove"
            | "/owner/models/routing"
            | "/owner/instructions"
            | "/owner/nodes/{node}/workspaces/{name}/t3-login"
            | "/owner/nodes/{node}/model-login"
            | "/owner/nodes/{node}/workspaces/{name}/t3-login/cancel"
            | "/owner/nodes/{node}/model-login/cancel"
            | "/owner/nodes/{node}/model-login/callback"
            | "/owner/nodes/{node}/model-key"
            | "/owner/nodes/{node}/model-route"
            | "/owner/nodes/{node}/t3-connect"
            | "/owner/nodes/{node}/workspaces/{name}/network"
            | "/owner/nodes/{node}/workspace-delete"
            | "/owner/nodes/{node}/workspaces"
            | "/owner/nodes/{node}/workspaces/{name}/shell"
            | "/owner/nodes/{node}/workspaces/{name}/desktop"
            | "/owner/nodes/{node}/workspaces/{name}/start"
            | "/owner/nodes/{node}/workspaces/{name}/stop"
            | "/owner/nodes/{node}/workspaces/{name}/checkpoint"
            | "/owner/nodes/{node}/workspaces/{name}/restore"
            | "/owner/updates"
            | "/owner/updates/packages"
            | "/owner/nodes/{node}/thaw"
            | "/owner/nodes/{node}/remove"
            | "/owner/nodes/{node}/return"
            | "/owner/nodes/{node}/tasks/{task}/clear-pause",
        )
        | ("GET", "/owner/nodes/{node}/workspaces/{name}/desktop") => Route::PrepareOperation,
        ("POST", "/owner/panic" | "/owner/nodes/{node}/panic") => Route::Panic,
        _ => Route::Unknown,
    }
}
#[cfg(test)]
tokio::task_local! { pub(crate) static LOCAL_PATHS: (std::path::PathBuf, std::path::PathBuf); }
fn local_paths() -> (std::path::PathBuf, std::path::PathBuf) {
    #[cfg(test)]
    if let Ok(paths) = LOCAL_PATHS.try_with(Clone::clone) {
        return paths;
    }
    (
        "/var/lib/vegetableos-hub-public/identity.json".into(),
        "/run/vegetableos/node-control.sock".into(),
    )
}
/// P4T1 enrolls only the local node. Never derive SSH destinations from request data.
pub(crate) async fn node(inbox: Shared, node: String, args: Vec<String>) -> Result<Value> {
    let local = std::fs::read(local_paths().0)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    if local.as_ref().and_then(|v| v["node_id"].as_str()) != Some(node.as_str()) {
        return crate::aggregate::dispatch(inbox, node, args).await;
    }
    local_node(node, args).await
}
/// The control socket drops every connection beyond sixteen (`MaxConnections`), and a dropped
/// question looks like an answer that never came. The rest wait here, with room left for Frost.
static LOCAL_AT_ONCE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(12);
// Local-only control transport, also used before the first owner is registered.
pub(crate) async fn local_node(node: String, args: Vec<String>) -> Result<Value> {
    let (identity_path, socket_path) = local_paths();
    let turn = if args.first().is_some_and(|verb| verb == "panic") {
        None
    } else {
        Some(LOCAL_AT_ONCE.acquire().await.map_err(error)?)
    };
    tokio::task::spawn_blocking(move || {
        let _turn = turn; // Until the machine answers, even if the browser has left.
        let identity: Value =
            serde_json::from_slice(&std::fs::read(identity_path).map_err(error)?).map_err(error)?;
        if identity["node_id"] != node {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "no enrolled transport for node".into(),
            ));
        }
        let mut socket = std::os::unix::net::UnixStream::connect(socket_path).map_err(error)?;
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(
                NODE_COMMAND_RUNTIME_SECS,
            )))
            .map_err(error)?;
        socket
            .set_write_timeout(Some(std::time::Duration::from_secs(5)))
            .map_err(error)?;
        let bytes = serde_json::to_vec(&args).map_err(error)?;
        if bytes.len() > 1024 * 1024 {
            return Err(error("control request too large"));
        }
        socket.write_all(&bytes).map_err(error)?;
        socket.shutdown(std::net::Shutdown::Write).map_err(error)?;
        let bytes = control_response(&mut socket)?;
        if bytes.len() > 1024 * 1024 {
            return Err(error("control response too large"));
        }
        let response: Value = serde_json::from_slice(&bytes).map_err(error)?;
        if let Some(e) = response["error"].as_str() {
            return Err((StatusCode::CONFLICT, e.to_owned()));
        }
        Ok(Json(
            response
                .get("result")
                .ok_or_else(|| error("missing control result"))?
                .clone(),
        ))
    })
    .await
    .map_err(error)?
}
fn control_response(
    socket: &mut std::os::unix::net::UnixStream,
) -> std::result::Result<Vec<u8>, (StatusCode, String)> {
    let mut bytes = Vec::new();
    socket
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| outcome_unknown())?;
    if bytes.is_empty() {
        return Err(outcome_unknown());
    }
    Ok(bytes)
}
#[test]
fn local_timeout_and_killed_command_have_unknown_outcome() {
    use std::os::unix::net::UnixStream;
    let (mut client, server) = UnixStream::pair().unwrap();
    client
        .set_read_timeout(Some(std::time::Duration::from_millis(10)))
        .unwrap();
    assert_eq!(
        control_response(&mut client).unwrap_err(),
        outcome_unknown()
    );
    drop(server);
    assert_eq!(
        control_response(&mut client).unwrap_err(),
        outcome_unknown()
    );
}
fn outcome_unknown() -> (StatusCode, String) {
    (
        StatusCode::GATEWAY_TIMEOUT,
        "outcome unknown; do not automatically retry".into(),
    )
}
async fn approvals(State(s): State<Shared>) -> Json<Value> {
    let mut inbox = s.lock().await;
    updates::prune(&mut inbox);
    let rows = inbox.requests.clone();
    drop(inbox);
    Json(json!(
        rows
            .iter()
            .map(|(node, body)| json!({"node":node,"canonical":body,"expired":body["operation"]["expires"].as_i64().is_none_or(|e| e <= crate::rollup::now())}))
            .collect::<Vec<_>>()
    ))
}
#[derive(Deserialize)]
#[serde(untagged)]
enum DismissApproval {
    ById(DismissById),
    Deletion(DismissDeletion),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DismissById {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DismissDeletion {
    operation: veg_common::authz::Operation,
    digest: String,
}

async fn dismiss_approval(
    State(s): State<Shared>,
    Json(request): Json<DismissApproval>,
) -> Result<Value> {
    // Only remove the hub's queue entry. A dispatched operation may still complete on its node.
    match request {
        DismissApproval::ById(request) => {
            if request.id.len() != 64 {
                return Err(error("expected a 64-character hexadecimal request ID"));
            }
            let id = veg_common::identity::unhex(&request.id).map_err(error)?;
            let id = json!(id.as_slice());
            s.lock()
                .await
                .requests
                .retain(|(_, body)| body["operation"]["id"] != id);
        }
        // Beta.7 clients may still have the deletion screen loaded during an update.
        DismissApproval::Deletion(request) => {
            let op = request.operation;
            if op.kind != "workspace-delete"
                || request.digest != veg_common::identity::hex(&op.digest())
            {
                return Err(error("invalid deletion notice"));
            }
            let operation = json!(op);
            s.lock().await.requests.retain(|(node, pending)| {
                node != &op.node
                    || pending["operation"] != operation
                    || pending["digest"] != request.digest
            });
        }
    }
    Ok(Json(json!({"status":"dismissed"})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    operation: veg_common::authz::Operation,
    assertion: Value,
}
async fn approve(State(s): State<Shared>, Json(a): Json<Approval>) -> Result<Value> {
    let canonical = json!({"operation":a.operation,"assertion":a.assertion});
    let op = &a.operation;
    updates::prune(&mut *s.lock().await);
    if op.expires <= u64::try_from(crate::rollup::now()).unwrap_or(0) {
        return Err((
            StatusCode::CONFLICT,
            veg_common::validation::approval_message(
                &op.kind,
                "operation expired or expiry exceeds fifteen minutes",
            ),
        ));
    }
    if !s
        .lock()
        .await
        .requests
        .iter()
        .any(|(n, v)| n == &op.node && v["operation"] == canonical["operation"])
    {
        return Err(error("operation is not pending"));
    }
    if updates::is_batch(&canonical["operation"]) {
        let result = updates::approve(s.clone(), a).await;
        s.lock()
            .await
            .requests
            .retain(|(_, v)| v["operation"] != canonical["operation"]);
        return result;
    }
    if machine_change(&op.kind) {
        s.lock()
            .await
            .requests
            .retain(|(_, v)| v["operation"] != canonical["operation"]);
        // As with a deletion below, all of it happens, also when the browser goes away.
        let change = tokio::spawn(machines::approve(s, a));
        return change.await.map_err(|_| outcome_unknown())?;
    }
    let deletion = op.kind == "workspace-delete";
    let relay = relay_approval(s, a.operation, canonical);
    if deletion {
        // The passkey-approved delete may outlive the browser or proxy. Keep its reply receiver alive.
        tokio::spawn(relay).await.map_err(|_| outcome_unknown())?
    } else {
        relay.await
    }
}
/// The hub issues and checks these itself; no machine may ask for one.
pub(crate) fn machine_change(kind: &str) -> bool {
    matches!(kind, machines::REMOVE | machines::RETURN)
}
async fn relay_approval(
    s: Shared,
    op: veg_common::authz::Operation,
    canonical: Value,
) -> Result<Value> {
    let result = node(
        s.clone(),
        op.node.clone(),
        vec!["apply".into(), canonical.to_string()],
    )
    .await
    .map_err(|(status, message)| {
        if status == StatusCode::CONFLICT {
            (
                status,
                veg_common::validation::approval_message(&op.kind, &message),
            )
        } else {
            (
                status,
                "The machine did not confirm the result. Check its state before trying again."
                    .into(),
            )
        }
    })?;
    s.lock()
        .await
        .requests
        .retain(|(n, v)| n != &op.node || v["operation"] != canonical["operation"]);
    Ok(result)
}
async fn prepare(s: Shared, node_id: String, args: Vec<String>) -> Result<Value> {
    let deletion = args
        .first()
        .is_some_and(|a| a == "prepare-workspace-delete");
    let workspace = args.first().is_some_and(|a| a == "prepare-workspace");
    let pending = node(s.clone(), node_id.clone(), args)
        .await
        .map_err(|(status, message)| {
            if deletion {
                (
                    status,
                    veg_common::validation::approval_message("workspace-delete", &message),
                )
            } else if workspace {
                (
                    status,
                    veg_common::validation::workspace_prepare_message(&message).to_owned(),
                )
            } else {
                (status, message)
            }
        })?;
    queue(&s, node_id, pending.0).await
}
/// Show a request in Approvals and tell the owner's devices about it.
async fn queue(s: &Shared, node_id: String, pending: Value) -> Result<Value> {
    let mut inbox = s.lock().await;
    // Re-preparation must not fill the bounded inbox with expired requests.
    inbox.requests.retain(|(_, body)| {
        body["operation"]["expires"]
            .as_i64()
            .is_some_and(|e| e > crate::rollup::now())
    });
    let operation: veg_common::authz::Operation =
        serde_json::from_value(pending["operation"].clone()).map_err(error)?;
    if machine_change(&operation.kind) {
        // One for each machine, so these need no other limit. A machine must not be able to fill
        // the queue and so prevent its own removal.
        inbox.requests.retain(|(node, body)| {
            *node != node_id || body["operation"]["kind"] != operation.kind.as_str()
        });
    } else if inbox.requests.len() >= 128 {
        return Err((StatusCode::TOO_MANY_REQUESTS, "queue full".into()));
    }
    let push = inbox.push.clone();
    inbox.requests.push((node_id, pending.clone()));
    drop(inbox);
    if let Some(push) = push {
        tokio::task::spawn_blocking(move || {
            let _ = push.notify(crate::push::Event::Approval(operation.id));
        });
    }
    Ok(Json(pending))
}
async fn paused_tasks(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    node(s, n, vec!["paused-tasks".into()]).await
}
async fn clear_pause(
    State(s): State<Shared>,
    Path((n, task)): Path<(String, String)>,
) -> Result<Value> {
    prepare(s, n, vec!["prepare-clear-pause".into(), task]).await
}
async fn thaw(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    prepare(s, n, vec!["prepare-thaw".into()]).await
}
async fn panic_node(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    node(s, n, vec!["panic".into()]).await
}
async fn panic_fleet(State(s): State<Shared>) -> Result<Value> {
    let identity: Value = serde_json::from_slice(
        &std::fs::read("/var/lib/vegetableos-hub-public/identity.json").map_err(error)?,
    )
    .map_err(error)?;
    let local = identity["node_id"]
        .as_str()
        .ok_or_else(|| error("identity"))?;
    panic_all(s, local.into()).await
}
/// Freeze this machine first and on its own: that must work even when the hub's state does not.
async fn panic_all(s: Shared, local: String) -> Result<Value> {
    let others = async {
        let limit = std::time::Duration::from_secs(2);
        let mut nodes = tokio::time::timeout(limit, members(&s)).await.ok()??;
        nodes.remove(&local);
        Some(panic_nodes(s.clone(), nodes).await)
    };
    let (mut results, others) =
        tokio::join!(panic_nodes(s.clone(), [local.clone()].into()), others);
    let unknown = others.is_none();
    results.extend(others.unwrap_or_default());
    panic_report(results, unknown)
}
async fn members(s: &Shared) -> Option<std::collections::BTreeSet<String>> {
    let (mut nodes, adoption) = {
        let inbox = s.lock().await;
        let nodes: std::collections::BTreeSet<String> = inbox.telemetry.keys().cloned().collect();
        (nodes, inbox.adoption.clone())
    };
    if let Some(hub) = adoption {
        let enrolled = tokio::task::spawn_blocking(move || hub.lock().ok()?.enrolled().ok());
        nodes.extend(enrolled.await.ok()??);
    }
    Some(nodes)
}
type Panicked = Vec<(String, Result<Value>)>;
async fn panic_nodes(s: Shared, nodes: std::collections::BTreeSet<String>) -> Panicked {
    futures_util::future::join_all(nodes.into_iter().map(|n| {
        let s = s.clone();
        async move {
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(9),
                node(s, n.clone(), vec!["panic".into()]),
            )
            .await
            .unwrap_or_else(|_| Err(outcome_unknown()));
            (n, result)
        }
    }))
    .await
}
fn panic_report(results: Panicked, unknown: bool) -> Result<Value> {
    let failed = results.iter().any(|(_, result)| result.is_err());
    let results = json!(
        results
            .into_iter()
            .map(|(n, result)| match result {
                Ok(v) => json!({"node":n,"result":v.0}),
                Err((_, e)) => json!({"node":n,"error":e}),
            })
            .collect::<Vec<_>>()
    );
    if unknown {
        Err((
            StatusCode::SERVICE_UNAVAILABLE,
            format!(
                "The hub cannot list the other machines. Freeze them from their consoles. {results}"
            ),
        ))
    } else if failed {
        Err((StatusCode::SERVICE_UNAVAILABLE, results.to_string()))
    } else {
        Ok(Json(results))
    }
}
async fn projection(s: Shared, key: &str) -> Json<Value> {
    Json(json!(
        s.lock()
            .await
            .telemetry
            .iter()
            .map(|(n, v)| json!({"node":n,"items":v[key].as_array().cloned().unwrap_or_default()}))
            .collect::<Vec<_>>()
    ))
}
async fn tasks(State(s): State<Shared>) -> Json<Value> {
    projection(s, "tasks").await
}
async fn completions(State(s): State<Shared>) -> Json<Value> {
    projection(s, "completions").await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;
    #[tokio::test]
    async fn production_monitoring_preserves_task_completion_telemetry() {
        let inbox = Arc::new(Mutex::new(Inbox {
            monitoring: Some(Arc::new(std::sync::Mutex::new(
                crate::rollup::Store::open(std::path::Path::new(":memory:")).unwrap(),
            ))),
            ..Default::default()
        }));
        let ingress =
            crate::nodeapi::router(Listener::Node, Principal::Node("a".into()), inbox.clone());
        for (route, payload) in [
            (
                "telemetry",
                json!({"tasks":[{"id":"task"}],"completions":[{"id":"done"}]}),
            ),
            (
                "metrics",
                json!({"host":{"cpu_percent":10},"workspaces":{"bad":{"cpu_percent":101},"malformed":{"cpu_seconds":"text"},"good":{"cpu_seconds":1}}}),
            ),
        ] {
            let response = ingress
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/nodes/a/{route}"))
                        .body(axum::body::Body::from(payload.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NO_CONTENT);
        }
        assert_eq!(
            tasks(State(inbox.clone())).await.0[0]["items"][0]["id"],
            "task"
        );
        assert_eq!(
            completions(State(inbox.clone())).await.0[0]["items"][0]["id"],
            "done"
        );
        let result = crate::rollup::run(&inbox, |store| store.query("a", None))
            .await
            .unwrap();
        assert_eq!(result["workspaces"], json!(["good"]));
    }
    #[tokio::test]
    #[ignore = "owner-plane VM only: real veg-hub UID and node control socket required"]
    async fn bench_http_socket_relay() {
        assert!(!rustix::process::geteuid().is_root());
        // Synthetic session exists only in this test executable, never veg-hub.
        let app = router_session(Arc::default(), "/unused".into(), 0);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        tokio::task::spawn_blocking(move || {
            let path = "/owner/status";
            let mut response = ureq::get(format!("http://{address}{path}"))
                .header("Cookie", &format!("__Host-veg-owner={}", "ab".repeat(32)))
                .call()
                .unwrap();
            assert_eq!(response.status().as_u16(), 200);
            let body = response.body_mut().read_to_string().unwrap();
            let value: Value = serde_json::from_str(&body).unwrap();
            assert!(value.is_object());
            if path == "/owner/status" {
                assert_eq!(value["status"], "ok");
            }
        })
        .await
        .unwrap();
        server.abort();
    }
    #[tokio::test]
    async fn merged_owner_router_keeps_api_denial_and_static_shell() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<main>shell</main>").unwrap();
        std::fs::write(dir.path().join("app.js"), "export {};").unwrap();
        let session = dir.path().join("session");
        let token = "ab".repeat(32);
        std::fs::write(&session, &token).unwrap();
        std::fs::set_permissions(&session, std::fs::Permissions::from_mode(0o600)).unwrap();
        let api = router_session(Arc::default(), session, rustix::process::geteuid().as_raw())
            .fallback(|| async { StatusCode::FORBIDDEN });
        let app = crate::owner_router(api, dir.path().into());
        for (url, auth, expected) in [
            ("/owner/status", true, 200),
            ("/owner/approvals", true, 200),
            ("/owner/status", false, 403),
            ("/owner/unknown", true, 403),
            ("/owner", false, 403),
            ("/app.js", false, 200),
            ("/approvals/abc", false, 200),
        ] {
            let mut request = Request::builder().uri(url);
            if auth {
                request = request.header("cookie", format!("__Host-veg-owner={token}"));
            }
            let response = app
                .clone()
                .oneshot(request.body(axum::body::Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), expected, "{url}");
            assert_eq!(
                response.headers()["cross-origin-opener-policy"],
                "same-origin"
            );
            assert_eq!(
                response.headers()["strict-transport-security"],
                "max-age=31536000"
            );
            assert!(
                response.headers()["content-security-policy"]
                    .to_str()
                    .unwrap()
                    .contains("require-trusted-types-for")
            );
        }
    }
    #[tokio::test]
    async fn dismiss_approval_requires_owner_session_and_removes_only_the_selected_request() {
        let inbox: Shared = Arc::default();
        let operations = [[1_u8; 32], [2_u8; 32]];
        for id in operations {
            inbox
                .lock()
                .await
                .requests
                .push(("node-a".into(), json!({"operation":{"id":id,"expires":1}})));
        }
        let app = router_session(inbox.clone(), "/unused".into(), 0);
        for (session, id, expected, remaining) in [
            (false, "01".repeat(32), 403, 2),
            (true, "invalid".into(), 400, 2),
            (true, "01".repeat(32), 200, 1),
            (true, "01".repeat(32), 200, 1),
        ] {
            let mut request = Request::builder()
                .method("POST")
                .uri("/owner/approvals/dismiss")
                .header("content-type", "application/json");
            if session {
                request = request.header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)));
            }
            let response = app
                .clone()
                .oneshot(
                    request
                        .body(axum::body::Body::from(json!({"id":id}).to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), expected);
            let inbox = inbox.lock().await;
            assert_eq!(inbox.requests.len(), remaining);
            assert_eq!(
                inbox.requests.last().unwrap().1["operation"]["id"],
                json!(operations[1])
            );
        }
    }
    #[tokio::test]
    async fn valid_hex_session_and_exact_route_mapping() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session");
        let token = "ab".repeat(32);
        std::fs::write(&path, format!("{token}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let uid = std::fs::metadata(&path).unwrap().uid();
        for (method, pattern) in ROUTES {
            assert_ne!(classify(&method.to_uppercase(), pattern), Route::Unknown);
            let uri = pattern.replace("{node}", "a").replace("{name}", "template");
            let inbox: Shared = Arc::default();
            inbox.lock().await.relay.seen.insert("a".into(), 0);
            let response = router_session(inbox, path.clone(), uid)
                .oneshot(
                    axum::http::Request::builder()
                        .method(method.to_uppercase().as_str())
                        .uri(uri)
                        .header("cookie", format!("__Host-veg-owner={token}"))
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from("{}"))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert!(
                !matches!(
                    response.status(),
                    StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
                ),
                "{method} {pattern}"
            );
        }
        for (method, uri) in [
            ("POST", "/owner/status"),
            ("DELETE", "/owner/approvals"),
            ("GET", "/owner/nodes/a/thaw"),
            ("POST", "/owner/new"),
            ("GET", "/owner/new"),
        ] {
            assert_eq!(classify(method, uri), Route::Unknown);
            let response = router_session(Arc::default(), path.clone(), uid)
                .oneshot(
                    axum::http::Request::builder()
                        .method(method)
                        .uri(uri)
                        .header("cookie", format!("__Host-veg-owner={token}"))
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert!(!response.status().is_success());
        }
        for bad in ["00".repeat(32), "ab".repeat(31)] {
            let response = router_session(Arc::default(), path.clone(), uid)
                .oneshot(
                    axum::http::Request::builder()
                        .uri("/owner/status")
                        .header("cookie", format!("__Host-veg-owner={bad}"))
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
    #[tokio::test]
    async fn session_cannot_substitute_a_canonical_operation() {
        let operation = veg_common::authz::Operation {
            kind: "thaw".into(),
            node: "a".into(),
            target: "node".into(),
            parameters: std::collections::BTreeMap::new(),
            id: [1; 32],
            expires: u64::MAX,
        };
        let inbox: Shared = Arc::default();
        inbox
            .lock()
            .await
            .requests
            .push(("a".into(), json!({"operation":operation})));
        let mut replaced = operation.clone();
        replaced.target = "different".into();
        let rejected = approve(
            State(inbox),
            Json(Approval {
                operation: replaced,
                assertion: json!({}),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(rejected.0, StatusCode::BAD_REQUEST);
    }
    #[tokio::test]
    async fn every_owner_route_rejects_bearer_and_node_without_session() {
        for (method, path) in ROUTES {
            let path = path.replace("{node}", "a").replace("{name}", "template");
            let response = router(Arc::default())
                .layer(middleware::from_fn_with_state(
                    crate::owner::Auth::new(veg_common::install_config::OwnerAccess {
                        hostname: "owner.example.test".into(),
                        team: "team".into(),
                        audience: "a".repeat(64),
                        email: "owner@example.test".into(),
                    })
                    .unwrap(),
                    crate::owner::session,
                ))
                .oneshot(
                    axum::http::Request::builder()
                        .method(method.to_uppercase().as_str())
                        .uri(path)
                        .header("Authorization", "Bearer owner")
                        .header("Cf-Access-Jwt-Assertion", "owner")
                        .body(axum::body::Body::from("{}"))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
}

#[cfg(test)]
mod multinode_remediation {
    use super::*;
    async fn next(s: &Shared, node: &str) -> Value {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let command = crate::aggregate::exchange(&mut *s.lock().await, node, &Value::Null);
                if !command.is_null() {
                    return command;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap()
    }
    #[tokio::test]
    async fn local_workspace_prepare_preserves_closed_messages_and_creates_no_approval() {
        for message in [
            "versioned template is not imported",
            "The workspace template is not installed on this machine yet.",
            "The configured model broker is unreachable. Start veg-broker.service before continuing.",
            "The model broker configuration is malformed or unreadable. Repair it before continuing.",
            "Move /etc/vegetableos/broker.json to /etc/vegetableos/broker/config.json before continuing.",
            "Frost is active on this machine. Use your passkey to thaw it before creating a workspace.",
            "private /internal/path token=secret",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let identity = dir.path().join("identity.json");
            let socket = dir.path().join("node.sock");
            std::fs::write(&identity, json!({"node_id":"local"}).to_string()).unwrap();
            let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
            listener.set_nonblocking(true).unwrap();
            let server = std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
                let (mut stream, _) = loop {
                    match listener.accept() {
                        Ok(connection) => break connection,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && std::time::Instant::now() < deadline =>
                        {
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                        Err(e) => panic!("local control transport not reached: {e}"),
                    }
                };
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).unwrap();
                assert_eq!(
                    serde_json::from_slice::<Value>(&bytes).unwrap()[0],
                    "workspace-create"
                );
                stream
                    .write_all(json!({"error":message}).to_string().as_bytes())
                    .unwrap();
            });
            let state: Shared = Arc::default();
            let result = LOCAL_PATHS
                .scope(
                    (identity, socket),
                    create_workspace(State(state.clone()), Path("local".into()), Json(json!({}))),
                )
                .await;
            server.join().unwrap();
            let (status, body) = result.unwrap_err();
            assert_eq!(status, StatusCode::CONFLICT);
            assert_eq!(body, create_message(message));
            assert_eq!(body, create_message(&body), "the relay already worded it");
            assert!(!body.contains("secret"));
            assert!(state.lock().await.requests.is_empty());
        }
    }
    #[tokio::test]
    async fn workspace_prepare_preserves_safe_refusals_and_redacts_diagnostics() {
        for message in [
            "A workspace with this name already exists. Choose another name.",
            "This machine cannot provide the requested CPU or memory.",
            "Workspace storage is unavailable. Check this machine's storage pool and try again.",
            "There is not enough safe storage capacity for this workspace. Free space or choose a smaller size.",
            "Frost is active on this machine. Use your passkey to thaw it before creating a workspace.",
            "The configured model broker is unreachable. Start veg-broker.service before continuing.",
            "The model broker configuration is malformed or unreadable. Repair it before continuing.",
            "Move /etc/vegetableos/broker.json to /etc/vegetableos/broker/config.json before continuing.",
            "private /internal/path token=secret",
        ] {
            let s: Shared = Arc::default();
            s.lock()
                .await
                .relay
                .seen
                .insert("remote".into(), crate::rollup::now());
            let state = s.clone();
            let task = tokio::spawn(async move {
                create_workspace(State(state), Path("remote".into()), Json(json!({}))).await
            });
            let cmd = next(&s, "remote").await;
            crate::aggregate::exchange(
                &mut *s.lock().await,
                "remote",
                &json!({"id":cmd["id"],"result":{"error":message}}),
            );
            let (status, body) = task.await.unwrap().unwrap_err();
            assert_eq!(status, StatusCode::CONFLICT);
            assert_eq!(body, create_message(message));
            assert_eq!(body, create_message(&body), "the relay already worded it");
            assert!(!body.contains("secret"));
            assert!(s.lock().await.requests.is_empty());
        }
    }
    #[tokio::test]
    async fn multinode_panic_does_not_wait_for_stale_online_peer() {
        let s: Shared = Arc::default();
        for n in ["a-stale", "z-live"] {
            s.lock()
                .await
                .relay
                .seen
                .insert(n.into(), crate::rollup::now() - 60);
        }
        let state = s.clone();
        let started = std::time::Instant::now();
        let task = tokio::spawn(async move {
            panic_report(
                panic_nodes(state, ["a-stale".into(), "z-live".into()].into()).await,
                false,
            )
        });
        let cmd = next(&s, "z-live").await;
        assert_eq!(cmd["args"], json!(["panic"]));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        crate::aggregate::exchange(
            &mut *s.lock().await,
            "z-live",
            &json!({"id":cmd["id"],"result":{"contained":true}}),
        );
        let result = tokio::time::timeout(std::time::Duration::from_secs(10), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        let rows: Value = serde_json::from_str(&result.1).unwrap();
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|v| v["node"] == "z-live" && v["result"]["contained"] == true)
        );
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|v| v["node"] == "a-stale"
                    && v["error"] == "outcome unknown; do not automatically retry")
        );
    }
    #[tokio::test]
    async fn multinode_prepare_approve_forwards_and_verifier_refuses() {
        for kind in ["thaw", "model-route", "workspace-create"] {
            let s: Shared = Arc::default();
            let n = "remote";
            s.lock()
                .await
                .relay
                .seen
                .insert(n.into(), crate::rollup::now());
            let operation = veg_common::authz::Operation {
                kind: kind.into(),
                node: n.into(),
                target: "node".into(),
                parameters: std::collections::BTreeMap::default(),
                id: [9; 32],
                expires: u64::MAX,
            };
            let state = s.clone();
            let task = tokio::spawn(async move {
                prepare(state, n.into(), vec![format!("prepare-{kind}")]).await
            });
            let cmd = next(&s, n).await;
            assert_eq!(cmd["args"], json!([format!("prepare-{kind}")]));
            assert!(crate::aggregate::exchange(&mut *s.lock().await, n, &Value::Null).is_null());
            crate::aggregate::exchange(
                &mut *s.lock().await,
                n,
                &json!({"id":cmd["id"],"result":{"operation":operation}}),
            );
            let _ = task.await.unwrap().unwrap();
            let state = s.clone();
            let expected = operation.clone();
            let task = tokio::spawn(async move {
                approve(
                    State(state),
                    Json(Approval {
                        operation: expected,
                        assertion: json!({}),
                    }),
                )
                .await
            });
            let cmd = next(&s, n).await;
            assert_eq!(cmd["args"][0], "apply");
            let forwarded: Value = serde_json::from_str(cmd["args"][1].as_str().unwrap()).unwrap();
            assert_eq!(forwarded, json!({"operation":operation,"assertion":{}}));
            // Exercise the same deterministic verifier used by node control.
            let dir = tempfile::tempdir().unwrap();
            let mut verifier =
                veg_common::authz::Store::open(&dir.path().join("authorization"), n).unwrap();
            let assertion = serde_json::from_value(json!({
            "id":"AQID", "rawId":[1,2,3], "type":"public-key",
            "response":{"clientDataJSON":[1], "authenticatorData":[1], "signature":[1]}, "extensions":{}
        })).unwrap();
            assert!(verifier.consume(&operation, &assertion).is_err());
            crate::aggregate::exchange(
                &mut *s.lock().await,
                n,
                &json!({"id":cmd["id"],"result":{"error":"verifier refused"}}),
            );
            assert_eq!(
                task.await.unwrap().unwrap_err().1,
                veg_common::validation::approval_message(kind, "verifier refused")
            );
        }
    }
}

#[cfg(test)]
mod runtime_budget {
    #[test]
    fn local_panic_unit_outlives_the_workspace_lock_wait() {
        // panic_node waits up to 60 s for the workspace lock before freezing or force-stopping.
        const _: () = assert!(super::NODE_COMMAND_RUNTIME_SECS >= 60 + 120);
    }
}

async fn workspace_skills(
    State(s): State<Shared>,
    Path((n, w)): Path<(String, String)>,
) -> Result<Value> {
    node(s, n, vec!["workspace-skills-list".into(), w]).await
}

// Recovery reuses the node's snapshot journal, tenant checkpoint and restore approval.
async fn workspace_snapshots(
    State(s): State<Shared>,
    Path((n, w)): Path<(String, String)>,
) -> Result<Value> {
    node(s, n, vec!["workspace-snapshots".into(), w]).await
}
async fn workspace_checkpoint(
    State(s): State<Shared>,
    Path((n, w)): Path<(String, String)>,
) -> Result<Value> {
    node(s, n, vec!["fleet".into(), "checkpoint".into(), w]).await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreRequest {
    snapshot: String,
}
async fn workspace_restore(
    State(s): State<Shared>,
    Path((n, w)): Path<(String, String)>,
    Json(r): Json<RestoreRequest>,
) -> Result<Value> {
    prepare(s, n, vec!["prepare-restore".into(), w, r.snapshot]).await
}

async fn start_work(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    // The machine reports each workspace's state; only the hub knows which starts it still awaits.
    // Read that list first: a stop that ends while the machine answers must not leave an old
    // "Running" standing alone.
    let waiting = lifecycle::waiting(&n);
    let mut status = node(s, n, vec!["start-work-status".into()]).await?;
    if status.0.is_object() {
        status.0["operations"] = waiting;
    }
    Ok(status)
}
async fn create_workspace(
    State(s): State<Shared>,
    Path(n): Path<String>,
    Json(v): Json<Value>,
) -> Result<Value> {
    // Decision 79: the signed-in owner session creates directly; root performs the
    // closed typed validation, whole-machine default and all resource admission.
    node(s, n, vec!["workspace-create".into(), v.to_string()])
        .await
        .map_err(|(status, message)| (status, create_message(&message)))
}
/// Closed creation errors: safe preparation refusals, otherwise the creation summary.
fn create_message(message: &str) -> String {
    let safe = veg_common::validation::workspace_prepare_message(message);
    if safe.starts_with("This machine could not prepare") {
        veg_common::validation::approval_message("workspace-create", message)
    } else {
        safe.to_owned()
    }
}

async fn login_action(
    s: Shared,
    n: String,
    headers: axum::http::HeaderMap,
    action: &str,
) -> Result<Value> {
    // Provider credentials and callbacks must never enter the remote-node relay,
    // whose general control transport may place arguments in a process command.
    if n != login_hub()? {
        return Err(error("provider accounts are managed on the hub"));
    }
    let token =
        crate::owner::session_token(&headers).ok_or_else(|| error("owner session required"))?;
    let owner = veg_common::identity::digest_hex(token.as_bytes());
    let value = node(s, n, vec!["model-login".into(), action.into(), owner]).await?;
    if value.0.get("error").is_some() {
        return Err(error("login busy or unavailable"));
    }
    Ok(value)
}
fn login_hub() -> std::result::Result<String, (StatusCode, String)> {
    let identity: Value =
        serde_json::from_slice(&std::fs::read(local_paths().0).map_err(error)?).map_err(error)?;
    identity["node_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| error("hub unavailable"))
}
async fn models_action(s: Shared, headers: axum::http::HeaderMap, action: &str) -> Result<Value> {
    login_action(s, login_hub()?, headers, action).await
}
async fn models(State(s): State<Shared>, headers: axum::http::HeaderMap) -> Result<Value> {
    static LIST: Mutex<Option<(std::time::Instant, Value)>> = Mutex::const_new(None);
    asked_once(&LIST, || models_action(s, headers, "list")).await
}
/// Pages that ask together share one answer. It is always to a question put after the page asked,
/// so a page never shows something older than itself.
async fn asked_once<F>(
    last: &Mutex<Option<(std::time::Instant, Value)>>,
    ask: impl FnOnce() -> F,
) -> Result<Value>
where
    F: Future<Output = Result<Value>>,
{
    let arrived = std::time::Instant::now();
    let mut last = last.lock().await;
    if let Some((asked, answer)) = &*last
        && *asked >= arrived
    {
        return Ok(Json(answer.clone()));
    }
    let asked = std::time::Instant::now();
    let answer = ask().await?;
    *last = Some((asked, answer.0.clone()));
    Ok(answer)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelKey {
    provider: String,
    api_key: String,
}
async fn model_key(
    State(s): State<Shared>,
    Path(n): Path<String>,
    headers: axum::http::HeaderMap,
    Json(v): Json<ModelKey>,
) -> Result<Value> {
    let provider = Some(v.provider.as_str())
        .filter(|p| ["opencode", "opencode-go"].contains(p))
        .ok_or_else(|| error("invalid OpenCode provider"))?;
    let key = Some(v.api_key.as_str())
        .filter(|k| k.len() <= 4096 && k.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(|| error("invalid OpenCode key"))?;
    login_action(s, n, headers, &format!("key:{provider}:{key}")).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelRouting {
    enabled: bool,
    subagents: bool,
    ttl_minutes: u16,
    rebind_on: String,
}
async fn model_routing(
    State(s): State<Shared>,
    headers: axum::http::HeaderMap,
    Json(v): Json<ModelRouting>,
) -> Result<Value> {
    if !(1..=1440).contains(&v.ttl_minutes) || !["quota", "any"].contains(&v.rebind_on.as_str()) {
        return Err(error("invalid account routing settings"));
    }
    models_action(
        s,
        headers,
        &format!(
            "routing:{}:{}:{}:{}",
            u8::from(v.enabled),
            u8::from(v.subagents),
            v.ttl_minutes,
            v.rebind_on
        ),
    )
    .await
}
async fn models_remove(State(s): State<Shared>, headers: axum::http::HeaderMap) -> Result<Value> {
    models_action(s, headers, "remove").await
}
async fn model_login_poll(
    State(s): State<Shared>,
    Path(n): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Value> {
    login_action(s, n, headers, "poll").await
}
async fn model_login_start(
    State(s): State<Shared>,
    Path(n): Path<String>,
    headers: axum::http::HeaderMap,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Value> {
    let provider = params.get("provider").map_or("codex", String::as_str);
    if ![
        "codex",
        "claude",
        "antigravity",
        "kimi",
        "kimi-ai",
        "xai",
        "meta",
    ]
    .contains(&provider)
    {
        return Err(error("provider login unavailable at this pin"));
    }
    let action = if provider == "codex" {
        "start".into()
    } else {
        format!("start:{provider}")
    };
    login_action(s, n, headers, &action).await
}
async fn model_login_callback(
    State(s): State<Shared>,
    Path(n): Path<String>,
    headers: axum::http::HeaderMap,
    Json(v): Json<Value>,
) -> Result<Value> {
    let url = v["url"]
        .as_str()
        .filter(|v| v.len() <= 4096 && v.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(|| error("invalid callback"))?;
    login_action(s, n, headers, &format!("callback:{url}")).await
}
async fn model_login_cancel(
    State(s): State<Shared>,
    Path(n): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Value> {
    login_action(s, n, headers, "cancel").await
}
async fn model_route(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    prepare(s, n, vec!["prepare-model-route".into()]).await
}
#[cfg(test)]
mod login_transport_tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    #[tokio::test]
    async fn workspace_desktop_requires_owner_and_desktop_header() {
        let inbox: Shared = Arc::default();
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert("a".into(), crate::rollup::now());
        let app = router_session(inbox, "/unused".into(), 0);
        for (cookie, marker, expected) in [
            (false, true, StatusCode::FORBIDDEN),
            (true, false, StatusCode::FORBIDDEN),
            (true, true, StatusCode::OK),
        ] {
            let mut req = Request::post("/owner/nodes/a/workspaces/demo/desktop")
                .header("content-type", "application/json");
            if cookie {
                req = req.header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)));
            }
            if marker {
                req = req.header("x-vegetableos-desktop", "1");
            }
            let response = app
                .clone()
                .oneshot(
                    req.body(Body::from(r#"{"windows":false,"page":"p","again":false}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
            if expected == StatusCode::OK {
                assert_eq!(response.headers()["cache-control"], "no-store");
            }
        }
    }

    #[tokio::test]
    async fn workspace_shell_requires_the_owner_cookie_and_same_origin_header() {
        let inbox: Shared = Arc::default();
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert("a".into(), crate::rollup::now());
        let app = router_session(inbox, "/unused".into(), 0);
        for (cookie, marker, expected) in [
            (false, true, StatusCode::FORBIDDEN),
            (true, false, StatusCode::FORBIDDEN),
            (true, true, StatusCode::OK),
        ] {
            let mut req = Request::post("/owner/nodes/a/workspaces/demo/shell")
                .header("content-type", "application/json");
            if cookie {
                req = req.header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)));
            }
            if marker {
                req = req.header("x-vegetableos-terminal", "1");
            }
            let response = app
                .clone()
                .oneshot(
                    req.body(Body::from(r#"{"action":"open","windows":false}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
            if cookie {
                assert_eq!(response.headers()["cache-control"], "no-store");
            }
        }
    }

    #[tokio::test]
    async fn t3_routes_are_session_bound_ephemeral_and_not_cached() {
        for (method, suffix, action, fail) in [
            ("GET", "", "poll", false),
            ("POST", "", "start", false),
            ("POST", "/cancel", "cancel", false),
            ("POST", "", "start", true),
        ] {
            let inbox: Shared = Arc::default();
            inbox
                .lock()
                .await
                .relay
                .seen
                .insert("a".into(), crate::rollup::now());
            let app = router_session(inbox.clone(), "/unused".into(), 0);
            let uri = format!("/owner/nodes/a/workspaces/demo/t3-login{suffix}");
            let task = tokio::spawn(async move {
                app.oneshot(
                    Request::builder()
                        .method(method)
                        .uri(uri)
                        .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
            });
            let command = loop {
                let mut i = inbox.lock().await;
                let c = crate::aggregate::exchange(&mut i, "a", &json!({}));
                if !c.is_null() {
                    break c;
                }
                drop(i);
                tokio::task::yield_now().await;
            };
            assert_eq!(
                command["args"],
                json!([
                    "t3-login",
                    "demo",
                    action,
                    veg_common::identity::digest_hex("ab".repeat(32).as_bytes())
                ])
            );
            let result = if fail {
                json!({"error":"busy"})
            } else {
                json!({"state":"waiting","url":"https://clerk.t3.codes/device","code":"BCDF-GHJK"})
            };
            crate::aggregate::exchange(
                &mut *inbox.lock().await,
                "a",
                &json!({"id":command["id"],"result":result}),
            );
            let response = task.await.unwrap();
            assert_eq!(
                response.status(),
                if fail {
                    StatusCode::CONFLICT
                } else {
                    StatusCode::OK
                }
            );
            assert_eq!(response.headers()["cache-control"], "no-store");
            let i = inbox.lock().await;
            assert!(i.requests.is_empty() && i.telemetry.is_empty() && i.relay.pending.is_empty());
        }
    }
    #[tokio::test]
    async fn pages_that_ask_together_share_an_answer_no_older_than_themselves() {
        let (last, questions) = (Mutex::new(None), std::cell::Cell::new(0));
        let ask = || {
            asked_once(&last, || async {
                questions.set(questions.get() + 1);
                let number = questions.get();
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                if number == 4 {
                    return Err(error("busy"));
                }
                Ok(Json(json!(number)))
            })
        };
        let answers = futures_util::future::join_all((0..40).map(|_| ask())).await;
        let numbers: Vec<_> = answers.into_iter().map(|a| a.unwrap().0).collect();
        // The first question was already under way when the others asked.
        assert_eq!(numbers[0], json!(1));
        assert!(numbers[1..].iter().all(|number| *number == json!(2)));
        assert_eq!(ask().await.unwrap().0, json!(3));
        // A failure is nobody else's answer.
        assert!(ask().await.is_err());
        assert_eq!(ask().await.unwrap().0, json!(5));
    }
    #[tokio::test]
    async fn many_tabs_wait_their_turn_at_the_hub_machine_and_frost_does_not() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let directory = tempfile::tempdir().unwrap();
        let identity = directory.path().join("identity.json");
        let socket = directory.path().join("control.sock");
        std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let ask = |verb: &str| local_node("hub".into(), vec![verb.into()]);
        let tabs = futures_util::future::join_all((0..40).map(|_| ask("model-login")));
        let frost = async {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            ask("panic").await
        };
        let server = async {
            // Nobody gets an answer before Frost has come through.
            let mut waiting = Vec::new();
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).await.unwrap();
                waiting.push(stream);
                assert!(waiting.len() <= 16, "the socket would drop this one");
                if bytes == br#"["panic"]"# {
                    break;
                }
            }
            for _ in 0..41 {
                let mut stream = if let Some(stream) = waiting.pop() {
                    stream
                } else {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    stream.read_to_end(&mut Vec::new()).await.unwrap();
                    stream
                };
                stream.write_all(br#"{"result":{}}"#).await.unwrap();
            }
        };
        let (tabs, frost, ()) = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            LOCAL_PATHS.scope((identity, socket), async {
                tokio::join!(tabs, frost, server)
            }),
        )
        .await
        .unwrap();
        assert!(frost.is_ok());
        assert!(tabs.iter().all(std::result::Result::is_ok));
    }
    #[tokio::test]
    async fn fleet_panic_freezes_the_hub_machine_while_shared_state_is_locked() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let directory = tempfile::tempdir().unwrap();
        let identity = directory.path().join("identity.json");
        let socket = directory.path().join("control.sock");
        std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let inbox: Shared = Arc::default();
        let _held = inbox.lock().await;
        let client = LOCAL_PATHS.scope((identity, socket), panic_all(inbox.clone(), "hub".into()));
        let server = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            assert_eq!(bytes, br#"["panic"]"#);
            stream
                .write_all(br#"{"result":{"frozen":true}}"#)
                .await
                .unwrap();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(client, server)
        })
        .await
        .unwrap();
        // Frozen here, and honest that the rest of the fleet was not reached.
        let (status, message) = result.unwrap_err();
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(message.contains("Freeze them from their consoles"));
        assert!(message.contains(r#""frozen":true"#));
    }
    #[tokio::test]
    async fn login_is_session_scoped_ephemeral_and_not_cached() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let directory = tempfile::tempdir().unwrap();
        let identity = directory.path().join("identity.json");
        let socket = directory.path().join("control.sock");
        std::fs::write(&identity, r#"{"node_id":"a"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let inbox: Shared = Arc::default();
        let app = router_session(inbox.clone(), "/unused".into(), 0);
        let client = LOCAL_PATHS.scope((identity, socket), async {
            app.oneshot(
                Request::builder()
                    .uri("/owner/nodes/a/model-login")
                    .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
        });
        let server = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                json!([
                    "model-login",
                    "poll",
                    veg_common::identity::digest_hex("ab".repeat(32).as_bytes())
                ])
            );
            stream
                .write_all(
                    json!({"result":{"state":"waiting","code":"SYNTHETIC-CODE"}})
                        .to_string()
                        .as_bytes(),
                )
                .await
                .unwrap();
        };
        let (response, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            tokio::join!(client, server)
        })
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let i = inbox.lock().await;
        assert!(i.requests.is_empty() && i.telemetry.is_empty() && i.relay.pending.is_empty());
    }
}

#[cfg(test)]
mod approval_expiry_tests {
    use super::*;

    fn deletion(id: u8) -> veg_common::authz::Operation {
        veg_common::authz::Operation {
            kind: "workspace-delete".into(),
            node: "node-a".into(),
            target: "demo".into(),
            parameters: std::collections::BTreeMap::default(),
            id: [id; 32],
            expires: u64::try_from(crate::rollup::now()).unwrap() + 300,
        }
    }

    fn pending(operation: &veg_common::authz::Operation) -> Value {
        json!({"operation":operation,"digest":veg_common::identity::hex(&operation.digest())})
    }

    #[tokio::test]
    async fn deletion_dismissal_removes_only_the_exact_owner_queue_item() {
        use axum::body::Body;
        use tower::ServiceExt;

        let state: Shared = Arc::default();
        let mut old = deletion(1);
        old.expires = 1;
        let old = pending(&old);
        let replacement = pending(&deletion(2));
        state.lock().await.requests.extend([
            ("node-a".into(), old.clone()),
            ("node-a".into(), replacement.clone()),
        ]);
        let app = router_session(state.clone(), "/unused".into(), 0);
        let post = |body: Value, owner| {
            let mut request = Request::builder()
                .method("POST")
                .uri("/owner/approvals/dismiss")
                .header("content-type", "application/json");
            if owner {
                request = request.header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)));
            }
            app.clone()
                .oneshot(request.body(Body::from(body.to_string())).unwrap())
        };
        assert_eq!(
            post(old.clone(), false).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        let mut mismatched = old.clone();
        mismatched["digest"] = replacement["digest"].clone();
        assert_ne!(
            post(mismatched, true).await.unwrap().status(),
            StatusCode::OK
        );
        assert_eq!(
            approvals(State(state.clone()))
                .await
                .0
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            post(old.clone(), true).await.unwrap().status(),
            StatusCode::OK
        );
        assert_eq!(post(old, true).await.unwrap().status(), StatusCode::OK);
        let rows = approvals(State(state.clone())).await.0;
        assert_eq!(rows.as_array().unwrap().len(), 1);
        assert_eq!(rows[0]["canonical"], replacement);
        assert!(state.lock().await.relay.pending.is_empty());
    }

    #[tokio::test]
    async fn deletion_confirmation_survives_the_owner_request_disconnecting() {
        let state: Shared = Arc::default();
        let operation = deletion(3);
        {
            let mut inbox = state.lock().await;
            inbox.requests.push(("node-a".into(), pending(&operation)));
            inbox
                .relay
                .seen
                .insert("node-a".into(), crate::rollup::now());
        }
        let request = tokio::spawn(approve(
            State(state.clone()),
            Json(Approval {
                operation,
                assertion: json!({}),
            }),
        ));
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            let command = loop {
                let cmd =
                    crate::aggregate::exchange(&mut *state.lock().await, "node-a", &Value::Null);
                if !cmd.is_null() {
                    break cmd;
                }
                tokio::task::yield_now().await;
            };
            assert_eq!(command["args"][0], "apply");
            request.abort();
            assert!(request.await.unwrap_err().is_cancelled());
            {
                let mut inbox = state.lock().await;
                let id = command["id"].as_u64().unwrap();
                assert!(!inbox.relay.pending[&id].2.is_closed());
                let reply = json!({"id":id,"result":{"status":"applied"}});
                assert!(crate::aggregate::exchange(&mut inbox, "node-a", &reply).is_null());
            }
            while !state.lock().await.requests.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn local_apply_diagnostics_are_closed_before_reaching_the_browser() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let identity = dir.path().join("identity.json");
        let socket = dir.path().join("node.sock");
        std::fs::write(&identity, r#"{"node_id":"local"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let state: Shared = Arc::default();
        let operation = veg_common::authz::Operation {
            kind: "workspace-create".into(),
            node: "local".into(),
            target: "demo".into(),
            parameters: std::collections::BTreeMap::default(),
            id: [2; 32],
            expires: u64::try_from(crate::rollup::now()).unwrap() + 300,
        };
        state
            .lock()
            .await
            .requests
            .push(("local".into(), json!({"operation":operation})));
        let server = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap()[0], "apply");
            stream
                .write_all(br#"{"error":"private /etc/secret token=hidden"}"#)
                .await
                .unwrap();
        };
        let client = LOCAL_PATHS.scope(
            (identity, socket),
            approve(
                State(state),
                Json(Approval {
                    operation,
                    assertion: json!({}),
                }),
            ),
        );
        let ((), result) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            tokio::join!(server, client)
        })
        .await
        .unwrap();
        let (status, message) = result.unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(message.starts_with("The workspace could not be created:"));
        assert!(!message.contains("secret"));
        assert!(!message.contains("hidden"));
    }
    #[tokio::test]
    async fn marks_expired_inbox_items_and_refuses_before_transport() {
        let state: Shared = Arc::default();
        let mut operation = veg_common::authz::Operation {
            kind: "workspace-create".into(),
            node: "local".into(),
            target: "demo".into(),
            parameters: std::collections::BTreeMap::default(),
            id: [1; 32],
            expires: 1,
        };
        state
            .lock()
            .await
            .requests
            .push(("local".into(), json!({"operation": operation})));
        operation.expires = u64::try_from(crate::rollup::now()).unwrap() + 300;
        state
            .lock()
            .await
            .requests
            .push(("local".into(), json!({"operation": operation})));
        let rows = approvals(State(state.clone())).await.0;
        assert_eq!(rows[0]["expired"], true);
        assert_eq!(rows[1]["expired"], false);
        operation.expires = 1;
        let (status, message) = approve(
            State(state),
            Json(Approval {
                operation,
                assertion: json!({}),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(message.contains("approval expired"));
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum WorkspaceKind {
    Windows,
}
#[derive(Deserialize)]
struct WorkspaceQuery {
    kind: Option<WorkspaceKind>,
    /// Stop only: cut the power instead of asking the workspace to shut down.
    #[serde(default)]
    force: bool,
}

async fn start_workspace(
    State(s): State<Shared>,
    Path((n, name)): Path<(String, String)>,
    Query(query): Query<WorkspaceQuery>,
) -> Result<Value> {
    workspace_action(s, n, name, "start", query).await
}
async fn stop_workspace(
    State(s): State<Shared>,
    Path((n, name)): Path<(String, String)>,
    Query(query): Query<WorkspaceQuery>,
) -> Result<Value> {
    let action = if query.force { "power-off" } else { "stop" };
    workspace_action(s, n, name, action, query).await
}
async fn workspace_action(
    s: Shared,
    n: String,
    name: String,
    action: &str,
    query: WorkspaceQuery,
) -> Result<Value> {
    if !veg_common::validation::valid_dns(&name, false)
        || name.contains('.')
        || name.len() > 40
        || !name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
    {
        return Err(error("invalid workspace name"));
    }
    let prefix = match query.kind {
        Some(WorkspaceKind::Windows) => "windows",
        None => "workspace",
    };
    let verb = format!("{prefix}-{action}");
    let waiting = lifecycle::begin(&n, &name, if action == "start" { "start" } else { "stop" });
    // Wait in a task of its own: the machine carries on when the owner's request goes away,
    // and the wait must stay listed until the machine answers.
    let value = tokio::spawn(async move {
        let result = node(s, n, vec![verb, name]).await;
        drop(waiting);
        result
    })
    .await
    .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, String::new()))
    .and_then(|result| result)
    .map_err(|(code, _)| {
        let message = if action == "power-off" && code == StatusCode::CONFLICT {
            // A machine on an older release does not know the request.
            "Nothing was turned off. Update this machine first, then try again."
        } else {
            "Workspace result unknown. Refresh its state before trying again."
        };
        (code, message.into())
    })?;
    workspace_result(value)
}
fn workspace_result(value: Json<Value>) -> Result<Value> {
    let (code, message) = match value["status"].as_str() {
        Some("ok") => return Ok(value),
        Some("busy") => (
            StatusCode::CONFLICT,
            "This machine is busy with another workspace operation. Try again shortly.",
        ),
        Some("not_found") => (
            StatusCode::NOT_FOUND,
            "Workspace not found. Refresh the workspace list.",
        ),
        Some("already_running") => (StatusCode::CONFLICT, "This workspace is already running."),
        Some("still_running") => (
            StatusCode::CONFLICT,
            "This workspace did not shut down in time and is still running. Try again, or open it and choose Turn off now under More actions.",
        ),
        Some("task_paused") => (
            StatusCode::CONFLICT,
            "This workspace's task is paused. Clear the pause on the machine's sheet, under Frost and thaw, with your passkey before starting it.",
        ),
        Some("upgrade_required") => (
            StatusCode::CONFLICT,
            "This workspace needs a configuration upgrade. On the machine, run sudo veg-node workspace upgrade with the workspace name, then start it again.",
        ),
        Some("isolation_changed") => (
            StatusCode::CONFLICT,
            "This Windows VM's isolation configuration changed. On its machine, inspect the Incus VM's devices and security settings before starting it.",
        ),
        // Every other failure, a start that broke late included: the cause is not known here.
        _ => (
            StatusCode::CONFLICT,
            "This machine reported a problem with the operation. Check the workspace's state before trying again.",
        ),
    };
    Err((code, message.into()))
}

#[cfg(test)]
mod workspace_lifecycle_tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    #[tokio::test]
    #[allow(clippy::too_many_lines)] // One table of results.
    async fn owner_workspace_actions_relay_closed_results() {
        for action in ["start", "stop", "power-off"] {
            for (status, expected) in [
                ("ok", 200),
                ("busy", 409),
                ("still_running", 409),
                ("not_found", 404),
                ("already_running", 409),
                ("task_paused", 409),
                ("upgrade_required", 409),
                ("private secret", 409),
                ("unknown to an older release", 409),
            ] {
                let inbox: Shared = Arc::default();
                inbox
                    .lock()
                    .await
                    .relay
                    .seen
                    .insert("a".into(), crate::rollup::now());
                let app = router_session(inbox.clone(), "/unused".into(), 0);
                let query = if status == "ok" { "?kind=windows" } else { "?" };
                let path = if action == "power-off" {
                    format!("stop{query}&force=true")
                } else {
                    format!("{action}{query}")
                };
                let uri = format!("/owner/nodes/a/workspaces/demo/{path}");
                let call = tokio::spawn(async move {
                    app.oneshot(
                        Request::builder()
                            .method("POST")
                            .uri(uri)
                            .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
                            .body(Body::empty())
                            .unwrap(),
                    )
                    .await
                    .unwrap()
                });
                let command = loop {
                    let mut i = inbox.lock().await;
                    let c = crate::aggregate::exchange(&mut i, "a", &json!({}));
                    if !c.is_null() {
                        break c;
                    }
                    drop(i);
                    tokio::task::yield_now().await;
                };
                assert_eq!(
                    command["args"],
                    json!([
                        format!(
                            "{}-{action}",
                            if status == "ok" {
                                "windows"
                            } else {
                                "workspace"
                            }
                        ),
                        "demo"
                    ])
                );
                crate::aggregate::exchange(
                    &mut *inbox.lock().await,
                    "a",
                    &if status.starts_with("unknown") {
                        json!({"id":command["id"],"result":{"error":"control refused"}})
                    } else {
                        json!({"id":command["id"],"result":{"status":status,"workspace":"demo"}})
                    },
                );
                let response = call.await.unwrap();
                assert_eq!(response.status().as_u16(), expected);
                let body = to_bytes(response.into_body(), 16384).await.unwrap();
                let said = String::from_utf8_lossy(&body);
                assert!(!said.contains("secret"));
                if status.starts_with("unknown") {
                    assert_eq!(
                        said.contains("Update this machine first"),
                        action == "power-off"
                    );
                }
                if status == "still_running" {
                    assert!(said.contains("Turn off now"));
                }
                if status == "task_paused" {
                    // Canopy names that part of the machine's sheet "Frost and thaw".
                    assert!(
                        said.contains(
                            "Clear the pause on the machine's sheet, under Frost and thaw"
                        )
                    );
                }
                if status == "private secret" {
                    // The cause is unknown: a start that broke late is not a refusal, and
                    // nothing says the configuration is at fault.
                    assert!(said.contains("reported a problem"));
                    assert!(!said.contains("refused") && !said.contains("configuration"));
                }
                if status == "upgrade_required" {
                    assert!(String::from_utf8_lossy(&body).contains("configuration upgrade"));
                }
            }
        }
    }
    #[tokio::test]
    async fn a_start_stays_listed_after_its_request_goes_away() {
        let node = "waits-after-request";
        let inbox: Shared = Arc::default();
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert(node.into(), crate::rollup::now());
        let request = |method: &str, path: &str| {
            let app = router_session(inbox.clone(), "/unused".into(), 0);
            let request = Request::builder()
                .method(method)
                .uri(format!("/owner/nodes/{node}/{path}"))
                .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
                .body(Body::empty())
                .unwrap();
            tokio::spawn(async move { app.oneshot(request).await.unwrap() })
        };
        let next_command = || async {
            loop {
                let command =
                    crate::aggregate::exchange(&mut *inbox.lock().await, node, &json!({}));
                if !command.is_null() {
                    break command;
                }
                tokio::task::yield_now().await;
            }
        };

        let start = request("POST", "workspaces/demo/start");
        let starting = next_command().await;
        assert_eq!(starting["args"], json!(["workspace-start", "demo"]));
        // The owner reloads the page: their request ends, the machine carries on.
        start.abort();
        let _ = start.await;

        let status = request("GET", "start-work");
        let asked = next_command().await;
        assert_eq!(asked["args"], json!(["start-work-status"]));
        crate::aggregate::exchange(
            &mut *inbox.lock().await,
            node,
            &json!({"id":asked["id"],"result":{"workspaces":[{"name":"demo","state":"Running"}]}}),
        );
        let body = to_bytes(status.await.unwrap().into_body(), 16384)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["workspaces"][0]["name"], "demo");
        assert_eq!(body["operations"].as_array().unwrap().len(), 1);
        assert_eq!(body["operations"][0]["workspace"], "demo");
        assert_eq!(body["operations"][0]["action"], "start");
        assert!(body["operations"][0]["started_at"].as_i64().unwrap() > 0);

        // The machine finishes; nothing is waited on any more.
        crate::aggregate::exchange(
            &mut *inbox.lock().await,
            node,
            &json!({"id":starting["id"],"result":{"status":"ok","workspace":"demo"}}),
        );
        while lifecycle::waiting(node) != json!([]) {
            tokio::task::yield_now().await;
        }

        // A stop ends while the machine's answer to "what is running?" is on its way. That
        // answer still says Running, so it must come with the stop that explains it.
        let stop = request("POST", "workspaces/demo/stop");
        let stopping = next_command().await;
        assert_eq!(stopping["args"], json!(["workspace-stop", "demo"]));
        let status = request("GET", "start-work");
        let asked = next_command().await;
        crate::aggregate::exchange(
            &mut *inbox.lock().await,
            node,
            &json!({"id":stopping["id"],"result":{"status":"ok","workspace":"demo"}}),
        );
        stop.await.unwrap();
        assert_eq!(lifecycle::waiting(node), json!([]));
        crate::aggregate::exchange(
            &mut *inbox.lock().await,
            node,
            &json!({"id":asked["id"],"result":{"workspaces":[{"name":"demo","state":"Running"}]}}),
        );
        let body = to_bytes(status.await.unwrap().into_body(), 16384)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["workspaces"][0]["state"], "Running");
        assert_eq!(body["operations"][0]["action"], "stop");
    }
    #[tokio::test]
    async fn workspace_actions_require_owner_session_and_strict_names() {
        for action in ["start", "stop"] {
            let app = router_session(Arc::default(), "/unused".into(), 0);
            let response = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/owner/nodes/a/workspaces/demo/{action}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            for name in ["Demo", "demo-", "a.b"] {
                assert_eq!(
                    workspace_action(
                        Arc::default(),
                        "a".into(),
                        name.into(),
                        action,
                        WorkspaceQuery {
                            kind: None,
                            force: false
                        }
                    )
                    .await
                    .unwrap_err()
                    .0,
                    StatusCode::BAD_REQUEST
                );
            }
        }
    }
}

pub(crate) async fn sync_network_controls(s: &Shared) -> Result<Value> {
    let identity: Value =
        serde_json::from_slice(&std::fs::read(local_paths().0).map_err(error)?).map_err(error)?;
    let hub = identity["node_id"]
        .as_str()
        .ok_or_else(|| error("hub identity unavailable"))?
        .to_owned();
    let local = local_node(hub.clone(), vec!["network-control-addresses".into()]).await?;
    let mut addresses: std::collections::BTreeSet<std::net::Ipv4Addr> =
        serde_json::from_value(local["addresses"].clone()).map_err(error)?;
    let mut nodes = Vec::new();
    // Decision 79: enrolled node addresses also form the peer SSH relay directory.
    let mut peers = Vec::new();
    {
        let inbox = s.lock().await;
        if let Some(adoption) = &inbox.adoption {
            let adoption = adoption.lock().map_err(error)?;
            let enrolled = adoption.enrolled().map_err(error)?;
            for machine in adoption.list().map_err(error)? {
                let id = format!("node-{}", &machine.fingerprint[..58]);
                if enrolled.contains(&id) && id != hub {
                    if let Some(std::net::SocketAddr::V4(address)) = machine.address {
                        addresses.insert(*address.ip());
                        peers.push(json!({"node":id,"address":address.ip()}));
                    }
                    nodes.push(id);
                }
            }
        }
    }
    let body = serde_json::to_string(&addresses).map_err(error)?;
    let peers = json!(peers).to_string();
    let _ = local_node(
        hub.clone(),
        vec!["network-controls-sync".into(), body.clone()],
    )
    .await?;
    let _ = local_node(hub, vec!["workspace-peers-sync".into(), peers.clone()]).await;
    let mut pending = tokio::task::JoinSet::new();
    for id in nodes {
        let state = s.clone();
        let body = body.clone();
        let peers = peers.clone();
        pending.spawn(async move {
            let _ = node(
                state.clone(),
                id.clone(),
                vec!["workspace-peers-sync".into(), peers],
            )
            .await;
            node(state, id, vec!["network-controls-sync".into(), body]).await
        });
        if pending.len() >= 8 {
            let _ = pending.join_next().await;
        }
    }
    while pending.join_next().await.is_some() {}
    Ok(Json(json!(addresses)))
}

async fn workspace_network_show(
    State(s): State<Shared>,
    Path((n, name)): Path<(String, String)>,
    Query(query): Query<WorkspaceQuery>,
) -> Result<Value> {
    let verb = match query.kind {
        Some(WorkspaceKind::Windows) => "windows-network-show",
        None => "workspace-network-show",
    };
    node(s, n, vec![verb.into(), name]).await
}
async fn windows_initial_password(
    State(s): State<Shared>,
    Path((node_id, name)): Path<(String, String)>,
) -> Result<Value> {
    node(s, node_id, vec!["windows-initial-password".into(), name]).await
}
async fn workspace_network_set(
    State(s): State<Shared>,
    Path((n, name)): Path<(String, String)>,
    Query(query): Query<WorkspaceQuery>,
    Json(policy): Json<Value>,
) -> Result<Value> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Policy {
        other_workspaces: bool,
        local_network: bool,
        internet: bool,
    }
    let parsed: Policy =
        serde_json::from_value(policy.clone()).map_err(|_| error("invalid network policy"))?;
    let policy = json!({"other_workspaces":parsed.other_workspaces,"local_network":parsed.local_network,"internet":parsed.internet});
    let addresses = sync_network_controls(&s).await?.0;
    let mut body = json!({"workspace":name,"policy":policy,"control_addresses":addresses});
    if matches!(query.kind, Some(WorkspaceKind::Windows)) {
        body["windows"] = json!(true);
    }
    node(s, n, vec!["workspace-network-set".into(), body.to_string()]).await
}

async fn t3_connect(
    State(s): State<Shared>,
    Path(n): Path<String>,
    Json(v): Json<Value>,
) -> Result<Value> {
    // Decision 79: owner-session toggle without a passkey; the node stops the
    // workspace and applies the same T3 Connect exception.
    node(s, n, vec!["t3-connect-set".into(), v.to_string()]).await
}

async fn delete_workspace(
    State(s): State<Shared>,
    Path(n): Path<String>,
    Json(v): Json<Value>,
) -> Result<Value> {
    prepare(s, n, vec!["prepare-workspace-delete".into(), v.to_string()]).await
}

#[cfg(test)]
mod workspace_delete_tests {
    use super::*;
    use tower::ServiceExt;
    #[tokio::test]
    async fn delete_prepare_requires_owner_session() {
        let response = router_session(Arc::default(), "/unused".into(), 0)
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/owner/nodes/a/workspace-delete")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"workspace":"demo"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    #[tokio::test]
    async fn delete_prepare_relays_only_to_owner_control_and_closes_errors() {
        let inbox: Shared = Arc::default();
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert("a".into(), crate::rollup::now());
        let app = router_session(inbox.clone(), "/unused".into(), 0);
        let call = tokio::spawn(async move {
            app.oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/owner/nodes/a/workspace-delete")
                    .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"workspace":"demo"}"#))
                    .unwrap(),
            )
            .await
            .unwrap()
        });
        let command = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let mut i = inbox.lock().await;
                let command = crate::aggregate::exchange(&mut i, "a", &json!({}));
                if !command.is_null() {
                    break command;
                }
                drop(i);
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            command["args"],
            json!(["prepare-workspace-delete", r#"{"workspace":"demo"}"#])
        );
        crate::aggregate::exchange(
            &mut *inbox.lock().await,
            "a",
            &json!({"id":command["id"],"result":{"error":"token=secret /etc/private"}}),
        );
        let response = call.await.unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = axum::body::to_bytes(response.into_body(), 16384)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(
            text.contains("The workspace could not be deleted"),
            "{text}"
        );
        assert!(!text.contains("secret") && !text.contains("/etc/private"));
    }
    #[test]
    fn delete_errors_never_expose_node_diagnostics() {
        let safe = veg_common::validation::approval_message(
            "workspace-delete",
            "token=secret /etc/private",
        );
        assert_eq!(
            safe,
            "The workspace could not be deleted: the machine could not complete the operation. Check its state before creating another request."
        );
    }
}

#[cfg(test)]
mod models_tests {
    use super::*;
    #[tokio::test]
    async fn account_operations_target_the_hub_and_redact_transport() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let identity = dir.path().join("identity.json");
        let socket = dir.path().join("control.sock");
        std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let server = async {
            for action in ["list", "remove"] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).await.unwrap();
                let args: Vec<String> = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(
                    args,
                    vec![
                        "model-login".to_string(),
                        action.into(),
                        veg_common::identity::digest_hex("ab".repeat(32).as_bytes())
                    ]
                );
                stream
                    .write_all(
                        br#"{"result":{"accounts":[],"models":[],"models_available":false}}"#,
                    )
                    .await
                    .unwrap();
            }
        };
        let client = LOCAL_PATHS.scope((identity, socket), async {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                "cookie",
                format!("__Host-veg-owner={}", "ab".repeat(32))
                    .parse()
                    .unwrap(),
            );
            for action in ["list", "remove"] {
                let response = models_action(Arc::default(), headers.clone(), action)
                    .await
                    .unwrap();
                assert_eq!(response.0["accounts"], json!([]));
            }
        });
        tokio::join!(server, client);
    }
}

#[cfg(test)]
mod workspace_network_tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tower::ServiceExt;

    #[tokio::test]
    async fn windows_initial_password_requires_owner_session() {
        let response = router_session(Arc::default(), "/unused".into(), 0)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/owner/nodes/a/workspaces/win-example/windows-initial-password")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    #[tokio::test]
    async fn network_mutation_pins_root_addresses_and_refuses_browser_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let identity = dir.path().join("identity.json");
        std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
        let socket = dir.path().join("control.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        LOCAL_PATHS.scope((identity,socket), async {
            let server = async {
                for verb in ["network-control-addresses","network-controls-sync","workspace-peers-sync","workspace-network-set"] {
                    let (mut stream,_) = listener.accept().await.unwrap();
                    let mut bytes = Vec::new();
                    stream.read_to_end(&mut bytes).await.unwrap();
                    let args: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(args[0],verb);
                    if verb == "workspace-network-set" {
                        let body: Value = serde_json::from_str(args[1].as_str().unwrap()).unwrap();
                        assert_eq!(body["control_addresses"],json!(["93.184.216.34","192.168.1.2"]));
                        assert_eq!(body["workspace"],"demo");
                    }
                    if verb == "workspace-peers-sync" {
                        assert_eq!(args[1], "[]");
                    }
                    let result = if verb == "network-control-addresses" {json!({"addresses":["192.168.1.2","93.184.216.34"]})} else {json!({"policy":{"other_workspaces":false,"local_network":true,"internet":true},"restart_required":true})};
                    stream.write_all(json!({"result":result}).to_string().as_bytes()).await.unwrap();
                }
            };
            let client = workspace_network_set(State(Arc::default()),Path(("hub".into(),"demo".into())),Query(WorkspaceQuery { kind: None, force: false }),Json(json!({"other_workspaces":false,"local_network":true,"internet":true})));
            let ((),result) = tokio::time::timeout(std::time::Duration::from_secs(3), async {tokio::join!(server,client)}).await.unwrap();
            assert!(result.is_ok(),"{result:?}");
            assert!(workspace_network_set(State(Arc::default()),Path(("hub".into(),"demo".into())),Query(WorkspaceQuery { kind: None, force: false }),Json(json!({"other_workspaces":false,"local_network":true,"internet":true,"control_addresses":[]}))).await.is_err());
        }).await;
    }
}

async fn t3_login_action(
    s: Shared,
    n: String,
    workspace: String,
    headers: axum::http::HeaderMap,
    action: &str,
) -> Result<Value> {
    let token =
        crate::owner::session_token(&headers).ok_or_else(|| error("owner session required"))?;
    let owner = veg_common::identity::digest_hex(token.as_bytes());
    let value = node(
        s,
        n,
        vec!["t3-login".into(), workspace, action.into(), owner],
    )
    .await?;
    if value.0.get("error").is_some() {
        return Err(error("T3 login busy or unavailable"));
    }
    Ok(value)
}
async fn t3_login_poll(
    State(s): State<Shared>,
    Path((n, workspace)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
) -> Result<Value> {
    t3_login_action(s, n, workspace, headers, "poll").await
}
async fn t3_login_start(
    State(s): State<Shared>,
    Path((n, workspace)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
) -> Result<Value> {
    t3_login_action(s, n, workspace, headers, "start").await
}
async fn t3_login_cancel(
    State(s): State<Shared>,
    Path((n, workspace)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
) -> Result<Value> {
    t3_login_action(s, n, workspace, headers, "cancel").await
}

#[cfg(test)]
#[tokio::test]
async fn provider_keys_and_callbacks_never_enter_the_remote_node_relay() {
    let directory = tempfile::tempdir().unwrap();
    let identity = directory.path().join("identity.json");
    std::fs::write(&identity, r#"{"node_id":"local-hub"}"#).unwrap();
    let socket = directory.path().join("unused.sock");
    let state: Shared = Arc::default();
    LOCAL_PATHS
        .scope((identity, socket), async {
            for action in [
                "key:opencode-go:fixture-key",
                "callback:http://localhost:54545/oauth-callback?code=fixture&state=fixture",
                "start",
            ] {
                let result = login_action(
                    state.clone(),
                    "remote-node".into(),
                    axum::http::HeaderMap::new(),
                    action,
                )
                .await;
                assert_eq!(
                    result.unwrap_err().1,
                    "provider accounts are managed on the hub"
                );
            }
            assert!(state.lock().await.relay.pending.is_empty());
        })
        .await;
}
