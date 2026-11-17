//! Decision 79: ordinary workspace-to-workspace SSH across the fleet.
//!
//! Every node uses the same overlapping guest subnet, so guests cannot route to
//! another node's workspaces. This bounded relay carries only TCP to a named
//! workspace's port 22: guests reach it on the bridge, nodes reach each other
//! over fleet mTLS. Guest sshd still authenticates every login.
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConnection, StreamOwned,
    pki_types::{PrivatePkcs8KeyDer, ServerName},
};
use std::{
    fs,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use veg_common::egress::{FLEET_SSH_PORT, HOST, PEER_SSH_PORT};
const TLS: &str = "/var/lib/vegetableos/tls/local.json";
const PEERS: &str = "/var/lib/vegetableos/peer-nodes.json";
const CONNECTIONS: usize = 128;

#[derive(Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Peer {
    pub node: String,
    pub address: std::net::Ipv4Addr,
}
pub(crate) fn valid_peers(peers: &[Peer]) -> bool {
    peers.len() <= 256
        && peers
            .iter()
            .all(|p| veg_common::validation::valid_team(&p.node) && !p.address.is_loopback())
}
/// The hub supplies enrolled node addresses; root stores them for the relay.
pub(crate) fn sync(body: &str) -> Result<serde_json::Value, String> {
    let peers: Vec<Peer> = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if !valid_peers(&peers) {
        return Err("invalid peer nodes".into());
    }
    crate::init::write_changed(
        Path::new(PEERS),
        &serde_json::to_string(&peers).map_err(|e| e.to_string())?,
        0o644,
        false,
    )?;
    Ok(serde_json::json!({"peers":peers.len()}))
}

fn tls() -> Result<veg_common::tls::FleetTls, String> {
    let path = Path::new(TLS);
    crate::init::safe_path(path)?;
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Run both listeners until the process stops; systemd restarts it.
pub(crate) fn serve() -> Result<(), String> {
    if !rustix::process::geteuid().is_root() {
        return Err("peer SSH relay requires root".into());
    }
    let tls = tls()?;
    let server = Arc::new(tls.server_config()?);
    let node = tls.node_id.clone();
    let client = Arc::new(client_config(&tls)?);
    drop(tls);
    let slots = Arc::new(Mutex::new(0usize));
    let fleet = TcpListener::bind(("0.0.0.0", FLEET_SSH_PORT)).map_err(|e| e.to_string())?;
    {
        let slots = slots.clone();
        thread::spawn(move || {
            for stream in fleet.incoming().flatten() {
                let server = server.clone();
                spawn(&slots, move || inbound(stream, server));
            }
        });
    }
    // The bridge address appears once Incus brings the bridge up.
    let guests = loop {
        match TcpListener::bind((HOST, PEER_SSH_PORT)) {
            Ok(listener) => break listener,
            Err(_) => thread::sleep(Duration::from_secs(2)),
        }
    };
    for stream in guests.incoming().flatten() {
        let (client, node) = (client.clone(), node.clone());
        spawn(&slots, move || outbound(stream, &client, &node));
    }
    Ok(())
}
fn spawn(slots: &Arc<Mutex<usize>>, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
    {
        let Ok(mut used) = slots.lock() else { return };
        if *used >= CONNECTIONS {
            return;
        }
        *used += 1;
    }
    let slots = slots.clone();
    thread::spawn(move || {
        if let Err(error) = work() {
            eprintln!("peer SSH: {error}");
        }
        if let Ok(mut used) = slots.lock() {
            *used -= 1;
        }
    });
}

fn line(stream: &mut impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mut byte = [0];
    while bytes.len() <= 128 {
        stream.read_exact(&mut byte).map_err(|e| e.to_string())?;
        if byte[0] == b'\n' {
            return String::from_utf8(bytes).map_err(|_| "invalid request".into());
        }
        bytes.push(byte[0]);
    }
    Err("request too long".into())
}
/// `ws-NAME` or `NAME`, as typed after `ssh`.
fn target(text: &str) -> Result<String, String> {
    let name = text.trim().strip_prefix("ws-").unwrap_or(text.trim());
    crate::workspace::validate_name(name)?;
    Ok(name.into())
}
fn local(name: &str) -> Result<Option<TcpStream>, String> {
    let Some((_, address)) = crate::workspace::allocations()?
        .into_iter()
        .find(|(n, _)| n == name)
    else {
        return Ok(None);
    };
    if crate::workspace::get_instance(name)?.is_none() {
        return Ok(None);
    }
    let address: SocketAddr = format!("{address}:22").parse().map_err(|_| "address")?;
    TcpStream::connect_timeout(&address, Duration::from_secs(5))
        .map(Some)
        .map_err(|_| format!("workspace {name} SSH is not reachable; start it first"))
}

fn outbound(mut guest: TcpStream, config: &Arc<ClientConfig>, node: &str) -> Result<(), String> {
    guest
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    let source = match guest.peer_addr().map_err(|e| e.to_string())?.ip() {
        std::net::IpAddr::V4(ip) => ip.to_string(),
        std::net::IpAddr::V6(_) => return Err("IPv6 source refused".into()),
    };
    let Some((source, _)) = crate::workspace::allocations()?
        .into_iter()
        .find(|(_, address)| *address == source)
    else {
        return Err("source is not a workspace".into());
    };
    if !crate::workspace_network::read(&source)?.other_workspaces {
        let _ = guest.write_all(b"NO other workspaces are disabled for this workspace\n");
        return Err(format!("{source}: other workspaces disabled"));
    }
    let request = line(&mut guest)?;
    let (workspace, machine) = request
        .split_once('.')
        .map_or((request.as_str(), None), |(workspace, machine)| {
            (workspace, Some(machine))
        });
    let name = target(workspace)?;
    if machine.is_some_and(|m| !veg_common::validation::valid_team(m)) {
        return Err("invalid peer machine".into());
    }
    guest.set_read_timeout(None).map_err(|e| e.to_string())?;
    let here = machine.is_none_or(|m| m == node || (m == "hub" && crate::t3_access::is_hub()));
    if here && let Some(peer) = local(&name)? {
        guest.write_all(b"OK\n").map_err(|e| e.to_string())?;
        return splice_plain(guest, peer);
    }
    for (address, server) in peers(node)? {
        if machine.is_some_and(|m| {
            if m == "hub" {
                server != "veg-hub.local"
            } else {
                server != format!("{m}.nodes.vegetableos.invalid")
            }
        }) {
            continue;
        }
        let Ok(mut remote) = remote(config, address, &server) else {
            continue;
        };
        if remote.write_all(format!("{name}\n").as_bytes()).is_err() {
            continue;
        }
        match line(&mut remote).as_deref() {
            Ok("OK") => {
                guest.write_all(b"OK\n").map_err(|e| e.to_string())?;
                return splice_tls(Box::new(remote), guest);
            }
            Ok(reason) if reason.starts_with("NO ") => {
                let _ = guest.write_all(format!("{reason}\n").as_bytes());
                return Ok(());
            }
            _ => {}
        }
    }
    let _ = guest.write_all(
        format!("NO workspace {name} was not found on a reachable machine\n").as_bytes(),
    );
    Ok(())
}
fn inbound(socket: TcpStream, config: Arc<rustls::ServerConfig>) -> Result<(), String> {
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    let mut stream = StreamOwned::new(
        ServerConnection::new(config).map_err(|e| e.to_string())?,
        socket,
    );
    // Fleet CA client authentication is mandatory in the server config.
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|_| "fleet TLS authentication failed")?;
    }
    let name = target(&line(&mut stream)?)?;
    match local(&name) {
        Ok(Some(peer)) => {
            stream.write_all(b"OK\n").map_err(|e| e.to_string())?;
            splice_tls(Box::new(stream), peer)
        }
        Ok(None) => stream.write_all(b"NO\n").map_err(|e| e.to_string()),
        Err(error) => {
            // Workspace exists here but is unreachable: say so instead of searching on.
            let _ = stream.write_all(format!("NO {error}\n").as_bytes());
            Ok(())
        }
    }
}

fn client_config(tls: &veg_common::tls::FleetTls) -> Result<ClientConfig, String> {
    let mut roots = RootCertStore::empty();
    roots
        .add(tls.ca.clone().into())
        .map_err(|e| e.to_string())?;
    ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_client_auth_cert(
            vec![tls.client.clone().into()],
            PrivatePkcs8KeyDer::from(tls.client_key.clone()).into(),
        )
        .map_err(|e| e.to_string())
}
static HUB: Mutex<Option<SocketAddr>> = Mutex::new(None);
/// Other enrolled nodes from the hub, plus the hub itself on spokes.
fn peers(node: &str) -> Result<Vec<(SocketAddr, String)>, String> {
    let mut result = Vec::new();
    if !crate::t3_access::is_hub() {
        let cached = *HUB.lock().map_err(|_| "hub cache")?;
        let hub = match cached {
            Some(address) => Some(address),
            None => crate::telemetry::hub_addresses()
                .ok()
                .and_then(|a| a.into_iter().next()),
        };
        if let Some(mut address) = hub {
            *HUB.lock().map_err(|_| "hub cache")? = Some(address);
            address.set_port(FLEET_SSH_PORT);
            result.push((address, "veg-hub.local".into()));
        }
    }
    let peers: Vec<Peer> = match fs::read(PEERS) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    for peer in peers.into_iter().filter(|p| p.node != node) {
        result.push((
            SocketAddr::from((peer.address, FLEET_SSH_PORT)),
            format!("{}.nodes.vegetableos.invalid", peer.node),
        ));
    }
    Ok(result)
}
fn remote(
    config: &Arc<ClientConfig>,
    address: SocketAddr,
    server: &str,
) -> Result<StreamOwned<ClientConnection, TcpStream>, String> {
    let socket =
        TcpStream::connect_timeout(&address, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    let connection = ClientConnection::new(
        config.clone(),
        ServerName::try_from(server.to_owned()).map_err(|_| "server name")?,
    )
    .map_err(|e| e.to_string())?;
    let mut stream = StreamOwned::new(connection, socket);
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|_| "fleet TLS authentication failed")?;
    }
    Ok(stream)
}

fn splice_plain(a: TcpStream, b: TcpStream) -> Result<(), String> {
    let (mut a_read, mut b_write) = (
        a.try_clone().map_err(|e| e.to_string())?,
        b.try_clone().map_err(|e| e.to_string())?,
    );
    let upload = thread::spawn(move || {
        let _ = io::copy(&mut a_read, &mut b_write);
        let _ = b_write.shutdown(std::net::Shutdown::Write);
    });
    let (mut b_read, mut a_write) = (b, a);
    let _ = io::copy(&mut b_read, &mut a_write);
    let _ = a_write.shutdown(std::net::Shutdown::Write);
    let _ = upload.join();
    Ok(())
}
trait Duplex: Read + Write + Send {
    fn socket(&self) -> &TcpStream;
}
impl Duplex for StreamOwned<ClientConnection, TcpStream> {
    fn socket(&self) -> &TcpStream {
        &self.sock
    }
}
impl Duplex for StreamOwned<ServerConnection, TcpStream> {
    fn socket(&self) -> &TcpStream {
        &self.sock
    }
}
/// A rustls stream cannot be split. Short read timeouts release the lock so the
/// other direction can write; SSH tolerates the bounded extra latency.
fn splice_tls(tls: Box<dyn Duplex>, plain: TcpStream) -> Result<(), String> {
    tls.socket()
        .set_read_timeout(Some(Duration::from_millis(20)))
        .map_err(|e| e.to_string())?;
    let shutdown = tls.socket().try_clone().map_err(|e| e.to_string())?;
    let tls = Arc::new(Mutex::new(tls));
    let (writer, mut plain_read) = (tls.clone(), plain.try_clone().map_err(|e| e.to_string())?);
    let upload = thread::spawn(move || {
        let mut buffer = [0; 16384];
        while let Ok(n) = plain_read.read(&mut buffer) {
            if n == 0 {
                break;
            }
            let Ok(mut tls) = writer.lock() else { break };
            if tls
                .write_all(&buffer[..n])
                .and_then(|()| tls.flush())
                .is_err()
            {
                break;
            }
        }
        let _ = shutdown.shutdown(std::net::Shutdown::Write);
    });
    let mut plain = plain;
    let mut buffer = [0; 16384];
    loop {
        let read = {
            let Ok(mut tls) = tls.lock() else { break };
            tls.read(&mut buffer)
        };
        match read {
            Ok(0) => break,
            Ok(n) => {
                if plain.write_all(&buffer[..n]).is_err() {
                    break;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                thread::sleep(Duration::from_millis(1));
            }
            Err(_) => break,
        }
    }
    let _ = plain.shutdown(std::net::Shutdown::Both);
    let _ = upload.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targets_accept_plain_and_instance_names_only() {
        assert_eq!(target("demo").unwrap(), "demo");
        assert_eq!(target("ws-demo\r").unwrap(), "demo");
        for bad in ["", "ws-", "../x", "Demo", "a b", "demo.lan"] {
            assert!(target(bad).is_err(), "{bad}");
        }
        assert_eq!(line(&mut &b"demo\nrest"[..]).unwrap(), "demo");
        assert!(line(&mut &[b'a'; 160][..]).is_err());
    }
    #[test]
    fn peer_directory_is_bounded() {
        let peer = |node: &str, address: &str| Peer {
            node: node.into(),
            address: address.parse().unwrap(),
        };
        assert!(valid_peers(&[peer("node-a", "192.168.1.20")]));
        assert!(!valid_peers(&[peer("../x", "192.168.1.20")]));
        assert!(!valid_peers(&[peer("node-a", "127.0.0.1")]));
    }
    #[test]
    fn plain_splice_carries_both_directions() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let echo = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut text = String::new();
            s.read_to_string(&mut text).unwrap();
            s.write_all(text.to_uppercase().as_bytes()).unwrap();
        });
        let front = TcpListener::bind("127.0.0.1:0").unwrap();
        let front_address = front.local_addr().unwrap();
        let relay = thread::spawn(move || {
            let (guest, _) = front.accept().unwrap();
            splice_plain(guest, TcpStream::connect(address).unwrap()).unwrap();
        });
        let mut client = TcpStream::connect(front_address).unwrap();
        client.write_all(b"hello").unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let mut reply = String::new();
        client.read_to_string(&mut reply).unwrap();
        assert_eq!(reply, "HELLO");
        echo.join().unwrap();
        relay.join().unwrap();
    }
}
