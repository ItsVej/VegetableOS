//! Privileged adapter. All paths, pins and policy come from root-owned node state.
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, io::Write, os::unix::fs::PermissionsExt, path::Path};
use veg_common::{authz::Operation, ledger::Ledger};
use veg_node::changes::{self, Catalog, Prepared, Request};
const ROOT: &str = "/var/lib/vegetableos/changes";
const CATALOG: &str = "/etc/vegetableos/catalog.json";
fn root() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join("changes");
    }
    Path::new(ROOT).into()
}
pub(crate) fn forget(workspace: &str) -> Result<(), String> {
    let path = root().join(format!("{workspace}.json"));
    #[cfg(test)]
    let testing = crate::panic::test_root().is_some();
    #[cfg(not(test))]
    let testing = false;
    if !testing {
        crate::init::safe_path(&path)?;
    }
    match fs::remove_file(&path) {
        Ok(()) => fs::File::open(path.parent().ok_or("missing changes parent")?)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    crate::init::safe_path(path)?;
    fs::read(path).map_err(|e| e.to_string())
}
fn state(workspace: &str) -> Result<Vec<u8>, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("changes-state", json!(workspace)) {
        return result.and_then(|v| serde_json::to_vec(&v).map_err(|e| e.to_string()));
    }
    let p = root().join(format!("{workspace}.json"));
    crate::init::safe_path(&p)?;
    match fs::read(&p) {
        Ok(v) => Ok(v),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}
fn prepare(request: &Request, expiry: Option<u64>) -> Result<Prepared, String> {
    crate::workspace::validate_name(&request.workspace)?;
    let mut catalog: Catalog = match read(Path::new(CATALOG)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(_)
            if request.recipe.as_deref() == Some("opencode-operator")
                && !Path::new(CATALOG).exists() =>
        {
            Catalog {
                recipes: std::collections::BTreeMap::default(),
                skills: std::collections::BTreeMap::default(),
            }
        }
        Err(error) => return Err(error),
    };
    if request.recipe.as_deref() == Some("opencode-operator")
        && !catalog.recipes.contains_key("opencode-operator")
    {
        catalog.recipes.insert(
            "opencode-operator".into(),
            crate::assistant::catalog_entry()?,
        );
    }
    // Every entry and parent must be root-controlled, including artifact directories.
    for entry in catalog.recipes.values().chain(catalog.skills.values()) {
        crate::init::safe_path(&entry.path)?;
    }
    let previous = state(&request.workspace)?;
    let granted = granted_egress(&request.workspace)?;
    let mut p = changes::compute(&catalog, request, &granted, &previous)?;
    if !p.diff.egress.is_empty() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        p.diff.egress_expires_utc = Some(egress_expiry(now, expiry)?);
    }
    if p.diff.runtime.is_none() {
        crate::changes_vm::existing_workspace(&request.workspace)?;
    }
    if let Some(runtime) = &p.diff.runtime {
        p.diff.provisioning = Some(crate::changes_vm::binding(&request.workspace, runtime)?);
    }
    if request.recipe.as_deref() == Some("rakazo") {
        let selected = veg_node::bot::selection(Path::new("/var/lib/vegetableos"))?;
        if selected["manifest_sha256"] != json!(p.diff.recipe_digest) {
            return Err("Rakazo desired manifest differs from pinned catalog".into());
        }
        p.diff.bot = Some(selected);
    }
    Ok(p)
}
fn egress_expiry(now: u64, signed: Option<u64>) -> Result<u64, String> {
    let maximum = now.checked_add(3600).ok_or("egress clock overflow")?;
    let expiry = signed.unwrap_or(maximum);
    if expiry <= now || expiry > maximum {
        return Err("egress expiry must be within one hour".into());
    }
    Ok(expiry)
}
fn retained_expiry(old: u64, expiry: u64, now: u64) -> u64 {
    if old > now { old.min(expiry) } else { expiry }
}
fn audit(workspace: &str, event: &str, digest: &str, allowed: bool) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(
        "changes-audit",
        json!({"workspace":workspace,"event":event,"digest":digest,"allowed":allowed}),
    ) {
        return result.map(|_| ());
    }

    let node = crate::approve::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?;
    changes::audit(
        &mut Ledger::open(Path::new(veg_common::ledger::DEFAULT_PATH))?,
        &node,
        workspace,
        event,
        digest,
        allowed,
    )
}
pub(crate) fn request(action: &str, body: &str) -> Result<Value, String> {
    let _lock = crate::workspace::operation_lock()?;
    crate::panic::allow_operations()?;
    let _policy_lock = policy_lock()?;
    let request: Request = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if (action == "install_recipe" && request.recipe.is_none())
        || (action == "add_skill" && request.skill.is_none())
    {
        return Err("tool requires its matching catalog selection".into());
    }
    let p = prepare(&request, None)?;
    if action == "install_recipe" && p.free {
        admit(&request, &p, true)?;
    }
    audit(
        &request.workspace,
        "propose",
        &veg_common::identity::digest_hex(&serde_json::to_vec(&p.diff).map_err(|e| e.to_string())?),
        true,
    )?;
    if action == "install_recipe" && p.free {
        if let Err(error) = execute(&request, &p) {
            audit(
                &request.workspace,
                "refuse",
                &veg_common::identity::digest_hex(body.as_bytes()),
                false,
            )?;
            return Err(error);
        }
        return Ok(json!({"status":"applied"}));
    }
    let parameters = p.parameters()?;
    let op = crate::approve::enrolled_store()?
        .issue(
            "change-set",
            &request.workspace,
            parameters,
            veg_common::authz::DEFAULT_TTL,
        )
        .map_err(|e| e.to_string())?;
    Ok(changes::pending(&op))
}
pub(crate) fn apply(op: &Operation, assertion: Value) -> Result<Value, String> {
    crate::panic::allow_operations()?;
    let _policy_lock = policy_lock()?;
    let result = (|| {
        let request: Request = serde_json::from_str(
            op.parameters
                .get("request")
                .ok_or("missing signed selection")?,
        )
        .map_err(|e| e.to_string())?;
        let signed: changes::Diff = serde_json::from_str(
            op.parameters
                .get("canonical_diff")
                .ok_or("missing signed diff")?,
        )
        .map_err(|e| e.to_string())?;
        let p = prepare(&request, signed.egress_expires_utc)?;
        let execute_approved = || {
            with_supported(&p, || {
                admit(&request, &p, false)?;
                changes::authorize(&mut crate::approve::enrolled_store()?, op, assertion, &p)?;
                audit(
                    &op.target,
                    "approve",
                    &veg_common::identity::hex(&op.digest()),
                    true,
                )?;
                execute_with_rate(&request, &p, false)?;
                Ok(json!({"status":"applied"}))
            })
        };
        if let Some(selected) = &p.diff.bot {
            veg_node::bot::with_selection(
                Path::new("/var/lib/vegetableos"),
                selected,
                execute_approved,
            )
        } else {
            execute_approved()
        }
    })();
    if result.is_err() {
        audit(
            &op.target,
            "refuse",
            &veg_common::identity::hex(&op.digest()),
            false,
        )?;
    }
    result
}
fn with_supported<T>(
    p: &Prepared,
    effects: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    supported(p)?;
    effects()
}
fn supported(p: &Prepared) -> Result<(), String> {
    if p.diff.recipe.as_deref() == Some("rakazo") {
        return Err(
            "Rakazo application adapter incomplete: no approval consumed or VM started".into(),
        );
    }
    if p.diff.credential_types.contains("broker-task-token")
        && p.diff.recipe.as_deref() != Some("opencode-operator")
    {
        return Err("broker-task-token delivery deferred to #VOBP6T5; approval unconsumed".into());
    }
    if p.diff
        .runtime
        .as_ref()
        .is_some_and(|r| r.bridge != veg_node::recipe::Bridge::Workspace)
        && (!p.diff.egress.is_empty()
            || p.recipe
                .as_ref()
                .is_some_and(|r| !r.manifest().egress.is_empty()))
    {
        return Err(
            "non-workspace egress identity deferred to #VOBP6T5; approval unconsumed".into(),
        );
    }
    if p.diff.recipe.as_deref() == Some("opencode-operator") && p.diff.workspace != "assistant" {
        return Err("operator recipe requires the assistant identity".into());
    }
    let operator = p.diff.recipe.as_deref() == Some("opencode-operator")
        && p.diff
            .runtime
            .as_ref()
            .is_some_and(|r| r.bridge == veg_node::recipe::Bridge::Operator);
    if p.diff.recipe.as_deref() == Some("opencode-operator") && !operator {
        return Err("operator recipe requires the operator runtime".into());
    }
    if p.diff
        .runtime
        .as_ref()
        .map_or(!p.diff.ports.is_empty(), |r| {
            !r.ingress_ports.is_subset(&p.diff.ports)
        })
        || p.diff.egress.iter().any(|e| !e.ends_with(":443"))
        || p.diff
            .mcp
            .iter()
            .any(|name| name != "veg-mcp" && !(operator && name == "fleet"))
        || p.diff.credential_types.iter().any(|t| {
            t != "broker-task-token"
                && !(operator
                    && matches!(
                        t.as_str(),
                        "fleet-mcp-client"
                            | "cloudflare-access-service-token"
                            | "operator-ui-basic-auth"
                    ))
        })
    {
        return Err(
            "recipe requires scoped network/runtime adapter; approval unconsumed, no VM changed"
                .into(),
        );
    }
    Ok(())
}
fn checkpoint_needed(request: &Request, p: &Prepared) -> Result<bool, String> {
    Ok(needs_changes(p, &state(&request.workspace)?)?
        && p.diff
            .runtime
            .as_ref()
            .is_none_or(|r| r.bridge == veg_node::recipe::Bridge::Workspace)
        && crate::changes_vm::running(&request.workspace, p.diff.runtime.as_ref())?)
}
fn admit(request: &Request, p: &Prepared, free: bool) -> Result<(), String> {
    supported(p)?;
    crate::changes_vm::admit(
        &request.workspace,
        p.diff.runtime.as_ref(),
        p.diff.provisioning.as_ref(),
    )?;
    if checkpoint_needed(request, p)? {
        crate::snapshot::change_admit(&request.workspace, free)?;
    }
    Ok(())
}
fn execute(request: &Request, p: &Prepared) -> Result<(), String> {
    execute_with_rate(request, p, p.free)
}
fn execute_with_rate(request: &Request, p: &Prepared, free: bool) -> Result<(), String> {
    admit(request, p, free)?;
    if p.diff.recipe.as_deref() == Some("opencode-operator") {
        crate::assistant::progress("installing")?;
    }
    if p.diff.recipe.as_deref() != Some("opencode-operator")
        && !needs_changes(p, &state(&request.workspace)?)?
    {
        if p.diff.runtime.is_none()
            || crate::changes_vm::running(&request.workspace, p.diff.runtime.as_ref())?
        {
            return Ok(());
        }
        #[cfg(test)]
        if let Some(result) = crate::panic::effect("changes-provision", json!(request.workspace)) {
            return result.map(|_| ());
        }
        let mut written = false;
        let result = crate::changes_vm::provision(
            &request.workspace,
            p.diff.runtime.as_ref(),
            p.diff.provisioning.as_ref(),
            &mut written,
        );
        return finish_execution(&request.workspace, p, result, written);
    }
    if checkpoint_needed(request, p)? {
        capture_change(&request.workspace)?;
    }
    let mut profile_written = false;
    let result = execute_inner(request, p, &mut profile_written);
    finish_execution(&request.workspace, p, result, profile_written)
}
fn capture_change(workspace: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("change-capture", json!(workspace)) {
        return result.map(|_| ());
    }
    crate::snapshot::capture(workspace, crate::snapshot::Kind::Change, &[])?
        .ok_or("change set requires a change-set checkpoint before touching a running workspace")?;
    Ok(())
}
fn finish_execution(
    workspace: &str,
    p: &Prepared,
    result: Result<(), String>,
    profile_written: bool,
) -> Result<(), String> {
    if let Err(error) = result {
        if p.diff.recipe.as_deref() == Some("opencode-operator") {
            let _ = crate::assistant::failed();
        }
        let stopped = crate::changes_vm::stop(workspace, p.diff.runtime.as_ref());
        let cleaned =
            crate::changes_vm::cleanup(workspace, p.diff.runtime.as_ref(), profile_written);
        let recorded = audit(
            workspace,
            "failed",
            &veg_common::identity::digest_hex(
                &serde_json::to_vec(&p.diff).map_err(|e| e.to_string())?,
            ),
            false,
        );
        return Err(format!(
            "change set failed: {error}; VM stop: {stopped:?}; runtime cleanup: {cleaned:?}; failed ledger row: {recorded:?}"
        ));
    }
    Ok(())
}
#[allow(clippy::too_many_lines)]
fn execute_inner(
    request: &Request,
    p: &Prepared,
    profile_written: &mut bool,
) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("changes-execute", json!(request.workspace)) {
        return result.map(|_| ());
    }
    let workspace = &request.workspace;
    crate::changes_vm::provision(
        workspace,
        p.diff.runtime.as_ref(),
        p.diff.provisioning.as_ref(),
        profile_written,
    )?;
    let previous = state(workspace)?;
    let mut installed_recipes = installed_recipes(&previous)?;
    let install_key = serde_json::to_string(&json!([p.diff.recipe_digest, p.diff.runtime]))
        .map_err(|e| e.to_string())?;
    let installed = installed_recipes.contains(&install_key);
    let instance = crate::changes_vm::instance(workspace, p.diff.runtime.as_ref());
    let stage = "/run/veg-recipe";
    crate::workspace::command(
        "/usr/bin/incus",
        &[
            "exec",
            &instance,
            "--",
            "/usr/bin/mkdir",
            "-p",
            "-m",
            "0700",
            "--",
            stage,
        ],
        None,
    )?;
    let result = (|| {
        if let Some(recipe) = &p.recipe
            && !installed
        {
            for (name, bytes) in recipe.approved_payload() {
                if p.diff.recipe.as_deref() == Some("opencode-operator")
                    && name.starts_with("host-proxy.")
                {
                    continue;
                }
                push(&instance, &format!("{stage}/{name}"), bytes)?;
            }
            crate::workspace::command(
                "/usr/bin/incus",
                &[
                    "exec",
                    &instance,
                    "--",
                    "/usr/bin/python3",
                    &format!("{stage}/{}", recipe.manifest().installer),
                ],
                None,
            )?;
        }
        if !p.skills.is_empty() {
            crate::workspace::command(
                "/usr/bin/incus",
                &[
                    "exec",
                    &instance,
                    "--",
                    "/usr/bin/mkdir",
                    "-p",
                    "/etc/vegetableos/skills",
                ],
                None,
            )?;
            for (pin, bytes) in &p.skills {
                push(&instance, &format!("/etc/vegetableos/skills/{pin}"), bytes)?;
            }
        }
        if p.diff.recipe.as_deref() == Some("opencode-operator") {
            crate::assistant::activate(
                p.recipe
                    .as_ref()
                    .ok_or("missing operator recipe")?
                    .approved_payload(),
            )?;
        }
        grant_egress(workspace, p)?;
        let root = &root();
        crate::init::safe_path(root)?;
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let previous = state(workspace)?;
        let mut granted = BTreeSet::<String>::new();
        if !previous.is_empty() {
            let v: Value = serde_json::from_slice(&previous).map_err(|e| e.to_string())?;
            granted =
                serde_json::from_value(v["granted_egress"].clone()).map_err(|e| e.to_string())?;
        }
        granted.extend(p.diff.egress.iter().cloned());
        if p.diff.recipe_digest.is_some() {
            installed_recipes.insert(install_key);
        }
        let bytes = serde_json::to_vec(
            &json!({"diff":p.diff,"granted_egress":granted,"installed_recipes":installed_recipes}),
        )
        .map_err(|e| e.to_string())?;
        let mut file = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
        file.write_all(&bytes)
            .and_then(|()| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        file.persist(root.join(format!("{workspace}.json")))
            .map_err(|e| e.to_string())?;
        fs::File::open(root)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())?;
        audit(
            workspace,
            "apply",
            &veg_common::identity::digest_hex(&bytes),
            true,
        )
    })();
    let cleanup = crate::workspace::command(
        "/usr/bin/incus",
        &["exec", &instance, "--", "/usr/bin/rm", "-rf", "--", stage],
        None,
    )
    .map(|_| ());
    result.and(cleanup)?;
    if p.diff.recipe.as_deref() == Some("opencode-operator") {
        crate::assistant::reload_hub()?;
    }
    Ok(())
}
fn needs_changes(p: &Prepared, previous: &[u8]) -> Result<bool, String> {
    let key = serde_json::to_string(&json!([p.diff.recipe_digest, p.diff.runtime]))
        .map_err(|e| e.to_string())?;
    Ok(!p.skills.is_empty()
        || !p.diff.egress.is_empty()
        || !installed_recipes(previous)?.contains(&key))
}
fn installed_recipes(previous: &[u8]) -> Result<BTreeSet<String>, String> {
    if previous.is_empty() {
        return Ok(BTreeSet::new());
    }
    let v: Value = serde_json::from_slice(previous).map_err(|e| e.to_string())?;
    let mut installed: BTreeSet<String> =
        serde_json::from_value(v.get("installed_recipes").cloned().unwrap_or(json!([])))
            .map_err(|e| e.to_string())?;
    if !v["diff"]["recipe_digest"].is_null() {
        installed.insert(
            serde_json::to_string(&(&v["diff"]["recipe_digest"], &v["diff"]["runtime"]))
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(installed)
}

fn push(instance: &str, path: &str, bytes: &[u8]) -> Result<(), String> {
    // Binary artifact transfer via a private host temporary file; never Incus config.
    let mut f = tempfile::NamedTempFile::new_in(crate::workspace::runtime_directory()?)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    crate::workspace::command(
        "/usr/bin/incus",
        &[
            "file",
            "push",
            "--uid=0",
            "--gid=0",
            "--mode=0600",
            f.path().to_str().ok_or("invalid staging path")?,
            &format!("{instance}{path}"),
        ],
        None,
    )
    .map(|_| ())
}

fn grants_path(workspace: &str) -> std::path::PathBuf {
    Path::new("/etc/vegetableos/egress/workspaces").join(format!("{workspace}.json"))
}
fn grants(workspace: &str) -> Result<std::collections::BTreeMap<String, u64>, String> {
    let path = grants_path(workspace);
    crate::init::safe_path(&path)?;
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(std::collections::BTreeMap::new()),
        Err(e) => Err(e.to_string()),
    }
}
fn granted_egress(workspace: &str) -> Result<BTreeSet<String>, String> {
    let template = crate::workspace::get_instance(workspace)?.map_or_else(
        || crate::workspace::TEMPLATE.into(),
        |v| {
            v["config"]["user.vegetableos.template"]
                .as_str()
                .unwrap_or("")
                .to_owned()
        },
    );
    if template.is_empty()
        || !template
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return Err("invalid reserved template".into());
    }
    let policy: Vec<String> = serde_json::from_slice(&read(
        &Path::new("/etc/vegetableos/egress").join(format!("{template}.json")),
    )?)
    .map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    Ok(policy
        .into_iter()
        .chain(
            grants(workspace)?
                .into_iter()
                .filter(|(_, expiry)| *expiry > now)
                .map(|(host, _)| host),
        )
        .map(|h| format!("{h}:443"))
        .collect())
}
fn grant_egress(workspace: &str, p: &Prepared) -> Result<(), String> {
    if p.diff.egress.is_empty() {
        return Ok(());
    }
    let path = grants_path(workspace);
    let dir = path.parent().ok_or("missing grant parent")?;
    crate::init::safe_path(dir)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut entries = grants(workspace)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    for destination in &p.diff.egress {
        let host = destination
            .strip_suffix(":443")
            .ok_or("only proxy HTTPS grants are supported")?;
        let expiry = p
            .diff
            .egress_expires_utc
            .ok_or("missing signed grant expiry")?;
        entries
            .entry(host.into())
            .and_modify(|old| *old = retained_expiry(*old, expiry, now))
            .or_insert(expiry);
    }
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(&serde_json::to_vec(&entries).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))
        .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(&path).map_err(|e| e.to_string())?;
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

fn policy_lock() -> Result<fs::File, String> {
    let dir = Path::new("/etc/vegetableos/egress/workspaces");
    crate::init::safe_path(dir)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("policy.lock");
    crate::init::safe_path(&path)?;
    let file = fs::File::create(path).map_err(|e| e.to_string())?;
    file.lock().map_err(|e| e.to_string())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assistant_supported_rules_are_closed() {
        let mut p = Prepared { diff: serde_json::from_value(json!({"workspace":"assistant","recipe":"opencode-operator","recipe_digest":null,"egress":[],"ports":[4096],"runtime":{"vcpu":4,"memory_gib":8,"disk_gib":32,"bridge":"operator","reserved_address":"10.232.0.2","ingress_ports":[4096],"guest_docker_override":false},"egress_expires_utc":null,"credential_types":["broker-task-token","fleet-mcp-client","cloudflare-access-service-token","operator-ui-basic-auth"],"skills":[],"mcp":["fleet"],"previous":""})).unwrap(), recipe:None, skills:std::collections::BTreeMap::new(), free:false };
        assert!(supported(&p).is_ok());
        p.diff.workspace = "other".into();
        assert!(supported(&p).unwrap_err().contains("assistant identity"));
        p.diff.workspace = "assistant".into();
        p.diff.runtime.as_mut().unwrap().bridge = veg_node::recipe::Bridge::Workspace;
        assert!(supported(&p).unwrap_err().contains("operator runtime"));
        p.diff.runtime.as_mut().unwrap().bridge = veg_node::recipe::Bridge::Operator;
        p.diff.mcp.insert("other".into());
        assert!(supported(&p).is_err());
        p.diff.mcp.remove("other");
        p.diff.credential_types.insert("other".into());
        assert!(supported(&p).is_err());
    }
    #[test]
    fn egress_is_bounded_stable_and_never_extends_active_grants() {
        assert_eq!(egress_expiry(100, None).unwrap(), 3700);
        assert_eq!(egress_expiry(200, Some(3700)).unwrap(), 3700);
        assert!(egress_expiry(100, Some(3701)).is_err());
        assert!(egress_expiry(100, Some(100)).is_err());
        assert!(egress_expiry(100, Some(u64::MAX)).is_err());
        assert_eq!(retained_expiry(500, 3700, 100), 500);
        assert_eq!(retained_expiry(5000, 3700, 100), 3700);
        assert_eq!(retained_expiry(50, 3700, 100), 3700);
    }
    #[test]
    fn rakazo_refuses_before_consumption_or_vm_effects() {
        let p = Prepared { diff: serde_json::from_value(json!({"workspace":"demo","recipe":"rakazo","recipe_digest":null,"egress":[],"ports":[],"runtime":null,"egress_expires_utc":null,"credential_types":[],"skills":[],"mcp":[],"previous":""})).unwrap(), recipe:None, skills:std::collections::BTreeMap::default(), free:false };
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = veg_common::authz::Store::open(dir.path(), "test-node").unwrap();
        let op = store
            .issue("change-set", "demo", p.parameters().unwrap(), 120)
            .unwrap();
        let db = dir.path().join("owner.sqlite3");
        let before = fs::read(&db).unwrap();
        let mut reached_consume = false;
        let error = with_supported(&p, || {
            reached_consume = true;
            changes::authorize(&mut store, &op, json!({}), &p)?;
            execute(
                &Request {
                    workspace: "demo".into(),
                    recipe: Some("rakazo".into()),
                    skill: None,
                },
                &p,
            )
        })
        .unwrap_err();
        assert!(error.contains("Rakazo application adapter incomplete"));
        assert!(!reached_consume);
        assert_eq!(before, fs::read(&db).unwrap());
        assert!(
            execute(
                &Request {
                    workspace: "demo".into(),
                    recipe: Some("rakazo".into()),
                    skill: None
                },
                &p
            )
            .unwrap_err()
            .contains("no approval consumed")
        );
    }
    #[test]
    fn noop_reinstall_has_no_checkpoint_or_freeze() {
        let p = Prepared { diff: serde_json::from_value(json!({"workspace":"demo","recipe":"plain","recipe_digest":"pinned","egress":[],"ports":[],"runtime":null,"egress_expires_utc":null,"credential_types":[],"skills":[],"mcp":[],"previous":""})).unwrap(), recipe:None, skills:std::collections::BTreeMap::default(), free:true };
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, _| match name {
                "changes-state" => Ok(json!({"diff":{"recipe_digest":"pinned","runtime":null}})),
                "changes-workspace" => Ok(json!({"status_code":103})),
                _ => panic!("no-op attempted effect {name}"),
            }));
        });
        for _ in 0..100 {
            execute(
                &Request {
                    workspace: "demo".into(),
                    recipe: Some("plain".into()),
                    skill: None,
                },
                &p,
            )
            .unwrap();
        }
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    fn plain() -> (Request, Prepared) {
        (Request {workspace:"demo".into(), recipe:Some("plain".into()), skill:None},
        Prepared { diff: serde_json::from_value(json!({"workspace":"demo","recipe":"plain","recipe_digest":"pinned","egress":[],"ports":[],"runtime":null,"egress_expires_utc":null,"credential_types":[],"skills":[],"mcp":[],"previous":""})).unwrap(), recipe:None, skills:std::collections::BTreeMap::default(), free:true })
    }
    #[test]
    fn free_then_approved_succeeds_but_second_free_has_no_effects() {
        use std::{cell::RefCell, rc::Rc};
        let captures = Rc::new(RefCell::new(Vec::new()));
        let observed = captures.clone();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, value| match name {
                "changes-state" => Ok(json!({})),
                "changes-workspace" => Ok(json!({"status_code":103})),
                "changes-running" => Ok(json!(true)),
                "change-admit" => {
                    if value == true {
                        crate::snapshot::scoped_budget(
                            &observed.borrow(),
                            100,
                            600,
                            crate::snapshot::Kind::Change,
                        )?;
                    }
                    Ok(Value::Null)
                }
                "change-capture" => {
                    observed
                        .borrow_mut()
                        .push(crate::snapshot::Snapshot::parse("change-100-0").unwrap());
                    Ok(Value::Null)
                }
                "changes-execute" => Ok(Value::Null),
                _ => panic!("unexpected effect {name}"),
            }));
        });
        let (request, p) = plain();
        execute(&request, &p).unwrap();
        let error = execute(&request, &p).unwrap_err();
        assert_eq!(error, "change checkpoint rate limit");
        assert_eq!(captures.borrow().len(), 1);
        // The approved path bypasses the interval even for a computed free recipe.
        execute_with_rate(&request, &p, false).unwrap();
        assert_eq!(captures.borrow().len(), 2);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn preauthorization_refusal_preserves_approval() {
        let (request, p) = plain();
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = veg_common::authz::Store::open(dir.path(), "test-node").unwrap();
        let op = store
            .issue("change-set", "demo", p.parameters().unwrap(), 120)
            .unwrap();
        let db = dir.path().join("owner.sqlite3");
        let before = fs::read(&db).unwrap();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, _| match name {
                "changes-workspace" => Ok(json!({"status_code":103})),
                "changes-state" => Ok(json!({})),
                "changes-running" => Ok(json!(true)),
                "change-admit" => Err("restore recovery required".into()),
                _ => panic!("unexpected effect {name}"),
            }));
        });
        let result = (|| {
            admit(&request, &p, false)?;
            changes::authorize(&mut store, &op, json!({}), &p)
        })();
        assert_eq!(result.unwrap_err(), "restore recovery required");
        assert_eq!(before, fs::read(db).unwrap());
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn stopped_noop_runtime_provisions_without_checkpoint() {
        let provisioned = std::rc::Rc::new(std::cell::Cell::new(false));
        let observed = provisioned.clone();
        let (request, mut p) = plain();
        let runtime = json!({"vcpu":2,"memory_gib":2,"disk_gib":12,"bridge":"bot","reserved_address":"10.231.0.2","ingress_ports":[],"guest_docker_override":true});
        p.diff.runtime = Some(serde_json::from_value(runtime.clone()).unwrap());
        p.diff.provisioning = Some(json!({"current":"approved"}));
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, value| match name {
                "changes-binding" => Ok(json!({"current":"approved"})),
                "changes-state" => Ok(json!({"diff":{"recipe_digest":"pinned","runtime":runtime}})),
                "changes-running" => {
                    assert_eq!(value, "bot-rakazo");
                    Ok(json!(false))
                }
                "changes-provision" => {
                    observed.set(true);
                    Ok(Value::Null)
                }
                _ => panic!("no-op attempted checkpoint or execution effect {name}"),
            }));
        });
        execute_with_rate(&request, &p, false).unwrap();
        assert!(provisioned.get());
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn deletion_forgets_installed_recipe_record() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        fs::create_dir(dir.path().join("changes")).unwrap();
        let path = dir.path().join("changes/demo.json");
        fs::write(&path, b"installed").unwrap();
        forget("demo").unwrap();
        assert!(!path.exists());
        forget("demo").unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn installed_history_survives_a_b_a() {
        let a = json!({"recipe_digest":"a","runtime":null});
        let first = installed_recipes(&serde_json::to_vec(&json!({"diff":a})).unwrap()).unwrap();
        let second = installed_recipes(
            &serde_json::to_vec(
                &json!({"diff":{"recipe_digest":"b","runtime":null},"installed_recipes":first}),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(second.contains(&serde_json::to_string(&("a", Value::Null)).unwrap()));
        assert_eq!(second.len(), 2);
    }
    #[test]
    fn unsupported_runtime_never_falls_back_to_workspace_defaults() {
        let mut diff: changes::Diff = serde_json::from_value(json!({
            "workspace":"demo","recipe":null,"recipe_digest":null,
            "egress":[],"ports":[],"egress_expires_utc":null,"credential_types":[],
            "skills":[],"mcp":[],"previous":"","runtime":null
        }))
        .unwrap();
        let mut p = Prepared {
            diff,
            recipe: None,
            skills: std::collections::BTreeMap::new(),
            free: false,
        };
        assert!(supported(&p).is_ok());
        diff = serde_json::from_value(serde_json::to_value(&p.diff).unwrap()).unwrap();
        diff.runtime = Some(serde_json::from_value(json!({"vcpu":2,"memory_gib":2,"disk_gib":12,
            "bridge":"workspace","reserved_address":null,"ingress_ports":[],"guest_docker_override":false})).unwrap());
        p.diff = diff;
        assert!(supported(&p).is_ok());
        p.diff.credential_types.insert("broker-task-token".into());
        assert!(supported(&p).unwrap_err().contains("delivery deferred"));
        p.diff.credential_types.clear();
        for bridge in ["bot", "operator"] {
            p.diff.runtime = Some(serde_json::from_value(json!({"vcpu":2,"memory_gib":2,"disk_gib":12,
                "bridge":bridge,"reserved_address":null,"ingress_ports":[],"guest_docker_override":false})).unwrap());
            p.diff.egress.insert("example.org:443".into());
            assert!(
                supported(&p)
                    .unwrap_err()
                    .contains("egress identity deferred")
            );
        }
        p.diff.egress.clear();
        let mut manifest: Value =
            serde_json::from_slice(include_bytes!("../../../recipes/codex/manifest.json")).unwrap();
        manifest["egress"] = json!(["example.org:443"]);
        manifest["artifacts"] = json!([{"name":"install.py","url":null,"sha256":veg_common::identity::digest_hex(b"checked")}]);
        let bytes = serde_json::to_vec(&manifest).unwrap();
        p.recipe = Some(
            veg_node::recipe::verify(&bytes, &veg_common::identity::digest_hex(&bytes), |_| {
                Ok(b"checked".to_vec())
            })
            .unwrap(),
        );
        for bridge in ["bot", "operator"] {
            p.diff.runtime.as_mut().unwrap().bridge = if bridge == "bot" {
                veg_node::recipe::Bridge::Bot
            } else {
                veg_node::recipe::Bridge::Operator
            };
            assert!(p.diff.egress.is_empty());
            assert!(
                supported(&p)
                    .unwrap_err()
                    .contains("egress identity deferred")
            );
        }
        p.recipe = None;
        p.diff.runtime = None;
        p.diff.ports.insert(8080);
        assert!(supported(&p).is_err());
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;
    #[test]
    fn refusals_and_installer_failure_preserve_approved_workspace_profile() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let profiles = dir.path().join("runtime-profiles");
        fs::create_dir(&profiles).unwrap();
        let path = profiles.join("demo.json");
        let runtime: veg_node::recipe::Runtime = serde_json::from_value(json!({"vcpu":4,"memory_gib":8,"disk_gib":32,"bridge":"workspace","reserved_address":null,"ingress_ports":[],"guest_docker_override":false})).unwrap();
        let bytes = serde_json::to_vec(&runtime).unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut p = Prepared { diff: serde_json::from_value(json!({"workspace":"demo","recipe":null,"recipe_digest":null,"egress":[],"ports":[],"runtime":runtime,"egress_expires_utc":null,"credential_types":[],"skills":[],"mcp":[],"previous":""})).unwrap(), recipe:None, skills:std::collections::BTreeMap::default(), free:false };
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, _| match name {
                "changes-binding" => Ok(json!({"current":"approved"})),
                "changes-stop" | "changes-audit" => Ok(Value::Null),
                // Cleanup must skip the workspace profile before reaching this hook.
                _ => panic!("unexpected effect {name}"),
            }));
        });
        let mut written = false;
        let drift = crate::changes_vm::provision(
            "demo",
            Some(&runtime),
            Some(&json!({"current":"drifted"})),
            &mut written,
        )
        .unwrap_err();
        assert!(drift.contains("binding drifted"));
        assert!(!written);
        assert!(finish_execution("demo", &p, Err(drift), written).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let mut different = runtime.clone();
        different.vcpu = 8;
        p.diff.runtime = Some(different.clone());
        let envelope = crate::changes_vm::provision(
            "demo",
            Some(&different),
            Some(&json!({"current":"approved"})),
            &mut written,
        )
        .unwrap_err();
        assert!(envelope.contains("envelope differs"));
        assert!(!written);
        assert!(finish_execution("demo", &p, Err(envelope), written).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        p.diff.runtime = Some(runtime);
        assert!(
            finish_execution(
                "demo",
                &p,
                Err("installer failed on existing VM".into()),
                false
            )
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn partial_failure_stops_then_records_failed_ledger_row() {
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let metadata = fs::metadata(temp.path()).unwrap();
        let owner = (metadata.uid(), metadata.gid());
        let path = temp.path().join("ledger.sqlite");
        let ledger_path = path.clone();
        let mut stopped = false;
        crate::panic::EFFECT.with(|effect| {
            *effect.borrow_mut() = Some(Box::new(move |name, value| match name {
                "changes-stop" => {
                    assert_eq!(value, "bot-rakazo");
                    stopped = true;
                    Ok(Value::Null)
                }
                "changes-cleanup" => Ok(Value::Null),
                "changes-audit" => {
                    assert!(stopped);
                    assert_eq!(value["event"], "failed");
                    assert_eq!(value["allowed"], false);
                    changes::audit(
                        &mut Ledger::open_owned(&ledger_path, owner)?,
                        "test-node",
                        "demo",
                        "failed",
                        value["digest"].as_str().unwrap(),
                        false,
                    )?;
                    Ok(Value::Null)
                }
                _ => panic!("unexpected effect {name}"),
            }));
        });
        let p = Prepared { diff: serde_json::from_value(json!({"workspace":"demo","recipe":null,"recipe_digest":null,"egress":[],"ports":[8080],"runtime":{"vcpu":4,"memory_gib":8,"disk_gib":32,"bridge":"bot","reserved_address":"10.231.0.2","ingress_ports":[8080],"guest_docker_override":true},"egress_expires_utc":null,"credential_types":[],"skills":[],"mcp":[],"previous":""})).unwrap(), recipe:None, skills:std::collections::BTreeMap::default(), free:false };
        for phase in [
            "create",
            "start",
            "network",
            "stage",
            "installer",
            "grant",
            "cleanup",
            "persist",
        ] {
            let error =
                finish_execution("demo", &p, Err(format!("injected {phase} failure")), false)
                    .unwrap_err();
            assert!(error.contains("VM stop: Ok"));
            assert!(error.contains("failed ledger row: Ok"), "{error}");
        }
        crate::panic::EFFECT.with(|effect| *effect.borrow_mut() = None);
        let rows = Ledger::open_owned(&path, owner)
            .unwrap()
            .page(0, 50)
            .unwrap();
        assert_eq!(rows.len(), 8);
        assert!(rows.iter().all(|r| r.to_string().contains("failed")));
    }
}
