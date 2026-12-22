//! Release format 1: compact JSON in declaration order, no trailing newline.
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use std::io::Read;

pub const KEYS: &str = include_str!("../../../releases/keys.json");
/// Largest accepted ISO: below 8 GiB (decisions 63 and 80). The image ships the workspace
/// template; while the repository is private, media come from an owner-supplied source.
pub const MAX_ISO_SIZE: u64 = 8 * 1024 * 1024 * 1024 - 1;
/// GitHub refuses release files of 2 GiB, so the ISO is published in parts of this size.
/// The signed size gives their number, and the signed checksum covers them joined.
pub const ISO_PART: u64 = 1024 * 1024 * 1024;
#[must_use]
pub fn iso_part_name(index: u64) -> String {
    format!("vegetableos-live.iso.part{index}")
}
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<Vec<CliArtifact>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_template: Option<WorkspaceTemplate>,
}
/// A locally imported Incus image; never an alias or a guest-controlled URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceTemplate {
    pub version: String,
    pub digest: String,
}
impl WorkspaceTemplate {
    #[must_use]
    pub fn valid(&self) -> bool {
        self.version.strip_prefix("ubuntu-26.04-").is_some_and(|v| {
            let parts: Vec<_> = v.split('.').collect();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|p| p.parse::<u64>().is_ok_and(|n| n.to_string() == *p))
        }) && self
            .digest
            .strip_prefix("sha256:")
            .is_some_and(|d| is_hex(d, 64))
    }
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

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CliArtifact {
    pub platform: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
}
impl CliArtifact {
    #[must_use]
    pub fn valid(&self, tag: &str) -> bool {
        matches!(
            self.platform.as_str(),
            "x86_64-unknown-linux-gnu"
                | "aarch64-unknown-linux-gnu"
                | "x86_64-unknown-linux-musl"
                | "aarch64-unknown-linux-musl"
                | "x86_64-apple-darwin"
                | "aarch64-apple-darwin"
        ) && self.size > 0
            && self.size <= 268_435_456
            && is_hex(&self.sha256, 64)
            && self.url
                == format!(
                    "https://github.com/ItsVej/VegetableOS/releases/download/{tag}/veg-{}",
                    self.platform
                )
    }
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
        let cli_valid = self.cli.as_ref().is_none_or(|artifacts| {
            !artifacts.is_empty()
                && artifacts.len() <= 6
                && artifacts.iter().all(|a| a.valid(&self.tag))
                && artifacts.windows(2).all(|w| w[0].platform < w[1].platform)
        });
        let format_valid = match self.format {
            1 => self.cli.is_none() && self.workspace_template.is_none(),
            2 => self.cli.is_some() && self.workspace_template.is_none(),
            3 => self
                .workspace_template
                .as_ref()
                .is_some_and(WorkspaceTemplate::valid),
            _ => false,
        };
        if !format_valid
            || !cli_valid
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
            || !valid_created(&self.created)
        {
            return Err("invalid release manifest".into());
        }
        Ok(())
    }
}
/// Validate canonical UTC release/image time with second precision.
#[must_use]
pub fn valid_created(t: &str) -> bool {
    t.len() == 20
        && t.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        })
        && &t[17..19] != "60"
        && time::OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).is_ok()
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
        assert_eq!(
            verify_with(&[], b"", "").unwrap_err(),
            "no release key pinned"
        );
        // Production pins only the owner's keys: never the TEST fixture key, and a
        // release signed with the fixture key is refused.
        let production: Vec<ReleaseKey> = serde_json::from_str(KEYS).unwrap();
        assert_eq!(production.len(), 2);
        assert_eq!(production[0].label, "owner release key 2026-11");
        assert_eq!(
            production[0].public_key,
            "b0afb1686c19ef502f045b788675707c23c81ac409e0a1a3d69d0c73dc183e4c"
        );
        assert_eq!(production[1].label, "owner release key 2026-11-08");
        assert_eq!(
            production[1].public_key,
            "8549ca30d7745d2d2ab8f877b6090b79fc86f3fb89905b0519ce702d99fb5ea2"
        );
        assert!(
            production
                .iter()
                .all(|p| keys.iter().all(|t| t.public_key != p.public_key))
        );
        let good = std::fs::read(root.join("good.json")).unwrap();
        let sig = std::fs::read_to_string(root.join("good.sig")).unwrap();
        assert_eq!(
            verify(&good, &sig).unwrap_err(),
            "release signature refused"
        );
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    #[test]
    fn fleet_update_template_manifest_is_compatible_and_signed() {
        use ring::{
            rand::SystemRandom,
            signature::{Ed25519KeyPair, KeyPair},
        };
        let mut m = parse(include_bytes!("../../../fixtures/releases/good.json")).unwrap();
        assert!(m.workspace_template.is_none());
        m.format = 3;
        m.workspace_template = Some(WorkspaceTemplate {
            version: "ubuntu-26.04-3.2.0".into(),
            digest: format!("sha256:{}", "a".repeat(64)),
        });
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let keys = [ReleaseKey {
            label: "test".into(),
            public_key: hex(key.public_key().as_ref()),
        }];
        let bytes = m.canonical().unwrap();
        let signature = hex(key.sign(&bytes).as_ref());
        verify_with(&keys, &bytes, &signature).unwrap();
        m.workspace_template.as_mut().unwrap().digest = format!("sha256:{}", "b".repeat(64));
        assert!(verify_with(&keys, &m.canonical().unwrap(), &signature).is_err());
        m.workspace_template.as_mut().unwrap().digest = "latest".into();
        assert!(m.validate().is_err());
        m.workspace_template.as_mut().unwrap().digest = format!("sha256:{}", "a".repeat(64));
        m.workspace_template.as_mut().unwrap().version = "ubuntu-26.04-03.2.0".into();
        assert!(m.validate().is_err());
        m.format = 1;
        assert!(m.validate().is_err());
    }
    #[test]
    fn iso_size_cap_allows_media_over_two_gib() {
        let mut m = parse(include_bytes!("../../../fixtures/releases/good.json")).unwrap();
        for size in [2_541_252_608, 2 * 1024 * 1024 * 1024, MAX_ISO_SIZE] {
            m.iso.size = size;
            m.validate().unwrap();
        }
        for size in [0, MAX_ISO_SIZE + 1] {
            m.iso.size = size;
            assert!(m.validate().is_err());
        }
    }
    #[test]
    fn fleet_update_v2_artifact_digests_are_signed_and_v1_stays_verifiable() {
        use ring::{
            rand::SystemRandom,
            signature::{Ed25519KeyPair, KeyPair},
        };
        let bytes = include_bytes!("../../../fixtures/releases/good.json");
        let mut m = parse(bytes).unwrap();
        assert_eq!(m.canonical().unwrap(), bytes);
        m.format = 2;
        m.cli = Some(vec![CliArtifact {
            platform: "x86_64-unknown-linux-gnu".into(),
            size: 3,
            sha256: hex(digest::digest(&digest::SHA256, b"veg").as_ref()),
            url: format!(
                "https://github.com/ItsVej/VegetableOS/releases/download/{}/veg-x86_64-unknown-linux-gnu",
                m.tag
            ),
        }]);
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let keys = vec![ReleaseKey {
            label: "ephemeral test".into(),
            public_key: hex(key.public_key().as_ref()),
        }];
        let canonical = m.canonical().unwrap();
        let signature = hex(key.sign(&canonical).as_ref());
        verify_with(&keys, &canonical, &signature).unwrap();
        m.cli.as_mut().unwrap()[0].sha256 = "f".repeat(64);
        assert!(verify_with(&keys, &m.canonical().unwrap(), &signature).is_err());
    }
}
