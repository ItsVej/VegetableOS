//! RFC 8291 section 3 / RFC 8188: exactly one aes128gcm record.
use super::{Result, invalid};
use p256::{PublicKey, Sec1Point, SecretKey};
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
struct Length(usize);
impl hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}
fn expand<const N: usize>(prk: &hkdf::Prk, info: &[u8]) -> Result<[u8; N]> {
    let mut out = [0; N];
    prk.expand(&[info], Length(N))
        .map_err(|_| invalid())?
        .fill(&mut out)
        .map_err(|_| invalid())?;
    Ok(out)
}
fn material(
    secret: &SecretKey,
    public: &PublicKey,
    auth: &[u8],
    salt: &[u8],
    receiver: &[u8],
    sender: &[u8],
) -> Result<([u8; 16], [u8; 12])> {
    if auth.len() != 16 || salt.len() != 16 {
        return Err(invalid());
    }
    let shared = secret.diffie_hellman(public);
    let mut info = b"WebPush: info\0".to_vec();
    info.extend_from_slice(receiver);
    info.extend_from_slice(sender);
    let extracted = hkdf::Salt::new(hkdf::HKDF_SHA256, auth).extract(shared.raw_secret_bytes());
    let ikm: [u8; 32] = expand(&extracted, &info)?;
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&ikm);
    Ok((
        expand(&prk, b"Content-Encoding: aes128gcm\0")?,
        expand(&prk, b"Content-Encoding: nonce\0")?,
    ))
}
pub(super) fn encrypt(payload: &[u8], receiver: &[u8], auth: &[u8]) -> Result<Vec<u8>> {
    let rng = SystemRandom::new();
    let mut salt = [0; 16];
    rng.fill(&mut salt).map_err(|_| invalid())?;
    let secret = loop {
        let mut bytes = [0; 32];
        rng.fill(&mut bytes).map_err(|_| invalid())?;
        if let Ok(secret) = SecretKey::from_slice(&bytes) {
            break secret;
        }
    };
    encrypt_with(payload, receiver, auth, &secret, salt)
}
fn encrypt_with(
    payload: &[u8],
    receiver: &[u8],
    auth: &[u8],
    secret: &SecretKey,
    salt: [u8; 16],
) -> Result<Vec<u8>> {
    // 4096 is the complete push-service message limit, including the 86-byte header.
    if payload.len() > 3993 {
        return Err(invalid());
    }
    let public = PublicKey::from_sec1_bytes(receiver).map_err(|_| invalid())?;
    let sender = Sec1Point::from(secret.public_key());
    let (key, nonce) = material(secret, &public, auth, &salt, receiver, sender.as_bytes())?;
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &key).map_err(|_| invalid())?,
    );
    let mut record = payload.to_vec();
    record.push(2); // final-record delimiter; no padding
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::empty(),
        &mut record,
    )
    .map_err(|_| invalid())?;
    let mut out = salt.to_vec();
    out.extend_from_slice(&4096u32.to_be_bytes());
    out.push(65);
    out.extend_from_slice(sender.as_bytes());
    out.extend_from_slice(&record);
    Ok(out)
}
#[cfg(test)]
pub(super) fn decrypt(bytes: &[u8], secret: &SecretKey, auth: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() < 103 || bytes[20] != 65 {
        return Err(invalid());
    }
    let sender = &bytes[21..86];
    let public = PublicKey::from_sec1_bytes(sender).map_err(|_| invalid())?;
    let receiver = Sec1Point::from(secret.public_key());
    let (key, nonce) = material(
        secret,
        &public,
        auth,
        &bytes[..16],
        receiver.as_bytes(),
        sender,
    )?;
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &key).map_err(|_| invalid())?,
    );
    let mut record = bytes[86..].to_vec();
    let plain = key
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::empty(),
            &mut record,
        )
        .map_err(|_| invalid())?;
    let end = plain.iter().rposition(|b| *b != 0).ok_or_else(invalid)?;
    if plain[end] != 2 {
        return Err(invalid());
    }
    Ok(plain[..end].to_vec())
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[test]
fn published_encryption_vector() {
    use super::decode;
    let secret =
        SecretKey::from_slice(&decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw").unwrap())
            .unwrap();
    let ua = decode(
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
    )
    .unwrap();
    let auth = decode("BTBZMqHH6r4Tts7J_aSIgg").unwrap();
    let salt = decode("DGv6ra1nlYgDCS1FRnbzlw")
        .unwrap()
        .try_into()
        .unwrap();
    let cipher = encrypt_with(
        b"When I grow up, I want to be a watermelon",
        &ua,
        &auth,
        &secret,
        salt,
    )
    .unwrap();
    assert_eq!(cipher, decode("DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN").unwrap());
}
