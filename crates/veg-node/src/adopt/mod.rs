//! Node-local adoption. Discovery and join proofs confer no authorization.
#![allow(missing_debug_implementations)] // Secrets and encrypted provisioning are not printable.
use ring::{aead, hmac};
use serde::{Deserialize, Serialize};

use veg_common::{
    authz::{Operation, Owner, Store},
    identity,
};
use zeroize::Zeroizing;
pub mod fleet;
mod service;
pub use service::serve;
#[cfg(feature = "test-support")]
pub use service::test_listener;
const ERROR: &str = "adoption rejected";
pub type Result<T> = std::result::Result<T, &'static str>;

/// JSON transport; vectors are byte arrays. Unknown fields are refused.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub ephemeral_key: Vec<u8>,
    pub nonce: [u8; 12],
    pub owner: Owner,
    pub ciphertext: Vec<u8>,
    pub mac: Vec<u8>,
    pub operation: Operation,
    pub assertion: serde_json::Value,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provisioning {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_username: Option<String>,
    #[serde(default)]
    pub hostname: Option<String>,
    pub node_credential: serde_json::Value,
    pub owner_ssh_keys: Vec<String>,
}

/// Secret is memory-only. A restart before approval generates a new code and
/// encryption key; a committed owner pin prevents any subsequent listener.
pub struct Pending {
    key: openssl::pkey::PKey<openssl::pkey::Private>,
    secret: Zeroizing<Vec<u8>>,
    pub public: Vec<u8>,
}
impl Pending {
    /// # Errors
    /// Fails closed on unavailable entropy.
    pub fn new() -> Result<Self> {
        let key = openssl::pkey::PKey::generate_x25519().map_err(|_| ERROR)?;
        let public = key.raw_public_key().map_err(|_| ERROR)?;
        let secret = identity::unhex(&identity::random_hex(32)?)?;
        Ok(Self {
            key,
            secret,
            public,
        })
    }
    /// Pairing code access for cross-crate listener tests only.
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn test_pairing_code(&self) -> String {
        identity::hex(&self.secret).clone()
    }
    /// Explicitly write only to a locally opened console, never stdout/journal.
    /// # Errors
    /// Console write errors contain no secret bytes.
    pub fn show_console(&self, address: std::net::SocketAddr) -> Result<()> {
        use std::io::Write;
        let mut console = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/console")
            .map_err(|_| ERROR)?;
        let text = Zeroizing::new(identity::hex(&self.secret));
        let grouped = Zeroizing::new(
            text.as_bytes()
                .chunks(4)
                .map(|c| std::str::from_utf8(c).unwrap_or(""))
                .collect::<Vec<_>>()
                .join(" "),
        );
        writeln!(console, "Welcome to your garden. Compare this fingerprint, then enter the code in Canopy.\nAddress: {address}\nFingerprint: {}\nPairing code: {}", identity::digest_hex(&self.public), grouped.as_str()).map_err(|_| ERROR)
    }
    /// Verify MAC before key agreement or decryption. No errors include input.
    fn decrypt(&self, e: &Envelope) -> Result<Zeroizing<Vec<u8>>> {
        let digest = identity::digest_hex(&e.ciphertext);
        let message = mac_message(&self.public, &e.owner, &digest)?;
        hmac::verify(
            &hmac::Key::new(hmac::HMAC_SHA256, &self.secret),
            &message,
            &e.mac,
        )
        .map_err(|_| ERROR)?;
        self.decrypt_with_secret(e, &self.secret)
    }
    fn decrypt_with_secret(&self, e: &Envelope, secret: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let peer = openssl::pkey::PKey::public_key_from_raw_bytes(
            &e.ephemeral_key,
            openssl::pkey::Id::X25519,
        )
        .map_err(|_| ERROR)?;
        let mut derive = openssl::derive::Deriver::new(&self.key).map_err(|_| ERROR)?;
        derive.set_peer(&peer).map_err(|_| ERROR)?;
        let shared = Zeroizing::new(derive.derive_to_vec().map_err(|_| ERROR)?);
        let key = encryption_key(&shared, &self.public, &e.ephemeral_key, secret)?;
        let mut plaintext = Zeroizing::new(e.ciphertext.clone());
        let len = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key.as_ref()).map_err(|_| ERROR)?,
        )
        .open_in_place(
            aead::Nonce::assume_unique_for_key(e.nonce),
            aead::Aad::from(self.public.as_slice()),
            &mut plaintext,
        )
        .map_err(|_| ERROR)?
        .len();
        plaintext.truncate(len);
        Ok(plaintext)
    }
    /// Complete only after the node verifies the owner's batch assertion.
    /// Owner pin, operation consumption and plaintext payload receipt commit in
    /// one FULL synchronous SQLite transaction (see `authz::Store::adopt`).
    /// # Errors
    /// Any malformed, unauthenticated or already adopted request is rejected.
    pub fn accept(&self, store: &mut Store, e: &Envelope, now: u64) -> Result<Zeroizing<Vec<u8>>> {
        if store.has_owner().map_err(|_| ERROR)? {
            return Err(ERROR);
        }
        let plaintext = self.decrypt(e)?;
        validate_payload(&plaintext)?;
        let payload: Provisioning = serde_json::from_slice(&plaintext).map_err(|_| ERROR)?;
        if let Some(node_id) = payload.node_credential["node_id"].as_str() {
            crate::activation::validate_identity(node_id, &self.public).map_err(|_| ERROR)?;
        }
        verify_membership(&self.public, &plaintext, &e.operation, now)?;
        store
            .adopt(&e.owner, &e.operation, e.assertion.clone(), &plaintext, now)
            .map_err(|_| ERROR)?;
        Ok(plaintext)
    }
}
fn validate_payload(bytes: &[u8]) -> Result<()> {
    let payload: Provisioning = serde_json::from_slice(bytes).map_err(|_| ERROR)?;
    if payload
        .owner_username
        .as_deref()
        .is_some_and(|name| !veg_common::install_config::valid_owner_username(name))
    {
        return Err(ERROR);
    }
    veg_common::validation::owner_keys(&payload.owner_ssh_keys).map_err(|_| ERROR)?;
    if payload
        .hostname
        .as_ref()
        .is_some_and(|h| !valid_hostname(h))
        || !payload.node_credential.is_object()
    {
        return Err(ERROR);
    }
    Ok(())
}
fn valid_hostname(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 63
        && h.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && h.as_bytes()[0].is_ascii_alphanumeric()
        && h.as_bytes()[h.len() - 1].is_ascii_alphanumeric()
}
/// Apply only the already committed, validated hostname; safe to retry after a crash.
/// # Errors
/// Host file or kernel hostname failures require supervisor retry.
pub fn apply_hostname(receipt: &[u8]) -> Result<()> {
    validate_payload(receipt)?;
    let payload: Provisioning = serde_json::from_slice(receipt).map_err(|_| ERROR)?;
    // Generic-media nodes have no firstboot owner. Only committed, node-verified
    // provisioning reaches here; transport authentication cannot install keys.
    let root = std::path::Path::new("/");
    if veg_common::owner_user::configured(root).is_none() {
        let owner = veg_common::install_config::Owner {
            username: payload.owner_username,
            password_hash: None,
            ssh_keys: payload.owner_ssh_keys.clone(),
            github: None,
        };
        let keys = veg_common::validation::owner_keys(&owner.ssh_keys)
            .map_err(|_| ERROR)?
            .join("\n");
        let mut run = |cmd: &str, args: &[&str]| {
            std::process::Command::new(cmd)
                .args(args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map_err(|_| ERROR)
                .and_then(|s| if s.success() { Ok(()) } else { Err(ERROR) })
        };
        veg_common::owner_user::provision(root, &owner, &keys, &mut run).map_err(|_| ERROR)?;
        veg_common::owner_user::configure_ssh(root, &mut run).map_err(|_| ERROR)?;
        run("systemctl", &["reload", "sshd.service"])?;
    }

    if let Some(hostname) = payload.hostname {
        std::fs::write("/etc/hostname", format!("{hostname}\n")).map_err(|_| ERROR)?;
        if !std::process::Command::new("/usr/bin/timeout")
            .args([
                "--signal=KILL",
                "5s",
                "/usr/bin/hostnamectl",
                "set-hostname",
                &hostname,
            ])
            .status()
            .map_err(|_| ERROR)?
            .success()
        {
            return Err(ERROR);
        }
    }
    Ok(())
}
/// Canonical batch parameters: fingerprint -> SHA256 of exact plaintext bytes.
/// # Errors
/// Missing self, invalid digests, expiry and any non-adoption action fail.
pub fn verify_membership(public: &[u8], plaintext: &[u8], op: &Operation, now: u64) -> Result<()> {
    let fingerprint = identity::digest_hex(public);
    if op.kind != "adopt"
        || op.node != "batch"
        || op.target != "fleet"
        || now >= op.expires
        || op.expires > now.saturating_add(veg_common::authz::MAX_TTL)
        || op.parameters.is_empty()
        || op.parameters.len() > 1024
        || op.parameters.iter().any(|(k, v)| {
            !veg_common::install_config::fleet::valid_hex(k, 32)
                || !veg_common::install_config::fleet::valid_hex(v, 32)
        })
        || op.parameters.get(&fingerprint) != Some(&identity::digest_hex(plaintext))
    {
        return Err(ERROR);
    }
    Ok(())
}
fn fields(domain: &[u8], values: &[&[u8]]) -> Vec<u8> {
    let mut out = domain.to_vec();
    for v in values {
        out.extend_from_slice(&(v.len() as u64).to_be_bytes());
        out.extend_from_slice(v);
    }
    out
}
/// # Errors
/// Rejects a malformed owner encoding.
pub fn mac_message(node: &[u8], owner: &Owner, digest: &str) -> Result<Vec<u8>> {
    let owner = serde_json::to_vec(owner).map_err(|_| ERROR)?;
    Ok(fields(
        b"VegetableOS/adoption-mac/v1\0",
        &[node, &owner, digest.as_bytes()],
    ))
}
/// HKDF-SHA256: fixed salt, shared secret plus console secret IKM (empty for fleet).
/// # Errors
/// Rejects invalid shared secret or KDF failure.
pub fn encryption_key(
    shared: &[u8],
    node: &[u8],
    ephemeral: &[u8],
    secret: &[u8],
) -> Result<Zeroizing<[u8; 32]>> {
    if shared.len() != 32 || (!secret.is_empty() && secret.len() != 32) {
        return Err(ERROR);
    }
    let mut ikm = Zeroizing::new(shared.to_vec());
    ikm.extend_from_slice(secret);
    let salt = ring::hkdf::Salt::new(
        ring::hkdf::HKDF_SHA256,
        b"VegetableOS/adoption-encryption/v1",
    );
    let info = fields(b"keys\0", &[node, ephemeral]);
    let mut key = Zeroizing::new([0; 32]);
    salt.extract(&ikm)
        .expand(&[&info], ring::hkdf::HKDF_SHA256)
        .map_err(|_| ERROR)?
        .fill(key.as_mut())
        .map_err(|_| ERROR)?;
    Ok(key)
}
#[cfg(test)]
mod tests;
