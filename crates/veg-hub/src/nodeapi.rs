//! Separate ingress planes; node data is inert, never an approval.
use crate::authz::{self, Listener, Principal, Route};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    routing::{get, post},
};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path as FilePath,
    sync::Arc,
};
use tokio::sync::Mutex;
use veg_common::{identity, tls::FleetTls};

// Fixed-size inboxes: only the latest telemetry and 128 pending requests.
#[derive(Default, Debug)]
pub struct Inbox {
    pub(crate) relay: crate::aggregate::Relay,
    pub(crate) shells: crate::shell::Shells,
    pub(crate) desktops: crate::desktop::Desktops,
    pub(crate) adoption: Option<crate::adopt::Shared>,
    /// Handshakes finished by the node listener, so a self-check can tell a queue from a hang.
    pub(crate) accepted: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) monitoring: Option<Arc<std::sync::Mutex<crate::rollup::Store>>>,
    pub(crate) push: Option<Arc<crate::push::Push>>,
    pub(crate) recovery: Arc<crate::recovery::Recovery>,
    pub(crate) telemetry: BTreeMap<String, serde_json::Value>,
    pub(crate) instruction_delivery: BTreeMap<String, (String, i64)>,
    pub(crate) instruction_status: BTreeMap<String, serde_json::Value>,
    pub(crate) update_rollout: serde_json::Value,
    pub(crate) requests: Vec<(String, serde_json::Value)>,
}
impl Inbox {
    /// Drop what a removed machine left behind.
    pub(crate) fn forget(&mut self, node: &str) {
        self.relay.seen.remove(node);
        self.relay.pending.retain(|_, (n, _, _)| n != node);
        self.telemetry.remove(node);
        self.instruction_delivery.remove(node);
        self.instruction_status.remove(node);
        self.requests.retain(|(n, _)| n != node);
        self.recovery.forget(node);
    }
}
#[derive(Clone, Debug)]
struct Connection {
    listener: Listener,
    principal: Principal,
    inbox: Arc<Mutex<Inbox>>,
}

pub fn router(listener: Listener, principal: Principal, inbox: Arc<Mutex<Inbox>>) -> Router {
    let routes = match listener {
        Listener::Node => Router::new()
            .route(
                "/nodes/{id}/models/{*path}",
                axum::routing::any(model_infer).layer(DefaultBodyLimit::disable()),
            )
            .route("/nodes/{id}/telemetry", post(telemetry))
            .route("/nodes/{id}/control", post(control))
            .route("/nodes/{id}/renew", post(renew))
            .route("/nodes/{id}/shell", post(shell))
            .route(
                "/nodes/{id}/desktop",
                post(desktop).layer(DefaultBodyLimit::max(veg_common::desktop::MAX_FRAME + 256)),
            )
            .route("/nodes/{id}/workspace-ssh-key", post(workspace_ssh_key))
            .route(
                "/nodes/{id}/ledger",
                post(ledger).layer(DefaultBodyLimit::max(8 * 1024 * 1024)),
            )
            .route("/nodes/{id}/metrics", post(metrics))
            .route("/nodes/{id}/hub-messages", post(hub_messages))
            .route("/nodes/{id}/recovery-copy", post(recovery_copy))
            .route("/nodes/{id}/requests", post(request))
            .route("/nodes/{id}/workspace-template", get(template_index))
            .route("/nodes/{id}/workspace-template/{part}", get(template_part)),
        Listener::Owner => Router::new().route("/owner/status", get(owner_status)),
    };
    routes
        .fallback(unknown)
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(Connection {
            listener,
            principal,
            inbox,
        })
}
/// Ask again for every request, so a machine the owner removes stops at once.
pub(crate) fn while_accepted(
    app: Router,
    accepted: impl Fn() -> bool + Clone + Send + Sync + 'static,
) -> Router {
    app.layer(axum::middleware::from_fn(
        move |mut request: axum::extract::Request, next: axum::middleware::Next| {
            let still = Accepted(Arc::new(accepted.clone()));
            async move {
                if !(still.0)() {
                    return Err(StatusCode::FORBIDDEN);
                }
                request.extensions_mut().insert(still);
                Ok(next.run(request).await)
            }
        },
    ))
}
/// Whether the machine still belongs here. Its report can arrive slowly, so this is checked again
/// when something is written or handed out; removing the machine clears whatever came before that.
#[derive(Clone)]
struct Accepted(Arc<dyn Fn() -> bool + Send + Sync>);
type Current = Option<axum::Extension<Accepted>>;
fn removed(current: &Current) -> bool {
    current.as_ref().is_some_and(|accepted| !(accepted.0.0)())
}
async fn model_infer(
    State(c): State<Connection>,
    Path((id, _)): Path<(String, String)>,
    request: axum::extract::Request,
) -> axum::response::Response {
    if !authz::permitted(c.listener, &c.principal, Route::Models(&id)) {
        return axum::response::IntoResponse::into_response(StatusCode::FORBIDDEN);
    }
    crate::model_transport::from_node(&id, request).await
}

async fn unknown(State(c): State<Connection>) -> StatusCode {
    if authz::permitted(c.listener, &c.principal, Route::Unknown) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}
async fn owner_status(State(c): State<Connection>) -> StatusCode {
    if authz::permitted(c.listener, &c.principal, Route::OwnerStatus) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::FORBIDDEN
    }
}
async fn ledger(
    State(c): State<Connection>,
    Path(id): Path<String>,
    axum::Json(value): axum::Json<serde_json::Value>,
) -> StatusCode {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return StatusCode::FORBIDDEN;
    }
    let Some(day) = value["day"].as_u64() else {
        return StatusCode::BAD_REQUEST;
    };
    let Some(text) = value["jsonl"].as_str() else {
        return StatusCode::BAD_REQUEST;
    };
    let text = text.to_owned();
    match crate::rollup::run(&c.inbox, move |s| s.ledger(&id, day, &text)).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(_) => StatusCode::BAD_REQUEST,
    }
}
async fn workspace_ssh_key(
    State(c): State<Connection>,
    Path(id): Path<String>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    // Use the same certificate/path identity binding as telemetry; owner principals are refused.
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match tokio::task::spawn_blocking(crate::workspace_ssh::key).await {
        Ok(Ok(pair)) => axum::Json(pair).into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
async fn shell(
    State(c): State<Connection>,
    current: Current,
    Path(id): Path<String>,
    axum::Json(report): axum::Json<crate::shell::NodeReport>,
) -> Result<axum::Json<serde_json::Value>, (StatusCode, &'static str)> {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return Err((StatusCode::FORBIDDEN, "Node identity required"));
    }
    let mut inbox = c.inbox.lock().await;
    if removed(&current) {
        return Err((StatusCode::FORBIDDEN, "This machine was removed"));
    }
    inbox.shells.node(&id, report).map(axum::Json)
}
async fn desktop(
    State(c): State<Connection>,
    current: Current,
    Path(id): Path<String>,
    axum::Json(report): axum::Json<veg_common::desktop::Report>,
) -> Result<axum::Json<serde_json::Value>, StatusCode> {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut inbox = c.inbox.lock().await;
    if removed(&current) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(axum::Json(inbox.desktops.node(&id, report)))
}

async fn control(
    State(c): State<Connection>,
    current: Current,
    Path(id): Path<String>,
    axum::Json(reply): axum::Json<serde_json::Value>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut inbox = c.inbox.lock().await;
    if removed(&current) {
        return StatusCode::FORBIDDEN.into_response();
    }
    axum::Json(crate::aggregate::exchange(&mut inbox, &id, &reply)).into_response()
}
/// The certificate this connection was opened with.
#[derive(Clone, Debug)]
pub(crate) struct Presented(pub(crate) Arc<[u8]>);
/// A member's next certificate. Adopted machines only: the hub renews its own at startup.
async fn renew(
    State(c): State<Connection>,
    axum::Extension(presented): axum::Extension<Presented>,
    Path(id): Path<String>,
) -> Result<axum::Json<serde_json::Value>, StatusCode> {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return Err(StatusCode::FORBIDDEN);
    }
    let adoption = c.inbox.lock().await.adoption.clone();
    let hub = adoption.ok_or(StatusCode::NOT_FOUND)?;
    let issued = crate::adopt::renew(hub, &id, &presented.0).await?;
    Ok(axum::Json(issued))
}
#[derive(serde::Deserialize)]
struct Has {
    /// The recovery copy this member already keeps.
    copy: Option<String>,
}
/// Members ask every minute. The answer doubles as proof that the hub still works.
async fn hub_messages(
    State(c): State<Connection>,
    Path(id): Path<String>,
    axum::extract::Query(has): axum::extract::Query<Has>,
) -> Result<axum::Json<veg_common::push::HubMessages>, StatusCode> {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return Err(StatusCode::FORBIDDEN);
    }
    let (push, recovery) = {
        let inbox = c.inbox.lock().await;
        (inbox.push.clone(), inbox.recovery.clone())
    };
    let mut messages = match push {
        None => veg_common::push::HubMessages::default(),
        Some(push) => tokio::task::spawn_blocking(move || push.hub_messages())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)?,
    };
    messages.copy = recovery.compare(&id, has.copy);
    Ok(axum::Json(messages))
}
/// The locked copy itself, for a member to keep.
async fn recovery_copy(
    State(c): State<Connection>,
    Path(id): Path<String>,
) -> Result<axum::Json<serde_json::Value>, StatusCode> {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return Err(StatusCode::FORBIDDEN);
    }
    let recovery = c.inbox.lock().await.recovery.clone();
    recovery
        .current()
        .map(axum::Json)
        .ok_or(StatusCode::NOT_FOUND)
}
async fn telemetry(
    State(c): State<Connection>,
    current: Current,
    Path(id): Path<String>,
    body: Bytes,
) -> StatusCode {
    submit(c, &current, id, body, false).await
}
async fn template_index(
    State(c): State<Connection>,
    Path(id): Path<String>,
) -> axum::response::Response {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return axum::response::IntoResponse::into_response(StatusCode::FORBIDDEN);
    }
    crate::template_store::index().await
}
async fn template_part(
    State(c): State<Connection>,
    Path((id, part)): Path<(String, String)>,
) -> axum::response::Response {
    if !authz::permitted(c.listener, &c.principal, Route::Telemetry(&id)) {
        return axum::response::IntoResponse::into_response(StatusCode::FORBIDDEN);
    }
    crate::template_store::part(part).await
}
async fn metrics(
    State(c): State<Connection>,
    current: Current,
    Path(id): Path<String>,
    body: Bytes,
) -> StatusCode {
    if !authz::permitted(c.listener, &c.principal, Route::Metrics(&id)) {
        return StatusCode::FORBIDDEN;
    }
    let Ok(mut raw) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return StatusCode::BAD_REQUEST;
    };
    let Some(workspaces) = raw
        .get_mut("workspaces")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return StatusCode::BAD_REQUEST;
    };
    let entries = std::mem::take(workspaces);
    let Ok(mut sample) = serde_json::from_value::<veg_common::monitoring::Sample>(raw) else {
        return StatusCode::BAD_REQUEST;
    };
    let mut dropped = 0;
    for (name, entry) in entries {
        if let Ok(metrics) = serde_json::from_value(entry) {
            sample.workspaces.insert(name, metrics);
        } else {
            dropped += 1;
        }
    }
    dropped += sample.sanitize_workspaces();
    if dropped > 0 {
        eprintln!("monitoring: dropped {dropped} invalid workspace entries");
    }
    if sample.validate().is_err() {
        return StatusCode::BAD_REQUEST;
    }
    let received = crate::rollup::now();
    let ingest = move |store: &mut crate::rollup::Store| {
        if removed(&current) {
            return Err("this machine was removed".into());
        }
        store.ingest(&id, &sample, received)
    };
    match crate::rollup::run(&c.inbox, ingest).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}
async fn request(
    State(c): State<Connection>,
    current: Current,
    Path(id): Path<String>,
    body: Bytes,
) -> StatusCode {
    submit(c, &current, id, body, true).await
}
async fn submit(
    c: Connection,
    current: &Current,
    id: String,
    body: Bytes,
    request: bool,
) -> StatusCode {
    let route = if request {
        Route::PendingRequest(&id)
    } else {
        Route::Telemetry(&id)
    };
    if !authz::permitted(c.listener, &c.principal, route) {
        return StatusCode::FORBIDDEN;
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return StatusCode::BAD_REQUEST;
    };
    let mut inbox = c.inbox.lock().await;
    if removed(current) {
        return StatusCode::FORBIDDEN;
    }
    if request {
        // Inert transport cache; node retains durable pending operations.
        let too_late = crate::rollup::now().unsigned_abs() + 2 * veg_common::authz::MAX_TTL;
        let Ok(op) =
            serde_json::from_value::<veg_common::authz::Operation>(value["operation"].clone())
        else {
            return StatusCode::BAD_REQUEST;
        };
        if op.node != id
            || crate::api::machine_change(&op.kind)
            // One that never expires would never leave the queue. The machine's clock may be ahead.
            || op.expires > too_late
            || value["digest"] != identity::hex(&op.digest())
        {
            return StatusCode::BAD_REQUEST;
        }
        if inbox.requests.len() >= 128 {
            return StatusCode::TOO_MANY_REQUESTS;
        }
        let push = inbox.push.clone();
        let event = crate::push::Event::Approval(op.id);
        inbox.requests.push((id, value));
        drop(inbox);
        if let Some(push) = push {
            tokio::task::spawn_blocking(move || {
                push.observe_operation(&op);
                let _ = push.notify(event);
            });
        }
    } else {
        if let Some(hub) = &inbox.adoption
            && let Ok(h) = hub.lock()
        {
            h.seen(&id, &value);
        }
        inbox.relay.seen.insert(id.clone(), crate::rollup::now());
        inbox.telemetry.insert(id, value);
    }
    StatusCode::NO_CONTENT
}
fn rejected() -> io::Error {
    io::Error::other("missing, inconsistent or unsafe hub state")
}
fn check(path: &FilePath, mode: u32, directory: bool) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    if m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o7777 != mode
        || (directory && !m.is_dir())
        || (!directory && (!m.is_file() || m.nlink() != 1))
    {
        return Err(rejected());
    }
    Ok(())
}
fn read(path: &FilePath) -> io::Result<Vec<u8>> {
    check(path, 0o600, false)?;
    fs::read(path)
}
fn write_new(path: &FilePath, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("new");
    match fs::symlink_metadata(&tmp) {
        Ok(m) => {
            if !m.is_file() || m.nlink() != 1 || m.uid() != rustix::process::geteuid().as_raw() {
                return Err(rejected());
            }
            fs::remove_file(&tmp)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(data)?;
    file.sync_all()?;
    // Single hub process is enforced by the state-directory lock in main.
    fs::rename(&tmp, path)?;
    fs::File::open(path.parent().ok_or_else(rejected)?)?.sync_all()
}
/// Persist local enrollment next to installer fleet state. The registry pins the
/// exact issued certificate, so a CA-valid but unregistered cert has no role.
/// Recover interrupted creation or journaled renewal before serving; never rotate
/// a CA or node identity silently. No network enrollment endpoint exists.
pub fn enroll(state: &FilePath, node_id: &str) -> io::Result<FleetTls> {
    if !veg_common::validation::valid_team(node_id) {
        return Err(rejected());
    }
    let meta = fs::symlink_metadata(state)?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o022 != 0
    {
        return Err(rejected());
    }
    let dir = state.join("tls");
    if !dir.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
    }
    check(&dir, 0o700, true)?;
    let material = dir.join("local.json");
    let mut tls: FleetTls = if material.try_exists()? {
        serde_json::from_slice(&read(&material)?).map_err(|_| rejected())?
    } else {
        let tls = FleetTls::generate(node_id).map_err(|_| rejected())?;
        write_new(
            &material,
            &serde_json::to_vec(&tls).map_err(|_| rejected())?,
        )?;
        tls
    };
    if tls.node_id != node_id {
        return Err(rejected());
    }
    // A durable journal authorises exactly one pin transition. It is fsynced
    // before either target is replaced, and replayed before serving on restart.
    let journal = dir.join("renewal.json");
    if journal.try_exists()? {
        tls = finish_renewal(state, &tls, &read(&journal)?)?;
    }
    let registry = state.join("fleet-nodes.json");
    let record = registry_record(&tls);
    if registry.try_exists()? {
        let existing: serde_json::Value =
            serde_json::from_slice(&read(&registry)?).map_err(|_| rejected())?;
        if existing != record {
            return Err(rejected());
        }
    } else {
        write_new(
            &registry,
            &serde_json::to_vec(&record).map_err(|_| rejected())?,
        )?;
    }
    if tls.needs_renewal().map_err(|_| rejected())? {
        let previous = registry_record(&tls);
        tls.renew_leaves().map_err(io::Error::other)?;
        let transaction = serde_json::to_vec(&serde_json::json!({
            "previous": previous, "material": tls
        }))
        .map_err(|_| rejected())?;
        write_new(&journal, &transaction)?;
        tls = finish_renewal(state, &tls, &transaction)?;
    }
    tls.server_config().map_err(io::Error::other)?;
    Ok(tls)
}
fn registry_record(tls: &FleetTls) -> serde_json::Value {
    serde_json::json!({"version": 1, "local_node": {"id": tls.node_id,
        "certificate_sha256": identity::digest_hex(&tls.client)}})
}
fn finish_renewal(
    state: &FilePath,
    current: &FleetTls,
    transaction: &[u8],
) -> io::Result<FleetTls> {
    let value: serde_json::Value = serde_json::from_slice(transaction).map_err(|_| rejected())?;
    let next: FleetTls =
        serde_json::from_value(value["material"].clone()).map_err(|_| rejected())?;
    let record = registry_record(&next);
    let existing: serde_json::Value =
        serde_json::from_slice(&read(&state.join("fleet-nodes.json"))?).map_err(|_| rejected())?;
    if next.node_id != current.node_id
        || next.ca != current.ca
        || next.ca_key != current.ca_key
        || (existing != value["previous"] && existing != record)
        || (registry_record(current) != value["previous"] && registry_record(current) != record)
    {
        return Err(rejected());
    }
    // Replay even if the leaves have since expired: normal startup then renews
    // them again, or fails loudly if the CA can no longer sign.
    write_new(
        &state.join("tls/local.json"),
        &serde_json::to_vec(&next).map_err(|_| rejected())?,
    )?;
    write_new(
        &state.join("fleet-nodes.json"),
        &serde_json::to_vec(&record).map_err(|_| rejected())?,
    )?;
    fs::remove_file(state.join("tls/renewal.json"))?;
    fs::File::open(state.join("tls"))?.sync_all()?;
    Ok(next)
}
/// Only call after the TLS handshake has verified the fleet CA and expiry.
#[cfg(test)]
pub fn node_principal(tls: &FleetTls, peer: &[u8]) -> Principal {
    serving_principal(&tls.serving(), peer)
}
pub fn serving_principal(tls: &veg_common::tls::ServingTls, peer: &[u8]) -> Principal {
    if peer == tls.client {
        Principal::Node(tls.node_id.clone())
    } else {
        Principal::Anonymous
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use std::os::unix::fs::PermissionsExt;
    use tower::ServiceExt;
    #[test]
    fn enrollment_is_idempotent_private_and_pinned() {
        let tmp = tempfile::tempdir().unwrap();
        let first = enroll(tmp.path(), "veg-hub-01").unwrap();
        let next = enroll(tmp.path(), "veg-hub-01").unwrap();
        assert_eq!(first.ca_key, next.ca_key);
        assert_eq!(first.client, next.client);
        assert_eq!(
            node_principal(&first, &first.client),
            Principal::Node("veg-hub-01".into())
        );
        assert_eq!(node_principal(&first, &first.server), Principal::Anonymous);
        assert!(enroll(tmp.path(), "veg-other-01").is_err());
        check(&tmp.path().join("tls/local.json"), 0o600, false).unwrap();
        // Recover interrupted first enrollment.
        fs::remove_file(tmp.path().join("fleet-nodes.json")).unwrap();
        assert_eq!(enroll(tmp.path(), "veg-hub-01").unwrap().ca, first.ca);
        fs::set_permissions(
            tmp.path().join("tls/local.json"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        assert!(enroll(tmp.path(), "veg-hub-01").is_err());
    }
    #[test]
    fn startup_renews_stored_expired_and_near_expiry_certificates() {
        for age in [61, 100] {
            let tmp = tempfile::tempdir().unwrap();
            let mut old = enroll(tmp.path(), "veg-hub-01").unwrap();
            let key = rcgen::KeyPair::try_from(old.ca_key.as_slice()).unwrap();
            let issuer = rcgen::Issuer::from_ca_cert_der(&old.ca.clone().into(), &key).unwrap();
            let client_key = rcgen::KeyPair::generate().unwrap();
            let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
            params.not_before = time::OffsetDateTime::now_utc() - time::Duration::days(age);
            params.not_after = params.not_before + time::Duration::days(90);
            params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
            old.client = params
                .signed_by(&client_key, &issuer)
                .unwrap()
                .der()
                .to_vec();
            old.client_key = client_key.serialize_der();
            write_new(
                &tmp.path().join("tls/local.json"),
                &serde_json::to_vec(&old).unwrap(),
            )
            .unwrap();
            write_new(
                &tmp.path().join("fleet-nodes.json"),
                &serde_json::to_vec(&registry_record(&old)).unwrap(),
            )
            .unwrap();
            if age == 100 {
                let mut broken: FleetTls =
                    serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
                broken.ca_key.clear();
                write_new(
                    &tmp.path().join("tls/local.json"),
                    &serde_json::to_vec(&broken).unwrap(),
                )
                .unwrap();
                assert!(enroll(tmp.path(), "veg-hub-01").is_err());
                write_new(
                    &tmp.path().join("tls/local.json"),
                    &serde_json::to_vec(&old).unwrap(),
                )
                .unwrap();
            }
            let renewed = enroll(tmp.path(), "veg-hub-01").unwrap();
            assert_eq!(renewed.ca, old.ca);
            assert_ne!(renewed.client, old.client);
            assert_ne!(renewed.server, old.server);
            assert!(!renewed.needs_renewal().unwrap());
            assert_eq!(
                enroll(tmp.path(), "veg-hub-01").unwrap().client,
                renewed.client
            );
        }
    }
    #[test]
    fn renewal_journal_recovers_every_commit_boundary() {
        for boundary in 0..3 {
            let tmp = tempfile::tempdir().unwrap();
            let old = enroll(tmp.path(), "veg-hub-01").unwrap();
            let mut next: FleetTls =
                serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
            next.renew_leaves().unwrap();
            let transaction = serde_json::to_vec(&serde_json::json!({
                "previous": registry_record(&old), "material": next
            }))
            .unwrap();
            write_new(&tmp.path().join("tls/renewal.json"), &transaction).unwrap();
            if boundary >= 1 {
                write_new(
                    &tmp.path().join("tls/local.json"),
                    &serde_json::to_vec(&next).unwrap(),
                )
                .unwrap();
            }
            if boundary >= 2 {
                write_new(
                    &tmp.path().join("fleet-nodes.json"),
                    &serde_json::to_vec(&registry_record(&next)).unwrap(),
                )
                .unwrap();
            }
            let recovered = enroll(tmp.path(), "veg-hub-01").unwrap();
            assert_eq!(recovered.client, next.client);
            assert_eq!(recovered.ca, old.ca);
            assert!(!tmp.path().join("tls/renewal.json").exists());
            assert_eq!(
                enroll(tmp.path(), "veg-hub-01").unwrap().client,
                next.client
            );
        }
    }
    #[test]
    fn renewal_journal_that_changes_ca_or_matches_no_pin_is_refused() {
        for case in 0..3 {
            let tmp = tempfile::tempdir().unwrap();
            let old = enroll(tmp.path(), "veg-hub-01").unwrap();
            let mut next: FleetTls =
                serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
            next.renew_leaves().unwrap();
            let other = FleetTls::generate("veg-hub-01").unwrap();
            match case {
                0 => next.ca.clone_from(&other.ca),
                1 => next.ca_key.clone_from(&other.ca_key),
                _ => write_new(
                    &tmp.path().join("fleet-nodes.json"),
                    &serde_json::to_vec(&registry_record(&other)).unwrap(),
                )
                .unwrap(),
            }
            let transaction = serde_json::to_vec(&serde_json::json!({
                "previous": registry_record(&old), "material": next
            }))
            .unwrap();
            write_new(&tmp.path().join("tls/renewal.json"), &transaction).unwrap();
            let material = fs::read(tmp.path().join("tls/local.json")).unwrap();
            let registry = fs::read(tmp.path().join("fleet-nodes.json")).unwrap();
            assert!(enroll(tmp.path(), "veg-hub-01").is_err(), "case {case}");
            assert_eq!(
                fs::read(tmp.path().join("tls/local.json")).unwrap(),
                material
            );
            assert_eq!(
                fs::read(tmp.path().join("fleet-nodes.json")).unwrap(),
                registry
            );
        }
    }
    #[test]
    fn stale_new_files_recover_but_symlinks_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("tls")).unwrap();
        fs::set_permissions(tmp.path().join("tls"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(tmp.path().join("tls/local.new"), b"partial").unwrap();
        fs::write(tmp.path().join("fleet-nodes.new"), b"partial").unwrap();
        enroll(tmp.path(), "veg-hub-01").unwrap();
        let path = tmp.path().join("target.json");
        std::os::unix::fs::symlink(
            tmp.path().join("tls/local.json"),
            path.with_extension("new"),
        )
        .unwrap();
        assert!(write_new(&path, b"no").is_err());
        assert!(enroll(tmp.path(), "veg-hub-01").is_ok());
    }
    #[tokio::test]
    async fn private_workspace_key_is_not_available_to_owners_or_other_nodes() {
        for principal in [
            Principal::Anonymous,
            Principal::Owner,
            Principal::Node("b".into()),
        ] {
            let response = router(Listener::Node, principal, Arc::default())
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/nodes/a/workspace-ssh-key")
                        .body(Body::from("{}"))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
    #[tokio::test]
    async fn desktop_frames_require_the_matching_node_and_allow_a_display_payload() {
        for (principal, expected) in [
            (Principal::Node("a".into()), StatusCode::OK),
            (Principal::Node("b".into()), StatusCode::FORBIDDEN),
            (Principal::Owner, StatusCode::FORBIDDEN),
        ] {
            let inbox = Arc::default();
            let body = serde_json::json!({"frame": "A".repeat(32 * 1024)}).to_string();
            let reply = router(Listener::Node, principal, inbox)
                .oneshot(
                    Request::post("/nodes/a/desktop")
                        .header("content-type", "application/json")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(reply.status(), expected);
        }
    }

    #[tokio::test]
    async fn actual_routers_enforce_plane_and_node_binding() {
        for listener in [Listener::Node, Listener::Owner] {
            for principal in [
                Principal::Anonymous,
                Principal::Node("a".into()),
                Principal::Node("b".into()),
                Principal::Owner,
            ] {
                for (method, path, route, plane) in [
                    (
                        "POST",
                        "/nodes/a/telemetry",
                        Route::Telemetry("a"),
                        Listener::Node,
                    ),
                    (
                        "POST",
                        "/nodes/a/requests",
                        Route::PendingRequest("a"),
                        Listener::Node,
                    ),
                    (
                        "POST",
                        "/nodes/a/metrics",
                        Route::Metrics("a"),
                        Listener::Node,
                    ),
                    ("GET", "/owner/status", Route::OwnerStatus, Listener::Owner),
                ] {
                    let inbox = Arc::new(Mutex::new(Inbox {
                        monitoring: Some(Arc::new(std::sync::Mutex::new(
                            crate::rollup::Store::open(FilePath::new(":memory:")).unwrap(),
                        ))),
                        ..Default::default()
                    }));
                    let app = router(listener, principal.clone(), inbox);
                    let response = app
                        .oneshot(
                            Request::builder()
                                .method(method)
                                .uri(path)
                                .header("Authorization", "Bearer untrusted")
                                .header("Cf-Access-Jwt-Assertion", "untrusted")
                                .body(Body::from(if path.ends_with("/requests") {
                                let op = veg_common::authz::Operation {kind:"thaw".into(),node:"a".into(),target:"node".into(),parameters:BTreeMap::new(),id:[1;32],expires:1};
                                serde_json::json!({"digest":identity::hex(&op.digest()),"operation":op}).to_string()
                            } else if path.ends_with("/metrics") { r#"{"host":{},"workspaces":{}}"#.into() } else { "{}".into() }))
                                .unwrap(),
                        )
                        .await
                        .unwrap();
                    let expected = if plane != listener {
                        StatusCode::NOT_FOUND
                    } else if authz::permitted(listener, &principal, route) {
                        StatusCode::NO_CONTENT
                    } else {
                        StatusCode::FORBIDDEN
                    };
                    assert_eq!(
                        response.status(),
                        expected,
                        "{listener:?} {principal:?} {path}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod monitoring_tests {
    use super::*;
    use tower::ServiceExt;
    #[tokio::test]
    async fn metrics_are_typed_and_bound_to_their_certificate() {
        let inbox = Arc::new(Mutex::new(Inbox {
            monitoring: Some(Arc::new(std::sync::Mutex::new(
                crate::rollup::Store::open(FilePath::new(":memory:")).unwrap(),
            ))),
            ..Inbox::default()
        }));
        for (id, body, expected) in [
            ("b", r#"{"host":{},"workspaces":{}}"#, 403),
            ("a", r#"{"host":{"guest_text":1},"workspaces":{}}"#, 400),
            (
                "a",
                r#"{"host":{"pool_metadata_percent":80},"workspaces":{}}"#,
                204,
            ),
        ] {
            let response = router(Listener::Node, Principal::Node("a".into()), inbox.clone())
                .oneshot(
                    axum::http::Request::builder()
                        .method("POST")
                        .uri(format!("/nodes/{id}/metrics"))
                        .body(axum::body::Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), expected);
        }
        let guard = inbox.lock().await;
        let store = guard.monitoring.as_ref().unwrap().lock().unwrap();
        assert_eq!(
            store.query("a", None).unwrap()["points"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(
            store.query("b", None).unwrap()["points"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    #[tokio::test]
    #[allow(clippy::too_many_lines)] // One store covers auth, length, mismatch and symlink refusal.
    async fn enrolled_node_downloads_its_template_and_others_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let alias = veg_common::template_store::ALIAS;
        let disk_name = format!("{alias}.qcow2");
        let meta_name = format!("{alias}.metadata.tar.xz");
        fs::write(dir.path().join(&disk_name), b"disk").unwrap();
        fs::write(dir.path().join(&meta_name), b"meta").unwrap();
        let index = serde_json::json!({
            "template_version": "3.6.2",
            "artifacts": [
                {"file": disk_name, "size_bytes": 4, "sha256": "a".repeat(64)},
                {"file": meta_name, "size_bytes": 4, "sha256": "b".repeat(64)}
            ]
        })
        .to_string();
        fs::write(dir.path().join("artifacts.json"), &index).unwrap();
        let store = dir.path().to_owned();
        let get = |method: &str, uri: &str, principal: Principal| {
            let store = store.clone();
            let method = method.to_owned();
            let uri = uri.to_owned();
            async move {
                crate::template_store::scope(store, async move {
                    router(Listener::Node, principal, Arc::default())
                        .oneshot(
                            axum::http::Request::builder()
                                .method(method.as_str())
                                .uri(uri.as_str())
                                .body(axum::body::Body::empty())
                                .unwrap(),
                        )
                        .await
                        .unwrap()
                })
                .await
            }
        };
        let index_response = get(
            "GET",
            "/nodes/a/workspace-template",
            Principal::Node("a".into()),
        )
        .await;
        assert_eq!(index_response.status(), StatusCode::OK);
        assert_eq!(
            index_response
                .headers()
                .get("content-length")
                .unwrap()
                .to_str()
                .unwrap(),
            index.len().to_string()
        );
        let body = axum::body::to_bytes(index_response.into_body(), 16 * 1024)
            .await
            .unwrap();
        assert_eq!(body, index);
        let disk = get(
            "GET",
            "/nodes/a/workspace-template/disk",
            Principal::Node("a".into()),
        )
        .await;
        assert_eq!(
            disk.headers()
                .get("content-length")
                .unwrap()
                .to_str()
                .unwrap(),
            "4"
        );
        let disk_body = axum::body::to_bytes(disk.into_body(), 1024).await.unwrap();
        assert_eq!(disk_body, "disk");
        for principal in [
            Principal::Anonymous,
            Principal::Owner,
            Principal::Node("b".into()),
        ] {
            let response = get("GET", "/nodes/a/workspace-template/disk", principal).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
        let missing = get(
            "GET",
            "/nodes/a/workspace-template/qcow2",
            Principal::Node("a".into()),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        fs::write(dir.path().join(&disk_name), b"disks").unwrap();
        let mismatched = get(
            "GET",
            "/nodes/a/workspace-template/disk",
            Principal::Node("a".into()),
        )
        .await;
        assert_eq!(mismatched.status(), StatusCode::NOT_FOUND);
        fs::write(dir.path().join(&disk_name), b"disk").unwrap();
        std::os::unix::fs::symlink(dir.path().join(&meta_name), dir.path().join("link")).unwrap();
        fs::remove_file(dir.path().join(&disk_name)).unwrap();
        std::os::unix::fs::symlink(dir.path().join(&meta_name), dir.path().join(&disk_name))
            .unwrap();
        let linked = get(
            "GET",
            "/nodes/a/workspace-template/disk",
            Principal::Node("a".into()),
        )
        .await;
        assert_eq!(linked.status(), StatusCode::NOT_FOUND);
    }
}
