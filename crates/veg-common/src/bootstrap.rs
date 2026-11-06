//! Single-use first-owner media authority; never serialize the plaintext code.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bootstrap {
    pub hash: [u8; 32],
    pub expires: u64,
}
/// Canonicalize pasted or grouped codes before hashing.
/// # Errors
/// Refuses codes without exactly 32 hexadecimal characters.
pub fn hash(code: &str) -> Result<[u8; 32], &'static str> {
    let code = zeroize::Zeroizing::new(
        code.to_ascii_lowercase()
            .chars()
            .filter(char::is_ascii_hexdigit)
            .collect::<String>(),
    );
    if code.len() != 32 {
        return Err("malformed bootstrap code");
    }
    let mut input = b"VegetableOS/first-owner-bootstrap/v1\0".to_vec();
    input.extend_from_slice(code.as_bytes());
    let input = zeroize::Zeroizing::new(input);
    let mut hash = [0; 32];
    hash.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, &input).as_ref());
    Ok(hash)
}
