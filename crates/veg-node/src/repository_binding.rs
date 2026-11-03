//! Owner-only host repository lifecycle. No guest transport or publication authority.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use veg_common::authz::Operation;
use veg_publisher::repository_binding::{Plan, Repository};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub workspace: String,
    pub repository: String,
    pub enabled: bool,
}
fn config(workspace: &str, public: bool) -> PathBuf {
    PathBuf::from(if public {
        "/etc/vegetableos/publisher-receivers"
    } else {
        "/etc/vegetableos/publisher"
    })
    .join(format!("{workspace}.json"))
}
#[cfg(test)]
thread_local! {static TEST_RECORDS: std::cell::RefCell<Option<PathBuf>> = const {std::cell::RefCell::new(None)};}
fn record(workspace: &str) -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = TEST_RECORDS.with(|r| r.borrow().clone()) {
        return dir.join(format!("binding-{workspace}.json"));
    }
    PathBuf::from("/etc/vegetableos/github").join(format!("binding-{workspace}.json"))
}
fn previous(workspace: &str) -> Result<String, String> {
    #[cfg(test)]
    if let Some(r) = crate::panic::effect("repository-previous", json!(workspace)) {
        return r.map(|v| v.as_str().unwrap().to_owned());
    }
    let p = record(workspace);
    match fs::symlink_metadata(&p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("absent".into()),
        _ => {
            veg_publisher::private_file(&p)?;
            Ok(fs::read_to_string(p).map_err(|e| e.to_string())?)
        }
    }
}
fn identity(workspace: &str) -> Result<(String, String), String> {
    #[cfg(test)]
    if let Some(r) = crate::panic::effect("repository-identity", json!(workspace)) {
        return serde_json::from_value(r?).map_err(|e| e.to_string());
    }
    crate::workspace::validate_name(workspace)?;
    veg_publisher::receiver_workspace(workspace)?;
    crate::snapshot::allow_start(workspace)?;
    let v = crate::workspace::get_instance(workspace)?.ok_or("workspace missing")?;
    crate::workspace::validate_instance(&v, workspace)?;
    let created = v["created_at"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("workspace creation missing")?;
    // Host delivery state determines the task, including restored task identities.
    let p = Path::new("/var/lib/vegetableos/snapshots")
        .join(workspace)
        .join("delivered-binding.json");
    crate::init::safe_path(&p)?;
    let task = match fs::read(&p) {
        Ok(b) => {
            let map: BTreeMap<String, String> =
                serde_json::from_slice(&b).map_err(|_| "invalid host task map")?;
            if map.len() != 1 {
                return Err("one host task binding required".into());
            }
            map.into_keys().next().ok_or("task missing")?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => workspace.into(),
        Err(e) => return Err(e.to_string()),
    };
    let uuid = v["expanded_config"]["volatile.uuid"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("workspace UUID missing")?;
    Ok((format!("{created}:{uuid}"), task))
}
fn parameters(
    r: &Request,
    approved_uuid: Option<&str>,
) -> Result<BTreeMap<String, String>, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(
        "repository-parameters",
        json!({"workspace":r.workspace,"repository":r.repository,"enabled":r.enabled,"approved_uuid":approved_uuid}),
    ) {
        return serde_json::from_value(result?).map_err(|e| e.to_string());
    }
    crate::workspace::validate_name(&r.workspace)?;
    veg_publisher::receiver_workspace(&r.workspace)?;
    if r.enabled {
        crate::panic::allow_operations()?;
    }
    let live = if r.enabled {
        Some(identity(&r.workspace)?)
    } else {
        None
    };
    let old = previous(&r.workspace)?;
    let prior: Option<Value> = if old == "absent" {
        None
    } else {
        Some(serde_json::from_str(&old).map_err(|_| "invalid binding state")?)
    };
    let old_params: Option<BTreeMap<String, String>> = prior
        .as_ref()
        .map(|v| serde_json::from_value(v["parameters"].clone()).map_err(|e| e.to_string()))
        .transpose()?;
    let instance = if let Some((instance, _)) = &live {
        if old_params
            .as_ref()
            .is_some_and(|p| p.get("workspace_identity") != Some(instance))
        {
            return Err(
                "workspace identity changed; archive old receiver state before binding".into(),
            );
        }
        instance.clone()
    } else {
        old_params
            .as_ref()
            .and_then(|p| p.get("workspace_identity"))
            .ok_or("binding identity missing")?
            .clone()
    };
    let mut p = if r.enabled {
        let (app, rows) = crate::github::inventory()?;
        Plan::new(
            &crate::approve::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?,
            &r.workspace,
            &live.as_ref().ok_or("workspace missing")?.1,
            app,
            Repository::discovered(&rows, &r.repository)?,
        )?
        .parameters()?
    } else {
        unbind_parameters(&old, &r.repository)?
    };
    if r.enabled {
        p.extend(crate::repository_storage::parameters(
            &r.workspace,
            approved_uuid,
            old_params.as_ref(),
        )?);
    }
    if r.enabled && p["storage_pool"] != "manual" {
        let mut receiver: Value =
            serde_json::from_str(&p["receiver_config"]).map_err(|e| e.to_string())?;
        receiver["storage_device"] = json!(format!("/dev/veg-workspaces/{}", p["storage_lv"]));
        let config = receiver.to_string();
        p.insert(
            "receiver_digest".into(),
            veg_common::identity::digest_hex(config.as_bytes()),
        );
        p.insert("receiver_config".into(), config);
    }
    p.insert("workspace_identity".into(), instance);
    p.insert(
        "previous".into(),
        veg_common::identity::digest_hex(old.as_bytes()),
    );
    Ok(p)
}
fn unbind_parameters(old: &str, repository: &str) -> Result<BTreeMap<String, String>, String> {
    let v: Value = serde_json::from_str(old).map_err(|_| "repository is not bound")?;
    if v["enabled"] != true || v["parameters"]["repository"] != repository {
        return Err("binding already disabled or repository changed".into());
    }
    Ok(BTreeMap::from([("repository".into(), repository.into())]))
}
pub(crate) fn prepare(body: &str) -> Result<Value, String> {
    let r: Request = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let p = parameters(&r, None)?;
    let op = crate::approve::enrolled_store()?
        .issue(
            if r.enabled {
                "repository-bind"
            } else {
                "repository-unbind"
            },
            &r.workspace,
            p,
            300,
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({"operation":op,"digest":veg_common::identity::hex(&op.digest())}))
}
fn systemctl(args: &[&str]) -> Result<String, String> {
    #[cfg(test)]
    if let Some(r) = crate::panic::effect("repository-systemctl", json!(args)) {
        return r.map(|v| v.as_str().unwrap_or("").into());
    }
    crate::workspace::command_status("/usr/bin/systemctl", args, None)
}
pub(crate) fn write(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    crate::init::safe_path(path)?;
    let parent = path.parent().ok_or("missing config parent")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
fn validate_configs(workspace: &str, p: &BTreeMap<String, String>) -> Result<(), String> {
    #[cfg(test)]
    if let Some(r) = crate::panic::effect("repository-validate", json!([workspace, p])) {
        return r.map(|_| ());
    }
    for (public, key) in [(true, "receiver_config"), (false, "publication_config")] {
        let path = config(workspace, public);
        crate::init::safe_path(&path)?;
        let m = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !m.is_file()
            || m.uid() != 0
            || m.gid() != 0
            || m.nlink() != 1
            || m.mode() & 0o7777 != if public { 0o644 } else { 0o600 }
            || fs::read(&path).map_err(|e| e.to_string())?
                != p.get(key).ok_or("missing config")?.as_bytes()
        {
            return Err("publisher configuration drift".into());
        }
    }
    let c: veg_publisher::Config =
        serde_json::from_str(&p["publication_config"]).map_err(|e| e.to_string())?;
    veg_publisher::production_destination(&c)?;
    veg_publisher::private_file(&c.key)?;
    veg_publisher::provision::validate_staging(&c.publish_repo)
}
pub(crate) fn apply(
    op: &Operation,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    let enabled = match op.kind.as_str() {
        "repository-bind" => true,
        "repository-unbind" => false,
        _ => return Err("invalid repository operation".into()),
    };
    let r = Request {
        workspace: op.target.clone(),
        repository: op
            .parameters
            .get("repository")
            .ok_or("repository missing")?
            .clone(),
        enabled,
    };
    let p = parameters(&r, op.parameters.get("storage_uuid").map(String::as_str))?; // Fresh App discovery, before consuming approval.
    if op.parameters != p {
        return Err("repository operation drift".into());
    }

    let old = previous(&op.target)?;
    let old_parameters = if old == "absent" {
        None
    } else {
        let v: Value = serde_json::from_str(&old).map_err(|e| e.to_string())?;
        let old: BTreeMap<String, String> =
            serde_json::from_value(v["parameters"].clone()).map_err(|e| e.to_string())?;
        Some(old)
    };
    // Rebinding shares the publisher's receive lock, so provisioning cannot race
    // an in-flight receive/import/publication. Unbind can still stop broken state.
    let _receive_lock = if enabled {
        old_parameters
            .as_ref()
            .map(|old| {
                let c: veg_publisher::Config =
                    serde_json::from_str(&old["publication_config"]).map_err(|e| e.to_string())?;
                let lock = veg_publisher::receive_lock(&c)?;
                // A failed rebind may have written the fresh exact configs already.
                for (public, key) in [(true, "receiver_config"), (false, "publication_config")] {
                    acceptable_config(&config(&op.target, public), &p[key], Some(&old[key]))?;
                }
                Ok::<_, String>(lock)
            })
            .transpose()?
    } else {
        None
    };
    if enabled {
        for (public, key) in [(true, "receiver_config"), (false, "publication_config")] {
            acceptable_config(
                &config(&op.target, public),
                &p[key],
                old_parameters
                    .as_ref()
                    .and_then(|o| o.get(key))
                    .map(String::as_str),
            )?;
        }
        crate::repository_storage::preflight(&op.target, &p, old_parameters.is_some())?;
        preflight_publication(&op.target, &p, old_parameters.is_some())?;
    }
    consume()?;
    // Keep the prior binding stable so a fresh approval can retry exact partial configs.
    write(
        &pending(&op.target),
        json!({"enabled":enabled,"parameters":p})
            .to_string()
            .as_bytes(),
        0o600,
    )?;
    if enabled {
        crate::panic::allow_operations()?;
    }
    transition(&op.target, enabled, || {
        provision(&op.target, &p, old_parameters.is_some())
    })?;
    let saved = if enabled {
        &p
    } else {
        old_parameters.as_ref().ok_or("binding disappeared")?
    };
    write(
        &record(&op.target),
        json!({"enabled":enabled,"parameters":saved})
            .to_string()
            .as_bytes(),
        0o600,
    )?;
    fs::remove_file(pending(&op.target)).map_err(|e| e.to_string())?;
    fs::File::open(record(&op.target).parent().ok_or("record parent")?)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(json!({"status":"applied"}))
}
fn preflight_publication(
    workspace: &str,
    p: &BTreeMap<String, String>,
    reuse: bool,
) -> Result<(), String> {
    let c: veg_publisher::Config =
        serde_json::from_str(&p["publication_config"]).map_err(|e| e.to_string())?;
    veg_publisher::production_destination(&c)?;
    veg_publisher::private_file(&c.key)?;
    crate::init::safe_path(&c.publish_repo)?;
    let parent = c
        .publish_repo
        .parent()
        .ok_or("publication parent missing")?;
    let m = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
    if !m.is_dir() || m.uid() != 0 || m.gid() != 0 || m.mode() & 0o7777 != 0o700 {
        return Err("publication directory must be root-owned 0700".into());
    }
    if !reuse && !pending(workspace).exists() {
        require_absent(&c.publish_repo)?;
    } else if c.publish_repo.exists() {
        veg_publisher::publication_repository(&c.publish_repo)?;
    }
    Ok(())
}
fn provision(workspace: &str, p: &BTreeMap<String, String>, reuse: bool) -> Result<(), String> {
    crate::repository_storage::provision(workspace, p, reuse)?;
    let c: veg_publisher::Config =
        serde_json::from_str(&p["publication_config"]).map_err(|e| e.to_string())?;
    // Root-owned publication state is never accessed by the receiver.
    crate::init::safe_path(&c.publish_repo)?;
    veg_publisher::provision::initialize_staging(&c.publish_repo)?;
    veg_common::ledger::Ledger::open(&c.ledger)?;
    write(
        &config(workspace, true),
        p["receiver_config"].as_bytes(),
        0o644,
    )?;
    write(
        &config(workspace, false),
        p["publication_config"].as_bytes(),
        0o600,
    )?;
    validate_configs(workspace, p)?;
    Ok(())
}
fn pending(workspace: &str) -> PathBuf {
    record(workspace).with_extension("pending.json")
}
fn config_matches(bytes: &[u8], fresh: &str, previous: Option<&str>) -> bool {
    bytes == fresh.as_bytes() || previous.is_some_and(|p| bytes == p.as_bytes())
}
fn acceptable_config(path: &Path, fresh: &str, previous: Option<&str>) -> Result<(), String> {
    crate::init::safe_path(path)?;
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(m)
            if m.is_file()
                && m.uid() == 0
                && m.gid() == 0
                && m.nlink() == 1
                && m.mode() & 0o7777
                    == if path.starts_with("/etc/vegetableos/publisher-receivers") {
                        0o644
                    } else {
                        0o600
                    } =>
        {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            if config_matches(&bytes, fresh, previous) {
                Ok(())
            } else {
                Err("publisher configuration drift; owner recovery required".into())
            }
        }
        _ => Err("unexpected publisher config; owner recovery required".into()),
    }
}
pub(crate) fn delete_allowed(workspace: &str) -> Result<(), String> {
    let old = match fs::read_to_string(record(workspace)) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "absent".into(),
        Err(e) => return Err(e.to_string()),
    };
    if pending(workspace).exists()
        || (old != "absent"
            && serde_json::from_str::<Value>(&old).map_err(|e| e.to_string())?["enabled"] == true)
    {
        return Err("Unbind the repository in Canopy before deleting this workspace.".into());
    }
    Ok(())
}
fn require_absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err("unexpected publisher config; owner recovery required".into()),
    }
}
fn transition(
    workspace: &str,
    enabled: bool,
    provision: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let service = format!("veg-publisher@{workspace}.service");
    let init = format!("veg-publisher-init@{workspace}.service");
    systemctl(&["disable", "--now", &service])?;
    if enabled {
        provision()?;
        systemctl(&["daemon-reload"])?;
        systemctl(&["start", &init])?;
        // First provisioning creates systemd's state alias and staging directory.
        // Re-run the generator now so subsequent control services can lock state.
        systemctl(&["daemon-reload"])?;
        crate::panic::allow_operations()?;
        systemctl(&["enable", "--now", &service])?;
        systemctl(&["is-active", &service])?;
    }
    Ok(())
}
#[cfg(test)]
pub(crate) fn status(workspace: &str) -> Value {
    status_for(workspace, None, None)
}
pub(crate) fn status_for(
    workspace: &str,
    instance: Option<&Value>,
    services: Option<&BTreeMap<String, bool>>,
) -> Value {
    let checked = (|| -> Result<Value, String> {
        crate::workspace::validate_name(workspace)?;
        let old = previous(workspace)?;
        if pending(workspace).exists() {
            let repository = fs::read(pending(workspace))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .and_then(|v| v["parameters"]["repository"].as_str().map(str::to_owned));
            return Ok(
                json!({"state":"needs recovery","reason":"apply_incomplete","repository":repository}),
            );
        }
        if old == "absent" {
            return Ok(json!({"state":"not connected"}));
        }
        let v: Value = serde_json::from_str(&old).map_err(|e| e.to_string())?;
        let p: BTreeMap<String, String> =
            serde_json::from_value(v["parameters"].clone()).map_err(|e| e.to_string())?;
        if v["enabled"] != true {
            return Ok(json!({"state":"unbound","repository":p["repository"]}));
        }
        let current = if let Some(v) = instance {
            format!(
                "{}:{}",
                v["created_at"].as_str().unwrap_or(""),
                v["expanded_config"]["volatile.uuid"].as_str().unwrap_or("")
            )
        } else {
            identity(workspace)?.0
        };
        if p["workspace_identity"] != current {
            return Err("workspace identity drift".into());
        }
        validate_configs(workspace, &p)?;
        let service = format!("veg-publisher@{workspace}.service");
        let ready = if let Some(services) = services {
            services.get(&service).copied().unwrap_or(false)
        } else {
            systemctl(&["is-enabled", &service])?.trim() == "enabled"
                && systemctl(&["is-active", &service])?.trim() == "active"
        };
        if !ready {
            return Err("receiver not enabled and active".into());
        }
        Ok(json!({"state":"ready","repository":p["repository"]}))
    })();
    checked.unwrap_or_else(|error| {
        let repository = previous(workspace)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v["parameters"]["repository"].as_str().map(str::to_owned));
        json!({"state":"unavailable","repository":repository,"reason":match error.as_str() {"workspace identity drift"=>"workspace_identity_changed", "workspace missing"=>"workspace_missing", "receiver not enabled and active"=>"receiver_inactive", _=>"configuration_invalid"}})
    })
}

pub(crate) fn services() -> BTreeMap<String, bool> {
    let text = systemctl(&[
        "show",
        "--property=Id,ActiveState,UnitFileState",
        "veg-publisher@*.service",
    ])
    .unwrap_or_default();
    text.split("\n\n")
        .filter_map(|block| {
            let fields: BTreeMap<_, _> = block.lines().filter_map(|l| l.split_once('=')).collect();
            Some((
                fields.get("Id")?.to_string(),
                fields.get("ActiveState") == Some(&"active")
                    && fields.get("UnitFileState") == Some(&"enabled"),
            ))
        })
        .collect()
}
pub(crate) fn orphans(names: &[String]) -> Vec<Value> {
    let Ok(entries) = fs::read_dir("/etc/vegetableos/github") else {
        return vec![];
    };
    let mut rows = BTreeMap::new();
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        let Some(name) = file.strip_prefix("binding-").and_then(|s| {
            s.strip_suffix(".pending.json")
                .or_else(|| s.strip_suffix(".json"))
        }) else {
            continue;
        };
        if names.iter().any(|n| n == name) || crate::workspace::validate_name(name).is_err() {
            continue;
        }
        if let Ok(v) = fs::read(entry.path())
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()))
            && v["enabled"] == true
        {
            rows.insert(name.to_owned(),json!({"name":name,"state":"needs recovery","reason":"workspace_missing","repository":v["parameters"]["repository"]}));
        }
    }
    rows.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    #[test]
    fn lifecycle_orders_validation_reload_namespace_initialization_and_enablement() {
        for failure in ["", "provision", "start", "enable"] {
            let calls = Rc::new(RefCell::new(Vec::<String>::new()));
            let c = calls.clone();
            let fail = failure.to_owned();
            crate::panic::EFFECT.with(|e| {
                *e.borrow_mut() = Some(Box::new(move |name, v| {
                    if name == "panic_status" {
                        return Ok(json!("clear"));
                    }
                    if name == "drop-status" {
                        return Ok(json!(false));
                    }
                    assert_eq!(name, "repository-systemctl");
                    let verb = v[0].as_str().unwrap().to_owned();
                    c.borrow_mut().push(verb.clone());
                    if verb == fail {
                        Err("mock failure".into())
                    } else {
                        Ok(json!("active"))
                    }
                }));
            });
            let result = transition("demo", true, || {
                calls.borrow_mut().push("provision".into());
                if failure == "provision" {
                    Err("mock config/quota failure".into())
                } else {
                    Ok(())
                }
            });
            let expected: &[&str] = match failure {
                "provision" => &["disable", "provision"],
                "start" => &["disable", "provision", "daemon-reload", "start"],
                "enable" => &[
                    "disable",
                    "provision",
                    "daemon-reload",
                    "start",
                    "daemon-reload",
                    "enable",
                ],
                _ => &[
                    "disable",
                    "provision",
                    "daemon-reload",
                    "start",
                    "daemon-reload",
                    "enable",
                    "is-active",
                ],
            };
            assert_eq!(*calls.borrow(), expected);
            assert_eq!(result.is_ok(), failure.is_empty());
            calls.borrow_mut().clear();
            transition("demo", false, || {
                panic!("unbind provisioned or removed state")
            })
            .unwrap();
            assert_eq!(*calls.borrow(), ["disable"]);
            crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        }
    }
    #[test]
    fn requests_cannot_supply_discovered_identity_configs_or_task() {
        for field in [
            "repository_id",
            "installation_id",
            "task",
            "receiver_config",
            "publication_config",
        ] {
            let mut v = json!({"workspace":"demo","repository":"owner/repo","enabled":true});
            v[field] = json!("injected");
            assert!(serde_json::from_value::<Request>(v).is_err());
        }
        assert_eq!(status("../bad")["state"], "unavailable");
    }
}

#[cfg(test)]
mod drift_tests {
    use super::*;
    #[test]
    fn apply_keeps_the_uuid_selected_during_preparation() {
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, v| {
                match name {
                    "repository-parameters" => {
                        let uuid = v["approved_uuid"].as_str();
                        let mut p =
                            crate::repository_storage::test_parameters("demo", uuid).unwrap();
                        p.insert("repository".into(), "owner/repo".into());
                        Ok(json!(p))
                    }
                    // Stop after apply's real parameter reconstruction and drift check.
                    "repository-previous" => Err("round trip verified".into()),
                    _ => panic!("unexpected effect {name}"),
                }
            }));
        });
        let request = Request {
            workspace: "demo".into(),
            repository: "owner/repo".into(),
            enabled: true,
        };
        let prepared = parameters(&request, None).unwrap();
        let op = Operation {
            kind: "repository-bind".into(),
            target: "demo".into(),
            node: "hub".into(),
            parameters: prepared,
            id: [0; 32],
            expires: 300,
        };
        assert_eq!(
            apply(&op, || panic!("must not mutate")).unwrap_err(),
            "round trip verified"
        );
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn apply_rebuilds_before_consuming_and_never_consumes_changed_discovery() {
        let p = BTreeMap::from([
            ("repository".into(), "owner/repo".into()),
            ("repository_id".into(), "42".into()),
        ]);
        let op = Operation {
            kind: "repository-bind".into(),
            target: "demo".into(),
            node: "hub".into(),
            parameters: p.clone(),
            id: [0; 32],
            expires: 300,
        };
        for field in [
            "repository_id",
            "installation_id",
            "default_branch",
            "receiver_digest",
            "publication_digest",
            "previous",
            "workspace_identity",
        ] {
            let mut fresh = p.clone();
            fresh.insert(field.into(), "changed".into());
            crate::panic::EFFECT.with(|e| {
                *e.borrow_mut() = Some(Box::new(move |name, v| {
                    assert_eq!(name, "repository-parameters");
                    assert_eq!(v["workspace"], "demo");
                    Ok(json!(fresh))
                }));
            });
            assert_eq!(
                apply(&op, || panic!("consumed drift")).unwrap_err(),
                "repository operation drift"
            );
            crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        }
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;
    #[test]
    fn readiness_requires_identity_validated_configs_enabled_and_active_service() {
        for failure in [
            "",
            "repository-identity",
            "repository-validate",
            "is-enabled",
            "is-active",
        ] {
            let fail = failure.to_owned();
            crate::panic::EFFECT.with(|e|*e.borrow_mut()=Some(Box::new(move |name,v| {
                let step=if name=="repository-systemctl" {v[0].as_str().unwrap()} else {name};
                if step==fail { return Err("mock unavailable".into()); }
                match name {
                    "repository-previous"=>Ok(json!(json!({"enabled":true,"parameters":{"workspace_identity":"incarnation","repository":"owner/repo"}}).to_string())),
                    "repository-identity"=>Ok(json!(["incarnation","task"])),
                    "repository-validate"=>Ok(Value::Null),
                    "repository-systemctl"=>Ok(json!(if step=="is-enabled" {"enabled"} else {"active"})),
                    _=>panic!("unexpected effect {name}"),
                }
            })));
            assert_eq!(
                status("demo")["state"],
                if failure.is_empty() {
                    "ready"
                } else {
                    "unavailable"
                }
            );
            crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        }
    }
    #[test]
    fn orphan_configs_and_symlinks_are_not_adopted_or_removed() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        require_absent(&p).unwrap();
        fs::write(&p, "unexpected").unwrap();
        assert!(require_absent(&p).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "unexpected");
        let alias = d.path().join("alias.json");
        std::os::unix::fs::symlink("missing", &alias).unwrap();
        assert!(require_absent(&alias).is_err());
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn exact_partial_configs_can_retry_but_other_bytes_cannot() {
        assert!(config_matches(b"fresh", "fresh", None));
        assert!(config_matches(b"fresh", "new", Some("fresh")));
        assert!(!config_matches(b"fresh", "new", None));
        assert!(!config_matches(b"fresh\n", "fresh", None));
    }
    #[test]
    fn unbind_is_exact_and_uses_only_the_durable_record() {
        let record=json!({"enabled":true,"parameters":{"repository":"owner/repo","workspace_identity":"deleted-incarnation"}}).to_string();
        assert_eq!(
            unbind_parameters(&record, "owner/repo").unwrap()["repository"],
            "owner/repo"
        );
        assert!(unbind_parameters(&record, "owner/other").is_err());
        assert!(unbind_parameters(&record.replace("true", "false"), "owner/repo").is_err());
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;
    #[test]
    fn pending_is_visible_and_blocks_delete_without_a_committed_binding() {
        let d = tempfile::tempdir().unwrap();
        TEST_RECORDS.with(|r| *r.borrow_mut() = Some(d.path().into()));
        assert_eq!(status("demo")["state"], "not connected");
        fs::write(
            pending("demo"),
            json!({"enabled":true,"parameters":{"repository":"owner/repo"}}).to_string(),
        )
        .unwrap();
        let status = status("demo");
        assert_eq!(status["state"], "needs recovery");
        assert_eq!(status["reason"], "apply_incomplete");
        assert!(delete_allowed("demo").unwrap_err().contains("Unbind"));
        fs::remove_file(pending("demo")).unwrap();
        fs::write(record("demo"), r#"{"enabled":true}"#).unwrap();
        assert!(delete_allowed("demo").is_err());
        fs::write(record("demo"), r#"{"enabled":false}"#).unwrap();
        delete_allowed("demo").unwrap();
        TEST_RECORDS.with(|r| *r.borrow_mut() = None);
    }
}
