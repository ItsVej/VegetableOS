//! Shared, offline bootstrap input validation. Errors never include input.

#[must_use]
pub fn valid_dns(value: &str, fqdn: bool) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && (!fqdn || value.contains('.'))
        && !value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

#[must_use]
pub fn valid_team(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[must_use]
pub fn valid_aud(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[must_use]
pub fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

/// Validate one OpenSSH public key and remove its comment.
/// No options, certificates, private keys, or additional lines are accepted.
/// # Errors
/// Rejects malformed keys, options, certificates and unsupported algorithms.
pub fn public_key(text: &str) -> Result<String, String> {
    let text = text.strip_suffix("\n").unwrap_or(text);
    let text = text.strip_suffix("\r").unwrap_or(text);
    if text.len() > 16384
        || text.contains(['\r', '\n'])
        || text.chars().any(|c| c.is_control() && c != '\t')
    {
        return Err("expected exactly one OpenSSH public key".into());
    }
    let kind = text.split_whitespace().next().unwrap_or("");
    if ![
        "ssh-ed25519",
        "ssh-rsa",
        "ecdsa-sha2-nistp256",
        "ecdsa-sha2-nistp384",
        "ecdsa-sha2-nistp521",
        "sk-ssh-ed25519@openssh.com",
        "sk-ecdsa-sha2-nistp256@openssh.com",
    ]
    .contains(&kind)
    {
        return Err(
            "unsupported public key type; no options, certificates or private keys allowed".into(),
        );
    }
    let key =
        ssh_key::PublicKey::from_openssh(text).map_err(|_| "invalid OpenSSH public key body")?;
    validate_key_material(key.key_data())?;
    let mut key = key;
    key.set_comment("");
    key.to_openssh()
        .map(|s| format!("{s}\n"))
        .map_err(|_| "invalid OpenSSH public key body".into())
}

fn validate_key_material(key: &ssh_key::public::KeyData) -> Result<(), String> {
    use ssh_key::public::{EcdsaPublicKey, KeyData};
    let valid = match key {
        KeyData::Ecdsa(EcdsaPublicKey::NistP256(p)) => {
            p256::PublicKey::from_sec1_bytes(p.as_bytes()).is_ok()
        }
        KeyData::Ecdsa(EcdsaPublicKey::NistP384(p)) => {
            p384::PublicKey::from_sec1_bytes(p.as_bytes()).is_ok()
        }
        KeyData::Ecdsa(EcdsaPublicKey::NistP521(p)) => {
            p521::PublicKey::from_sec1_bytes(p.as_bytes()).is_ok()
        }
        KeyData::SkEcdsaSha2NistP256(k) => {
            p256::PublicKey::from_sec1_bytes(k.ec_point().as_bytes()).is_ok()
        }
        KeyData::Rsa(k) => {
            let n = k.n.as_positive_bytes().unwrap_or_default();
            let e = k.e.as_positive_bytes().unwrap_or_default();
            // OpenSSH's modern minimum; odd modulus and a sensible odd exponent.
            let bits = n.len() * 8 - n.first().map_or(0, |b| b.leading_zeros() as usize);
            (2048..=16384).contains(&bits)
                && n.last().is_some_and(|b| b & 1 == 1)
                && (1..=8).contains(&e.len())
                && e.last().is_some_and(|b| b & 1 == 1)
                && (e.len() > 1 || e[0] >= 3)
        }
        KeyData::Ed25519(_) | KeyData::SkEd25519(_) => true,
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err("invalid SSH public key material (RSA needs 2048–16384 bits; EC point must be on curve)".into())
    }
}

/// GitHub usernames: 1–39 ASCII letters/digits or single interior hyphens.
#[must_use]
pub fn valid_github(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Validate 1–8 keys, deduplicating public key material (comments do not count).
/// Preserve the first key's comment for the owner's review.
/// # Errors
/// Rejects empty/oversized lists or invalid keys.
pub fn owner_keys(keys: &[String]) -> Result<Vec<String>, &'static str> {
    if keys.is_empty() || keys.len() > 1024 {
        return Err("owner needs 1–8 SSH public keys");
    }
    let mut seen = Vec::new();
    let mut result = Vec::new();
    for key in keys {
        let canonical = public_key(key).map_err(|_| "invalid owner SSH public key")?;
        if !seen.contains(&canonical) {
            seen.push(canonical);
            result.push(key.trim().to_owned());
        }
    }
    if result.len() > 8 {
        return Err("owner needs 1–8 unique SSH public keys");
    }
    Ok(result)
}

#[must_use]
pub fn safe_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
#[must_use]
pub fn valid_hostname(s: &str) -> bool {
    valid_dns(s, false) && s.len() <= 64
}
#[must_use]
pub fn valid_disk_sizes(min: u64, max: u64) -> bool {
    min >= 1 << 30 && max <= 1 << 50 && min <= max
}
#[must_use]
pub fn valid_wifi_passphrase(s: &str) -> bool {
    (8..=63).contains(&s.len()) && s.bytes().all(|b| (b' '..=b'~').contains(&b))
        || s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
#[must_use]
pub fn valid_pairing_secret(s: &str) -> bool {
    safe_text(s, 1024) && s.len() >= 16
}
#[must_use]
pub fn valid_hub(s: &str) -> bool {
    if s.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    if let Ok(address) = s.parse::<std::net::SocketAddr>() {
        return address.port() != 0;
    }
    let (host, port) = s.split_once(':').map_or((s, None), |(h, p)| (h, Some(p)));
    valid_dns(host, false) && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::elliptic_curve::sec1::ToSec1Point;
    use ssh_key::{
        Mpint, PublicKey,
        public::{EcdsaPublicKey, RsaPublicKey},
    };
    #[test]
    fn wifi_passphrase_ascii_boundaries_and_hex_psk() {
        for good in [" ".repeat(8), "~".repeat(63), "aA09".repeat(16)] {
            assert!(valid_wifi_passphrase(&good));
        }
        for bad in [
            "a".repeat(7),
            "g".repeat(64),
            "a".repeat(65),
            "é".repeat(8),
            "1234567\n".into(),
            "1234567\x7f".into(),
            "1234567\x1f".into(),
        ] {
            assert!(!valid_wifi_passphrase(&bad), "{bad:?}");
        }
    }
    #[test]
    fn rejects_off_curve_weak_rsa_and_noncanonical_base64() {
        // Standard curve generator, public fixture only; no private key generated.
        let generator = p256::AffinePoint::GENERATOR.to_sec1_point(false);
        let point = EcdsaPublicKey::from_sec1_bytes(generator.as_bytes()).unwrap();
        let key = PublicKey::new(point.into(), "FAKE-generator-fixture")
            .to_openssh()
            .unwrap();
        assert!(public_key(&key).is_ok());
        let mut bad_point = [0; 65];
        bad_point[0] = 4;
        let bad = PublicKey::new(
            EcdsaPublicKey::from_sec1_bytes(&bad_point).unwrap().into(),
            "FAKE-off-curve",
        )
        .to_openssh()
        .unwrap();
        assert!(public_key(&bad).is_err());
        let rsa = RsaPublicKey {
            e: Mpint::from_positive_bytes(&[3]).unwrap(),
            n: Mpint::from_positive_bytes(&[0x80, 1]).unwrap(),
        };
        assert!(
            public_key(
                &PublicKey::new(rsa.into(), "FAKE-small-RSA")
                    .to_openssh()
                    .unwrap()
            )
            .is_err()
        );
        let encoded = key.split_whitespace().nth(1).unwrap();
        assert!(encoded.ends_with('='));
        let mut noncanonical = encoded.as_bytes().to_vec();
        let index = noncanonical.len() - 2;
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let value = alphabet
            .iter()
            .position(|b| *b == noncanonical[index])
            .unwrap();
        noncanonical[index] = alphabet[value | 1];
        assert!(
            public_key(&key.replace(encoded, &String::from_utf8(noncanonical).unwrap())).is_err()
        );
    }
    #[test]
    fn shared_field_boundaries() {
        assert!(valid_disk_sizes(1 << 30, 1 << 50));
        assert!(!valid_disk_sizes(1 << 30, (1 << 50) + 1));
        assert!(valid_wifi_passphrase("FAKE-password"));
        assert!(!valid_wifi_passphrase("short"));
        assert!(!valid_wifi_passphrase("FAKE-pass\n"));
        assert!(valid_pairing_secret("FAKE-pairing-secret"));
        assert!(!valid_pairing_secret("short"));
        assert!(valid_hub("[2001:db8::1]:443"));
        assert!(!valid_hub("192.0.2.1:0"));
    }
}
