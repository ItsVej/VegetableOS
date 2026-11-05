//! Approved persistent runtime provisioning; no remote images or generic operator start.
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};
use veg_node::recipe::{Bridge, Runtime};
pub(crate) const RETIRED_OPERATOR_INSTANCE: &str = "op-operator";
pub(crate) const RETIRED_BOT_INSTANCE: &str = "bot-rakazo";
pub(crate) const RUNTIME_INSTANCES: [&str; 2] = [RETIRED_OPERATOR_INSTANCE, RETIRED_BOT_INSTANCE];
const PROFILES: &str = "/var/lib/vegetableos/runtime-profiles";
fn profiles() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join("runtime-profiles");
    }
    Path::new(PROFILES).into()
}
fn safe_path(path: &Path) -> Result<(), String> {
    #[cfg(test)]
    if crate::panic::test_root().is_some_and(|r| path.starts_with(r)) {
        return Ok(());
    }
    crate::init::safe_path(path)
}
fn current_workspace(project: &str) -> Result<Option<Value>, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("changes-workspace", json!(project)) {
        return result.map(|v| if v.is_null() { None } else { Some(v) });
    }
    crate::workspace::get_instance(project)
}

pub(crate) fn workspace_profile(project: &str) -> Result<Option<Runtime>, String> {
    let path = profiles().join(format!("{project}.json"));
    safe_path(&path)?;
    match fs::read(path) {
        Ok(bytes) => {
            let runtime: Runtime = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            runtime.validate()?;
            if runtime.bridge != Bridge::Workspace {
                return Err("workspace profile bridge mismatch".into());
            }
            Ok(Some(runtime))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn instance(project: &str, runtime: Option<&Runtime>) -> String {
    match runtime.map(|r| r.bridge) {
        Some(Bridge::Operator) => RETIRED_OPERATOR_INSTANCE.into(),
        Some(Bridge::Bot) => RETIRED_BOT_INSTANCE.into(),
        _ => format!("ws-{project}"),
    }
}
pub(crate) fn running(project: &str, runtime: Option<&Runtime>) -> Result<bool, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("changes-running", json!(instance(project, runtime)))
    {
        return result.map(|v| v == true);
    }
    Ok(crate::incus::api(
        "GET",
        &format!("/instances/{}", instance(project, runtime)),
        None,
        true,
    )?
    .is_some_and(|v| v["status_code"] == 103))
}
/// Refuse known binding/profile conflicts before consuming the assertion.
pub(crate) fn admit(
    project: &str,
    runtime: Option<&Runtime>,
    signed: Option<&Value>,
) -> Result<(), String> {
    if whole_machine(project)?.is_some() && runtime.is_some() {
        return Err("Whole-machine sizes are fixed at creation.".into());
    }
    let Some(runtime) = runtime else {
        return existing_workspace(project);
    };
    if signed != Some(&binding(project, runtime)?) {
        return Err("provisioning binding drifted".into());
    }
    if runtime.bridge == Bridge::Workspace {
        crate::snapshot::allow_start(project)?;
        let previous = workspace_profile(project)?;
        if previous.as_ref().is_some_and(|r| r != runtime)
            || (previous.is_none() && current_workspace(project)?.is_some())
        {
            return Err("existing VM envelope differs; explicit migration required".into());
        }
    }
    Ok(())
}
pub(crate) fn binding(project: &str, runtime: &Runtime) -> Result<Value, String> {
    runtime.validate()?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("changes-binding", json!(project)) {
        return result;
    }
    let vm = crate::incus::api(
        "GET",
        &format!("/instances/{}", instance(project, Some(runtime))),
        None,
        true,
    )?;
    if vm
        .as_ref()
        .is_some_and(|v| v["expanded_config"]["user.vegetableos.project"] != project)
    {
        return Err("reserved runtime identity already belongs to another project".into());
    }
    if vm
        .as_ref()
        .is_some_and(|v| !matches!(v["status_code"].as_u64(), Some(102 | 103)))
    {
        return Err("runtime is neither stopped nor running; inspect it".into());
    }
    let current = vm.map(|v| veg_common::identity::digest_hex(json!({"config":v["expanded_config"],"devices":v["expanded_devices"],"profiles":v["profiles"]}).to_string().as_bytes()));
    if !runtime.ingress_ports.is_empty() {
        let role = Path::new("/etc/vegetableos/role");
        safe_path(role)?;
        if fs::read_to_string(role).map_err(|e| e.to_string())?.trim() != "hub" {
            return Err("declared ingress requires the hub-local Cloudflare connector".into());
        }
    }
    let alias = crate::incus::api(
        "GET",
        &format!("/images/aliases/{}", crate::workspace::TEMPLATE),
        None,
        false,
    )?
    .ok_or("local template missing")?;
    let fingerprint = alias["target"]
        .as_str()
        .ok_or("template fingerprint missing")?;
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid local fingerprint".into());
    }
    let image = crate::incus::api("GET", &format!("/images/{fingerprint}"), None, false)?
        .ok_or("template image missing")?;
    if image["type"] != "virtual-machine"
        || image["properties"]["os"] != "Ubuntu"
        || image["properties"]["version"]
            != crate::workspace::TEMPLATE.trim_start_matches("ubuntu-26.04-")
    {
        return Err("template identity mismatch".into());
    }
    Ok(
        json!({"instance":instance(project, Some(runtime)),"template":crate::workspace::TEMPLATE,"fingerprint":fingerprint,
        "current":current}),
    )
}
pub(crate) fn existing_workspace(project: &str) -> Result<(), String> {
    let vm = current_workspace(project)?;
    require_running_workspace(vm.as_ref())
}
fn require_running_workspace(vm: Option<&Value>) -> Result<(), String> {
    if vm.is_none_or(|v| v["status_code"] != 103) {
        return Err(
            "change set requires an existing running workspace; use template-only task intake"
                .into(),
        );
    }
    Ok(())
}
pub(crate) fn cleanup(
    project: &str,
    runtime: Option<&Runtime>,
    profile_written: bool,
) -> Result<(), String> {
    if runtime.is_some_and(|r| r.bridge == Bridge::Workspace) && !profile_written {
        return Ok(());
    }
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("changes-cleanup", json!(project)) {
        return result.map(|_| ());
    }
    let Some(runtime) = runtime else {
        return Ok(());
    };
    match runtime.bridge {
        Bridge::Workspace => remove(&profiles().join(format!("{project}.json"))),
        Bridge::Operator | Bridge::Bot => Ok(()),
    }
}
fn remove(path: &Path) -> Result<(), String> {
    safe_path(path)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn provision(
    project: &str,
    runtime: Option<&Runtime>,
    binding: Option<&Value>,
    profile_written: &mut bool,
) -> Result<(), String> {
    let Some(runtime) = runtime else {
        return existing_workspace(project);
    };
    runtime.validate()?;
    if binding != Some(&self::binding(project, runtime)?) {
        return Err("provisioning binding drifted".into());
    }
    if runtime.bridge == Bridge::Workspace {
        let dir = profiles();
        safe_path(&dir)?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{project}.json"));
        let previous = workspace_profile(project)?;
        if previous.as_ref().is_some_and(|r| r != runtime)
            || (previous.is_none() && current_workspace(project)?.is_some())
        {
            return Err("existing VM envelope differs; explicit migration required".into());
        }
        if previous.is_none() {
            let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
            file.write_all(&serde_json::to_vec(runtime).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            file.as_file().sync_all().map_err(|e| e.to_string())?;
            file.persist(path).map_err(|e| e.to_string())?;
            *profile_written = true;
        }
        if current_workspace(project)?.is_none() {
            crate::workspace::lifecycle("create", project)?;
        }
        return crate::workspace::lifecycle("start", project);
    }
    Err("retired runtime".into())
}
/// Static network over Incus vsock (the pinned image is credential-free; never cloud-init).
/// Runtime VMs have no cloud-init seed and no /workspace disk, so cloud-init, the workspace
/// volume unit, lxd-agent and networkd-wait-online would hold boot before dbus and logind
/// start and graceful shutdown would time out. `--now` also cancels their jobs in the current
/// boot, not only from the next one.
pub(crate) fn stop(project: &str, runtime: Option<&Runtime>) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("changes-stop", json!(instance(project, runtime))) {
        return result.map(|_| ());
    }

    let name = instance(project, runtime);
    if let Some(vm) = crate::incus::api("GET", &format!("/instances/{name}"), None, true)?
        && vm["status_code"] != 102
    {
        crate::workspace::command("/usr/bin/incus", &["stop", "--force", &name], None)?;
    }
    Ok(())
}

pub(crate) fn profile_values(spec: &mut Value, runtime: &Runtime, config: &str, devices: &str) {
    spec[config]["limits.cpu"] = json!(runtime.vcpu.to_string());
    spec[config]["limits.memory"] = json!(format!("{}GiB", runtime.memory_gib));
    spec[devices]["root"]["size"] = json!(format!("{}GiB", runtime.disk_gib.max(15)));
}

pub(crate) fn remove_workspace_profile(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    remove(&profiles().join(format!("{project}.whole.json")))?;
    remove(&profiles().join(format!("{project}.json")))
}
/// Persist only the closed workspace profile, without changing an existing envelope.
pub(crate) fn write_workspace_profile(
    project: &str,
    vcpu: u16,
    memory_gib: u16,
) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    let runtime = Runtime {
        vcpu,
        memory_gib,
        disk_gib: 15,
        bridge: Bridge::Workspace,
        reserved_address: None,
        ingress_ports: std::collections::BTreeSet::default(),
        guest_docker_override: false,
    };
    runtime.validate()?;
    write_profile(
        project,
        "json",
        &serde_json::to_vec(&runtime).map_err(|e| e.to_string())?,
    )
}

/// Include interrupted creation records, not just live Incus instances.
pub(crate) fn whole_machine_names() -> Result<Vec<String>, String> {
    let dir = profiles();
    safe_path(&dir)?;
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut names = Vec::new();
    for entry in entries {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        if let Some(project) = name.to_str().and_then(|n| n.strip_suffix(".whole.json")) {
            whole_machine(project)?.ok_or("Whole-machine creation record missing")?;
            names.push(project.to_owned());
        }
    }
    Ok(names)
}
pub(crate) fn whole_machine(project: &str) -> Result<Option<crate::start_work::Create>, String> {
    crate::workspace::validate_name(project)?;
    let path = profiles().join(format!("{project}.whole.json"));
    safe_path(&path)?;
    match fs::read(path) {
        Ok(bytes) => {
            let value: crate::start_work::Create =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            // Template metadata can predate a host/template update. The stored resource
            // envelope remains fixed; creation requests still validate the current template.
            if !value.whole_machine
                || value.name != project
                || value.vcpu == 0
                || value.memory_gib == 0
                || value.size_gib == 0
            {
                return Err("Invalid whole-machine config".into());
            }
            Ok(Some(value))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn write_whole_machine(request: &crate::start_work::Create) -> Result<(), String> {
    crate::workspace::validate_name(&request.name)?;
    write_profile(
        &request.name,
        "whole.json",
        &serde_json::to_vec(request).map_err(|e| e.to_string())?,
    )
}

fn write_profile(project: &str, suffix: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = profiles();
    safe_path(&dir)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist_noclobber(dir.join(format!("{project}.{suffix}")))
        .map_err(|e| e.to_string())?;
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod workspace_profile_tests {
    use super::*;
    #[test]
    fn coding_profile_has_new_limits_and_cannot_overwrite_existing() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        write_workspace_profile("demo", 4, 8).unwrap();
        let profile = workspace_profile("demo").unwrap().unwrap();
        assert_eq!(
            (profile.vcpu, profile.memory_gib, profile.disk_gib),
            (4, 8, 15)
        );
        assert!(write_workspace_profile("demo", 2, 2).is_err());
        assert_eq!(workspace_profile("demo").unwrap().unwrap(), profile);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn plain_recipe_and_skill_require_running_existing_workspace() {
        assert!(
            require_running_workspace(None)
                .unwrap_err()
                .contains("template-only")
        );
        assert!(require_running_workspace(Some(&json!({"status_code":102}))).is_err());
        assert!(require_running_workspace(Some(&json!({"status_code":103}))).is_ok());
    }
    #[test]
    fn workspace_profile_keeps_explicit_sizes_and_minimum_root() {
        assert_eq!(instance("demo", None), "ws-demo");
        let mut runtime: Runtime = serde_json::from_value(json!({"vcpu":4,"memory_gib":8,"disk_gib":32,"bridge":"workspace","reserved_address":null,"ingress_ports":[],"guest_docker_override":false})).unwrap();
        assert_eq!(instance("demo", Some(&runtime)), "ws-demo");
        let mut plan = crate::workspace::desired("demo");
        for (requested, expected) in [(32, "32GiB"), (12, "15GiB"), (64, "64GiB")] {
            runtime.disk_gib = requested;
            profile_values(&mut plan, &runtime, "expanded_config", "expanded_devices");
            assert_eq!(plan["expanded_devices"]["root"]["size"], expected);
        }
        assert_eq!(plan["expanded_config"]["limits.cpu"], "4");
        assert_eq!(plan["expanded_config"]["limits.memory"], "8GiB");
        assert_eq!(plan["expanded_devices"]["eth0"]["network"], "vegbr-ws");
        assert_eq!(
            plan["expanded_devices"]["eth0"]["ipv4.address"],
            veg_common::egress::workspace_address("demo")
        );
    }
}
