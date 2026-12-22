//! systemd hears from the hub only after it has done what its clients need. A running
//! process proves nothing: in December 2026 a stranded lock left one "active" for weeks.
use std::{
    net::SocketAddr,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls::{self, pki_types::ServerName};

const STEP: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(15);

#[derive(Clone)]
#[allow(missing_debug_implementations)] // Holds the fleet CA configuration, nothing printable.
pub(crate) struct Probe {
    inbox: crate::api::Shared,
    nodes: SocketAddr,
    owners: SocketAddr,
    connector: tokio_rustls::TlsConnector,
}
impl Probe {
    pub(crate) fn new(
        inbox: crate::api::Shared,
        nodes: u16,
        owners: SocketAddr,
        ca: &[u8],
    ) -> Result<Self, String> {
        let mut roots = rustls::RootCertStore::empty();
        roots.add(ca.to_vec().into()).map_err(|e| e.to_string())?;
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        Ok(Self {
            inbox,
            nodes: SocketAddr::from(([127, 0, 0, 1], nodes)),
            owners,
            connector: Arc::new(config).into(),
        })
    }
    /// Take the shared state, the metrics store and both listeners the way clients do.
    /// Only a hang or a dead listener fails: a restart cannot fix a refused query.
    pub(crate) async fn check(&self, step: Duration) -> Result<(), &'static str> {
        async fn within<T>(
            step: Duration,
            name: &'static str,
            work: impl Future<Output = T>,
        ) -> Result<T, &'static str> {
            tokio::time::timeout(step, work).await.map_err(|_| name)
        }
        let (adoption, accepted) = {
            let inbox = within(step, "shared state is locked", self.inbox.lock()).await?;
            (inbox.adoption.clone(), Arc::clone(&inbox.accepted))
        };
        if let Some(hub) = adoption {
            let registry = tokio::task::spawn_blocking(move || drop(hub.lock()));
            let _ = within(step, "machine registry is locked", registry).await?;
        }
        let _ = within(
            step,
            "metrics store is not answering",
            crate::rollup::run(&self.inbox, |store| store.nodes()),
        )
        .await?;
        // TLS 1.3 completes for the client before the hub refuses it for lacking a certificate.
        let before = accepted.load(Ordering::Relaxed);
        match within(step, "node listener is not answering", async {
            let socket = tokio::net::TcpStream::connect(self.nodes).await?;
            let name = ServerName::try_from("veg-hub.local").map_err(std::io::Error::other)?;
            self.connector.connect(name, socket).await.map(drop)
        })
        .await
        {
            Ok(answer) => answer.map_err(|_| "node listener refused a connection")?,
            // Waiting behind other callers is load, not a hang. A restart would only drop them.
            Err(_) if accepted.load(Ordering::Relaxed) != before => {}
            Err(hang) => return Err(hang),
        }
        within(step, "dashboard is not answering", async {
            let mut socket = tokio::net::TcpStream::connect(self.owners).await?;
            socket
                .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .await?;
            // Any status will do. Without an Access identity the expected one is a refusal.
            socket.read_exact(&mut [0; 12]).await.map(drop)
        })
        .await?
        .map_err(|_| "dashboard refused a connection")
    }
    /// Report ready once, then keep the watchdog fed for as long as checks pass.
    pub(crate) async fn run(self) {
        let mut ready = false;
        let mut interval = tokio::time::interval(EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            match self.check(STEP).await {
                Ok(()) => {
                    ready |= notify(if ready {
                        "WATCHDOG=1"
                    } else {
                        "READY=1\nWATCHDOG=1"
                    });
                }
                Err(reason) => eprintln!("hub self-check failed: {reason}"),
            }
        }
    }
}
/// Returns whether the message was delivered; there is nobody to tell outside systemd.
fn notify(state: &str) -> bool {
    use std::os::linux::net::SocketAddrExt;
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
        return true;
    };
    let sent = (|| {
        let address = match path.as_encoded_bytes().strip_prefix(b"@") {
            Some(name) => std::os::unix::net::SocketAddr::from_abstract_name(name)?,
            None => std::os::unix::net::SocketAddr::from_pathname(&path)?,
        };
        std::os::unix::net::UnixDatagram::unbound()?.send_to_addr(state.as_bytes(), &address)
    })();
    if let Err(error) = &sent {
        eprintln!("cannot reach the service manager: {error}");
    }
    sent.is_ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    const SOON: Duration = Duration::from_millis(500);

    async fn hub() -> (
        Probe,
        tokio::task::JoinHandle<()>,
        tokio::task::JoinHandle<()>,
    ) {
        let tls = Arc::new(
            veg_common::tls::FleetTls::generate("veg-hub-01")
                .unwrap()
                .serving(),
        );
        let store = crate::rollup::Store::open(std::path::Path::new(":memory:")).unwrap();
        let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
            monitoring: Some(Arc::new(std::sync::Mutex::new(store))),
            ..Default::default()
        }));
        let nodes = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owners = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let probe = Probe::new(
            inbox.clone(),
            nodes.local_addr().unwrap().port(),
            owners.local_addr().unwrap(),
            &tls.ca,
        )
        .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls.server_config().unwrap()));
        let nodes = tokio::spawn(async move {
            let _ =
                crate::serve_nodes(nodes, acceptor, tls, inbox, Duration::from_secs(3600)).await;
        });
        let owners = tokio::spawn(async move {
            let app = axum::Router::new()
                .fallback(|| async { axum::http::StatusCode::SERVICE_UNAVAILABLE });
            let _ = axum::serve(owners, app).await;
        });
        (probe, nodes, owners)
    }
    #[tokio::test]
    async fn a_working_hub_passes_and_each_hang_is_named() {
        let (probe, nodes, owners) = hub().await;
        assert_eq!(probe.check(SOON).await, Ok(()));

        let held = probe.inbox.clone().lock_owned().await;
        assert_eq!(probe.check(SOON).await, Err("shared state is locked"));
        drop(held);

        let store = probe.inbox.lock().await.monitoring.clone().unwrap();
        let (locked, wait) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            let _held = store.lock().unwrap();
            locked.send(()).unwrap();
            let _ = released.recv();
        });
        wait.recv().unwrap();
        assert_eq!(
            probe.check(SOON).await,
            Err("metrics store is not answering")
        );
        release.send(()).unwrap();
        holder.join().unwrap();
        assert_eq!(probe.check(SOON).await, Ok(()));

        owners.abort();
        let _ = owners.await;
        assert_eq!(
            probe.check(SOON).await,
            Err("dashboard refused a connection")
        );
        nodes.abort();
        let _ = nodes.await;
        assert_eq!(
            probe.check(SOON).await,
            Err("node listener refused a connection")
        );
    }
    /// A listener whose accept loop has stopped still completes TCP handshakes in the kernel.
    #[tokio::test]
    async fn a_backlog_that_nobody_accepts_is_a_hang() {
        let (mut probe, _nodes, _owners) = hub().await;
        let stuck = TcpListener::bind("127.0.0.1:0").await.unwrap();
        probe.nodes = stuck.local_addr().unwrap();
        assert_eq!(
            probe.check(SOON).await,
            Err("node listener is not answering")
        );
        // The same silence while other callers are being accepted is only a queue.
        let accepted = probe.inbox.lock().await.accepted.clone();
        let busy = tokio::spawn(async move {
            loop {
                accepted.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert_eq!(probe.check(SOON).await, Ok(()));
        busy.abort();
    }
}
