//! Ed25519 hub identity and domain-separated fresh challenges. No join protocol.
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use zeroize::Zeroizing;

#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| {
            [
                char::from(DIGITS[(b >> 4) as usize]),
                char::from(DIGITS[(b & 15) as usize]),
            ]
        })
        .collect()
}
/// # Errors
/// Rejects invalid or uppercase hex.
pub fn unhex(s: &str) -> Result<Zeroizing<Vec<u8>>, &'static str> {
    if !crate::install_config::fleet::valid_hex(s, s.len() / 2) {
        return Err("invalid identity encoding");
    }
    s.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| {
            let digit = |b| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
            Ok(digit(c[0]) * 16 + digit(c[1]))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Zeroizing::new)
}
#[must_use]
pub fn digest_hex(bytes: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, bytes).as_ref())
}
/// # Errors
/// Fails closed if the system CSPRNG is unavailable.
pub fn random_hex(bytes: usize) -> Result<Zeroizing<String>, &'static str> {
    let mut data = Zeroizing::new(vec![0; bytes]);
    SystemRandom::new()
        .fill(&mut data)
        .map_err(|_| "system random unavailable")?;
    Ok(Zeroizing::new(hex(&data)))
}
/// Private PKCS#8 bytes are only transported in zeroizing storage.
/// # Errors
/// Fails closed on entropy or key generation errors.
pub fn generate() -> Result<(Zeroizing<String>, String), &'static str> {
    let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| "hub identity generation failed")?;
    let pair =
        Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| "hub identity generation failed")?;
    Ok((
        Zeroizing::new(hex(doc.as_ref())),
        hex(pair.public_key().as_ref()),
    ))
}
/// # Errors
/// Only valid Ed25519 PKCS#8 identities are accepted.
pub fn public_key(private: &str) -> Result<String, &'static str> {
    let bytes = unhex(private)?;
    let pair = Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| "invalid hub private identity")?;
    Ok(hex(pair.public_key().as_ref()))
}
/// # Errors
/// Rejects malformed private identities.
pub fn sign(private: &str, challenge: &[u8]) -> Result<Vec<u8>, &'static str> {
    let bytes = unhex(private)?;
    let pair = Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| "invalid hub private identity")?;
    Ok(pair.sign(challenge).as_ref().to_vec())
}

/// # Errors
/// Rejects any malformed key, signature or signed message.
pub fn verify(public: &str, message: &[u8], signature: &[u8]) -> Result<(), &'static str> {
    if !crate::install_config::fleet::valid_hex(public, 32) {
        return Err("invalid hub public identity");
    }
    let public = unhex(public)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public.as_slice())
        .verify(message, signature)
        .map_err(|_| "hub identity proof rejected")
}
