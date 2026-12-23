//! Stick trust is authoritative; mDNS and the shared join credential are not.
use super::{ERROR, Result, fields};
use mdns_sd::{ServiceDaemon, ServiceEvent};
use ring::hmac;
use std::time::{Duration, Instant};
use veg_common::{
    authz::{Owner, Store},
    identity,
    install_config::fleet::{JoinCredential, OwnerPin},
};
use zeroize::Zeroizing;

/// Session proof transcript. The exporter MUST come from the current, completed
/// TLS connection, never from request JSON. The signature authenticates this
/// connection with the independently pinned installer identity.
pub struct Session {
    binding: [u8; 32],
    hub_key: String,
    transcript: Vec<u8>,
}
impl Session {
    /// # Errors
    /// Rejects unfinished TLS, expired credentials, bad identity or binding.
    pub fn authenticate(
        tls: &rustls::ClientConnection,
        fleet_id: &str,
        node_key: &[u8],
        hub_key: &str,
        signature: &[u8],
        join: &JoinCredential,
        now: u64,
    ) -> Result<Self> {
        join.validate()?;
        if tls.protocol_version() != Some(rustls::ProtocolVersion::TLSv1_3)
            || tls.is_handshaking()
            || now >= join.expires_at
            || !veg_common::validation::valid_uuid(fleet_id)
            || node_key.len() != 32
        {
            return Err(ERROR);
        }
        let binding = tls
            .export_keying_material(
                [0; 32],
                b"EXPORTER-VegetableOS-adoption-v1",
                Some(fleet_id.as_bytes()),
            )
            .map_err(|_| ERROR)?;
        Self::from_binding(binding, fleet_id, node_key, hub_key, signature)
    }
    fn from_binding(
        binding: [u8; 32],
        fleet_id: &str,
        node_key: &[u8],
        hub_key: &str,
        signature: &[u8],
    ) -> Result<Self> {
        let transcript = fields(
            b"VegetableOS/hub-adoption/v1\0",
            &[fleet_id.as_bytes(), node_key, &binding],
        );
        identity::verify(hub_key, &transcript, signature).map_err(|_| ERROR)?;
        Ok(Self {
            binding,
            transcript,
            hub_key: hub_key.to_owned(),
        })
    }
    /// Prove node possession only AFTER authenticating the hub. Hub checks the
    /// verifier SHA256(ASCII secret) already persisted by the installer.
    /// # Errors
    /// Invalid or expired join material never produces a proof.
    pub fn join_proof(&self, join: &JoinCredential, now: u64) -> Result<Vec<u8>> {
        join.validate()?;
        if now >= join.expires_at {
            return Err(ERROR);
        }
        let hex = Zeroizing::new(identity::digest_hex(join.secret.expose().as_bytes()));
        let verifier = identity::unhex(&hex)?;
        Ok(hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, &verifier),
            &fields(b"VegetableOS/node-join/v1\0", &[&self.transcript]),
        )
        .as_ref()
        .to_vec())
    }
    /// A new-fleet owner record is accepted only when the pinned hub signs it
    /// on this authenticated channel. Existing media additionally pin authority.
    /// # Errors
    /// Hub identity or owner replacements fail before passkey verification.
    pub fn accept(
        &self,
        store: &mut Store,
        pending: &super::Pending,
        encoded: &[u8],
        media_owner: Option<&OwnerPin>,
        signature: &[u8],
        now: u64,
    ) -> Result<Zeroizing<Vec<u8>>> {
        identity::verify(
            &self.hub_key,
            &fields(b"VegetableOS/hub-provision/v1\0", &[&self.binding, encoded]),
            signature,
        )
        .map_err(|_| ERROR)?;
        let envelope: super::Envelope = serde_json::from_slice(encoded).map_err(|_| ERROR)?;
        if !envelope.mac.is_empty() {
            return Err(ERROR);
        }
        verify_owner(&envelope.owner, media_owner)?;
        // Fleet uses the same node encryption but has no console MAC. The
        // pinned identity signature authenticates the whole ciphertext instead.
        let plaintext = pending.decrypt_with_secret(&envelope, &[])?;
        super::validate_payload(&plaintext)?;
        let payload: super::Provisioning = serde_json::from_slice(&plaintext).map_err(|_| ERROR)?;
        if let Some(node_id) = payload.node_credential["node_id"].as_str() {
            crate::activation::validate_identity(node_id, &pending.public).map_err(|_| ERROR)?;
        }
        if store.has_owner().map_err(|_| ERROR)? {
            // Only acknowledge a resend of the committed provisioning, never
            // apply it again or re-consume its (possibly now expired) operation.
            envelope
                .owner
                .matches_media(
                    &store
                        .export_owner()
                        .map_err(|_| ERROR)?
                        .media_pin()
                        .map_err(|_| ERROR)?,
                )
                .map_err(|_| ERROR)?;
            if store.adoption_receipt().map_err(|_| ERROR)?.as_deref() != Some(&plaintext) {
                return Err(ERROR);
            }
            return Ok(plaintext);
        }
        super::verify_membership(&pending.public, &plaintext, &envelope.operation, now)?;
        store
            .adopt(
                &envelope.owner,
                &envelope.operation,
                envelope.assertion.clone(),
                &plaintext,
                now,
            )
            .map_err(|_| ERROR)?;
        Ok(plaintext)
    }
}
fn verify_owner(owner: &Owner, media: Option<&OwnerPin>) -> Result<()> {
    if let Some(pin) = media {
        owner.matches_media(pin).map_err(|_| ERROR)?;
    }
    Ok(())
}
/// Only the IPv4 addresses, because that is all a hub listens on.
fn reachable(
    addresses: impl Iterator<Item = std::net::IpAddr>,
    port: u16,
) -> Vec<std::net::SocketAddr> {
    addresses
        .filter(std::net::IpAddr::is_ipv4)
        .map(|ip| std::net::SocketAddr::new(ip, port))
        .collect()
}
/// Resolve only matching fleet IDs. Addresses remain untrusted until Session.
/// Daemon must be restricted to the LAN uplink by the service caller.
/// # Errors
/// Missing or ambiguous discovery and daemon failures fail closed.
pub fn discover(
    daemon: &ServiceDaemon,
    fleet_id: &str,
    timeout: Duration,
) -> Result<Vec<std::net::SocketAddr>> {
    if !veg_common::validation::valid_uuid(fleet_id) {
        return Err(ERROR);
    }
    discover_hubs(daemon, Some(fleet_id), timeout)
}

/// Discover candidates without media; installed fleet TLS still authenticates them.
/// # Errors
/// Ambiguous or missing discovery fails closed.
pub fn discover_telemetry(
    daemon: &ServiceDaemon,
    timeout: Duration,
) -> Result<Vec<std::net::SocketAddr>> {
    discover_hubs(daemon, None, timeout)
}
fn discover_hubs(
    daemon: &ServiceDaemon,
    fleet_id: Option<&str>,
    timeout: Duration,
) -> Result<Vec<std::net::SocketAddr>> {
    let receiver = daemon.browse(crate::fleet::SERVICE).map_err(|_| ERROR)?;
    let started = Instant::now();
    let mut hubs = std::collections::BTreeSet::new();
    // Wi-Fi loses multicast, and an answer can arrive without its IPv4 address.
    while started.elapsed() < timeout || (hubs.is_empty() && started.elapsed() < timeout * 3) {
        if let Ok(ServiceEvent::ServiceResolved(info)) =
            receiver.recv_timeout(Duration::from_millis(100))
            && fleet_id.is_none_or(|id| info.get_property_val_str("fleet") == Some(id))
            && info.get_property_val_str("role") == Some("hub")
        {
            hubs.extend(reachable(
                info.get_addresses()
                    .iter()
                    .map(mdns_sd::ScopedIp::to_ip_addr),
                info.get_port(),
            ));
        }
    }
    daemon
        .stop_browse(crate::fleet::SERVICE)
        .map_err(|_| ERROR)?;
    if hubs.is_empty() {
        return Err(ERROR);
    }
    Ok(hubs.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_hub_is_only_reached_over_ipv4() {
        let found = ["fe80::1", "2001:db8::1", "192.168.1.20"].map(|a| a.parse().unwrap());
        assert_eq!(
            reachable(found.into_iter(), 443),
            ["192.168.1.20:443".parse().unwrap()]
        );
    }
    #[test]
    fn hub_supplied_owner_replacements_are_rejected() {
        let owner = super::super::tests::owner();
        let pin = owner.media_pin().unwrap();
        verify_owner(&owner, Some(&pin)).unwrap();
        for field in 0..3 {
            let mut replacement = pin.clone();
            match field {
                0 => replacement.cose_key = "a0".into(),
                1 => replacement.rp_id = "example.com".into(),
                _ => replacement.origin = "https://other.example.com".into(),
            }
            assert!(verify_owner(&owner, Some(&replacement)).is_err());
        }
        // Absence is a local new-fleet fact, never a network-supplied flag.
        verify_owner(&owner, None).unwrap();
    }
    #[test]
    fn wrong_channel_binding_and_expired_join_fail() {
        let (private, public) = identity::generate().unwrap();
        let fleet = "11111111-1111-4111-8111-111111111111";
        let node = [3; 32];
        let message = fields(
            b"VegetableOS/hub-adoption/v1\0",
            &[fleet.as_bytes(), &node, &[4; 32]],
        );
        let signature = identity::sign(&private, &message).unwrap();
        let session = Session::from_binding([4; 32], fleet, &node, &public, &signature).unwrap();
        assert!(Session::from_binding([5; 32], fleet, &node, &public, &signature).is_err());
        let join = JoinCredential {
            secret: identity::random_hex(32).unwrap().to_string().into(),
            expires_at: 100,
            use_cap: 1,
        };
        assert!(session.join_proof(&join, 99).is_ok());
        assert!(session.join_proof(&join, 100).is_err());
    }
}

/// Existing installer state, not a second media format. Hub-only verifier state
/// is rejected; all authority comes from this local root-owned file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub disk_serial: String,
    pub fleet_id: String,
    pub hub_public_key: String,
    pub owner_passkey: Option<OwnerPin>,
    pub join: JoinCredential,
    verifier: Option<serde_json::Value>,
}
impl Media {
    /// # Errors
    /// Requires an installed node's private handoff, never a hub handoff.
    pub fn load() -> Result<Self> {
        use std::{fs, io::Read, os::unix::fs::MetadataExt};
        let path = std::path::Path::new("/var/lib/vegetableos/fleet.json");
        for ancestor in path.ancestors() {
            let m = fs::symlink_metadata(ancestor).map_err(|_| ERROR)?;
            if m.is_symlink() || m.uid() != 0 || m.mode() & 0o022 != 0 {
                return Err(ERROR);
            }
        }
        if fs::metadata(path).map_err(|_| ERROR)?.mode() & 0o777 != 0o600 {
            return Err(ERROR);
        }
        let mut bytes = Zeroizing::new(Vec::new());
        fs::File::open(path)
            .map_err(|_| ERROR)?
            .take(65_537)
            .read_to_end(&mut bytes)
            .map_err(|_| ERROR)?;
        if bytes.len() > 65_536 {
            return Err(ERROR);
        }
        let mut media: Self = serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
        media.model = sanitize_fact(&media.model);
        media.disk_serial = sanitize_fact(&media.disk_serial);
        media.join.validate()?;
        if media.verifier.is_some()
            || !veg_common::validation::valid_uuid(&media.fleet_id)
            || !veg_common::install_config::fleet::valid_hex(&media.hub_public_key, 32)
        {
            return Err(ERROR);
        }
        if let Some(pin) = &media.owner_passkey {
            pin.validate()?;
        }
        Ok(media)
    }
}
fn sanitize_fact(s: &str) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect()
}
fn now() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ERROR)?
        .as_secs())
}
/// Exchange over a caller-owned TLS 1.3 stream. No join proof is sent until the
/// pinned hub signs this channel's exporter. This function does not install or
/// activate a credential; the durable receipt belongs to the host supervisor.
/// # Errors
/// Any transport, pin, credential or owner assertion failure refuses adoption.
pub fn exchange(
    stream: &mut rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>,
    media: &Media,
    pending: &super::Pending,
    store: &mut Store,
) -> Result<()> {
    exchange_with_timeout(stream, media, pending, store, Duration::from_secs(45))
}

use std::io::{Read, Write};
fn read_frame<T: serde::de::DeserializeOwned>(
    stream: &mut rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>,
    timeout: Duration,
) -> Result<T> {
    fn read_before(
        stream: &mut rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>,
        mut bytes: &mut [u8],
        deadline: Instant,
    ) -> Result<()> {
        while !bytes.is_empty() {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
                .ok_or(ERROR)?;
            stream
                .sock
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
    let deadline = Instant::now() + timeout;
    let mut n = [0; 4];
    read_before(stream, &mut n, deadline)?;
    let n = usize::try_from(u32::from_be_bytes(n)).map_err(|_| ERROR)?;
    if n > 262_144 {
        return Err(ERROR);
    }
    let mut bytes = Zeroizing::new(vec![0; n]);
    read_before(stream, &mut bytes, deadline)?;
    serde_json::from_slice(&bytes).map_err(|_| ERROR)
}
/// Ask the hub to take this machine back. The caller connected to the listener where machines
/// join, checked the hub's certificate and showed its own, which may have expired.
/// # Errors
/// An older hub, or one that already accepts this machine, closes the connection.
pub fn ask_to_return(
    stream: &mut rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>,
    node_key: &[u8],
    name: &str,
    facts: &serde_json::Value,
) -> Result<serde_json::Value> {
    let fact = |key: &str| facts[key].as_str().unwrap_or_default();
    write_frame(
        stream,
        &serde_json::json!({"node_key":node_key,"name":name,"model":fact("model"),"disk_serial":fact("disk_serial")}),
    )?;
    read_frame(stream, Duration::from_secs(10))
}
fn write_frame(stream: &mut impl Write, value: &impl serde::Serialize) -> Result<()> {
    let bytes = Zeroizing::new(serde_json::to_vec(value).map_err(|_| ERROR)?);
    if bytes.len() > 262_144 {
        return Err(ERROR);
    }
    stream
        .write_all(&u32::try_from(bytes.len()).map_err(|_| ERROR)?.to_be_bytes())
        .map_err(|_| ERROR)?;
    stream.write_all(&bytes).map_err(|_| ERROR)?;
    stream.flush().map_err(|_| ERROR)
}

fn exchange_with_timeout(
    stream: &mut rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>,
    media: &Media,
    pending: &super::Pending,
    store: &mut Store,
    heartbeat_timeout: Duration,
) -> Result<()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Proof {
        signature: Vec<u8>,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum Frame {
        Heartbeat,
        Delivery {
            envelope: String,
            signature: Vec<u8>,
        },
    }
    #[derive(serde::Serialize)]
    struct JoinRequest<'a> {
        join_proof: &'a [u8],
        model: String,
        disk_serial: String,
    }
    if now()? >= media.join.expires_at {
        return Err(ERROR);
    }
    write_frame(
        stream,
        &serde_json::json!({"version":1,"fleet_id":media.fleet_id,"node_key":pending.public}),
    )?;
    let proof: Proof = read_frame(
        stream,
        Duration::from_secs(media.join.expires_at.saturating_sub(now()?).min(45)),
    )?;
    let session = Session::authenticate(
        &stream.conn,
        &media.fleet_id,
        &pending.public,
        &media.hub_public_key,
        &proof.signature,
        &media.join,
        now()?,
    )?;
    let join_proof = Zeroizing::new(session.join_proof(&media.join, now()?)?);
    write_frame(
        stream,
        &JoinRequest {
            join_proof: &join_proof,
            model: sanitize_fact(&media.model),
            disk_serial: sanitize_fact(&media.disk_serial),
        },
    )?;
    loop {
        let remaining = media
            .join
            .expires_at
            .checked_sub(now()?)
            .filter(|n| *n > 0)
            .ok_or(ERROR)?;
        stream
            .sock
            .set_read_timeout(Some(Duration::from_secs(remaining).min(heartbeat_timeout)))
            .map_err(|_| ERROR)?;
        match read_frame::<Frame>(
            stream,
            Duration::from_secs(remaining).min(heartbeat_timeout),
        )? {
            Frame::Heartbeat => {}
            Frame::Delivery {
                envelope,
                signature,
            } => {
                if now()? >= media.join.expires_at {
                    return Err(ERROR);
                }
                let envelope =
                    Zeroizing::new(openssl::base64::decode_block(&envelope).map_err(|_| ERROR)?);
                if envelope.len() > 192_000 {
                    return Err(ERROR);
                }
                let receipt = session.accept(
                    store,
                    pending,
                    &envelope,
                    media.owner_passkey.as_ref(),
                    &signature,
                    now()?,
                )?;
                // A successful flush is the completion signal. Failure retries
                // with the same key even when adoption has already committed.
                write_frame(stream, &serde_json::json!({"type":"ack"}))?;
                // Commit remains successful even if host activation needs retry.
                if super::apply_hostname(&receipt).is_err() {
                    eprintln!("adoption committed; hostname application requires retry");
                }
                break;
            }
        }
    }
    Ok(())
}

// TLS encrypts the bootstrap exchange, but its certificate is not an authority.
// Authentication is the separate pinned Ed25519 signature over its exporter.
// No credential proof or provisioning is accepted before that signature.
#[derive(Debug)]
struct BootstrapCertificate;
impl rustls::client::danger::ServerCertVerifier for BootstrapCertificate {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> std::result::Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        signature: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            signature,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        signature: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            signature,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
/// Installed-node command. Discover on the physical LAN, then authenticate the
/// pinned hub before sending a join proof. No console secret is used here.
/// # Errors
/// Ambiguity, untrusted hubs and failed/closed adoption all refuse.
pub fn run() -> Result<()> {
    let media = Media::load()?;
    let mut store = Store::open(
        std::path::Path::new("/var/lib/vegetableos/authorization"),
        "local",
    )
    .map_err(|_| ERROR)?;
    // An adopted node never reopens adoption; it only re-applies its committed hostname.
    if settle_committed(&store, super::apply_hostname)? {
        say_joined();
        return Ok(());
    }
    let pending = super::Pending::new()?;
    say(&format!(
        "waiting {}",
        identity::digest_hex(&pending.public)
    ));
    let mut backoff = 1;
    if now()? < media.join.expires_at {
        show_on_console(&identity::digest_hex(&pending.public));
    }
    while now()? < media.join.expires_at {
        if connect_once(&media, &pending, &mut store).is_ok() {
            say_joined();
            let _ = std::fs::remove_file(JOINING);
            return Ok(());
        }
        let remaining = media.join.expires_at.saturating_sub(now()?);
        std::thread::sleep(Duration::from_secs(backoff.min(remaining)));
        backoff = (backoff * 2).min(30);
    }
    // Commit is durable even when no ack ever flushed; the hub reconciles via telemetry.
    if settle_committed(&store, super::apply_hostname)? {
        eprintln!("adoption committed; hub ack unconfirmed");
        say_joined();
        let _ = std::fs::remove_file(JOINING);
        return Ok(());
    }
    say("expired");
    show_on_console("expired");
    Err(ERROR)
}
/// One line on the serial console, for the PC that this machine may run inside. Nothing here is
/// secret, and `veg machine` waits for exactly these words.
fn say(state: &str) {
    eprintln!("vegetableos-join: {state}");
}
fn say_joined() {
    let name = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
    say(&format!("joined {}", name.trim()));
}

/// What the console tells an owner who is about to approve this machine: the fingerprint to compare
/// in Canopy, or that the time to join is over.
const JOINING: &str = "/run/vegetableos/joining";
fn show_on_console(state: &str) {
    let written = std::fs::create_dir_all("/run/vegetableos")
        .and_then(|()| std::fs::write(JOINING, format!("{state}\n")));
    if written.is_err() {
        eprintln!("the console cannot show the state of joining the hub");
    }
}

/// For an adopted node, re-apply the receipt's hostname (idempotent) and report success.
fn settle_committed(store: &Store, apply: impl FnOnce(&[u8]) -> Result<()>) -> Result<bool> {
    if !store.has_owner().map_err(|_| ERROR)? {
        return Ok(false);
    }
    if let Some(receipt) = store.adoption_receipt().map_err(|_| ERROR)?
        && apply(&receipt).is_err()
    {
        eprintln!("adoption committed; hostname application requires retry");
    }
    Ok(true)
}
fn joining_addresses(media: &Media) -> Result<Vec<std::net::SocketAddr>> {
    if let Some(hub) = crate::fleet::hinted_hub() {
        return Ok(vec![(hub, 443).into()]);
    }
    let iface = crate::fleet::lan_interface()
        .map_err(|_| ERROR)?
        .ok_or(ERROR)?;
    let daemon = crate::fleet::lan_daemon(&iface).map_err(|_| ERROR)?;
    let addresses = discover(&daemon, &media.fleet_id, Duration::from_secs(4));
    daemon.shutdown().map_err(|_| ERROR)?;
    addresses
}
fn connect_once(media: &Media, pending: &super::Pending, store: &mut Store) -> Result<()> {
    let addresses = joining_addresses(media)?;
    // Each retry reuses the boot service identity; the hub deduplicates uses.
    let socket = addresses
        .iter()
        .find_map(|a| std::net::TcpStream::connect_timeout(a, Duration::from_secs(5)).ok())
        .ok_or(ERROR)?;
    socket
        .set_read_timeout(Some(Duration::from_secs(45)))
        .map_err(|_| ERROR)?;
    socket
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| ERROR)?;
    let config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|_| ERROR)?
    .dangerous()
    .with_custom_certificate_verifier(std::sync::Arc::new(BootstrapCertificate))
    .with_no_client_auth();
    let connection = rustls::ClientConnection::new(
        std::sync::Arc::new(config),
        rustls::pki_types::ServerName::try_from("veg-hub.local").map_err(|_| ERROR)?,
    )
    .map_err(|_| ERROR)?;
    exchange(
        &mut rustls::StreamOwned::new(connection, socket),
        media,
        pending,
        store,
    )
}

#[cfg(test)]
mod transport_tests {
    use super::*;
    use serde_json::{Value, json};
    use std::os::unix::fs::PermissionsExt;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::Arc,
    };

    fn wire_write(s: &mut impl Write, value: &Value) {
        let b = serde_json::to_vec(value).unwrap();
        s.write_all(&u32::try_from(b.len()).unwrap().to_be_bytes())
            .unwrap();
        s.write_all(&b).unwrap();
        s.flush().unwrap();
    }
    fn wire_read(s: &mut impl Read) -> Value {
        let mut n = [0; 4];
        s.read_exact(&mut n).unwrap();
        let mut b = vec![0; u32::from_be_bytes(n) as usize];
        s.read_exact(&mut b).unwrap();
        serde_json::from_slice(&b).unwrap()
    }
    fn configs() -> (Arc<rustls::ClientConfig>, Arc<rustls::ServerConfig>) {
        let key = openssl::pkey::PKey::generate_ed25519().unwrap();
        let mut name = openssl::x509::X509NameBuilder::new().unwrap();
        name.append_entry_by_text("CN", "veg-hub.local").unwrap();
        let name = name.build();
        let mut cert = openssl::x509::X509::builder().unwrap();
        cert.set_version(2).unwrap();
        cert.set_subject_name(&name).unwrap();
        cert.set_issuer_name(&name).unwrap();
        cert.set_pubkey(&key).unwrap();
        cert.set_not_before(&openssl::asn1::Asn1Time::days_from_now(0).unwrap())
            .unwrap();
        cert.set_not_after(&openssl::asn1::Asn1Time::days_from_now(1).unwrap())
            .unwrap();
        cert.sign(&key, openssl::hash::MessageDigest::null())
            .unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.build().to_der().unwrap().into()],
                rustls::pki_types::PrivatePkcs8KeyDer::from(key.private_key_to_pkcs8().unwrap())
                    .into(),
            )
            .unwrap();
        let client = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(BootstrapCertificate))
            .with_no_client_auth();
        (Arc::new(client), Arc::new(server))
    }

    #[test]
    fn delivery_checks_raw_signature_binding_mac_and_new_fleet() {
        let (private, public) = identity::generate().unwrap();
        let pending = super::super::Pending::new().unwrap();
        let fleet = "11111111-1111-4111-8111-111111111111";
        let binding = [4; 32];
        let sig = identity::sign(
            &private,
            &fields(
                b"VegetableOS/hub-adoption/v1\0",
                &[fleet.as_bytes(), &pending.public, &binding],
            ),
        )
        .unwrap();
        let session =
            Session::from_binding(binding, fleet, &pending.public, &public, &sig).unwrap();
        let mut e = super::super::tests::make_envelope(&pending, &[]);
        e.mac.clear();
        e.assertion = super::super::tests::assertion(&e.operation);
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = Store::open(dir.path(), "node").unwrap();
        // Pretty JSON proves verification uses received bytes, not typed reserialization.
        let bytes = serde_json::to_vec_pretty(&e).unwrap();
        let signature = identity::sign(
            &private,
            &fields(b"VegetableOS/hub-provision/v1\0", &[&binding, &bytes]),
        )
        .unwrap();
        assert!(
            session
                .accept(&mut store, &pending, &bytes, None, &[0; 64], 100)
                .is_err()
        );
        let wrong = identity::sign(
            &private,
            &fields(b"VegetableOS/hub-provision/v1\0", &[&[5; 32], &bytes]),
        )
        .unwrap();
        assert!(
            session
                .accept(&mut store, &pending, &bytes, None, &wrong, 100)
                .is_err()
        );
        e.mac = vec![1];
        let mac_bytes = serde_json::to_vec(&e).unwrap();
        let mac_sig = identity::sign(
            &private,
            &fields(b"VegetableOS/hub-provision/v1\0", &[&binding, &mac_bytes]),
        )
        .unwrap();
        assert!(
            session
                .accept(&mut store, &pending, &mac_bytes, None, &mac_sig, 100)
                .is_err()
        );
        assert!(!store.has_owner().unwrap());
        session
            .accept(&mut store, &pending, &bytes, None, &signature, 100)
            .unwrap();
        assert!(store.has_owner().unwrap());
    }

    #[test]
    fn maximum_batch_fits_base64_frame_budget() {
        let pending = super::super::Pending::new().unwrap();
        let mut envelope = super::super::tests::make_envelope(&pending, &[]);
        envelope.mac.clear();
        envelope.operation.parameters = (0..1024)
            .map(|n| (format!("{n:064x}"), "a".repeat(64)))
            .collect();
        assert_eq!(
            serde_json::to_vec(&envelope.operation.parameters)
                .unwrap()
                .len(),
            137_217
        );
        let bytes = serde_json::to_vec(&envelope).unwrap();
        assert!(bytes.len() < 192_000);
        let frame = json!({"type":"delivery", "envelope":openssl::base64::encode_block(&bytes),
            "signature":vec![255_u8;64]});
        assert!(serde_json::to_vec(&frame).unwrap().len() < 262_144);
        let boundary = vec![255_u8; 192_000];
        let frame = json!({"type":"delivery","envelope":openssl::base64::encode_block(&boundary),
            "signature":vec![255_u8;64]});
        assert!(serde_json::to_vec(&frame).unwrap().len() < 262_144);
    }

    #[test]
    #[allow(clippy::too_many_lines)] // Complete reconnect and acknowledgement protocol fixture.
    fn tls_exporter_reconnect_same_key_and_heartbeat_deadline() {
        let (client, server) = configs();
        let (private, public) = identity::generate().unwrap();
        let pending = super::super::Pending::new().unwrap();
        let expected_key = pending.public.clone();
        let expiry = now().unwrap() + 100;
        let media = Media {
            model: "Model\n".into(),
            disk_serial: "Disk".into(),
            fleet_id: "11111111-1111-4111-8111-111111111111".into(),
            hub_public_key: public,
            owner_passkey: None,
            join: JoinCredential {
                secret: identity::random_hex(32).unwrap().to_string().into(),
                expires_at: expiry,
                use_cap: 1,
            },
            verifier: None,
        };
        let join_secret = Zeroizing::new(media.join.secret.expose().to_owned());
        let mut envelope = super::super::tests::make_envelope(&pending, &[]);
        envelope.mac.clear();
        envelope.operation.expires = expiry;
        envelope.assertion = super::super::tests::assertion(&envelope.operation);
        let bytes = serde_json::to_vec(&envelope).unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let observer_path = dir.path().to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let hub = std::thread::spawn(move || {
            for attempt in 0..3 {
                let (socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut stream = rustls::StreamOwned::new(
                    rustls::ServerConnection::new(server.clone()).unwrap(),
                    socket,
                );
                let hello = wire_read(&mut stream);
                assert_eq!(hello["node_key"], json!(expected_key));
                assert!(hello.get("model").is_none());
                assert!(hello.get("disk_serial").is_none());
                let fleet = hello["fleet_id"].as_str().unwrap();
                let binding = stream
                    .conn
                    .export_keying_material(
                        [0; 32],
                        b"EXPORTER-VegetableOS-adoption-v1",
                        Some(fleet.as_bytes()),
                    )
                    .unwrap();
                let transcript = fields(
                    b"VegetableOS/hub-adoption/v1\0",
                    &[fleet.as_bytes(), &expected_key, &binding],
                );
                wire_write(
                    &mut stream,
                    &json!({"signature":identity::sign(&private, &transcript).unwrap()}),
                );
                let proof = wire_read(&mut stream);
                assert_eq!(proof["model"], "Model");
                assert_eq!(proof["disk_serial"], "Disk");
                let hex = Zeroizing::new(identity::digest_hex(join_secret.as_bytes()));
                let verifier = identity::unhex(&hex).unwrap();
                let proof: Vec<u8> = serde_json::from_value(proof["join_proof"].clone()).unwrap();
                hmac::verify(
                    &hmac::Key::new(hmac::HMAC_SHA256, &verifier),
                    &fields(b"VegetableOS/node-join/v1\0", &[&transcript]),
                    &proof,
                )
                .unwrap();
                if attempt == 0 {
                    // Delivery lost when the peer disappears before receiving it.
                    // The next connection must get a fresh exporter signature.
                    std::thread::sleep(Duration::from_millis(1200));
                    // The delivery arrives after the node's deadline and is
                    // lost. A write/close alone must never count as success.
                    let _ = write_frame(
                        &mut stream,
                        &json!({"type":"delivery","envelope":openssl::base64::encode_block(&bytes),
                        "signature":identity::sign(&private, &fields(b"VegetableOS/hub-provision/v1\0", &[&binding, &bytes])).unwrap()}),
                    );
                } else {
                    for _ in 0..4 {
                        std::thread::sleep(Duration::from_millis(200));
                        wire_write(&mut stream, &json!({"type":"heartbeat"}));
                    }
                    wire_write(
                        &mut stream,
                        &json!({"type":"delivery","envelope":openssl::base64::encode_block(&bytes),
                        "signature":identity::sign(&private, &fields(b"VegetableOS/hub-provision/v1\0", &[&binding, &bytes])).unwrap()}),
                    );
                    assert_eq!(wire_read(&mut stream), json!({"type":"ack"}));
                    let observer = Store::open(&observer_path, "node").unwrap();
                    assert!(observer.has_owner().unwrap());
                    assert!(observer.adoption_receipt().unwrap().is_some());
                    // Treat the first ack as lost; serve the stored envelope
                    // again on the next authenticated connection.
                }
            }
        });
        let mut store = Store::open(dir.path(), "node").unwrap();
        for attempt in 0..3 {
            let socket = TcpStream::connect(address).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let connection = rustls::ClientConnection::new(
                client.clone(),
                rustls::pki_types::ServerName::try_from("veg-hub.local").unwrap(),
            )
            .unwrap();
            let mut stream = rustls::StreamOwned::new(connection, socket);
            let result = exchange_with_timeout(
                &mut stream,
                &media,
                &pending,
                &mut store,
                Duration::from_millis(500),
            );
            assert_eq!(result.is_ok(), attempt != 0);
            assert_eq!(store.has_owner().unwrap(), attempt != 0);
            if attempt != 0 {
                assert!(store.adoption_receipt().unwrap().is_some());
            }
        }
        hub.join().unwrap();
        assert!(store.has_owner().unwrap());
        // Commit then a lost ack until expiry: still adopted, hostname from the receipt.
        let mut applied = None;
        let settled = settle_committed(&store, |receipt| {
            applied = Some(receipt.to_vec());
            Err(ERROR)
        });
        assert_eq!(settled, Ok(true));
        assert_eq!(
            applied.as_deref(),
            store.adoption_receipt().unwrap().as_deref().map(|r| &r[..])
        );
        let fresh = tempfile::tempdir().unwrap();
        std::fs::set_permissions(fresh.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let empty = Store::open(fresh.path(), "node").unwrap();
        assert_eq!(settle_committed(&empty, |_| unreachable!()), Ok(false));
    }
}
