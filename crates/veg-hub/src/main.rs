//! Host-only hub ingress and owner API/static listener. Nodes remain the approval authority.
mod adopt;
mod aggregate;
mod alerts;
mod api;
mod attention;
mod authz;
mod bootstrap;
mod desktop;
mod fleet_mcp;
mod instructions;
mod liveness;
mod model_transport;
mod nodeapi;
mod openapi;
mod owner;
mod privilege;
mod push;
mod recovery;
mod rollup;
mod shell;
mod r#static;
mod template_store;
mod workspace_ssh;
use authz::{Listener, Principal};
use std::{
    fs,
    net::SocketAddr,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::net::TcpListener;

// OpenOptions sets CLOEXEC atomically; explicit unlock also covers fork-before-exec.
#[derive(Debug)]
struct FileLock(fs::File);
impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
fn file_lock(path: &Path) -> std::io::Result<FileLock> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(path)?;
    lock.try_lock()?;
    Ok(FileLock(lock))
}

#[allow(clippy::too_many_lines)] // Startup wiring stays in one place.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(mode) = std::env::args()
        .nth(1)
        .filter(|s| ["model-relay", "model-ingress"].contains(&s.as_str()))
    {
        return model_transport::serve(&mode)
            .await
            .map_err(|e| e as Box<dyn std::error::Error>);
    }
    if std::env::args().nth(1).as_deref() == Some("bootstrap") {
        return bootstrap::run();
    }
    if std::env::args().nth(1).as_deref() == Some("openapi") {
        println!("{}", serde_json::to_string_pretty(&openapi::spec())?);
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("mcp") && rustix::process::geteuid().is_root() {
        let args: Vec<_> = std::env::args().skip(2).collect();
        if args
            .first()
            .is_some_and(|v| matches!(v.as_str(), "configure"))
        {
            return fleet_mcp::cli(&args);
        }
        let status = std::process::Command::new("/usr/sbin/runuser")
            .args(["-u", "veg-hub", "--", "/usr/bin/veg-hub", "mcp"])
            .args(args)
            .status()?;
        return if status.success() {
            Ok(())
        } else {
            Err("hub token command failed".into())
        };
    }
    if std::env::args().nth(1).as_deref() == Some("prepare-state") {
        return privilege::prepare();
    }
    if rustix::process::geteuid().is_root()
        || fs::read_to_string("/etc/vegetableos/role")?.trim() != "hub"
    {
        return Err("veg-hub requires an unprivileged user and the hub role".into());
    }
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return fleet_mcp::cli(&std::env::args().skip(2).collect::<Vec<_>>());
    }
    let state = Path::new("/var/lib/vegetableos-hub");
    for path in state
        .ancestors()
        .chain(Path::new("/etc/vegetableos/role").ancestors())
    {
        let meta = fs::symlink_metadata(path)?;
        if meta.is_symlink()
            || (meta.uid() != 0 && meta.uid() != rustix::process::geteuid().as_raw())
            || meta.mode() & 0o022 != 0
        {
            return Err("unsafe hub state path".into());
        }
    }
    let _lock = file_lock(&state.join("hub.lock"))?;
    let tls = Arc::new(privilege::serving()?);
    let (adoption, _adoption_discovery) = adoption_or_disabled(start_adoption(state).await);
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls.server_config()?));
    // IPv4 node ingress only; owner bind is deliberately not configurable yet.
    let nodes = TcpListener::bind("0.0.0.0:9443").await?;
    let owners = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 9080))).await?;
    let monitoring_path = state.join("monitoring.sqlite");
    let node_id = tls.node_id.clone();
    let store = tokio::task::spawn_blocking(move || {
        let store = rollup::Store::open(&monitoring_path)?;
        store.register(&node_id, rollup::now())?;
        Ok::<_, String>(store)
    })
    .await??;
    let push = push::Push::open(state)?;
    let inbox = Arc::new(tokio::sync::Mutex::new(nodeapi::Inbox {
        adoption,
        push: Some(push.clone()),
        monitoring: Some(Arc::new(std::sync::Mutex::new(store))),
        update_rollout: tokio::task::spawn_blocking(api::updates::load).await?,
        ..Default::default()
    }));
    api::machines::forget_removed(&inbox).await;
    // Built before anything else can hold the inbox: what it finds missing here stays missing.
    let config_path = Path::new("/var/lib/vegetableos-hub-public/owner-access.json");
    let owner_app = configured_owner_router(
        config_path,
        Arc::clone(&inbox),
        "/usr/share/vegetableos/ui".into(),
    )?;
    let recovery = inbox.lock().await.recovery.clone();
    tokio::spawn(recovery::keep(recovery, state));
    let maintenance = inbox.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            instructions::sync_local(&maintenance).await;
            if api::sync_network_controls(&maintenance).await.is_err() {
                eprintln!("network control protection sync unavailable");
            }
            api::machines::forget_removed(&maintenance).await;
            if let Err(error) =
                rollup::run(&maintenance, |store| store.maintain(rollup::now())).await
            {
                eprintln!("monitoring maintenance: {error}");
            }
        }
    });
    let digest = push.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            let p = digest.clone();
            let _ = tokio::task::spawn_blocking(move || {
                p.digest(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs()),
                )
            })
            .await;
        }
    });
    let probe = liveness::Probe::new(
        Arc::clone(&inbox),
        nodes.local_addr()?.port(),
        owners.local_addr()?,
        &tls.ca,
    )?;
    let owner = async { axum::serve(owners, owner_app).await };
    // Leaves are renewed only at startup; check daily and exit non-zero when renewal is
    // due so `Restart=on-failure` restarts the hub and startup renews them.
    let node = serve_nodes(nodes, acceptor, tls, inbox, Duration::from_hours(24));
    tokio::select! { result = owner => result?, result = node => result?, () = probe.run() => {} }
    Ok(())
}

fn adoption_or_disabled<T, E>(
    result: Result<(Option<T>, Option<mdns_sd::ServiceDaemon>), E>,
) -> (Option<T>, Option<mdns_sd::ServiceDaemon>) {
    result.unwrap_or_else(|_| {
        eprintln!("adoption listener disabled: setup unavailable");
        (None, None)
    })
}
#[test]
fn adoption_failure_keeps_hub_available() {
    assert!(
        adoption_or_disabled::<(), _>(Err("private error"))
            .0
            .is_none()
    );
}
async fn start_adoption(
    state: &Path,
) -> Result<(Option<adopt::Shared>, Option<mdns_sd::ServiceDaemon>), Box<dyn std::error::Error>> {
    let credentials =
        std::env::var_os("CREDENTIALS_DIRECTORY").ok_or("missing systemd credentials")?;
    let fence = tokio::task::spawn_blocking(|| {
        privilege::control("adoption-fence", &serde_json::Value::Null).is_ok()
    })
    .await?;
    start_adoption_with_fence(state, Path::new(&credentials), || fence)
}
fn start_adoption_with_fence(
    state: &Path,
    credentials: &Path,
    fence: impl FnOnce() -> bool,
) -> Result<(Option<adopt::Shared>, Option<mdns_sd::ServiceDaemon>), Box<dyn std::error::Error>> {
    let adoption_config = credentials.join("adoption");
    if !adoption_config.exists() {
        return Ok((None, None));
    }
    if !fence() {
        eprintln!("adoption listener disabled: firewall table unavailable");
        return Ok((None, None));
    }
    let mut adoption_discovery = None;
    let config: Option<adopt::Config> = serde_json::from_slice(&fs::read(&adoption_config)?)?;
    let adoption = if let Some(config) = config {
        let meta = fs::symlink_metadata(&adoption_config)?;
        if !meta.is_file()
            || (meta.uid() != 0 && meta.uid() != rustix::process::geteuid().as_raw())
            || meta.mode() & 0o022 != 0
        {
            return Err("unsafe adoption configuration".into());
        }
        let installed: serde_json::Value =
            serde_json::from_slice(&fs::read(credentials.join("join-verifier"))?)?;
        if installed["fleet_id"] != config.fleet_id {
            return Err("adoption identity mismatch".into());
        }
        let address = config.listen;
        let fleet = privilege::serving()?;
        let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
        let mut bootstrap_tls = tokio_rustls::rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&tokio_rustls::rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(
                vec![fleet.server.clone().into()],
                tokio_rustls::rustls::pki_types::PrivatePkcs8KeyDer::from(fleet.server_key.clone())
                    .into(),
            )?;
        bootstrap_tls.max_early_data_size = 0;
        let hub = adopt::Hub::open(&state.join("adoption.sqlite"), config, fleet)?;
        if let Some(verifier) = installed.get("verifier").filter(|v| !v.is_null()) {
            let digest = verifier["sha256"].as_str().ok_or("missing join verifier")?;
            hub.lock().map_err(|_| "adoption lock")?.credential(
                &adopt::credential_id(digest),
                digest,
                verifier["expires_at"]
                    .as_u64()
                    .ok_or("missing join expiry")?,
                u32::try_from(verifier["use_cap"].as_u64().ok_or("missing join cap")?)?,
            )?;
        }
        adoption_discovery = Some(adopt::discovery(&hub)?);
        let listener = privilege::adoption_listener(address)?;
        let service = hub.clone();
        tokio::spawn(async move {
            let _ = adopt::bootstrap(
                listener,
                tokio_rustls::TlsAcceptor::from(Arc::new(bootstrap_tls)),
                service,
            )
            .await;
        });
        Some(hub)
    } else {
        None
    };
    Ok((adoption, adoption_discovery))
}

async fn serve_nodes(
    nodes: TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    tls: Arc<veg_common::tls::ServingTls>,
    inbox: Arc<tokio::sync::Mutex<nodeapi::Inbox>>,
    renewal_check: Duration,
) -> Result<(), Box<dyn std::error::Error>> {
    // Set once at startup. Connections must never wait for the inbox themselves: `select!`
    // stops polling a connection while another branch waits, and if that connection's own
    // request is next in line for the lock, nobody ever gets it again.
    let (adoption, connections) = {
        let inbox = inbox.lock().await;
        (inbox.adoption.clone(), Arc::clone(&inbox.accepted))
    };
    let adopted = {
        let adoption = adoption.clone();
        move |peer: &[u8]| {
            adoption
                .as_ref()
                .and_then(|hub| hub.lock().ok()?.principal(peer))
        }
    };
    // Bound concurrent handshakes/connections and idle lifetime.
    let permits = Arc::new(tokio::sync::Semaphore::new(64));
    let mut check = tokio::time::interval(renewal_check);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let (permit, socket, address) = tokio::select! {
            _ = check.tick() => {
                if tls.needs_renewal().unwrap_or(true) {
                    return Err("fleet leaf renewal due; exiting for restart".into());
                }
                continue;
            }
            accepted = async {
                let permit = Arc::clone(&permits).acquire_owned().await?;
                let (socket, address) = nodes.accept().await?;
                Ok::<_, Box<dyn std::error::Error>>((permit, socket, address.ip()))
            } => accepted?,
        };
        let (acceptor, tls, inbox) = (acceptor.clone(), tls.clone(), inbox.clone());
        let (adopted, connections) = (adopted.clone(), Arc::clone(&connections));
        let adoption = adoption.clone();
        tokio::spawn(async move {
            let permit = permit;
            {
                let Ok(Ok(stream)) =
                    tokio::time::timeout(Duration::from_secs(10), acceptor.accept(socket)).await
                else {
                    return;
                };
                connections.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(peer) = stream
                    .get_ref()
                    .1
                    .peer_certificates()
                    .and_then(|c| c.first())
                else {
                    return;
                };
                let mut principal = nodeapi::serving_principal(&tls, peer.as_ref());
                if principal == Principal::Anonymous
                    && let Some(id) = adopted(peer.as_ref())
                {
                    if let Some(hub) = adoption.as_ref().and_then(|hub| hub.lock().ok()) {
                        hub.connected(&id, address);
                    }
                    principal = Principal::Node(id);
                }
                if principal == Principal::Anonymous {
                    return;
                }
                drop(permit); // Only TLS handshakes share capacity; generations cannot starve control.
                let peer: Arc<[u8]> = peer.as_ref().into();
                let presented = nodeapi::Presented(peer.clone());
                let accepted = move || {
                    nodeapi::serving_principal(&tls, &peer) != Principal::Anonymous
                        || adopted(&peer).is_some()
                };
                let app = nodeapi::router(Listener::Node, principal, inbox.clone())
                    .layer(axum::Extension(presented));
                let app = nodeapi::while_accepted(app, accepted.clone());
                let builder = hyper::server::conn::http1::Builder::new();
                let connection = builder.serve_connection(
                    hyper_util::rt::TokioIo::new(stream),
                    hyper_util::service::TowerToHyperService::new(app),
                );
                tokio::pin!(connection);
                let mut revocation = tokio::time::interval(Duration::from_secs(5));
                loop {
                    tokio::select! {
                        _ = &mut connection => break,
                        _ = revocation.tick() => {
                            if !accepted() {
                                break;
                            }
                        }
                    }
                }
            }
        });
    }
    #[allow(unreachable_code)]
    Ok::<(), Box<dyn std::error::Error>>(())
}

fn configured_owner_router(
    path: &Path,
    inbox: Arc<tokio::sync::Mutex<nodeapi::Inbox>>,
    root: std::path::PathBuf,
) -> Result<axum::Router, Box<dyn std::error::Error>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(axum::Router::new().fallback(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    "owner Access is not configured",
                )
            }));
        }
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file()
        || (meta.uid() != 0 && meta.uid() != rustix::process::geteuid().as_raw())
        || meta.mode() & 0o022 != 0
    {
        return Err("unsafe owner Access configuration".into());
    }
    let config = serde_json::from_slice(&fs::read(path)?)?;
    if let Some(push) = inbox.try_lock()?.push.as_ref() {
        push.configure_subject(&config)?;
    }
    let auth = owner::Auth::new(config)?;
    Ok(authenticated_owner_router(inbox.clone(), root, auth).merge(fleet_mcp::configured(inbox)?))
}

fn authenticated_owner_router(
    inbox: Arc<tokio::sync::Mutex<nodeapi::Inbox>>,
    root: std::path::PathBuf,
    auth: Arc<owner::Auth>,
) -> axum::Router {
    let push = inbox.try_lock().ok().and_then(|i| i.push.clone());
    let adoption = inbox.try_lock().ok().and_then(|i| i.adoption.clone());
    let recovery = inbox.try_lock().map(|i| i.recovery.clone());
    let mut api = api::router(inbox).merge(recovery::router(recovery.unwrap_or_default()));
    // Features this hub was not set up for answer plainly instead of falling through to
    // the shell's 403, which clients would read as a lost session.
    api = api.merge(match adoption {
        Some(adoption) => adopt::router(adoption),
        None => not_configured(
            "/owner/adoption",
            "Adding machines is not set up on this hub: it was installed without a fleet profile.",
        ),
    });
    api = api.merge(match push {
        Some(push) => push::router(push),
        None => not_configured("/owner/push", "Notifications are not set up on this hub."),
    });
    owner_router(
        api.layer(axum::middleware::from_fn_with_state(
            auth.clone(),
            owner::session,
        ))
        .merge(owner::router(auth.clone())),
        root,
    )
    .layer(axum::middleware::from_fn_with_state(auth, owner::access))
}

fn not_configured(prefix: &'static str, message: &'static str) -> axum::Router {
    let reply = move || async move {
        (
            axum::http::StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({ "error": message })),
        )
    };
    axum::Router::new()
        .route(prefix, axum::routing::any(reply))
        .route(&format!("{prefix}/{{*rest}}"), axum::routing::any(reply))
}

// Exactly one fallback: public shell dispatch denies every unknown owner path.
fn owner_router(api: axum::Router, root: std::path::PathBuf) -> axum::Router {
    api.reset_fallback()
        .merge(r#static::router(root))
        .layer(axum::middleware::from_fn(r#static::headers))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn unconfigured_features_answer_not_found_only_with_a_session() {
        use tower::ServiceExt;
        let app = not_configured("/owner/adoption", "not set up")
            .layer(axum::middleware::from_fn_with_state(
                owner::test_session(),
                owner::session,
            ))
            .layer(axum::Extension(owner::test_identity()));
        for (path, method, session, expected) in [
            ("/owner/adoption", "GET", true, 404),
            ("/owner/adoption/credentials", "GET", true, 404),
            ("/owner/adoption/prepare", "POST", true, 404),
            ("/owner/adoption", "GET", false, 403),
        ] {
            let mut request = axum::http::Request::builder().uri(path).method(method);
            if session {
                request = request.header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)));
            }
            let response = app
                .clone()
                .oneshot(request.body(axum::body::Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), expected, "{method} {path}");
            if expected == 404 {
                let body = axum::body::to_bytes(response.into_body(), 4096)
                    .await
                    .unwrap();
                assert_eq!(body.as_ref(), br#"{"error":"not set up"}"#);
            }
        }
    }
    #[test]
    fn file_lock_releases_with_inherited_description_and_is_cloexec() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("test.lock");
        let held = file_lock(&path).unwrap();
        assert!(
            rustix::io::fcntl_getfd(&held.0)
                .unwrap()
                .contains(rustix::io::FdFlags::CLOEXEC)
        );
        let inherited = held.0.try_clone().unwrap();
        let probe = fs::File::open(&path).unwrap();
        assert!(matches!(
            probe.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(held);
        assert!(probe.try_lock().is_ok());
        drop(inherited);
    }

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::rustls::{
        self,
        pki_types::{PrivatePkcs8KeyDer, ServerName},
    };
    use veg_common::tls::FleetTls;

    #[tokio::test]
    async fn real_accept_loop_binds_certificate_to_node_routes() {
        // The same startup configuration path used by main must leave node serving available.
        use tower::ServiceExt;
        let dir = tempfile::tempdir().unwrap();
        let owner = configured_owner_router(
            &dir.path().join("owner-access.json"),
            Arc::default(),
            dir.path().into(),
        )
        .unwrap();
        for path in [
            "/",
            "/assets/app.js",
            "/unknown",
            "/owner/status",
            "/auth/start",
        ] {
            let response = owner
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .uri(path)
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                axum::http::StatusCode::SERVICE_UNAVAILABLE
            );
        }
        let mut fleet = FleetTls::generate("veg-hub-01").unwrap();
        let unpinned: FleetTls =
            serde_json::from_slice(&serde_json::to_vec(&fleet).unwrap()).unwrap();
        fleet.renew_leaves().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let tls = Arc::new(fleet.serving());
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls.server_config().unwrap()));
        let task = tokio::spawn(async move {
            serve_nodes(
                listener,
                acceptor,
                tls,
                Arc::default(),
                Duration::from_secs(3600),
            )
            .await
            .unwrap();
        });
        for (client, node, expected) in [
            (&fleet, "veg-hub-01", Some("204")),
            (&fleet, "veg-other-01", Some("403")),
            (&unpinned, "veg-hub-01", None),
        ] {
            let mut roots = rustls::RootCertStore::empty();
            roots.add(fleet.ca.clone().into()).unwrap();
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_client_auth_cert(
                vec![client.client.clone().into()],
                PrivatePkcs8KeyDer::from(client.client_key.clone()).into(),
            )
            .unwrap();
            let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
            let socket = tokio::net::TcpStream::connect(address).await.unwrap();
            let mut stream = connector
                .connect(ServerName::try_from("veg-hub.local").unwrap(), socket)
                .await
                .unwrap();
            let request = format!(
                "POST /nodes/{node}/telemetry HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            let _ = stream.write_all(request.as_bytes()).await;
            let mut response = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut response))
                .await
                .unwrap();
            let response = String::from_utf8(response).unwrap();
            if let Some(status) = expected {
                assert!(
                    response.starts_with(&format!("HTTP/1.1 {status}")),
                    "{response}"
                );
            } else {
                assert!(
                    response.is_empty(),
                    "unpinned certificate received a response"
                );
            }
        }
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn running_hub_exits_with_error_when_renewal_is_due() {
        let fleet = FleetTls::generate("veg-hub-01").unwrap();
        let key = rcgen::KeyPair::try_from(fleet.ca_key.as_slice()).unwrap();
        let issuer = rcgen::Issuer::from_ca_cert_der(&fleet.ca.clone().into(), &key).unwrap();
        let client_key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::days(61);
        params.not_after = params.not_before + time::Duration::days(90);
        params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
        let mut tls = fleet.serving();
        tls.client = params
            .signed_by(&client_key, &issuer)
            .unwrap()
            .der()
            .to_vec();
        assert!(tls.needs_renewal().unwrap());
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls.server_config().unwrap()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            serve_nodes(
                listener,
                acceptor,
                Arc::new(tls),
                Arc::default(),
                Duration::from_millis(10),
            ),
        )
        .await
        .unwrap();
        assert!(result.is_err());
    }
}

#[cfg(test)]
#[tokio::test]
async fn multinode_adoption_needs_media_and_firewall() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        start_adoption_with_fence(dir.path(), dir.path(), || panic!("no media"))
            .unwrap()
            .0
            .is_none()
    );
    fs::write(dir.path().join("fleet.json"), "{}").unwrap();
    fs::write(dir.path().join("adoption"), "invalid stale config").unwrap();
    assert!(
        start_adoption_with_fence(dir.path(), dir.path(), || false)
            .unwrap()
            .0
            .is_none()
    );
}
