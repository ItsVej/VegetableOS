//! Hub-side wire contract. Node implementations independently verify these bytes.
#![allow(missing_debug_implementations)] // Never format provisioning material.
use super::{Operation, Owner, Result};
use crate::identity;
use ring::{aead, hmac};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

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
    pub node_credential: serde_json::Value,
    pub owner_ssh_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
}
#[must_use]
pub fn fields(domain: &[u8], values: &[&[u8]]) -> Vec<u8> {
    let mut out = domain.to_vec();
    for value in values {
        out.extend_from_slice(&(value.len() as u64).to_be_bytes());
        out.extend_from_slice(value);
    }
    out
}
/// Encrypt exact passkey-bound plaintext. The optional console code is never
/// included in the resulting envelope, errors, or persisted state.
/// # Errors
/// Rejects malformed keys/codes, low-order keys and mismatched payload digests.
pub fn seal(
    node: &[u8],
    plaintext: &[u8],
    owner: Owner,
    operation: Operation,
    assertion: serde_json::Value,
    code: Option<&str>,
) -> Result<Envelope> {
    if node.len() != 32
        || operation.parameters.get(&identity::digest_hex(node))
            != Some(&identity::digest_hex(plaintext))
    {
        return Err("adoption rejected".into());
    }
    let ephemeral = openssl::pkey::PKey::generate_x25519()?;
    let peer = openssl::pkey::PKey::public_key_from_raw_bytes(node, openssl::pkey::Id::X25519)?;
    let mut derive = openssl::derive::Deriver::new(&ephemeral)?;
    derive.set_peer(&peer)?;
    let shared = Zeroizing::new(derive.derive_to_vec()?);
    let mut ikm = Zeroizing::new(shared.to_vec());
    let secret = if let Some(code) = code {
        let compact = Zeroizing::new(code.split_whitespace().collect::<String>());
        if compact.len() != 64 {
            return Err("adoption rejected".into());
        }
        let secret = identity::unhex(&compact)?;
        ikm.extend_from_slice(&secret);
        Some(secret)
    } else {
        None
    };
    let public = ephemeral.raw_public_key()?;
    let info = fields(b"keys\0", &[node, &public]);
    let salt = ring::hkdf::Salt::new(
        ring::hkdf::HKDF_SHA256,
        b"VegetableOS/adoption-encryption/v1",
    );
    let mut key = Zeroizing::new([0; 32]);
    salt.extract(&ikm)
        .expand(&[&info], ring::hkdf::HKDF_SHA256)
        .map_err(|_| "adoption rejected")?
        .fill(key.as_mut())
        .map_err(|_| "adoption rejected")?;
    let random = identity::unhex(&identity::random_hex(12)?)?;
    let mut nonce = [0; 12];
    nonce.copy_from_slice(&random);
    let mut ciphertext = plaintext.to_vec();
    aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key.as_ref())
            .map_err(|_| "adoption rejected")?,
    )
    .seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(node),
        &mut ciphertext,
    )
    .map_err(|_| "adoption rejected")?;
    let mac = if let Some(secret) = secret {
        hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, &secret),
            &fields(
                b"VegetableOS/adoption-mac/v1\0",
                &[
                    node,
                    &serde_json::to_vec(&owner)?,
                    identity::digest_hex(&ciphertext).as_bytes(),
                ],
            ),
        )
        .as_ref()
        .to_vec()
    } else {
        Vec::new()
    };
    Ok(Envelope {
        ephemeral_key: public,
        nonce,
        owner,
        ciphertext,
        mac,
        operation,
        assertion,
    })
}
