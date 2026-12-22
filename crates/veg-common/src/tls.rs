//! Fleet-only TLS. The installer identity is deliberately not a TLS key.
use rcgen::{BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair};
use rustls::{
    RootCertStore, ServerConfig,
    client::danger::HandshakeSignatureValid,
    pki_types::{CertificateDer, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Member leaves carry exactly one name: their node ID under this domain.
const NODE_DOMAIN: &str = ".nodes.vegetableos.invalid";

/// Host-only material. Never derive Debug: this contains private keys.
#[allow(missing_debug_implementations)] // Private keys must never be formatted.
#[derive(Serialize, Deserialize, zeroize::ZeroizeOnDrop)]
pub struct FleetTls {
    pub node_id: String,
    pub ca: Vec<u8>,
    pub ca_key: Vec<u8>,
    pub server: Vec<u8>,
    pub server_key: Vec<u8>,
    pub client: Vec<u8>,
    pub client_key: Vec<u8>,
}
impl FleetTls {
    /// Issue only the local node. Remote adoption is intentionally absent.
    /// # Errors
    /// Invalid identifiers or unavailable cryptography fail closed.
    pub fn generate(node_id: &str) -> Result<Self, String> {
        generate(node_id)
    }
    /// Copy only the material needed by the network-facing listener.
    #[must_use]
    pub fn serving(&self) -> ServingTls {
        ServingTls {
            node_id: self.node_id.clone(),
            ca: self.ca.clone(),
            server: self.server.clone(),
            server_key: self.server_key.clone(),
            client: self.client.clone(),
        }
    }
    /// TLS 1.3 with mandatory fleet-CA client authentication.
    /// # Errors
    /// Invalid or expired leaf material is fatal.
    pub fn server_config(&self) -> Result<ServerConfig, String> {
        self.serving().server_config()
    }
    /// Whether either leaf expires within the startup renewal window.
    /// # Errors
    /// Malformed certificates are rejected.
    pub fn needs_renewal(&self) -> Result<bool, String> {
        leaves_need_renewal(&self.server, &self.client)
    }
    /// Reissue both leaves using the persisted CA, without changing identity.
    /// # Errors
    /// Invalid or expired CA material is fatal.
    pub fn renew_leaves(&mut self) -> Result<(), String> {
        self.issue_leaves(time::OffsetDateTime::now_utc())
    }
    /// Issue a remote node's leaves without granting the hub's server name.
    /// # Errors
    /// Invalid CA or identity fails closed.
    pub fn renew_node_leaves(&mut self) -> Result<(), String> {
        self.issue_node_leaves(time::OffsetDateTime::now_utc())
    }
    /// `renew_node_leaves` as of a given moment, so tests can hold an aged credential.
    /// # Errors
    /// Invalid CA or identity fails closed.
    pub fn issue_node_leaves(&mut self, now: time::OffsetDateTime) -> Result<(), String> {
        self.issue_named_leaves(now, &format!("{}{NODE_DOMAIN}", self.node_id))
    }
    fn issue_leaves(&mut self, now: time::OffsetDateTime) -> Result<(), String> {
        self.issue_named_leaves(now, "veg-hub.local")
    }
    fn issue_named_leaves(
        &mut self,
        now: time::OffsetDateTime,
        server_name: &str,
    ) -> Result<(), String> {
        let ca_expiry = expires_at(&self.ca)?;
        if ca_expiry <= now + time::Duration::days(30) {
            // TODO(#VOBP8T1): CA replacement arrives with adoption; until then the last
            // 30 days of the ten-year CA are a loud startup failure.
            return Err("fleet CA requires owner-managed replacement".into());
        }
        let key = KeyPair::try_from(self.ca_key.as_slice()).map_err(error)?;
        let issuer =
            rcgen::Issuer::from_ca_cert_der(&self.ca.clone().into(), &key).map_err(error)?;
        let server_key = KeyPair::generate().map_err(error)?;
        let mut server = leaf_params(server_name, now, ca_expiry)?;
        server.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let server = server.signed_by(&server_key, &issuer).map_err(error)?;
        let client_key = KeyPair::generate().map_err(error)?;
        let mut client = leaf_params(&self.node_id, now, ca_expiry)?;
        client.subject_alt_names =
            CertificateParams::new(vec![format!("{}{NODE_DOMAIN}", self.node_id)])
                .map_err(error)?
                .subject_alt_names;
        client.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        let client = client.signed_by(&client_key, &issuer).map_err(error)?;
        self.server = server.der().to_vec();
        self.server_key = server_key.serialize_der();
        self.client = client.der().to_vec();
        self.client_key = client_key.serialize_der();
        Ok(())
    }
}

/// Serving material deliberately excludes the CA and local client private keys.
#[allow(missing_debug_implementations)]
#[derive(zeroize::ZeroizeOnDrop)]
pub struct ServingTls {
    pub node_id: String,
    pub ca: Vec<u8>,
    pub server: Vec<u8>,
    pub server_key: Vec<u8>,
    pub client: Vec<u8>,
}
impl ServingTls {
    /// Whether either served leaf is inside the renewal window. The running hub
    /// checks this periodically and exits so systemd restarts it and startup renews.
    /// # Errors
    /// Malformed certificates are rejected.
    pub fn needs_renewal(&self) -> Result<bool, String> {
        leaves_need_renewal(&self.server, &self.client)
    }
    /// TLS 1.3 with mandatory fleet-CA client authentication.
    /// # Errors
    /// Invalid persisted certificate or key material is fatal.
    pub fn server_config(&self) -> Result<ServerConfig, String> {
        for cert in [&self.server, &self.client] {
            if expires_at(cert)? <= time::OffsetDateTime::now_utc() {
                return Err("expired fleet leaf certificate; renewal required".into());
            }
        }
        self.config(self.members()?)
    }
    /// TLS 1.3 for the listener where machines join. They have no certificate yet. A member the
    /// hub no longer accepts shows its last one there, expired or not, to ask to come back.
    /// Whoever serves this must treat such a certificate as a name, never as permission.
    /// # Errors
    /// Invalid persisted certificate or key material is fatal.
    pub fn joining_config(&self) -> Result<ServerConfig, String> {
        self.config(Arc::new(AnyAge(self.members()?)))
    }
    fn members(&self) -> Result<Arc<dyn ClientCertVerifier>, String> {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(self.ca.clone()))
            .map_err(error)?;
        rustls::server::WebPkiClientVerifier::builder_with_provider(
            Arc::new(roots),
            Arc::new(rustls::crypto::ring::default_provider()),
        )
        .build()
        .map_err(error)
    }
    fn config(&self, verifier: Arc<dyn ClientCertVerifier>) -> Result<ServerConfig, String> {
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(error)?
            .with_client_cert_verifier(verifier)
            .with_single_cert(
                vec![self.server.clone().into()],
                rustls::pki_types::PrivatePkcs8KeyDer::from(self.server_key.clone()).into(),
            )
            .map_err(error)
    }
}
/// Checks everything about a member's certificate and its key except whether it has expired.
#[derive(Debug)]
struct AnyAge(Arc<dyn ClientCertVerifier>);
impl ClientCertVerifier for AnyAge {
    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        self.0.root_hint_subjects()
    }
    fn client_auth_mandatory(&self) -> bool {
        false
    }
    fn verify_client_cert(
        &self,
        leaf: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        // Judge it as of the moment the fleet CA issued it.
        let issued = member_leaf(leaf)
            .ok()
            .and_then(|leaf| u64::try_from(leaf.issued).ok())
            .ok_or(rustls::CertificateError::BadEncoding)?;
        let issued = UnixTime::since_unix_epoch(std::time::Duration::from_secs(issued));
        self.0.verify_client_cert(leaf, intermediates, issued)
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        leaf: &CertificateDer<'_>,
        signature: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls12_signature(message, leaf, signature)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        leaf: &CertificateDer<'_>,
        signature: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls13_signature(message, leaf, signature)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.supported_verify_schemes()
    }
}
fn leaves_need_renewal(server: &[u8], client: &[u8]) -> Result<bool, String> {
    Ok(leaf_needs_renewal(server)? || leaf_needs_renewal(client)?)
}
/// Whether a leaf is in the last 30 of its 90 days.
/// # Errors
/// Malformed certificates are rejected.
pub fn leaf_needs_renewal(der: &[u8]) -> Result<bool, String> {
    Ok(expires_at(der)? <= time::OffsetDateTime::now_utc() + time::Duration::days(30))
}
/// The member a client leaf names, and when it was issued.
#[derive(Debug, PartialEq, Eq)]
pub struct MemberLeaf {
    pub node_id: String,
    pub issued: i64,
    pub expires: i64,
}
/// Read a member's client leaf. This checks its shape only: the caller must already know
/// that the fleet CA signed it, from the TLS handshake or from its own records.
/// # Errors
/// Refuses anything but a client leaf naming exactly one member.
pub fn member_leaf(der: &[u8]) -> Result<MemberLeaf, String> {
    use x509_parser::extensions::GeneralName;
    let (rest, cert) = x509_parser::parse_x509_certificate(der).map_err(error)?;
    let usage = cert
        .extended_key_usage()
        .map_err(error)?
        .ok_or_else(|| error("usage"))?;
    let names = cert
        .subject_alternative_name()
        .map_err(error)?
        .ok_or_else(|| error("name"))?;
    let [GeneralName::DNSName(name)] = names.value.general_names.as_slice() else {
        return Err(error("name"));
    };
    let node_id = name
        .strip_suffix(NODE_DOMAIN)
        .filter(|id| crate::validation::valid_team(id))
        .ok_or_else(|| error("name"))?;
    if !rest.is_empty() || !usage.value.client_auth || usage.value.server_auth {
        return Err(error("usage"));
    }
    Ok(MemberLeaf {
        node_id: node_id.into(),
        issued: cert.validity().not_before.timestamp(),
        expires: cert.validity().not_after.timestamp(),
    })
}
fn expires_at(der: &[u8]) -> Result<time::OffsetDateTime, String> {
    let (rest, cert) = x509_parser::parse_x509_certificate(der).map_err(error)?;
    if !rest.is_empty() {
        return Err(error("trailing certificate data"));
    }
    time::OffsetDateTime::from_unix_timestamp(cert.validity().not_after.timestamp()).map_err(error)
}
fn leaf_params(
    name: &str,
    now: time::OffsetDateTime,
    ca_expiry: time::OffsetDateTime,
) -> Result<CertificateParams, String> {
    let mut params = CertificateParams::new(vec![name.into()]).map_err(error)?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, name);
    params.not_before = now - time::Duration::minutes(5);
    params.not_after = (now + time::Duration::days(90)).min(ca_expiry);
    Ok(params)
}
fn error(_: impl std::fmt::Display) -> String {
    "fleet TLS material or configuration rejected".into()
}
fn generate(node_id: &str) -> Result<FleetTls, String> {
    if !crate::validation::valid_team(node_id) {
        return Err("invalid node ID".into());
    }
    let ca_key = KeyPair::generate().map_err(error)?;
    let mut params = CertificateParams::new(Vec::<String>::new()).map_err(error)?;
    params.not_before = time::OffsetDateTime::now_utc() - time::Duration::minutes(5);
    params.not_after = params.not_before + time::Duration::days(3650);
    params.distinguished_name = rcgen::DistinguishedName::new();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "VegetableOS fleet CA");
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::CrlSign,
    ];
    let ca = params.self_signed(&ca_key).map_err(error)?;
    let mut tls = FleetTls {
        node_id: node_id.into(),
        ca: ca.der().to_vec(),
        ca_key: ca_key.serialize_der(),
        server: Vec::new(),
        server_key: Vec::new(),
        client: Vec::new(),
        client_key: Vec::new(),
    };
    tls.renew_leaves()?;
    Ok(tls)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use rustls::{
        ClientConfig, ClientConnection, ServerConnection,
        pki_types::{PrivatePkcs8KeyDer, ServerName},
    };
    fn handshake(server: &FleetTls, client: Option<&FleetTls>, tls12: bool) -> bool {
        handshake_with(server.server_config().unwrap(), server, client, tls12)
    }
    fn handshake_with(
        config: ServerConfig,
        server: &FleetTls,
        client: Option<&FleetTls>,
        tls12: bool,
    ) -> bool {
        let mut roots = RootCertStore::empty();
        roots.add(server.ca.clone().into()).unwrap();
        let builder =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_protocol_versions(&[if tls12 {
                    &rustls::version::TLS12
                } else {
                    &rustls::version::TLS13
                }])
                .unwrap()
                .with_root_certificates(roots);
        let client_config = if let Some(c) = client {
            // Unlike the ordinary way, this also lets a client show a certificate it has no key for.
            let key = PrivatePkcs8KeyDer::from(c.client_key.clone()).into();
            let key = rustls::crypto::ring::sign::any_supported_type(&key).unwrap();
            let shown = rustls::sign::CertifiedKey::new(vec![c.client.clone().into()], key);
            builder.with_client_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(shown)))
        } else {
            builder.with_no_client_auth()
        };
        let mut client = ClientConnection::new(
            Arc::new(client_config),
            ServerName::try_from("veg-hub.local").unwrap(),
        )
        .unwrap();
        let mut server = ServerConnection::new(Arc::new(config)).unwrap();
        for _ in 0..8 {
            let mut wire = Vec::new();
            client.write_tls(&mut wire).unwrap();
            server.read_tls(&mut wire.as_slice()).unwrap();
            if server.process_new_packets().is_err() {
                return false;
            }
            let mut wire = Vec::new();
            server.write_tls(&mut wire).unwrap();
            client.read_tls(&mut wire.as_slice()).unwrap();
            if client.process_new_packets().is_err() {
                return false;
            }
            if !client.is_handshaking() && !server.is_handshaking() {
                assert_eq!(
                    server.protocol_version(),
                    Some(rustls::ProtocolVersion::TLSv1_3)
                );
                return true;
            }
        }
        false
    }
    #[test]
    fn subjects_are_distinct_and_renewal_requires_a_signing_key() {
        let mut fleet = FleetTls::generate("veg-hub-01").unwrap();
        for (cert, expected) in [
            (&fleet.ca, "VegetableOS fleet CA"),
            (&fleet.server, "veg-hub.local"),
            (&fleet.client, "veg-hub-01"),
        ] {
            let (_, parsed) = x509_parser::parse_x509_certificate(cert).unwrap();
            assert_eq!(
                parsed
                    .subject()
                    .iter_common_name()
                    .next()
                    .unwrap()
                    .as_str()
                    .unwrap(),
                expected
            );
        }
        fleet
            .issue_leaves(rcgen::date_time_ymd(2000, 1, 1))
            .unwrap();
        fleet.ca_key.clear();
        assert!(fleet.renew_leaves().is_err());
        assert!(fleet.server_config().is_err());
    }
    #[test]
    fn renews_expired_and_near_expiry_leaves_from_same_ca() {
        for age in [61, 100] {
            let mut fleet = FleetTls::generate("veg-hub-01").unwrap();
            fleet
                .issue_leaves(time::OffsetDateTime::now_utc() - time::Duration::days(age))
                .unwrap();
            let ca = fleet.ca.clone();
            let old = fleet.client.clone();
            assert!(fleet.needs_renewal().unwrap());
            assert!(fleet.serving().needs_renewal().unwrap());
            if age == 100 {
                assert!(fleet.server_config().is_err());
            }
            fleet.renew_leaves().unwrap();
            assert_eq!(fleet.ca, ca);
            assert_ne!(fleet.client, old);
            assert!(!fleet.needs_renewal().unwrap());
            assert!(!fleet.serving().needs_renewal().unwrap());
            assert!(handshake(&fleet, Some(&fleet), false));
        }
    }
    #[test]
    fn member_leaf_names_one_member_and_refuses_other_leaves() {
        let mut fleet = FleetTls::generate("veg-node-01").unwrap();
        fleet
            .issue_node_leaves(time::OffsetDateTime::from_unix_timestamp(2_000_000_000).unwrap())
            .unwrap();
        assert_eq!(
            member_leaf(&fleet.client).unwrap(),
            MemberLeaf {
                node_id: "veg-node-01".into(),
                issued: 2_000_000_000 - 300,
                expires: 2_000_000_000 + 90 * 86400,
            }
        );
        // A server leaf, the CA, and trailing bytes identify nobody.
        assert!(member_leaf(&fleet.server).is_err());
        assert!(member_leaf(&fleet.ca).is_err());
        assert!(member_leaf(&[fleet.client.as_slice(), &[0]].concat()).is_err());
    }
    #[test]
    fn joining_takes_an_expired_member_but_no_other_certificate_or_key() {
        let fleet = FleetTls::generate("veg-hub-01").unwrap();
        let copy = |tls: &FleetTls| -> FleetTls {
            serde_json::from_slice(&serde_json::to_vec(tls).unwrap()).unwrap()
        };
        let joins = |client| {
            let config = fleet.serving().joining_config().unwrap();
            handshake_with(config, &fleet, client, false)
        };
        assert!(joins(None));
        let mut member = copy(&fleet);
        member.node_id = "veg-node-01".into();
        let long_ago = time::OffsetDateTime::now_utc() - time::Duration::days(100);
        member.issue_node_leaves(long_ago).unwrap();
        assert!(joins(Some(&member)));
        assert!(!handshake(&fleet, Some(&member), false));

        let mut without_key = copy(&member);
        without_key.client_key.clone_from(&fleet.client_key);
        assert!(!joins(Some(&without_key)));
        let mut server_leaf = copy(&member);
        server_leaf.client.clone_from(&member.server);
        server_leaf.client_key.clone_from(&member.server_key);
        assert!(!joins(Some(&server_leaf)));
        let mut stranger = FleetTls::generate("veg-node-01").unwrap();
        stranger.issue_node_leaves(long_ago).unwrap();
        assert!(!joins(Some(&stranger)));
    }
    #[test]
    fn tls_requires_current_fleet_client_and_tls13() {
        let fleet = FleetTls::generate("veg-hub-01").unwrap();
        assert!(handshake(&fleet, Some(&fleet), false));
        assert!(!handshake(&fleet, None, false));
        assert!(!handshake(
            &fleet,
            Some(&FleetTls::generate("veg-other-01").unwrap()),
            false
        ));
        assert!(!handshake(&fleet, Some(&fleet), true));
        let mut expired: FleetTls =
            serde_json::from_slice(&serde_json::to_vec(&fleet).unwrap()).unwrap();
        expired
            .issue_leaves(rcgen::date_time_ymd(2000, 1, 1))
            .unwrap();
        assert!(expired.server_config().is_err());
        assert!(!handshake(&fleet, Some(&expired), false));
    }
}
