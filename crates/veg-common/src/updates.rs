//! Authenticated update targets. Tags determine update precedence, never bootc inputs.
use crate::release::{self, Manifest, ReleaseKey};
use serde::{Deserialize, Serialize};
use std::{io::Read, path::Path};

pub const DEFAULT_SOURCE: &str = "https://github.com/ItsVej/VegetableOS/releases/latest/download";
/// Whether the hub is still taking its machines through an approved update.
#[must_use]
pub fn rollout_running(record: &serde_json::Value) -> bool {
    record["state"].as_str().is_some_and(|state| {
        !["applied", "failed", "consume_refused", "interrupted"].contains(&state)
    })
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub version: String,
    pub manifest_digest: String,
    pub image_digest: String,
    pub image: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_template: Option<release::WorkspaceTemplate>,
    /// Signed manifest creation time; fallback for unrecorded bench images.
    #[serde(default)]
    pub created: String,
}
impl Target {
    /// True only when this signed release was created after the booted image was built.
    /// Fails closed: a missing or malformed timestamp on either side is "not newer".
    #[must_use]
    pub fn newer_than(&self, booted_timestamp: Option<&str>) -> bool {
        match booted_timestamp {
            Some(b) if release::valid_created(b) && release::valid_created(&self.created) => {
                self.created.as_str() > b
            }
            _ => false,
        }
    }
    /// # Errors
    /// Refuses unsigned manifests and unpinned keys, including offline sources.
    pub fn verified(keys: &[ReleaseKey], bytes: &[u8], signature: &str) -> Result<Self, String> {
        if keys.is_empty() {
            return Err("no release key pinned yet".into());
        }
        let manifest = release::verify_with(keys, bytes, signature)?;
        Self::from_manifest(&manifest, bytes)
    }
    fn from_manifest(m: &Manifest, bytes: &[u8]) -> Result<Self, String> {
        let registry = m.image.r#ref.rsplit_once(':').ok_or("missing image tag")?.0;
        Ok(Self {
            version: m.tag.clone(),
            workspace_template: m.workspace_template.clone(),
            manifest_digest: crate::identity::digest_hex(bytes),
            image_digest: m.image.digest.clone(),
            image: format!("{registry}@{}", m.image.digest),
            created: m.created.clone(),
        })
    }
}
/// Read a local file/directory or an HTTPS release asset directory. No credentials.
/// # Errors
/// Missing, oversized or unreadable release inputs.
pub fn read_source(source: &str) -> Result<(Vec<u8>, String), String> {
    let read = |name: &str| -> Result<Vec<u8>, String> {
        if source.starts_with("https://") {
            let url = format!("{}/{name}", source.trim_end_matches('/'));
            let output = std::process::Command::new("/usr/bin/curl")
                .args([
                    "-q",
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--max-time",
                    "30",
                    "--max-filesize",
                    "16384",
                    "--",
                    &url,
                ])
                .env_clear()
                .env("PATH", "/usr/bin")
                .output()
                .map_err(|e| e.to_string())?;
            if !output.status.success() {
                return Err("release download failed".into());
            }
            Ok(output.stdout)
        } else {
            let path = Path::new(source.strip_prefix("file://").unwrap_or(source));
            let path = if path.is_dir() {
                path.join(name)
            } else if name == "manifest.json" {
                path.to_owned()
            } else {
                path.with_file_name(format!(
                    "{}.sig",
                    path.file_name()
                        .ok_or("missing filename")?
                        .to_string_lossy()
                ))
            };
            let mut bytes = Vec::new();
            std::fs::File::open(path)
                .map_err(|e| e.to_string())?
                .take(16385)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() > 16384 {
                return Err("release input too large".into());
            }
            Ok(bytes)
        }
    };
    Ok((
        read("manifest.json")?,
        String::from_utf8(read("manifest.json.sig")?).map_err(|e| e.to_string())?,
    ))
}
/// # Errors
/// Untrusted or unavailable release.
pub fn check(source: &str) -> Result<Target, String> {
    let keys: Vec<ReleaseKey> = serde_json::from_str(release::KEYS).map_err(|e| e.to_string())?;
    if keys.is_empty() {
        return Err("no release key pinned yet".into());
    }
    let (bytes, sig) = read_source(source)?;
    Target::verified(&keys, &bytes, &sig)
}
/// Only the booted deployment counts; a staged image is not running yet.
/// # Errors
/// Missing or malformed bootc status.
pub fn booted_digest(status: &serde_json::Value) -> Result<&str, String> {
    let digest = status["status"]["booted"]["image"]["imageDigest"]
        .as_str()
        .ok_or("bootc booted image digest unavailable")?;
    if !digest
        .strip_prefix("sha256:")
        .is_some_and(|s| s.len() == 64 && release::unhex(s).is_ok())
    {
        return Err("invalid booted image digest".into());
    }
    Ok(digest)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrecorded_image_fallback_requires_newer_creation_time() {
        let mut t = Target {
            version: "v1".into(),
            manifest_digest: String::new(),
            image_digest: String::new(),
            image: String::new(),
            workspace_template: None,
            created: "2026-11-05T10:39:43Z".into(),
        };
        // The fallback refuses publication times at or before the image build.
        assert!(!t.newer_than(Some("2026-11-05T21:40:23Z")));
        assert!(!t.newer_than(Some("2026-11-05T10:39:43Z")));
        assert!(t.newer_than(Some("2026-11-05T09:00:00Z")));
        // Fail closed on missing or malformed timestamps.
        assert!(!t.newer_than(None));
        assert!(!t.newer_than(Some("2026-11-05 09:00:00")));
        t.created = String::new();
        assert!(!t.newer_than(Some("2026-11-05T09:00:00Z")));
    }
    #[test]
    fn fleet_update_offline_source_has_no_signature_bypass() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = include_bytes!("../../../fixtures/releases/good.json");
        let sig = include_str!("../../../fixtures/releases/good.sig");
        std::fs::write(dir.path().join("manifest.json"), bytes).unwrap();
        std::fs::write(dir.path().join("manifest.json.sig"), sig).unwrap();
        let (read, signature) = read_source(dir.path().to_str().unwrap()).unwrap();
        assert_eq!(read, bytes);
        assert_eq!(signature, sig);
        // The production pin is the owner's key, so a fixture-signed source is refused.
        assert_eq!(
            check(dir.path().to_str().unwrap()).unwrap_err(),
            "release signature refused"
        );
    }
    #[test]
    fn fleet_update_release_trust_and_digest() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/releases");
        let keys = serde_json::from_slice::<Vec<ReleaseKey>>(
            &std::fs::read(dir.join("keys.json")).unwrap(),
        )
        .unwrap();
        let bytes = std::fs::read(dir.join("good.json")).unwrap();
        let sig = std::fs::read_to_string(dir.join("good.sig")).unwrap();
        assert_eq!(
            Target::verified(&[], &bytes, &sig).unwrap_err(),
            "no release key pinned yet"
        );
        let target = Target::verified(&keys, &bytes, &sig).unwrap();
        assert!(
            target
                .image
                .starts_with("ghcr.io/itsvej/vegetableos@sha256:")
        );
        assert!(!target.image.contains(&target.version));
        let wrong = std::fs::read_to_string(dir.join("wrong-key.sig")).unwrap();
        assert!(Target::verified(&keys, &bytes, &wrong).is_err());
        assert!(booted_digest(&serde_json::json!({"status":{"staged":{"image":{"imageDigest":target.image_digest}}}})).is_err());
    }
}
