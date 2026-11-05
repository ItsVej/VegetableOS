//! Approved persistent runtime provisioning; no remote images or generic operator start.
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};
use veg_node::recipe::{Bridge, Runtime};
pub(crate) const OPERATOR_INSTANCE: &str = "op-operator";
pub(crate) const BOT_INSTANCE: &str = "bot-rakazo";
pub(crate) const RUNTIME_INSTANCES: [&str; 2] = [OPERATOR_INSTANCE, BOT_INSTANCE];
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
        Some(Bridge::Operator) => OPERATOR_INSTANCE.into(),
        Some(Bridge::Bot) => BOT_INSTANCE.into(),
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
        "current":current,"assistant":if runtime.bridge == Bridge::Operator {Some(crate::assistant::binding()?)} else {None},"connector":match runtime.bridge {Bridge::Operator => "10.232.0.1", Bridge::Bot | Bridge::Workspace => "10.231.0.1"}}),
    )
}
fn spec(project: &str, runtime: &Runtime, binding: &Value) -> Value {
    let operator = runtime.bridge == Bridge::Operator;
    let (bridge, mac) = if operator {
        ("vegbr-op", "00:16:3e:23:20:02")
    } else {
        ("vegbr-bot", "00:16:3e:23:10:02")
    };
    json!({"name":instance(project, Some(runtime)),"type":"virtual-machine","profiles":[],
        "source":{"type":"image","fingerprint":binding["fingerprint"]},
        "config":{"boot.autostart":"false","security.guestapi":"false","security.secureboot":"false",
            "limits.cpu":runtime.vcpu.to_string(),"limits.memory":format!("{}GiB",runtime.memory_gib),
            "user.vegetableos.project":project,"user.vegetableos.template":crate::workspace::TEMPLATE},
        "devices":{"root":{"type":"disk","path":"/","pool":"workspaces","size":format!("{}GiB",runtime.disk_gib)},
            "eth0":{"type":"nic","network":bridge,"name":"eth0","host_name":instance(project,Some(runtime)),"hwaddr":mac,
                "ipv4.address":runtime.reserved_address,"ipv6.address":"none","security.mac_filtering":"true",
                "security.ipv4_filtering":"true","security.ipv6_filtering":"true","security.port_isolation":"true"}}})
}
fn validate(vm: &Value, expected: &Value) -> Result<(), String> {
    for key in ["name", "type", "profiles"] {
        if vm[key] != expected[key] {
            return Err(format!("runtime identity mismatch: {key}"));
        }
    }
    if vm["expanded_devices"] != expected["devices"] {
        return Err("runtime devices mismatch".into());
    }
    let actual = vm["expanded_config"]
        .as_object()
        .ok_or("missing expanded config")?;
    let wanted = expected["config"]
        .as_object()
        .ok_or("missing expected config")?;
    if wanted.iter().any(|(k, v)| actual.get(k) != Some(v))
        || actual.keys().any(|k| {
            !wanted.contains_key(k) && !k.starts_with("volatile.") && !k.starts_with("image.")
        })
    {
        return Err("runtime config mismatch".into());
    }
    Ok(())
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
        Bridge::Operator => {
            remove(Path::new("/var/lib/vegetableos/operator-ingress.json"))?;
            crate::net::ensure_operator()
        }
        Bridge::Bot => crate::net::ensure_bot(&std::collections::BTreeSet::new()),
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
    crate::pool::workspace_admit(u64::from(runtime.disk_gib))?;
    crate::vsock::check()?;
    match runtime.bridge {
        Bridge::Operator => {
            let path = Path::new("/var/lib/vegetableos/operator-ingress.json");
            safe_path(path)?;
            let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing parent")?)
                .map_err(|e| e.to_string())?;
            file.write_all(&serde_json::to_vec(&runtime.ingress_ports).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            file.as_file().sync_all().map_err(|e| e.to_string())?;
            file.persist(path).map_err(|e| e.to_string())?;
            crate::net::ensure_operator()?;
        }
        Bridge::Bot => crate::net::ensure_bot(&runtime.ingress_ports)?,
        Bridge::Workspace => unreachable!(),
    }
    let expected = spec(
        project,
        runtime,
        binding.ok_or("missing signed provisioning binding")?,
    );
    let name = instance(project, Some(runtime));
    let path = format!("/instances/{name}");
    if crate::incus::api("GET", &path, None, true)?.is_none() {
        crate::incus::api("POST", "/instances", Some(&expected), false)?;
    }
    let vm = crate::incus::api("GET", &path, None, false)?.ok_or("runtime VM missing")?;
    validate(&vm, &expected)?;
    match vm["status_code"].as_u64() {
        Some(102) => match runtime.bridge {
            Bridge::Operator => crate::net::start_operator()?,
            Bridge::Bot => {
                crate::net::check_bot(&runtime.ingress_ports)?;
                crate::workspace::command("/usr/bin/incus", &["start", &name], None)?;
            }
            Bridge::Workspace => unreachable!(),
        },
        Some(103) => match runtime.bridge {
            Bridge::Operator => crate::net::check_operator()?,
            _ => crate::net::check_bot(&runtime.ingress_ports)?,
        },
        _ => return Err("runtime VM must be stopped or running".into()),
    }
    let address = runtime.reserved_address.ok_or("missing reserved address")?;
    provision_network(&name, &runtime_network_script(address), 120)
}
/// Static network over Incus vsock (the pinned image is credential-free; never cloud-init).
/// Runtime VMs have no cloud-init seed and no /workspace disk, so cloud-init, the workspace
/// volume unit, lxd-agent and networkd-wait-online would hold boot before dbus and logind
/// start and graceful shutdown would time out. `--now` also cancels their jobs in the current
/// boot, not only from the next one.
fn runtime_network_script(address: std::net::Ipv4Addr) -> String {
    format!(
        "set -eu; mkdir -p /etc/netplan /etc/cloud/cloud.cfg.d; printf 'network:\n  config: disabled\n' > /etc/cloud/cloud.cfg.d/99-vegetableos-network.cfg; rm -f /etc/netplan/50-cloud-init.yaml; printf 'network:\n  version: 2\n  ethernets:\n    veg:\n      match:\n        name: e*\n      dhcp4: false\n      dhcp6: false\n      accept-ra: false\n      link-local: []\n      addresses: [{address}/30]\n' > /etc/netplan/99-vegetableos.yaml; chmod 600 /etc/netplan/99-vegetableos.yaml; netplan apply; touch /etc/cloud/cloud-init.disabled; systemctl disable --now veg-workspace-volume.service 2>/dev/null || true; systemctl mask --now lxd-agent.service systemd-networkd-wait-online.service"
    )
}
fn provision_network(name: &str, script: &str, attempts: usize) -> Result<(), String> {
    for attempt in 0..attempts {
        if crate::workspace::command_status(
            "/usr/bin/incus",
            &["exec", name, "--", "/bin/sh", "-ec", script],
            None,
        )
        .is_ok()
        {
            return Ok(());
        }
        if attempt + 1 < attempts {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    Err("runtime static network provisioning failed".into())
}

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
    let dir = profiles();
    safe_path(&dir)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{project}.json"));
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    file.write_all(&serde_json::to_vec(&runtime).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist_noclobber(path).map_err(|e| e.to_string())?;
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assistant_apply_binding_drift_is_refused_by_admit_and_provision() {
        let runtime: Runtime = serde_json::from_value(json!({"vcpu":4,"memory_gib":8,"disk_gib":32,
            "bridge":"operator","reserved_address":"10.232.0.2","ingress_ports":[4096],"guest_docker_override":false})).unwrap();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, _| {
                assert_eq!(name, "changes-binding");
                Ok(json!({"assistant":{"broker_config_sha256":"changed"}}))
            }));
        });
        let signed = json!({"assistant":{"broker_config_sha256":"approved"}});
        assert_eq!(
            admit("assistant", Some(&runtime), Some(&signed)).unwrap_err(),
            "provisioning binding drifted"
        );
        let mut written = false;
        assert_eq!(
            provision("assistant", Some(&runtime), Some(&signed), &mut written).unwrap_err(),
            "provisioning binding drifted"
        );
        assert!(!written);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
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
    fn provisioning_plan_per_bridge_kind() {
        for (kind, address, name, bridge, mac) in [
            (
                Bridge::Operator,
                "10.232.0.2",
                "op-operator",
                "vegbr-op",
                "00:16:3e:23:20:02",
            ),
            (
                Bridge::Bot,
                "10.231.0.2",
                "bot-rakazo",
                "vegbr-bot",
                "00:16:3e:23:10:02",
            ),
        ] {
            let r = Runtime {
                vcpu: 4,
                memory_gib: 8,
                disk_gib: 32,
                bridge: kind,
                reserved_address: Some(address.parse().unwrap()),
                ingress_ports: std::collections::BTreeSet::default(),
                guest_docker_override: false,
            };
            let binding = json!({"fingerprint":"a".repeat(64)});
            let plan = spec("demo", &r, &binding);
            assert_eq!(plan["name"], name);
            assert_eq!(plan["config"]["limits.cpu"], "4");
            assert_eq!(plan["config"]["limits.memory"], "8GiB");
            assert_eq!(plan["config"]["boot.autostart"], "false");
            assert_eq!(plan["devices"]["root"]["size"], "32GiB");
            assert_eq!(plan["devices"]["eth0"]["network"], bridge);
            assert_eq!(plan["devices"]["eth0"]["hwaddr"], mac);
            assert_eq!(plan["devices"]["eth0"]["ipv4.address"], address);
            let vm = json!({"name":name,"type":"virtual-machine","profiles":[],"expanded_config":plan["config"],"expanded_devices":plan["devices"]});
            assert!(validate(&vm, &plan).is_ok());
            for key in ["raw.qemu", "environment.TOKEN"] {
                let mut bad = vm.clone();
                bad["expanded_config"][key] = json!("forbidden");
                assert!(validate(&bad, &plan).is_err());
            }
            let mut bad = vm;
            bad["expanded_devices"]["eth0"]["network"] = json!("vegbr-ws");
            assert!(validate(&bad, &plan).is_err());
        }
        assert_eq!(instance("demo", None), "ws-demo");
        let r: Runtime = serde_json::from_value(json!({"vcpu":4,"memory_gib":8,"disk_gib":32,"bridge":"workspace","reserved_address":null,"ingress_ports":[],"guest_docker_override":false})).unwrap();
        assert_eq!(instance("demo", Some(&r)), "ws-demo");
        let mut plan = crate::workspace::desired("demo");
        profile_values(&mut plan, &r, "expanded_config", "expanded_devices");
        assert_eq!(plan["expanded_config"]["limits.cpu"], "4");
        assert_eq!(plan["expanded_config"]["limits.memory"], "8GiB");
        assert_eq!(plan["expanded_devices"]["root"]["size"], "32GiB");
        let mut legacy = r.clone();
        legacy.disk_gib = 12;
        profile_values(&mut plan, &legacy, "expanded_config", "expanded_devices");
        assert_eq!(plan["expanded_devices"]["root"]["size"], "15GiB");
        legacy.disk_gib = 64;
        profile_values(&mut plan, &legacy, "expanded_config", "expanded_devices");
        assert_eq!(plan["expanded_devices"]["root"]["size"], "64GiB");
        assert_eq!(plan["expanded_devices"]["eth0"]["network"], "vegbr-ws");
        assert_eq!(
            plan["expanded_devices"]["eth0"]["ipv4.address"],
            veg_common::egress::workspace_address("demo")
        );
    }
}

#[cfg(test)]
mod network_command_tests {
    #[test]
    fn netplan_warnings_accept_only_successful_exit() {
        for success in [true, false] {
            crate::panic::EFFECT.with(|r| *r.borrow_mut() = Some(Box::new(move |name, args| {
                assert_eq!(name, "workspace-command");
                assert_eq!(args[1][0], "exec");
                Ok(serde_json::json!({"success":success,"stderr":"Falling back to a hard restart"}))
            })));
            let result = super::provision_network("op-operator", "netplan apply", 1);
            crate::panic::EFFECT.with(|r| *r.borrow_mut() = None);
            assert_eq!(result.is_ok(), success);
        }
    }
}

#[cfg(test)]
mod runtime_boot_tests {
    #[test]
    fn runtime_provisioning_disables_units_that_block_boot_and_shutdown() {
        let script = super::runtime_network_script("10.232.0.2".parse().unwrap());
        assert!(script.starts_with("set -eu;"));
        assert!(script.contains("addresses: [10.232.0.2/30]"));
        // The units are switched off after the network is applied, and in the current boot.
        let applied = script.find("netplan apply;").unwrap();
        for needle in [
            "touch /etc/cloud/cloud-init.disabled;",
            "systemctl disable --now veg-workspace-volume.service 2>/dev/null || true;",
            "systemctl mask --now lxd-agent.service systemd-networkd-wait-online.service",
        ] {
            let at = script
                .find(needle)
                .unwrap_or_else(|| panic!("missing: {needle}"));
            assert!(at > applied, "{needle} must follow netplan apply");
        }
        // provision_network sends exactly that script to the guest shell.
        let sent = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let seen = sent.clone();
        crate::panic::EFFECT.with(|r| {
            *r.borrow_mut() = Some(Box::new(move |_, args| {
                *seen.borrow_mut() = args[1][5].as_str().unwrap().to_owned();
                Ok(serde_json::json!({"success":true,"stderr":"Created symlink"}))
            }));
        });
        let result = super::provision_network("op-operator", &script, 1);
        crate::panic::EFFECT.with(|r| *r.borrow_mut() = None);
        assert!(result.is_ok());
        assert_eq!(*sent.borrow(), script);
    }
}
