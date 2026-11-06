//! Activate only a committed, owner-approved receipt. All files stay on the host.
use openssl::{
    pkey::PKey,
    stack::Stack,
    x509::{X509, X509PurposeId, X509StoreContext, store::X509StoreBuilder},
};
use std::{
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};
use veg_common::{authz::Store, tls::FleetTls};

/// Validate both issued leaves, their private keys, CA chain, time and node SAN.
/// # Errors
/// Any mismatch refuses activation without changing installed material.
pub fn validate(bytes: &[u8]) -> Result<FleetTls, String> {
    let p: super::adopt::Provisioning =
        serde_json::from_slice(bytes).map_err(|_| "invalid receipt")?;
    let mut value = p.node_credential;
    let public: Vec<u8> = serde_json::from_value(value["adoption_public_key"].clone())
        .map_err(|_| "missing adoption identity")?;
    value["ca_key"] = serde_json::json!([]);
    let tls: FleetTls = serde_json::from_value(value).map_err(|_| "invalid credential")?;
    validate_identity(&tls.node_id, &public)?;
    if !veg_common::validation::valid_team(&tls.node_id) {
        return Err("invalid node identity".into());
    }
    let check = || -> Result<(), Box<dyn std::error::Error>> {
        for (cert, key, purpose) in [
            (&tls.client, &tls.client_key, X509PurposeId::SSL_CLIENT),
            (&tls.server, &tls.server_key, X509PurposeId::SSL_SERVER),
        ] {
            let mut roots = X509StoreBuilder::new()?;
            roots.add_cert(X509::from_der(&tls.ca)?)?;
            roots.set_purpose(purpose)?;
            let roots = roots.build();
            let cert = X509::from_der(cert)?;
            let key = PKey::private_key_from_der(key)?;
            if !cert.public_key()?.public_eq(&key) {
                return Err("key mismatch".into());
            }
            let chain = Stack::new()?;
            if !X509StoreContext::new()?.init(
                &roots,
                &cert,
                &chain,
                openssl::x509::X509StoreContextRef::verify_cert,
            )? {
                return Err("invalid issuer or validity".into());
            }
        }
        for leaf in [&tls.client, &tls.server] {
            let cert = X509::from_der(leaf)?;
            let sans = cert.subject_alt_names().ok_or("missing identity")?;
            if sans.len() != 1
                || sans[0].dnsname()
                    != Some(format!("{}.nodes.vegetableos.invalid", tls.node_id).as_str())
            {
                return Err("identity mismatch".into());
            }
        }
        Ok(())
    };
    check().map_err(|_| "credential validation failed".to_string())?;
    Ok(tls)
}
/// Bind an issued identity to this node's own adoption public key.
/// # Errors
/// Rejects a valid credential issued for another node.
pub fn validate_identity(node_id: &str, public: &[u8]) -> Result<(), String> {
    let fingerprint = veg_common::identity::digest_hex(public);
    if node_id != format!("node-{}", &fingerprint[..58]) {
        return Err("adoption identity mismatch".into());
    }
    Ok(())
}
/// # Errors
/// Requires root and the durable local authorization store; retries safely on boot.
pub fn run() -> Result<(), String> {
    if !rustix::process::geteuid().is_root() {
        return Err("activation requires root".into());
    }
    let store = Store::open(Path::new("/var/lib/vegetableos/authorization"), "local")
        .map_err(|e| e.to_string())?;
    let receipt = store
        .adoption_receipt()
        .map_err(|e| e.to_string())?
        .ok_or("no committed adoption")?;
    let tls = validate(&receipt)?;
    let dir = Path::new("/var/lib/vegetableos/tls");
    for path in dir.ancestors() {
        if let Ok(meta) = fs::symlink_metadata(path) {
            use std::os::unix::fs::MetadataExt;
            if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
                return Err("unsafe activation path".into());
            }
        }
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let bytes =
        zeroize::Zeroizing::new(serde_json::to_vec(&tls).map_err(|_| "credential encoding")?);
    let temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .mode(0o600)
        .open(temp.path())
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    temp.persist(dir.join("local.json"))
        .map_err(|_| "credential install failed")?;
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    super::adopt::apply_hostname(&receipt).map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_refuses_key_identity_issuer_and_validity_substitution() {
        let hub = FleetTls::generate("hub").unwrap();
        let mut node: FleetTls =
            serde_json::from_slice(&serde_json::to_vec(&hub).unwrap()).unwrap();
        node.node_id = format!(
            "node-{}",
            &veg_common::identity::digest_hex(b"own adoption key")[..58]
        );
        node.renew_node_leaves().unwrap();
        let receipt = |t: &FleetTls| {
            let mut value =
                serde_json::json!({"node_credential":t,"owner_ssh_keys":[],"hostname":"carrot"});
            value["node_credential"]["adoption_public_key"] =
                serde_json::json!(b"own adoption key".as_slice());
            serde_json::to_vec(&value).unwrap()
        };
        assert!(validate(&receipt(&node)).is_ok());
        // A correctly signed certificate with the matching key still fails after expiry.
        let original = X509::from_der(&node.client).unwrap();
        let mut expired = X509::builder().unwrap();
        expired.set_version(2).unwrap();
        expired.set_subject_name(original.subject_name()).unwrap();
        expired.set_issuer_name(original.issuer_name()).unwrap();
        let public = original.public_key().unwrap();
        expired.set_pubkey(&public).unwrap();
        let before = openssl::asn1::Asn1Time::from_unix(1).unwrap();
        let after = openssl::asn1::Asn1Time::from_unix(100).unwrap();
        expired.set_not_before(&before).unwrap();
        expired.set_not_after(&after).unwrap();
        let ca_key = PKey::private_key_from_der(&hub.ca_key).unwrap();
        expired
            .sign(&ca_key, openssl::hash::MessageDigest::sha256())
            .unwrap();
        let valid = node.client.clone();
        node.client = expired.build().to_der().unwrap();
        assert!(validate(&receipt(&node)).is_err());
        node.client = valid;
        let wrong = FleetTls::generate("other").unwrap();
        for field in ["node_id", "ca", "client_key", "server_key", "client"] {
            let mut value: serde_json::Value = serde_json::from_slice(&receipt(&node)).unwrap();
            value["node_credential"][field] = serde_json::to_value(&wrong).unwrap()[field].clone();
            assert!(
                validate(&serde_json::to_vec(&value).unwrap()).is_err(),
                "{field}"
            );
        }
    }
}

#[cfg(test)]
#[test]
fn activation_binds_own_fingerprint() {
    let public = b"own adoption key";
    let id = format!("node-{}", &veg_common::identity::digest_hex(public)[..58]);
    assert!(validate_identity(&id, public).is_ok());
    assert!(validate_identity(&id, b"other node").is_err());
}
