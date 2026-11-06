//! Bounded LAN-only listener. This command runs on the host, never a guest.
use super::{ERROR, Envelope, Pending, Result};
use std::{
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpListener},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use veg_common::{authz::Store, identity};

/// Run with an explicitly selected LAN IPv4 address. The existing workspace
/// and runner nft fences deny all guest host ports except broker/proxy.
/// # Errors
/// Unsafe uplinks, storage failures, closed adoption or socket failures refuse.
pub fn serve(dir: &Path, node: &str, address: SocketAddr) -> Result<()> {
    refuse_fleet_media(Path::new("/var/lib/vegetableos/fleet.json"))?;
    let IpAddr::V4(ip) = address.ip() else {
        return Err(ERROR);
    };
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || address.port() != 4761 {
        return Err(ERROR);
    }
    // Verify this is the selected physical uplink, not any guest bridge address.
    let iface = crate::fleet::lan_interface()
        .map_err(|_| ERROR)?
        .ok_or(ERROR)?;
    let route = std::process::Command::new("/usr/sbin/ip")
        .args(["-json", "address", "show", "dev", &iface])
        .output()
        .map_err(|_| ERROR)?;
    let interfaces: serde_json::Value = serde_json::from_slice(&route.stdout).map_err(|_| ERROR)?;
    if !route.status.success()
        || !interfaces.as_array().is_some_and(|a| {
            a.iter().any(|i| {
                i["addr_info"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v["local"] == ip.to_string()))
            })
        })
    {
        return Err(ERROR);
    }
    let mut store = Store::open(dir, node).map_err(|_| ERROR)?;
    if store.has_owner().map_err(|_| ERROR)? {
        return Err(ERROR);
    }
    let pending = Pending::new()?;
    let listener = TcpListener::bind(address).map_err(|_| ERROR)?;
    let daemon = crate::fleet::lan_daemon(&iface).map_err(|_| ERROR)?;
    let fingerprint = identity::digest_hex(&pending.public);
    let info = mdns_sd::ServiceInfo::new(
        crate::fleet::SERVICE,
        &format!("adopt-{}", &fingerprint[..16]),
        &format!("veg-adopt-{}.local.", &fingerprint[..16]),
        IpAddr::V4(ip),
        address.port(),
        [
            ("role", "discovered"),
            ("fingerprint", fingerprint.as_str()),
            ("key", identity::hex(&pending.public).as_str()),
        ]
        .as_slice(),
    )
    .map_err(|_| ERROR)?;
    daemon.register(info).map_err(|_| ERROR)?;
    pending.show_console(address)?;
    serve_listener(
        listener,
        pending,
        &mut store,
        || daemon.shutdown().map(|_| ()).map_err(|_| ERROR),
        super::apply_hostname,
    )
}
fn refuse_fleet_media(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(ERROR),
    }
}
fn serve_listener(
    listener: TcpListener,
    pending: Pending,
    store: &mut Store,
    shutdown: impl FnOnce() -> Result<()>,
    apply_hostname: impl FnOnce(&[u8]) -> Result<()>,
) -> Result<()> {
    loop {
        let (mut stream, _) = listener.accept().map_err(|_| ERROR)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|_| ERROR)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|_| ERROR)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let result = (|| {
            let mut length = [0; 4];
            read_before(&mut stream, &mut length, deadline)?;
            let length = usize::try_from(u32::from_be_bytes(length)).map_err(|_| ERROR)?;
            if length > 262_144 {
                return Err(ERROR);
            }
            let mut bytes = zeroize::Zeroizing::new(vec![0; length]);
            read_before(&mut stream, &mut bytes, deadline)?;
            if bytes.as_slice() == br#"{"get_key":true}"# {
                let response = serde_json::to_vec(&serde_json::json!({"node_key":pending.public}))
                    .map_err(|_| ERROR)?;
                stream
                    .write_all(
                        &u32::try_from(response.len())
                            .map_err(|_| ERROR)?
                            .to_be_bytes(),
                    )
                    .map_err(|_| ERROR)?;
                stream.write_all(&response).map_err(|_| ERROR)?;
                return Ok(None);
            }
            let envelope: Envelope = serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| ERROR)?
                .as_secs();
            pending.accept(store, &envelope, now).map(Some)
        })();
        // Close and zeroise before any potentially blocking response I/O.
        if let Ok(receipt) = result {
            let Some(receipt) = receipt else {
                continue;
            };
            drop(listener);
            drop(pending);
            if shutdown().is_err() {
                eprintln!("adoption committed; discovery shutdown failed");
            }
            let _ = stream.write_all(b"OK\n");
            if apply_hostname(&receipt).is_err() {
                eprintln!("adoption committed; hostname application requires retry");
            }

            return Ok(());
        }
        // Response is fixed and never quotes secret/request/parser errors.
        let _ = stream.write_all(b"REJECTED\n");
    }
}

fn read_before(
    stream: &mut std::net::TcpStream,
    mut bytes: &mut [u8],
    deadline: std::time::Instant,
) -> Result<()> {
    while !bytes.is_empty() {
        let remaining = deadline
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or(ERROR)?;
        stream
            .set_read_timeout(Some(remaining))
            .map_err(|_| ERROR)?;
        let count = stream.read(bytes).map_err(|_| ERROR)?;
        if count == 0 {
            return Err(ERROR);
        }
        bytes = &mut bytes[count..];
    }
    Ok(())
}

/// Run the production framing and verification listener on an isolated test socket.
/// # Errors
/// Returns the production listener's failure.
#[cfg(feature = "test-support")]
pub fn test_listener(listener: TcpListener, pending: Pending, store: &mut Store) -> Result<()> {
    serve_listener(listener, pending, store, || Ok(()), |_| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fleet_media_refuses_console_even_if_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fleet.json");
        refuse_fleet_media(&path).unwrap();
        std::fs::write(&path, b"invalid").unwrap();
        assert!(refuse_fleet_media(&path).is_err());
    }

    #[test]
    fn listener_caps_rejects_then_accepts_and_closes_even_on_shutdown_failure() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = Store::open(dir.path(), "node").unwrap();
        let pending = Pending::new().unwrap();
        let mut envelope = super::super::tests::envelope(&pending);
        envelope.operation.expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 100;
        envelope.assertion = super::super::tests::assertion(&envelope.operation);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (ok_seen, wait_for_ok) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let shutdown_done = std::cell::Cell::new(false);
            serve_listener(
                listener,
                pending,
                &mut store,
                || {
                    shutdown_done.set(true);
                    Err(ERROR)
                },
                |_| {
                    assert!(shutdown_done.get());
                    assert!(std::net::TcpStream::connect(address).is_err());
                    // The peer must receive OK before hostname application returns.
                    wait_for_ok.recv_timeout(Duration::from_secs(2)).unwrap();
                    Ok(())
                },
            )
        });
        let request = |bytes: &[u8], length: u32| {
            let mut stream = std::net::TcpStream::connect(address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream.write_all(&length.to_be_bytes()).unwrap();
            stream.write_all(bytes).unwrap();
            let mut response = Vec::new();
            stream.read_to_end(&mut response).unwrap();
            response
        };
        assert_eq!(request(&[], 262_145), b"REJECTED\n");
        assert_eq!(request(b"{}", 2), b"REJECTED\n");
        let lookup = br#"{"get_key":true}"#;
        let key = request(lookup, u32::try_from(lookup.len()).unwrap());
        let key_bytes = key.as_slice();
        assert_eq!(
            u32::from_be_bytes(key_bytes[..4].try_into().unwrap()) as usize,
            key_bytes.len() - 4
        );
        let bytes = serde_json::to_vec(&envelope).unwrap();
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream
            .write_all(&u32::try_from(bytes.len()).unwrap().to_be_bytes())
            .unwrap();
        stream.write_all(&bytes).unwrap();
        let mut response = [0; 3];
        stream.read_exact(&mut response).unwrap();
        assert_eq!(&response, b"OK\n");
        ok_seen.send(()).unwrap();
        server.join().unwrap().unwrap();
        assert!(std::net::TcpStream::connect(address).is_err());
    }
}
