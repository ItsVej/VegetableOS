//! Host-only TLS 1.3 client for P4's node ingress. No bearer or guest credentials.
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    pki_types::{PrivatePkcs8KeyDer, ServerName},
};
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    sync::Arc,
    time::Duration,
};
pub(crate) fn push(sample: &veg_common::monitoring::Sample) -> Result<(), String> {
    let path = Path::new("/var/lib/vegetableos/tls/local.json");
    crate::init::safe_path(path)?;
    let tls: veg_common::tls::FleetTls =
        serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let body = serde_json::to_vec(sample).map_err(|e| e.to_string())?;
    if body.len() > 16 * 1024 {
        return Err("telemetry exceeds ingress bound".into());
    }
    let mut roots = RootCertStore::empty();
    roots
        .add(tls.ca.clone().into())
        .map_err(|e| e.to_string())?;
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_client_auth_cert(
                vec![tls.client.clone().into()],
                PrivatePkcs8KeyDer::from(tls.client_key.clone()).into(),
            )
            .map_err(|e| e.to_string())?;
    // P4 enrolls only the hub's local node. Remote enrollment supplies transport in P8.
    let socket = TcpStream::connect_timeout(
        &"127.0.0.1:9443".parse().map_err(|_| "address")?,
        Duration::from_secs(3),
    )
    .map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    socket
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let connection = ClientConnection::new(
        Arc::new(config),
        ServerName::try_from("veg-hub.local").map_err(|_| "server name")?,
    )
    .map_err(|e| e.to_string())?;
    let mut stream = StreamOwned::new(connection, socket);
    write!(stream,"POST /nodes/{}/metrics HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",tls.node_id,body.len()).map_err(|e|e.to_string())?;
    stream.write_all(&body).map_err(|e| e.to_string())?;
    let mut response = [0u8; 128];
    let n = stream.read(&mut response).map_err(|e| e.to_string())?;
    if !response[..n].starts_with(b"HTTP/1.1 204 ") {
        return Err("hub refused telemetry".into());
    }
    Ok(())
}
