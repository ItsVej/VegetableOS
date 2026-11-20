//! The workspace template a node imports into its own Incus store.
//! Hashes are integrity checks. The enrolled hub is the only distributor.
use serde::Deserialize;

/// Incus alias this node creates workspaces from.
pub const ALIAS: &str = "ubuntu-26.04-3.6.2";
/// Copy shipped read-only in the OS image. Nodes import it and the hub serves it when present.
pub const IMAGE_STORE: &str = "/usr/share/vegetableos/workspace-template";
/// Hub copy served to enrolled nodes. The hub process can read this directory.
pub const HUB_STORE: &str = "/var/lib/vegetableos-hub/workspace-template";
/// Node copy used for the local Incus import. Root-only, like the rest of node state.
pub const NODE_STORE: &str = "/var/lib/vegetableos/workspace-template";
/// Metadata archive ceiling. The real archive is a few hundred bytes.
pub const MAX_METADATA: u64 = 1024 * 1024;
/// Disk ceiling. The published image is about 3.8 GiB; refuse unbounded downloads.
pub const MAX_DISK: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct Index {
    pub template_version: String,
    pub artifacts: Vec<Artifact>,
}
#[derive(Debug, Deserialize)]
pub struct Artifact {
    pub file: String,
    pub size_bytes: u64,
    pub sha256: String,
}

/// Closed download names. Callers never turn a manifest filename into a URL.
#[must_use]
pub fn part_file(part: &str) -> Option<String> {
    let suffix = match part {
        "metadata" => "metadata.tar.xz",
        "disk" => "qcow2",
        _ => return None,
    };
    Some(format!("{ALIAS}.{suffix}"))
}

/// # Errors
/// The index is not this node's template, or an artifact is the wrong size or name.
pub fn parse(bytes: &[u8]) -> Result<Index, String> {
    if bytes.len() > 16 * 1024 {
        return Err("template index too large".into());
    }
    let index: Index = serde_json::from_slice(bytes).map_err(|_| "invalid template index")?;
    if format!("ubuntu-26.04-{}", index.template_version) != ALIAS || index.artifacts.len() != 2 {
        return Err("template version or artifact set does not match this node".into());
    }
    for part in ["metadata", "disk"] {
        let name = part_file(part).ok_or("unknown template part")?;
        let artifact = index
            .artifacts
            .iter()
            .find(|a| a.file == name)
            .ok_or("missing template artifact")?;
        let limit = if part == "metadata" {
            MAX_METADATA
        } else {
            MAX_DISK
        };
        if artifact.size_bytes == 0 || artifact.size_bytes > limit || !is_sha256(&artifact.sha256) {
            return Err("template artifact size or hash is invalid".into());
        }
    }
    Ok(index)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> String {
        serde_json::json!({
            "template_version": "3.6.2",
            "artifacts": [
                {"file": format!("{ALIAS}.qcow2"), "size_bytes": 4, "sha256": "a".repeat(64)},
                {"file": format!("{ALIAS}.metadata.tar.xz"), "size_bytes": 4, "sha256": "b".repeat(64)}
            ]
        })
        .to_string()
    }

    #[test]
    fn accepts_the_pinned_alias_only() {
        let parsed = parse(index().as_bytes()).unwrap();
        assert_eq!(part_file("disk").unwrap(), format!("{ALIAS}.qcow2"));
        assert_eq!(parsed.artifacts.len(), 2);
        assert!(part_file("../disk").is_none());
        assert!(parse(b"{}").is_err());
        let mut bad = serde_json::from_str::<serde_json::Value>(&index()).unwrap();
        bad["template_version"] = serde_json::json!("3.6.0");
        assert!(parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        bad = serde_json::from_str::<serde_json::Value>(&index()).unwrap();
        bad["artifacts"][0]["file"] = serde_json::json!("../x.qcow2");
        assert!(parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        bad = serde_json::from_str::<serde_json::Value>(&index()).unwrap();
        bad["artifacts"][0]["sha256"] = serde_json::json!("A".repeat(64));
        assert!(parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        bad = serde_json::from_str::<serde_json::Value>(&index()).unwrap();
        bad["artifacts"][0]["size_bytes"] = serde_json::json!(MAX_DISK + 1);
        assert!(parse(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
}
