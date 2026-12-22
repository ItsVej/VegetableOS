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
    let (tls, public) = receipt_credential(bytes)?;
    validate_identity(&tls.node_id, &public)?;
    validate_leaves(&tls, true)?;
    Ok(tls)
}
/// The credential in an adoption receipt and the adoption key it was issued to.
fn receipt_credential(bytes: &[u8]) -> Result<(FleetTls, Vec<u8>), String> {
    let p: super::adopt::Provisioning =
        serde_json::from_slice(bytes).map_err(|_| "invalid receipt")?;
    let mut value = p.node_credential;
    let public: Vec<u8> = serde_json::from_value(value["adoption_public_key"].clone())
        .map_err(|_| "missing adoption identity")?;
    value["ca_key"] = serde_json::json!([]);
    let tls = serde_json::from_value(value).map_err(|_| "invalid credential")?;
    Ok((tls, public))
}
fn validate_leaves(tls: &FleetTls, current: bool) -> Result<(), String> {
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
            if !current {
                roots.set_flags(openssl::x509::verify::X509VerifyFlags::NO_CHECK_TIME)?;
            }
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
    check().map_err(|_| "credential validation failed".into())
}
/// The credential to run with: the newest one a renewal saved, or else the original receipt.
/// The receipt never changes, so preferring it would undo every renewal at the next boot and
/// stop activation altogether once its 90 days were over.
fn select(saved: &[impl AsRef<[u8]>], receipt: &[u8]) -> Result<FleetTls, String> {
    let (original, public) = receipt_credential(receipt)?;
    validate_identity(&original.node_id, &public)?;
    saved
        .iter()
        .filter_map(|bytes| serde_json::from_slice::<FleetTls>(bytes.as_ref()).ok())
        .filter(|tls| {
            // Even an expired one counts: it is still newer than the receipt.
            tls.node_id == original.node_id
                && tls.ca == original.ca
                && validate_leaves(tls, false).is_ok()
                && issued(tls) >= issued(&original)
        })
        .max_by_key(issued)
        .map_or_else(|| validate(receipt), Ok)
}
fn issued(tls: &FleetTls) -> Option<i64> {
    veg_common::tls::member_leaf(&tls.client)
        .ok()
        .map(|leaf| leaf.issued)
}
/// Check a renewed credential against the installed one, ready to replace it.
/// # Errors
/// Refuses another identity or CA, a mismatched key, and anything not newer.
pub fn accept_renewal(
    current: &FleetTls,
    mut issued_value: serde_json::Value,
) -> Result<FleetTls, String> {
    issued_value["ca_key"] = serde_json::json!([]);
    let next: FleetTls =
        serde_json::from_value(issued_value).map_err(|_| "invalid renewed credential")?;
    validate_leaves(&next, true)?;
    if next.node_id != current.node_id || next.ca != current.ca || issued(&next) <= issued(current)
    {
        return Err("renewed credential is not a newer one for this machine".into());
    }
    Ok(next)
}
/// The installed credential, and the renewal behind it. Releases from before renewal reset the
/// first one to the receipt at every boot; the second survives being rolled back to them.
const INSTALLED: &str = "local.json";
const RENEWED: &str = "renewed.json";
/// Replace the installed credential with a renewed one.
/// # Errors
/// Leaves a working credential in place on any failure.
pub fn install_renewal(dir: &Path, tls: &FleetTls) -> Result<(), String> {
    install(dir, RENEWED, tls)?;
    install(dir, INSTALLED, tls)
}
/// Write one credential atomically and durably.
fn install(dir: &Path, name: &str, tls: &FleetTls) -> Result<(), String> {
    let bytes =
        zeroize::Zeroizing::new(serde_json::to_vec(tls).map_err(|_| "credential encoding")?);
    let temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .mode(0o600)
        .open(temp.path())
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    temp.persist(dir.join(name))
        .map_err(|_| "credential install failed")?;
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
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
/// The public key behind this machine's name in the fleet, from its adoption.
/// # Errors
/// Requires root and a committed adoption.
pub fn adoption_key() -> Result<Vec<u8>, String> {
    receipt_credential(&receipt()?).map(|(_, public)| public)
}
fn receipt() -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    Store::open(Path::new("/var/lib/vegetableos/authorization"), "local")
        .map_err(|e| e.to_string())?
        .adoption_receipt()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "no committed adoption".into())
}
/// # Errors
/// Requires root and the durable local authorization store; retries safely on boot.
pub fn run() -> Result<(), String> {
    if !rustix::process::geteuid().is_root() {
        return Err("activation requires root".into());
    }
    let receipt = receipt()?;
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
    let saved = [INSTALLED, RENEWED]
        .map(|name| zeroize::Zeroizing::new(fs::read(dir.join(name)).unwrap_or_default()));
    install(dir, INSTALLED, &select(&saved, &receipt)?)?;
    super::adopt::apply_hostname(&receipt).map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_keeps_a_renewed_credential_after_the_receipt_expires() {
        let days_ago = |n| time::OffsetDateTime::now_utc() - time::Duration::days(n);
        let mut node = FleetTls::generate("hub").unwrap();
        node.node_id = format!(
            "node-{}",
            &veg_common::identity::digest_hex(b"own adoption key")[..58]
        );
        let copy = |t: &FleetTls| -> FleetTls {
            serde_json::from_value(serde_json::to_value(t).unwrap()).unwrap()
        };
        node.issue_node_leaves(days_ago(100)).unwrap();
        let mut value =
            serde_json::json!({"node_credential":node,"owner_ssh_keys":[],"hostname":"carrot"});
        value["node_credential"]["adoption_public_key"] =
            serde_json::json!(b"own adoption key".as_slice());
        let receipt = serde_json::to_vec(&value).unwrap();
        let bytes = |t: &FleetTls| serde_json::to_vec(t).unwrap();

        // Nothing installed and the receipt has expired: refuse, as before.
        assert!(select(&[b""], &receipt).is_err());
        // Off since it joined: it still starts, so it can ask the hub to come back.
        let lapsed = select(&[bytes(&node)], &receipt).unwrap();
        assert_eq!(lapsed.client, node.client);
        let mut renewed = copy(&node);
        renewed.issue_node_leaves(days_ago(10)).unwrap();
        let chosen = |saved: &[Vec<u8>]| select(saved, &receipt).unwrap().client.clone();
        assert_eq!(chosen(&[bytes(&renewed)]), renewed.client);
        // An older release reset the installed one to the receipt; the renewal still wins.
        assert_eq!(chosen(&[bytes(&node), bytes(&renewed)]), renewed.client);
        // Even a renewed credential that lapsed is newer than the receipt.
        renewed.issue_node_leaves(days_ago(95)).unwrap();
        assert_eq!(chosen(&[bytes(&renewed)]), renewed.client);
        // Damaged, foreign and older files never win over the receipt.
        let mut foreign = FleetTls::generate("hub").unwrap();
        foreign.node_id = node.node_id.clone();
        foreign.renew_node_leaves().unwrap();
        let mut older = copy(&node);
        older.issue_node_leaves(days_ago(101)).unwrap();
        for bad in [b"{".to_vec(), bytes(&foreign), bytes(&older)] {
            assert!(select(&[bad], &receipt).is_err());
        }
    }
    #[test]
    fn renewal_accepts_only_a_newer_credential_for_the_same_machine() {
        let mut current = FleetTls::generate("node-a").unwrap();
        current
            .issue_node_leaves(time::OffsetDateTime::now_utc() - time::Duration::days(61))
            .unwrap();
        let value = |t: &FleetTls| {
            let mut value = serde_json::to_value(t).unwrap();
            value.as_object_mut().unwrap().remove("ca_key");
            value
        };
        let mut next: FleetTls =
            serde_json::from_value(serde_json::to_value(&current).unwrap()).unwrap();
        assert!(accept_renewal(&current, value(&current)).is_err());
        next.renew_node_leaves().unwrap();
        let dir = tempfile::tempdir().unwrap();
        install_renewal(dir.path(), &accept_renewal(&current, value(&next)).unwrap()).unwrap();
        let saved: FleetTls =
            serde_json::from_slice(&fs::read(dir.path().join("local.json")).unwrap()).unwrap();
        assert_eq!(saved.client, next.client);
        assert!(saved.ca_key.is_empty());
        for field in ["client_key", "ca"] {
            let mut wrong = value(&next);
            wrong[field] = value(&FleetTls::generate("node-a").unwrap())[field].clone();
            assert!(accept_renewal(&current, wrong).is_err(), "{field}");
        }
        next.node_id = "node-b".into();
        next.renew_node_leaves().unwrap();
        assert!(accept_renewal(&current, value(&next)).is_err());
    }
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
