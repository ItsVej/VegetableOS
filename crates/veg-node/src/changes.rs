//! Node-computed change sets. The relay selects catalog identifiers, never policy or payload.
use crate::recipe::{self, VerifiedRecipe};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use veg_common::{
    authz::{Operation, Store},
    identity::{digest_hex, hex},
    ledger::{DecisionOutcome, Ledger, Payload, RuleCode, Trust},
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub recipes: BTreeMap<String, Entry>,
    pub skills: BTreeMap<String, Entry>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: PathBuf,
    pub sha256: String,
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub workspace: String,
    pub recipe: Option<String>,
    pub skill: Option<String>,
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Diff {
    pub workspace: String,
    pub recipe: Option<String>,
    pub recipe_digest: Option<String>,
    pub egress: BTreeSet<String>,
    pub ports: BTreeSet<u16>,
    pub runtime: Option<recipe::Runtime>,
    pub egress_expires_utc: Option<u64>,
    pub credential_types: BTreeSet<String>,
    pub skills: BTreeSet<String>,
    pub mcp: BTreeSet<String>,
    pub previous: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provisioning: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<Value>,
}
#[derive(Debug)]
pub struct Prepared {
    pub diff: Diff,
    pub recipe: Option<VerifiedRecipe>,
    pub skills: BTreeMap<String, Vec<u8>>,
    pub free: bool,
}
impl Prepared {
    /// # Errors
    /// Rejects serialization failures. All displayed fields participate in the operation digest.
    pub fn parameters(&self) -> Result<BTreeMap<String, String>, String> {
        let request = Request {
            workspace: self.diff.workspace.clone(),
            recipe: self.diff.recipe.clone(),
            skill: if self.diff.recipe.is_none() {
                self.diff.skills.first().cloned()
            } else {
                None
            },
        };
        Ok(BTreeMap::from([
            (
                "request".into(),
                serde_json::to_string(&request).map_err(|e| e.to_string())?,
            ),
            (
                "canonical_diff".into(),
                serde_json::to_string(&self.diff).map_err(|e| e.to_string())?,
            ),
        ]))
    }
}
/// # Errors
/// Rejects free-form skills, missing pins, altered artifacts and ambiguous requests.
pub fn compute(
    catalog: &Catalog,
    request: &Request,
    granted: &BTreeSet<String>,
    previous: &[u8],
) -> Result<Prepared, String> {
    if request.recipe.is_some() == request.skill.is_some() {
        return Err("select exactly one catalog recipe or pinned skill; free-form skills require a reviewed catalog entry and passkey".into());
    }
    let mut diff = Diff {
        workspace: request.workspace.clone(),
        recipe: request.recipe.clone(),
        recipe_digest: None,
        egress: BTreeSet::new(),
        ports: BTreeSet::new(),
        runtime: None,
        egress_expires_utc: None,
        credential_types: BTreeSet::new(),
        skills: BTreeSet::new(),
        mcp: BTreeSet::new(),
        provisioning: None,
        bot: None,
        previous: digest_hex(&serde_json::to_vec(&(previous, granted)).map_err(|e| e.to_string())?),
    };
    if let Some(name) = &request.recipe {
        let entry = catalog.recipes.get(name).ok_or("unknown catalog recipe")?;
        let bytes = std::fs::read(entry.path.join("manifest.json")).map_err(|e| e.to_string())?;
        let verified = recipe::verify(&bytes, &entry.sha256, |a| {
            std::fs::read(entry.path.join(&a.name)).map_err(|e| e.to_string())
        })?;
        let m = verified.manifest();
        if m.name != *name {
            return Err("catalog recipe name mismatch".into());
        }
        diff.runtime.clone_from(&m.runtime);
        diff.recipe_digest = Some(verified.digest().into());
        diff.egress = m
            .egress
            .iter()
            .filter(|e| !granted.contains(*e))
            .cloned()
            .collect();

        diff.ports = m.ports.iter().copied().collect();
        diff.credential_types = m.credential_types.iter().cloned().collect();
        diff.skills = m.skills.iter().cloned().collect();
        diff.mcp = m.mcp.iter().cloned().collect();
        // Recipe-embedded skills must also be in the pinned host catalog.
        let skills = diff
            .skills
            .iter()
            .map(|pin| verify_skill(catalog, pin).map(|bytes| (pin.clone(), bytes)))
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        let free = verified.classify(granted) == recipe::Classification::FreeInstall
            && diff.skills.is_empty();
        if free {
            verified.free_payload(granted)?;
        }
        Ok(Prepared {
            diff,
            recipe: Some(verified),
            skills,
            free,
        })
    } else {
        let pin = request.skill.as_ref().ok_or("missing skill")?;
        let bytes = verify_skill(catalog, pin)?;
        diff.skills.insert(pin.clone());
        Ok(Prepared {
            diff,
            recipe: None,
            skills: BTreeMap::from([(pin.clone(), bytes)]),
            free: false,
        })
    }
}
fn verify_skill(catalog: &Catalog, pin: &str) -> Result<Vec<u8>, String> {
    if pin.len() != 64
        || !pin
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(
            "free-form skill requires a reviewed digest-pinned catalog entry and passkey".into(),
        );
    }
    let entry = catalog
        .skills
        .get(pin)
        .ok_or("skill is not in pinned catalog; passkey cannot approve free-form bytes")?;
    let bytes = std::fs::read(&entry.path).map_err(|e| e.to_string())?;
    if entry.sha256 != pin || digest_hex(&bytes) != pin {
        return Err("skill digest drift".into());
    }
    Ok(bytes)
}
/// Verify the exact freshly reconstructed diff before consuming a single-use assertion.
/// # Errors
/// Refuses drift, replay, expiry, wrong node, missing pin or invalid WebAuthn assertion.
pub fn authorize(
    store: &mut Store,
    op: &Operation,
    assertion: Value,
    prepared: &Prepared,
) -> Result<(), String> {
    store
        .consume_checked(
            op,
            &serde_json::from_value(assertion).map_err(|e| e.to_string())?,
            || {
                if op.kind != "change-set"
                    || op.target != prepared.diff.workspace
                    || op.parameters != prepared.parameters().map_err(std::io::Error::other)?
                {
                    return Err("change set drifted; propose again".into());
                }
                Ok(())
            },
        )
        .map_err(|e| e.to_string())
}
/// Ledger events deliberately contain only identifiers and digests, never payloads or credentials.
/// # Errors
/// Ledger failure prevents progression to execution.
pub fn audit(
    ledger: &mut Ledger,
    node: &str,
    workspace: &str,
    event: &str,
    digest: &str,
    allowed: bool,
) -> Result<(), String> {
    ledger.append(
        node,
        "change-set",
        Trust::Trusted,
        Payload::Decision {
            task: workspace.into(),
            outcome: if allowed {
                DecisionOutcome::Allow
            } else {
                DecisionOutcome::Deny
            },
            rule: if allowed {
                RuleCode::WithinPolicy
            } else {
                RuleCode::InvalidRequest
            },
            detail: Some(event.into()),
            reservation: None,
            request: "change-set".into(),
            operation_digest: Some(digest.into()),
        },
        None,
    )?;
    Ok(())
}
/// # Errors
/// Serialization errors are propagated; this is the existing approval-screen format.
#[must_use]
pub fn pending(op: &Operation) -> Value {
    json!({"operation":op,"digest":hex(&op.digest())})
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, Catalog, Request) {
        let dir = tempfile::tempdir().unwrap();
        let mut m: Value =
            serde_json::from_slice(include_bytes!("../../../recipes/codex/manifest.json")).unwrap();
        m["artifacts"] = json!([{"name":"install.py","url":null,"sha256":digest_hex(b"checked")}]);
        let bytes = serde_json::to_vec(&m).unwrap();
        std::fs::write(dir.path().join("manifest.json"), &bytes).unwrap();
        std::fs::write(dir.path().join("install.py"), b"checked").unwrap();
        let catalog = Catalog {
            recipes: BTreeMap::from([(
                "codex".into(),
                Entry {
                    path: dir.path().into(),
                    sha256: digest_hex(&bytes),
                },
            )]),
            skills: BTreeMap::new(),
        };
        (
            dir,
            catalog,
            Request {
                workspace: "demo".into(),
                recipe: Some("codex".into()),
                skill: None,
            },
        )
    }
    #[test]
    fn every_runtime_value_participates_in_the_signed_diff() {
        let (dir, mut catalog, request) = fixture();
        let mut m: Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("manifest.json")).unwrap())
                .unwrap();
        m["ports"] = json!([8080, 8081]);
        m["runtime"] = json!({"vcpu":4,"memory_gib":8,"disk_gib":32,
            "bridge":"bot","reserved_address":"10.231.0.2","ingress_ports":[8080],
            "guest_docker_override":true});
        let mut signatures = BTreeSet::new();
        for (key, value) in [
            ("vcpu", json!(6)),
            ("memory_gib", json!(16)),
            ("disk_gib", json!(64)),
            ("ingress_ports", json!([8081])),
            ("guest_docker_override", json!(false)),
        ] {
            let mut changed = m.clone();
            changed["runtime"][key] = value.clone();
            let bytes = serde_json::to_vec(&changed).unwrap();
            std::fs::write(dir.path().join("manifest.json"), &bytes).unwrap();
            catalog.recipes.get_mut("codex").unwrap().sha256 = digest_hex(&bytes);
            let p = compute(&catalog, &request, &BTreeSet::new(), b"").unwrap();
            assert!(!p.free);
            let diff: Value =
                serde_json::from_str(&p.parameters().unwrap()["canonical_diff"]).unwrap();
            assert_eq!(diff["runtime"][key], value);
            assert!(signatures.insert(p.parameters().unwrap()["canonical_diff"].clone()));
        }
        m["runtime"] = json!({"vcpu":4,"memory_gib":8,"disk_gib":32,
            "bridge":"operator","reserved_address":"10.232.0.2","ingress_ports":[],
            "guest_docker_override":false});
        let bytes = serde_json::to_vec(&m).unwrap();
        std::fs::write(dir.path().join("manifest.json"), &bytes).unwrap();
        catalog.recipes.get_mut("codex").unwrap().sha256 = digest_hex(&bytes);
        let p = compute(&catalog, &request, &BTreeSet::new(), b"").unwrap();
        assert_eq!(
            serde_json::to_value(&p.diff).unwrap()["runtime"],
            m["runtime"]
        );
        assert!(!p.free);
    }

    #[test]
    fn plain_recipe_is_free_but_ports_credentials_and_new_egress_require_passkey() {
        let (dir, mut catalog, request) = fixture();
        assert!(
            compute(&catalog, &request, &BTreeSet::new(), b"")
                .unwrap()
                .free
        );
        let original = std::fs::read(dir.path().join("manifest.json")).unwrap();
        for (key, value) in [
            ("ports", json!([8080])),
            ("credential_types", json!(["broker-task-token"])),
            ("egress", json!(["example.org:443"])),
        ] {
            let mut m: Value = serde_json::from_slice(&original).unwrap();
            m[key] = value;
            let bytes = serde_json::to_vec(&m).unwrap();
            std::fs::write(dir.path().join("manifest.json"), &bytes).unwrap();
            catalog.recipes.get_mut("codex").unwrap().sha256 = digest_hex(&bytes);
            assert!(
                !compute(&catalog, &request, &BTreeSet::new(), b"")
                    .unwrap()
                    .free
            );
        }
        assert!(
            compute(
                &catalog,
                &request,
                &BTreeSet::from(["example.org:443".into()]),
                b""
            )
            .unwrap()
            .free
        );
    }
    #[test]
    fn apply_recomputes_pins_and_prior_state_and_refuses_drift() {
        let (dir, mut catalog, request) = fixture();
        let before = compute(&catalog, &request, &BTreeSet::new(), b"")
            .unwrap()
            .parameters()
            .unwrap();
        assert_ne!(
            before,
            compute(&catalog, &request, &BTreeSet::new(), b"changed")
                .unwrap()
                .parameters()
                .unwrap()
        );
        let bytes = std::fs::read(dir.path().join("manifest.json")).unwrap();
        let mut m: Value = serde_json::from_slice(&bytes).unwrap();
        m["ports"] = json!([443]);
        let bytes = serde_json::to_vec(&m).unwrap();
        std::fs::write(dir.path().join("manifest.json"), &bytes).unwrap();
        assert!(compute(&catalog, &request, &BTreeSet::new(), b"").is_err());
        catalog.recipes.get_mut("codex").unwrap().sha256 = digest_hex(&bytes);
        assert_ne!(
            before,
            compute(&catalog, &request, &BTreeSet::new(), b"")
                .unwrap()
                .parameters()
                .unwrap()
        );
        std::fs::write(dir.path().join("install.py"), b"drift").unwrap();
        assert!(compute(&catalog, &request, &BTreeSet::new(), b"").is_err());
    }
    #[test]
    fn free_form_skills_never_install_and_catalog_skills_always_need_passkey() {
        let (dir, mut catalog, mut request) = fixture();
        request.recipe = None;
        request.skill = Some("arbitrary instructions".into());
        assert!(
            compute(&catalog, &request, &BTreeSet::new(), b"")
                .unwrap_err()
                .contains("passkey")
        );
        let pin = digest_hex(b"reviewed skill");
        let path = dir.path().join("skill");
        std::fs::write(&path, b"reviewed skill").unwrap();
        catalog.skills.insert(
            pin.clone(),
            Entry {
                path: path.clone(),
                sha256: pin.clone(),
            },
        );
        request.skill = Some(pin.clone());
        let p = compute(&catalog, &request, &BTreeSet::new(), b"").unwrap();
        assert!(!p.free);
        assert!(p.diff.skills.contains(&pin));
        std::fs::write(path, b"drift").unwrap();
        assert!(compute(&catalog, &request, &BTreeSet::new(), b"").is_err());
    }
}
