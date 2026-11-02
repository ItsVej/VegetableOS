//! Release format 1: compact JSON in declaration order, no trailing newline.
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use std::io::Read;

pub const KEYS: &str = include_str!("../../../releases/keys.json");
pub const MAX_ISO_SIZE: u64 = 2 * 1024 * 1024 * 1024 - 1;
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseKey {
    pub label: String,
    pub public_key: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub tag: String,
    pub commit: String,
    pub iso: Iso,
    pub image: Image,
    pub created: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Iso {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub r#ref: String,
    pub digest: String,
}

#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| {
            [
                HEX[(b >> 4) as usize] as char,
                HEX[(b & 15) as usize] as char,
            ]
        })
        .collect()
}
/// # Errors
/// Invalid hex encoding.
pub fn unhex(value: &str) -> Result<Vec<u8>, String> {
    if !value.len().is_multiple_of(2)
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid lowercase hex".into());
    }
    (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}
fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len && unhex(value).is_ok()
}
#[must_use]
pub fn valid_tag(tag: &str) -> bool {
    tag.starts_with('v')
        && tag.len() <= 128
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
impl Manifest {
    /// # Errors
    /// JSON serialization failed.
    pub fn canonical(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(self).map_err(|e| e.to_string())
    }
    /// # Errors
    /// A schema field is invalid.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != 1
            || !valid_tag(&self.tag)
            || !is_hex(&self.commit, 40)
            || self.iso.name != "vegetableos-live.iso"
            || self.iso.size == 0
            || self.iso.size > MAX_ISO_SIZE
            || !is_hex(&self.iso.sha256, 64)
            || self.iso.url
                != format!(
                    "https://github.com/ItsVej/VegetableOS/releases/download/{}/vegetableos-live.iso",
                    self.tag
                )
            || self.image.r#ref != format!("ghcr.io/itsvej/vegetableos:{}", self.tag)
            || !self
                .image
                .digest
                .strip_prefix("sha256:")
                .is_some_and(|v| is_hex(v, 64))
            || self.created.len() != 20
            || !self.created.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                10 => b == b'T',
                13 | 16 => b == b':',
                19 => b == b'Z',
                _ => b.is_ascii_digit(),
            })
            // The browser has no leap seconds; `time` accepts a month-end `:60`.
            || &self.created[17..19] == "60"
            || time::OffsetDateTime::parse(
                &self.created,
                &time::format_description::well_known::Rfc3339,
            )
            .is_err()
        {
            return Err("invalid release manifest".into());
        }
        Ok(())
    }
}
/// # Errors
/// Malformed, noncanonical or unsupported manifest.
pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
    if bytes.len() > 16384 {
        return Err("invalid release manifest".into());
    }
    let m: Manifest = serde_json::from_slice(bytes).map_err(|_| "invalid release manifest")?;
    m.validate()?;
    if m.canonical()? != bytes {
        return Err("noncanonical manifest".into());
    }
    Ok(m)
}
/// # Errors
/// Invalid manifest or untrusted signature.
pub fn verify(bytes: &[u8], sig: &str) -> Result<Manifest, String> {
    let keys: Vec<ReleaseKey> = serde_json::from_str(KEYS).map_err(|e| e.to_string())?;
    verify_with(&keys, bytes, sig)
}
/// # Errors
/// Missing keys, invalid manifest or untrusted signature. Signature whitespace is refused.
pub fn verify_with(keys: &[ReleaseKey], bytes: &[u8], sig: &str) -> Result<Manifest, String> {
    if keys.is_empty() {
        return Err("no release key pinned".into());
    }
    let m = parse(bytes)?;
    if sig.len() != 128 {
        return Err("release signature refused".into());
    }
    let sig = unhex(sig).map_err(|_| "release signature refused")?;
    if !keys.iter().any(|key| {
        unhex(&key.public_key).is_ok_and(|k| {
            signature::UnparsedPublicKey::new(&signature::ED25519, k)
                .verify(bytes, &sig)
                .is_ok()
        })
    }) {
        return Err("release signature refused".into());
    }
    Ok(m)
}
/// # Errors
/// An input read failed.
pub fn checksum(mut input: impl Read) -> Result<(u64, String), String> {
    let mut ctx = digest::Context::new(&digest::SHA256);
    let mut size = 0;
    let mut buf = vec![0; 1024 * 1024];
    loop {
        let n = input.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
        size += n as u64;
    }
    Ok((size, hex(ctx.finish().as_ref())))
}
/// # Errors
/// An input read failed or ISO bytes mismatch.
pub fn verify_iso(m: &Manifest, input: impl Read) -> Result<(), String> {
    if checksum(input)? != (m.iso.size, m.iso.sha256.clone()) {
        return Err("ISO checksum mismatch".into());
    }
    Ok(())
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn shared_vectors() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/releases");
        let keys: Vec<ReleaseKey> =
            serde_json::from_slice(&std::fs::read(root.join("keys.json")).unwrap()).unwrap();
        for (name, error) in [
            ("good", None),
            ("bad-signature", Some("release signature refused")),
            ("wrong-key", Some("release signature refused")),
            ("unknown-key", Some("invalid release manifest")),
            ("wrong-format", Some("invalid release manifest")),
            ("bom", Some("invalid release manifest")),
            ("noncanonical", Some("noncanonical manifest")),
            ("signature-newline", Some("release signature refused")),
            ("signature-uppercase", Some("release signature refused")),
        ] {
            let bytes = std::fs::read(root.join(format!("{name}.json"))).unwrap();
            let sig = std::fs::read_to_string(root.join(format!("{name}.sig"))).unwrap();
            let result = verify_with(&keys, &bytes, &sig);
            assert_eq!(result.as_ref().err().map(String::as_str), error, "{name}");
            if let Ok(m) = result {
                verify_iso(&m, std::fs::File::open(root.join("good.iso")).unwrap()).unwrap();
                assert_eq!(
                    verify_iso(&m, std::fs::File::open(root.join("swapped.iso")).unwrap())
                        .unwrap_err(),
                    "ISO checksum mismatch"
                );
                for created in [
                    "2026-11-02t00:00:00z",
                    "2026-11-02T00:00:60Z",
                    "2026-06-30T23:59:60Z",
                    "2026-02-30T00:00:00Z",
                    "2026-11-02T24:00:00Z",
                ] {
                    let mut m = parse(&bytes).unwrap();
                    m.created = created.into();
                    assert_eq!(m.validate().unwrap_err(), "invalid release manifest");
                }
            }
        }
        assert_eq!(verify(b"", "").unwrap_err(), "no release key pinned");
    }
}
