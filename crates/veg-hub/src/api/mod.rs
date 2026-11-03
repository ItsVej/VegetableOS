//! Loopback owner plane; sessions transport assertions, never authorize nodes.
use crate::{
    authz::{self, Listener, Principal, Route},
    nodeapi::Inbox,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::Arc;
use tokio::sync::Mutex;

mod updates;

pub const ROUTES: &[(&str, &str)] = &[
    ("get", "/owner/status"),
    ("get", "/owner/updates"),
    ("post", "/owner/updates"),
    ("post", "/owner/updates/packages"),
    ("get", "/owner/nodes"),
    ("get", "/owner/ledgers"),
    ("get", "/owner/nodes/{node}/bot"),
    ("post", "/owner/nodes/{node}/bot"),
    ("get", "/owner/metrics"),
    ("get", "/owner/nodes/{node}/metrics"),
    ("get", "/owner/nodes/{node}/workspaces/{workspace}/metrics"),
    ("get", "/owner/approvals"),
    ("post", "/owner/approvals"),
    ("get", "/owner/tasks"),
    ("get", "/owner/nodes/{node}/paused-tasks"),
    ("get", "/owner/completions"),
    ("get", "/owner/nodes/{node}/templates"),
    ("post", "/owner/nodes/{node}/templates/{name}"),
    ("post", "/owner/nodes/{node}/panic"),
    ("post", "/owner/panic"),
    ("post", "/owner/nodes/{node}/thaw"),
    ("post", "/owner/nodes/{node}/tasks/{task}/clear-pause"),
    ("get", "/owner/openapi.json"),
];
type Shared = Arc<Mutex<Inbox>>;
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
            ("get", "/owner/updates") => get(updates::plan),
            ("post", "/owner/updates") => post(updates::prepare),
            ("post", "/owner/updates/packages") => post(updates::packages),
            ("get", "/owner/nodes/{node}/bot") => get(bot_status),
            ("post", "/owner/nodes/{node}/bot") => post(bot_request),
            ("get", "/owner/status") => get(|| async { Json(json!({"status":"ok"})) }),
            ("get", "/owner/nodes") => get(nodes),
            ("get", "/owner/ledgers") => get(ledgers),
            ("get", "/owner/metrics") => get(metric_nodes),
            ("get", "/owner/nodes/{node}/metrics") => get(node_metrics),
            ("get", "/owner/nodes/{node}/workspaces/{workspace}/metrics") => get(workspace_metrics),
            ("get", "/owner/approvals") => get(approvals),
            ("post", "/owner/approvals") => post(approve),
            ("get", "/owner/tasks") => get(tasks),
            ("get", "/owner/nodes/{node}/paused-tasks") => get(paused_tasks),
            ("get", "/owner/completions") => get(completions),
            ("get", "/owner/nodes/{node}/templates") => get(templates),
            ("post", "/owner/nodes/{node}/templates/{name}") => post(template),
            ("post", "/owner/nodes/{node}/panic") => post(panic_node),
            ("post", "/owner/panic") => post(panic_fleet),
            ("post", "/owner/nodes/{node}/thaw") => post(thaw),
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
                next.run(request).await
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
                json!({"node":id,"name":machine.name,"state":if enrolled.contains(&id) && !matches!(machine.state.as_str(), "Ready" | "Offline") { "Offline" } else { machine.state.as_str() }}),
            );
        }
    }
    if let Ok(bytes) = std::fs::read("/var/lib/vegetableos-hub-public/identity.json")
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
            .or_insert_with(|| json!({"node":id,"name":id}));
        row["state"] = json!(if crate::rollup::now().saturating_sub(*seen) >= 120 {
            "Offline"
        } else {
            "Ready"
        });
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
            "/owner/updates"
            | "/owner/approvals"
            | "/owner/nodes"
            | "/owner/ledgers"
            | "/owner/nodes/{node}/bot"
            | "/owner/metrics"
            | "/owner/nodes/{node}/metrics"
            | "/owner/nodes/{node}/workspaces/{workspace}/metrics"
            | "/owner/tasks"
            | "/owner/nodes/{node}/paused-tasks"
            | "/owner/completions"
            | "/owner/nodes/{node}/templates"
            | "/owner/openapi.json",
        ) => Route::OwnerRead,
        ("POST", "/owner/approvals") => Route::RelayAssertion,
        (
            "POST",
            "/owner/updates"
            | "/owner/updates/packages"
            | "/owner/nodes/{node}/bot"
            | "/owner/nodes/{node}/templates/{name}"
            | "/owner/nodes/{node}/thaw"
            | "/owner/nodes/{node}/tasks/{task}/clear-pause",
        ) => Route::PrepareOperation,
        ("POST", "/owner/panic" | "/owner/nodes/{node}/panic") => Route::Panic,
        _ => Route::Unknown,
    }
}
/// P4T1 enrolls only the local node. Never derive SSH destinations from request data.
pub(crate) async fn node(inbox: Shared, node: String, args: Vec<String>) -> Result<Value> {
    let local = std::fs::read("/var/lib/vegetableos-hub-public/identity.json")
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    if local.as_ref().and_then(|v| v["node_id"].as_str()) != Some(node.as_str()) {
        return crate::aggregate::dispatch(inbox, node, args).await;
    }
    local_node(node, args).await
}
// Local-only control transport, also used before the first owner is registered.
pub(crate) async fn local_node(node: String, args: Vec<String>) -> Result<Value> {
    tokio::task::spawn_blocking(move || {
        let identity: Value = serde_json::from_slice(
            &std::fs::read("/var/lib/vegetableos-hub-public/identity.json").map_err(error)?,
        )
        .map_err(error)?;
        if identity["node_id"] != node {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "no enrolled transport for node".into(),
            ));
        }
        let mut socket =
            std::os::unix::net::UnixStream::connect("/run/vegetableos/node-control.sock")
                .map_err(error)?;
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
    Json(json!(
        inbox
            .requests
            .iter()
            .map(|(node, body)| json!({"node":node,"canonical":body}))
            .collect::<Vec<_>>()
    ))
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
    let result = node(
        s.clone(),
        op.node.clone(),
        vec!["apply".into(), canonical.to_string()],
    )
    .await?;
    s.lock()
        .await
        .requests
        .retain(|(n, v)| n != &op.node || v["operation"] != canonical["operation"]);
    Ok(result)
}
async fn prepare(s: Shared, node_id: String, args: Vec<String>) -> Result<Value> {
    let pending = node(s.clone(), node_id.clone(), args).await?;
    let mut inbox = s.lock().await;
    if inbox.requests.len() >= 128 {
        return Err((StatusCode::TOO_MANY_REQUESTS, "queue full".into()));
    }
    let operation: veg_common::authz::Operation =
        serde_json::from_value(pending.0["operation"].clone()).map_err(error)?;
    let push = inbox.push.clone();
    inbox.requests.push((node_id, pending.0.clone()));
    drop(inbox);
    if let Some(push) = push {
        tokio::task::spawn_blocking(move || {
            let _ = push.notify(crate::push::Event::Approval(operation.id));
        });
    }
    Ok(pending)
}
async fn paused_tasks(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    node(s, n, vec!["paused-tasks".into()]).await
}
async fn templates(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    node(s, n, vec!["templates".into()]).await
}
async fn template(
    State(s): State<Shared>,
    Path((n, name)): Path<(String, String)>,
    Json(v): Json<Value>,
) -> Result<Value> {
    if !v.is_object() {
        return Err(error("template must be an object"));
    }
    prepare(s, n, vec!["prepare-template".into(), name, v.to_string()]).await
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
    let mut nodes: std::collections::BTreeSet<String> =
        s.lock().await.telemetry.keys().cloned().collect();
    if let Some(hub) = &s.lock().await.adoption {
        nodes.extend(hub.lock().map_err(error)?.enrolled().map_err(error)?);
    }
    nodes.insert(
        identity["node_id"]
            .as_str()
            .ok_or_else(|| error("identity"))?
            .into(),
    );
    panic_nodes(s, nodes).await
}
async fn panic_nodes(s: Shared, nodes: std::collections::BTreeSet<String>) -> Result<Value> {
    let mut results = Vec::new();
    let mut failed = false;
    let mut pending = tokio::task::JoinSet::new();
    for n in nodes {
        let s = s.clone();
        pending.spawn(async move {
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(9),
                node(s, n.clone(), vec!["panic".into()]),
            )
            .await
            .unwrap_or_else(|_| {
                Err((
                    StatusCode::GATEWAY_TIMEOUT,
                    "outcome unknown; do not automatically retry".into(),
                ))
            });
            (n, result)
        });
    }
    while let Some(result) = pending.join_next().await {
        let (n, result) = result.map_err(error)?;
        match result {
            Ok(v) => results.push(json!({"node":n,"result":v.0})),
            Err((_, e)) => {
                failed = true;
                results.push(json!({"node":n,"error":e}));
            }
        }
    }
    if failed {
        Err((StatusCode::SERVICE_UNAVAILABLE, json!(results).to_string()))
    } else {
        Ok(Json(json!(results)))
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

async fn bot_status(State(s): State<Shared>, Path(n): Path<String>) -> Result<Value> {
    node(s, n, vec!["bot-status".into()]).await
}
async fn bot_request(
    State(s): State<Shared>,
    Path(n): Path<String>,
    Json(v): Json<Value>,
) -> Result<Value> {
    // The node validates, pins and persists the exact desired team configuration.
    // There is deliberately no install/apply/approval endpoint here.
    node(s, n, vec!["request-bot".into(), v.to_string()]).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;
    #[test]
    fn bot_route_classification() {
        assert_eq!(classify("GET", "/owner/nodes/{node}/bot"), Route::OwnerRead);
        assert_eq!(
            classify("POST", "/owner/nodes/{node}/bot"),
            Route::PrepareOperation
        );
    }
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
            for path in ["/owner/status", "/owner/nodes/restore-test-node/templates"] {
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
            ("/owner/nodes/test/bot", false, 403),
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
            panic_nodes(state, ["a-stale".into(), "z-live".into()].into()).await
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
        let s: Shared = Arc::default();
        let n = "remote";
        s.lock()
            .await
            .relay
            .seen
            .insert(n.into(), crate::rollup::now());
        let operation = veg_common::authz::Operation {
            kind: "thaw".into(),
            node: n.into(),
            target: "node".into(),
            parameters: std::collections::BTreeMap::default(),
            id: [9; 32],
            expires: u64::MAX,
        };
        let state = s.clone();
        let task =
            tokio::spawn(
                async move { prepare(state, n.into(), vec!["prepare-thaw".into()]).await },
            );
        let cmd = next(&s, n).await;
        assert_eq!(cmd["args"], json!(["prepare-thaw"]));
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
        assert_eq!(task.await.unwrap().unwrap_err().1, "node refused operation");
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
