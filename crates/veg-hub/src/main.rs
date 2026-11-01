//! Host-only hub ingress and owner API/static listener. Nodes remain the approval authority.
mod alerts;
mod api;
mod authz;
mod fleet_mcp;
mod nodeapi;
mod openapi;
mod opencode_proxy;
mod owner;
mod privilege;
mod push;
mod rollup;
mod r#static;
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("openapi") {
        println!("{}", serde_json::to_string_pretty(&openapi::spec())?);
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("mcp") && rustix::process::geteuid().is_root() {
        let args: Vec<_> = std::env::args().skip(2).collect();
        if args.first().is_some_and(|v| v == "configure") {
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
        push: Some(push.clone()),
        monitoring: Some(Arc::new(std::sync::Mutex::new(store))),
        ..Default::default()
    }));
    let maintenance = inbox.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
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
    let config_path = Path::new("/var/lib/vegetableos-hub-public/owner-access.json");
    let owner_app = configured_owner_router(
        config_path,
        Arc::clone(&inbox),
        "/usr/share/vegetableos/ui".into(),
    )?;
    let owner = async { axum::serve(owners, owner_app).await };
    // Leaves are renewed only at startup; check daily and exit non-zero when renewal is
    // due so `Restart=on-failure` restarts the hub and startup renews them.
    let node = serve_nodes(nodes, acceptor, tls, inbox, Duration::from_hours(24));
    tokio::select! { result = owner => result?, result = node => result? }
    Ok(())
}

async fn serve_nodes(
    nodes: TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    tls: Arc<veg_common::tls::ServingTls>,
    inbox: Arc<tokio::sync::Mutex<nodeapi::Inbox>>,
    renewal_check: Duration,
) -> Result<(), Box<dyn std::error::Error>> {
    // Bound concurrent handshakes/connections and idle lifetime.
    let permits = Arc::new(tokio::sync::Semaphore::new(64));
    let mut check = tokio::time::interval(renewal_check);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let (permit, socket) = tokio::select! {
            _ = check.tick() => {
                if tls.needs_renewal().unwrap_or(true) {
                    return Err("fleet leaf renewal due; exiting for restart".into());
                }
                continue;
            }
            accepted = async {
                let permit = Arc::clone(&permits).acquire_owned().await?;
                let (socket, _) = nodes.accept().await?;
                Ok::<_, Box<dyn std::error::Error>>((permit, socket))
            } => accepted?,
        };
        let (acceptor, tls, inbox) = (acceptor.clone(), tls.clone(), inbox.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tokio::time::timeout(Duration::from_secs(30), async {
                let Ok(stream) = acceptor.accept(socket).await else {
                    return;
                };
                let Some(peer) = stream
                    .get_ref()
                    .1
                    .peer_certificates()
                    .and_then(|c| c.first())
                else {
                    return;
                };
                let principal = nodeapi::serving_principal(&tls, peer.as_ref());
                if principal == Principal::Anonymous {
                    return;
                }
                let app = nodeapi::router(Listener::Node, principal, inbox);
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(
                        hyper_util::rt::TokioIo::new(stream),
                        hyper_util::service::TowerToHyperService::new(app),
                    )
                    .await;
            })
            .await;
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
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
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
    let mut api = api::router(inbox).merge(opencode_proxy::router());
    if let Some(push) = push {
        api = api.merge(push::router(push));
    }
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
        let mut fleet = FleetTls::generate("veg-xps-01").unwrap();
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
            (&fleet, "veg-xps-01", Some("204")),
            (&fleet, "veg-other-01", Some("403")),
            (&unpinned, "veg-xps-01", None),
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
        let fleet = FleetTls::generate("veg-xps-01").unwrap();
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
