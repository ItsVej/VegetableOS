//! Catalog trust boundary. Pins come from trusted catalog state, never the submitted manifest.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use veg_common::identity::digest_hex;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u8,
    #[serde(deserialize_with = "Option::deserialize")]
    pub runtime: Option<Runtime>,
    pub name: String,
    pub version: String,
    pub egress: Vec<String>,
    pub ports: Vec<u16>,
    pub credential_types: Vec<String>,
    pub skills: Vec<String>,
    pub mcp: Vec<String>,
    pub installer: String,
    pub artifacts: Vec<Artifact>,
    pub licenses: Vec<RecipeLicense>,
}

/// Pinned VM envelope. Explicit null means the existing workspace defaults; any declaration
/// requires owner approval, including declarations equal to those defaults.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    pub vcpu: u16,
    pub memory_gib: u16,
    pub disk_gib: u16,
    pub bridge: Bridge,
    #[serde(deserialize_with = "Option::deserialize")]
    pub reserved_address: Option<std::net::Ipv4Addr>,
    #[serde(deserialize_with = "unique_ports")]
    pub ingress_ports: BTreeSet<u16>,
    pub guest_docker_override: bool,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Bridge {
    Workspace,
    Operator,
    Bot,
}
fn unique_ports<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeSet<u16>, D::Error> {
    let ports = Vec::<u16>::deserialize(d)?;
    let unique: BTreeSet<_> = ports.iter().copied().collect();
    if unique.len() != ports.len() {
        return Err(serde::de::Error::custom("duplicate ingress port"));
    }
    Ok(unique)
}
impl Runtime {
    /// # Errors
    /// Rejects unbounded profiles and addresses outside each bridge's reserved contract.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=64).contains(&self.vcpu)
            || !(1..=256).contains(&self.memory_gib)
            || !(12..=2048).contains(&self.disk_gib)
            || self.ingress_ports.contains(&0)
            || match self.bridge {
                Bridge::Workspace => {
                    self.reserved_address.is_some()
                        || self.guest_docker_override
                        || !self.ingress_ports.is_empty()
                }
                Bridge::Operator => {
                    self.reserved_address != Some(std::net::Ipv4Addr::new(10, 232, 0, 2))
                        || self.guest_docker_override
                }
                Bridge::Bot => {
                    self.reserved_address != Some(std::net::Ipv4Addr::new(10, 231, 0, 2))
                }
            }
        {
            return Err("invalid recipe runtime envelope".into());
        }
        Ok(())
    }
}

/// Upstream software declaration, not a repository dependency licence exception.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeLicense {
    pub component: String,
    pub license: String,
}

// A deliberately bounded set of OSI-approved SPDX identifiers. Extend through
// catalog review, never by changing the repository dependency allow-list.
const RECIPE_LICENSES: &[&str] = &[
    "PostgreSQL",
    "Apache-2.0",
    "MIT",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "0BSD",
    "Unlicense",
    "MPL-2.0",
    "MPL-1.1",
    "LGPL-2.0-only",
    "LGPL-2.0-or-later",
    "LGPL-2.1-only",
    "LGPL-2.1-or-later",
    "LGPL-3.0-only",
    "LGPL-3.0-or-later",
    "GPL-2.0-only",
    "GPL-2.0-or-later",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "AGPL-3.0-only",
    "AGPL-3.0-or-later",
    "Zlib",
    "BSL-1.0",
    "Artistic-2.0",
    "EPL-2.0",
];

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub name: String,
    #[serde(deserialize_with = "required_url")]
    pub url: Option<String>,
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    FreeInstall,
    RequiresChangeSet,
}

/// Phase 6 consumes the exact manifest digest and requested capabilities to compute
/// its canonical diff. This is a request, never evidence of owner approval.
#[derive(Debug)]
pub struct VerifiedRecipe {
    manifest: Manifest,
    digest: String,
    payload: BTreeMap<String, Vec<u8>>,
}

fn required_url<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(d)
}

fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && s != "."
        && s != ".."
}
fn pin(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Check manifest syntax and its trusted catalog pin.
///
/// # Errors
/// Returns an error for a digest mismatch or invalid manifest.
pub fn parse(bytes: &[u8], expected_sha256: &str) -> Result<Manifest, String> {
    if !pin(expected_sha256) || digest_hex(bytes) != expected_sha256 {
        return Err("recipe manifest SHA-256 mismatch".into());
    }
    let m: Manifest = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if m.schema_version != 1
        || !token(&m.name)
        || !token(&m.version)
        || !token(&m.installer)
        || m.artifacts.is_empty()
        || m.ports.contains(&0)
        || m.credential_types.iter().chain(&m.mcp).any(|s| !token(s))
        || m.skills.iter().any(|s| !pin(s))
        || m.egress.iter().any(|s| !valid_egress(s))
    {
        return Err("invalid recipe manifest".into());
    }
    if let Some(runtime) = &m.runtime {
        runtime.validate()?;
        if runtime
            .ingress_ports
            .iter()
            .any(|port| !m.ports.contains(port))
        {
            return Err("ingress must be a declared application port".into());
        }
    }
    let mut components = BTreeSet::new();
    if m.licenses.is_empty()
        || !m.licenses.iter().any(|l| l.component == m.name)
        || m.licenses.iter().any(|l| {
            l.component.is_empty()
                || l.component.len() > 256
                || l.component.trim() != l.component
                || l.component.chars().any(char::is_control)
                || !components.insert(&l.component)
                || !RECIPE_LICENSES.contains(&l.license.as_str())
        })
    {
        return Err("declare unique upstream components and OSI-approved recipe licences, including the app".into());
    }
    let mut names = BTreeSet::new();
    for a in &m.artifacts {
        if !token(&a.name)
            || !pin(&a.sha256)
            || !names.insert(&a.name)
            || a.url.as_ref().is_some_and(|s| {
                !s.starts_with("https://")
                    || s.contains(['#', '?', '\n', '\r', ' '])
                    || s.get(8..).is_none_or(|rest| {
                        rest.split('/')
                            .next()
                            .is_none_or(|host| !valid_egress(&format!("{host}:443")))
                    })
            })
        {
            return Err("invalid or duplicate artifact".into());
        }
    }
    if !names.contains(&m.installer) {
        return Err("installer must be a pinned artifact".into());
    }
    Ok(m)
}

fn valid_egress(s: &str) -> bool {
    let Some((host, port)) = s.split_once(':') else {
        return false;
    };
    host.contains('.')
        && host.parse::<std::net::IpAddr>().is_err()
        && !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && port
            .parse::<u16>()
            .is_ok_and(|p| p != 0 && p.to_string() == port)
}

/// All bytes are checked before an installer or artifact can be returned to a caller.
/// Fetch is host-only; it must not execute artifacts or forward credentials to guests.
///
/// # Errors
/// Returns an error if parsing, fetching or any artifact digest check fails.
pub fn verify(
    bytes: &[u8],
    expected_sha256: &str,
    mut fetch: impl FnMut(&Artifact) -> Result<Vec<u8>, String>,
) -> Result<VerifiedRecipe, String> {
    let manifest = parse(bytes, expected_sha256)?;
    let mut payload = BTreeMap::new();
    for a in &manifest.artifacts {
        let data = fetch(a)?;
        if digest_hex(&data) != a.sha256 {
            return Err(format!("artifact SHA-256 mismatch: {}", a.name));
        }
        payload.insert(a.name.clone(), data);
    }
    Ok(VerifiedRecipe {
        manifest,
        digest: expected_sha256.into(),
        payload,
    })
}

impl VerifiedRecipe {
    /// Verified bytes; callers must authorize envelope changes before execution.
    #[must_use]
    pub fn approved_payload(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.payload
    }

    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }
    /// `granted_egress` is loaded by the node from owner-approved policy, not the recipe.
    #[must_use]
    pub fn classify(&self, granted_egress: &BTreeSet<String>) -> Classification {
        if self.manifest.runtime.is_some()
            || !self.manifest.ports.is_empty()
            || !self.manifest.credential_types.is_empty()
            || self.manifest.mcp.iter().any(|name| name != "veg-mcp")
            || !self.manifest.skills.is_empty()
            || self
                .manifest
                .egress
                .iter()
                .any(|e| !granted_egress.contains(e))
        {
            Classification::RequiresChangeSet
        } else {
            Classification::FreeInstall
        }
    }
    /// No approval flag or bearer-token bypass. Phase 6 must implement node-verified
    /// passkey approval separately; this API only permits installation within policy.
    ///
    /// # Errors
    /// Refuses recipes requiring an owner-approved change set.
    pub fn free_payload(
        &self,
        granted_egress: &BTreeSet<String>,
    ) -> Result<&BTreeMap<String, Vec<u8>>, String> {
        if self.classify(granted_egress) != Classification::FreeInstall {
            return Err("requires_change_set: ports, credentials or egress outside owner-approved policy; node-verified passkey required".into());
        }
        Ok(&self.payload)
    }
}

/// Local host staging for image assembly and bench tooling. No networking, VM
/// execution, policy edits or approval capability. Output must be a new directory.
///
/// # Errors
/// Rejects invalid inputs, changes requiring approval, existing output or I/O failure.
pub fn stage(args: &[String]) -> Result<(), String> {
    let [directory, expected, output] = args else {
        return Err("usage: veg-node recipe-stage <recipe-directory> <trusted-manifest-sha256> <new-output-directory>".into());
    };
    let directory = std::path::Path::new(directory);
    let bytes = std::fs::read(directory.join("manifest.json")).map_err(|e| e.to_string())?;
    let verified = verify(&bytes, expected, |a| {
        std::fs::read(directory.join(&a.name)).map_err(|e| e.to_string())
    })?;
    let payload = verified.free_payload(&BTreeSet::new())?;
    stage_payload(payload, std::path::Path::new(output), |file, bytes| {
        use std::io::Write;
        file.write_all(bytes)
    })
}

fn stage_payload(
    payload: &BTreeMap<String, Vec<u8>>,
    output: &std::path::Path,
    mut write: impl FnMut(&mut std::fs::File, &[u8]) -> std::io::Result<()>,
) -> Result<(), String> {
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let temporary = tempfile::Builder::new()
        .prefix(".recipe-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    for (name, bytes) in payload {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temporary.path().join(name))
            .map_err(|e| e.to_string())?;
        write(&mut file, bytes).map_err(|e| e.to_string())?;
    }
    // Publish the complete payload without replacing even an empty existing directory.
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        temporary.path(),
        rustix::fs::CWD,
        output,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_contract_is_required_bounded_and_fail_closed() {
        let base = serde_json::json!({"vcpu":4,"memory_gib":8,"disk_gib":32,
            "bridge":"bot","reserved_address":"10.231.0.2","ingress_ports":[8080],
            "guest_docker_override":true});
        let mut m = manifest();
        m["ports"] = serde_json::json!([8080]);
        m["runtime"] = base.clone();
        assert_eq!(
            fixture(&m).classify(&BTreeSet::new()),
            Classification::RequiresChangeSet
        );
        for (key, value) in [
            ("vcpu", serde_json::json!(0)),
            ("memory_gib", serde_json::json!(257)),
            ("disk_gib", serde_json::json!(11)),
            ("bridge", serde_json::json!("unknown")),
            ("reserved_address", serde_json::json!("192.168.1.1")),
            ("ingress_ports", serde_json::json!([8080, 8080])),
            ("ingress_ports", serde_json::json!([4096])),
            ("guest_docker_override", serde_json::json!("true")),
            ("extra", serde_json::json!(true)),
        ] {
            let mut bad = m.clone();
            bad["runtime"][key] = value;
            let bytes = serde_json::to_vec(&bad).unwrap();
            assert!(parse(&bytes, &digest_hex(&bytes)).is_err(), "{key}");
        }
        let mut bad = m.clone();
        bad.as_object_mut().unwrap().remove("runtime");
        let bytes = serde_json::to_vec(&bad).unwrap();
        assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
        for bridge in ["workspace", "operator"] {
            m["runtime"] = base.clone();
            m["runtime"]["bridge"] = serde_json::json!(bridge);
            let bytes = serde_json::to_vec(&m).unwrap();
            assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
        }
    }

    #[test]
    fn operator_requires_change_set() {
        let bytes = include_bytes!("../../../recipes/opencode-operator/manifest.json");
        let expected = include_str!("../../../recipes/opencode-operator/manifest.sha256").trim();
        let manifest = parse(bytes, expected).unwrap();
        let recipe = VerifiedRecipe {
            manifest,
            digest: expected.into(),
            payload: BTreeMap::new(),
        };
        assert_eq!(
            recipe.classify(&BTreeSet::new()),
            Classification::RequiresChangeSet
        );
        assert!(recipe.free_payload(&BTreeSet::new()).is_err());
    }

    #[test]
    fn rakazo_cannot_be_freely_installed_even_with_granted_egress() {
        let bytes = include_bytes!("../../../recipes/rakazo/manifest.json");
        let expected = include_str!("../../../recipes/rakazo/manifest.sha256").trim();
        let manifest = parse(bytes, expected).unwrap();
        assert_eq!(manifest.egress, ["exp.host:443"]);
        assert_eq!(manifest.ports, [8080]);
        let recipe = VerifiedRecipe {
            manifest,
            digest: expected.into(),
            payload: BTreeMap::new(),
        };
        let granted = BTreeSet::from(["exp.host:443".into()]);
        assert_eq!(recipe.classify(&granted), Classification::RequiresChangeSet);
        assert!(recipe.free_payload(&granted).is_err());
    }
    const CODEX: &[u8] = include_bytes!("../../../recipes/codex/manifest.json");
    fn fixture(value: &serde_json::Value) -> VerifiedRecipe {
        let bytes = serde_json::to_vec(value).unwrap();
        verify(&bytes, &digest_hex(&bytes), |_| Ok(b"checked".to_vec())).unwrap()
    }
    fn manifest() -> serde_json::Value {
        let mut m: serde_json::Value = serde_json::from_slice(CODEX).unwrap();
        m["artifacts"] =
            serde_json::json!([{"name":"install.py","url":null,"sha256":digest_hex(b"checked")}]);
        m
    }
    #[test]
    fn catalog_schema_and_all_local_pins() {
        // Keep the manifest, pin and artifacts in the same compilation snapshot.
        // Mixing include_bytes! with runtime reads races checkout/rebase edits.
        let pin = include_str!("../../../recipes/codex/manifest.sha256");
        let m = parse(CODEX, pin.trim()).unwrap();
        assert_eq!(m.version, "0.166.0");
        let local: BTreeMap<&str, &[u8]> = BTreeMap::from([
            (
                "codex-launch.py",
                include_bytes!("../../../recipes/codex/codex-launch.py").as_slice(),
            ),
            (
                "codex.LICENSE",
                include_bytes!("../../../recipes/codex/codex.LICENSE").as_slice(),
            ),
            (
                "codex.NOTICE",
                include_bytes!("../../../recipes/codex/codex.NOTICE").as_slice(),
            ),
            (
                "codex.toml",
                include_bytes!("../../../recipes/codex/codex.toml").as_slice(),
            ),
            (
                "install.py",
                include_bytes!("../../../recipes/codex/install.py").as_slice(),
            ),
            (
                "test_codex.py",
                include_bytes!("../../../recipes/codex/test_codex.py").as_slice(),
            ),
        ]);
        assert_eq!(
            m.artifacts.iter().filter(|a| a.url.is_none()).count(),
            local.len()
        );
        for a in m.artifacts.iter().filter(|a| a.url.is_none()) {
            assert_eq!(digest_hex(local[a.name.as_str()]), a.sha256, "{}", a.name);
        }
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../recipes/schema.json")).unwrap();
        assert_eq!(schema["additionalProperties"], false);
        let fields: BTreeSet<_> = serde_json::to_value(&m)
            .unwrap()
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(
            fields,
            schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect()
        );
        for (key, value) in [
            ("unknown", serde_json::json!(true)),
            ("ports", serde_json::json!([0])),
            ("skills", serde_json::json!(["unpinned"])),
            ("egress", serde_json::json!(["*.example.org:443"])),
        ] {
            let mut bad = manifest();
            bad[key] = value;
            let bytes = serde_json::to_vec(&bad).unwrap();
            assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
        }
    }
    #[test]
    fn upstream_license_declarations_are_required_and_fail_closed() {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../recipes/schema.json")).unwrap();
        assert_eq!(
            schema["properties"]["licenses"]["items"]["properties"]["license"]["enum"],
            serde_json::json!(RECIPE_LICENSES)
        );
        let mut m = manifest();
        m["licenses"] = serde_json::json!([
            {"component":"codex", "license":"Apache-2.0"},
            {"component":"example-upstream-lib", "license":"LGPL-3.0-or-later"}
        ]);
        assert!(fixture(&m).free_payload(&BTreeSet::new()).is_ok());
        for value in [
            serde_json::json!([]),
            serde_json::json!([{"component":"not-the-app","license":"MIT"}]),
            serde_json::json!([{"component":"codex","license":"LicenseRef-unknown"}]),
            serde_json::json!([{"component":"codex","license":"proprietary"}]),
            serde_json::json!([{"component":"codex","license":"MIT"},{"component":"codex","license":"MIT"}]),
        ] {
            m["licenses"] = value;
            let bytes = serde_json::to_vec(&m).unwrap();
            assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
        }
        m.as_object_mut().unwrap().remove("licenses");
        let bytes = serde_json::to_vec(&m).unwrap();
        assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
    }

    #[test]
    fn digest_mismatches_fail_closed() {
        assert!(parse(CODEX, &"0".repeat(64)).is_err());
        let bytes = serde_json::to_vec(&manifest()).unwrap();
        assert!(verify(&bytes, &digest_hex(&bytes), |_| Ok(b"tampered".to_vec())).is_err());
    }
    #[test]
    fn port_credential_and_egress_never_install_freely() {
        assert!(fixture(&manifest()).free_payload(&BTreeSet::new()).is_ok());
        for (key, value) in [
            ("ports", serde_json::json!([443])),
            ("credential_types", serde_json::json!(["github"])),
            ("mcp", serde_json::json!(["fleet"])),
            ("egress", serde_json::json!(["example.org:443"])),
        ] {
            let mut m = manifest();
            m[key] = value;
            let v = fixture(&m);
            assert_eq!(
                v.classify(&BTreeSet::new()),
                Classification::RequiresChangeSet
            );
            assert!(
                v.free_payload(&BTreeSet::new())
                    .unwrap_err()
                    .contains("requires_change_set")
            );
        }
        let mut m = manifest();
        m["egress"] = serde_json::json!(["example.org:443"]);
        assert!(
            fixture(&m)
                .free_payload(&BTreeSet::from(["example.org:443".into()]))
                .is_ok()
        );
    }
    #[test]
    fn invalid_schema_and_artifact_shapes_are_rejected() {
        for (key, value) in [
            ("schema_version", serde_json::json!(2)),
            ("ports", serde_json::json!([65536])),
            (
                "credential_types",
                serde_json::json!([{"secret":"forbidden"}]),
            ),
            ("installer", serde_json::json!("../escape")),
            ("artifacts", serde_json::json!([])),
        ] {
            let mut m = manifest();
            m[key] = value;
            let bytes = serde_json::to_vec(&m).unwrap();
            assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
        }
        let mut m = manifest();
        let duplicate = m["artifacts"][0].clone();
        m["artifacts"].as_array_mut().unwrap().push(duplicate);
        let bytes = serde_json::to_vec(&m).unwrap();
        assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
    }

    #[test]
    fn unsafe_urls_and_artifact_paths_are_rejected() {
        for url in [
            "https://127.0.0.1/a",
            "https://localhost/a",
            "http://example.org/file",
            "https://user@example.org/file",
            "https://example.org/file?query",
            "https://example.org/file#fragment",
        ] {
            let mut m = manifest();
            m["artifacts"][0]["url"] = serde_json::json!(url);
            let bytes = serde_json::to_vec(&m).unwrap();
            assert!(parse(&bytes, &digest_hex(&bytes)).is_err(), "{url}");
        }
        let mut m = manifest();
        m["artifacts"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "name": "../escape", "url": null, "sha256": digest_hex(b"checked")
            }));
        let bytes = serde_json::to_vec(&m).unwrap();
        assert!(parse(&bytes, &digest_hex(&bytes)).is_err());
    }

    #[test]
    fn staging_is_atomic_on_mid_write_failure() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join("output");
        let payload = BTreeMap::from([
            ("a".into(), b"first".to_vec()),
            ("b".into(), b"second".to_vec()),
        ]);
        let mut writes = 0;
        let result = stage_payload(&payload, &output, |file, bytes| {
            writes += 1;
            if writes == 2 {
                file.write_all(&bytes[..1])?;
                return Err(std::io::Error::other("injected mid-write failure"));
            }
            file.write_all(bytes)
        });
        assert!(result.unwrap_err().contains("injected mid-write failure"));
        assert_eq!(writes, 2);
        assert!(!output.exists());
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    #[test]
    fn staging_publishes_complete_payload_and_refuses_existing_output() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let output = temp.path().join("output");
        std::fs::create_dir(&source).unwrap();
        let bytes = serde_json::to_vec(&manifest()).unwrap();
        std::fs::write(source.join("manifest.json"), &bytes).unwrap();
        std::fs::write(source.join("install.py"), b"checked").unwrap();
        let args = [
            source.to_str().unwrap().into(),
            digest_hex(&bytes),
            output.to_str().unwrap().into(),
        ];
        // Refuse an empty existing directory too; rename must never replace it.
        std::fs::create_dir(&output).unwrap();
        assert!(stage(&args).is_err());
        assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);
        std::fs::remove_dir(&output).unwrap();
        stage(&args).unwrap();
        assert_eq!(
            std::fs::read(output.join("install.py")).unwrap(),
            b"checked"
        );
        assert!(stage(&args).is_err());
        assert_eq!(
            std::fs::read(output.join("install.py")).unwrap(),
            b"checked"
        );
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 2);
    }

    #[test]
    fn staging_never_writes_on_mismatch_or_change_set() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let output = temp.path().join("output");
        std::fs::create_dir(&source).unwrap();
        for (m, content) in [
            (manifest(), b"corrupt".as_slice()),
            (
                {
                    let mut m = manifest();
                    m["ports"] = serde_json::json!([8080]);
                    m
                },
                b"checked".as_slice(),
            ),
        ] {
            let bytes = serde_json::to_vec(&m).unwrap();
            std::fs::write(source.join("manifest.json"), &bytes).unwrap();
            std::fs::write(source.join("install.py"), content).unwrap();
            assert!(
                stage(&[
                    source.to_str().unwrap().into(),
                    digest_hex(&bytes),
                    output.to_str().unwrap().into()
                ])
                .is_err()
            );
            assert!(!output.exists());
        }
    }
}
