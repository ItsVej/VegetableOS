//! Owner-controlled Windows VMs with private, node-local images.
use crate::{incus::api, windows_setup, workspace};
use serde_json::{Value, json};

pub(crate) const TEMPLATE: &str = "windows-11-pro";
pub(crate) const ROOT_GIB: u64 = 72;
const DRIVER_VOLUME: &str = "win11-netkvm";
const DRIVER_DEVICE: &str = "netkvm";

fn driver_media() -> Result<bool, String> {
    let Some(volume) = api(
        "GET",
        &format!("/storage-pools/workspaces/volumes/custom/{DRIVER_VOLUME}"),
        None,
        true,
    )?
    else {
        return Ok(false);
    };
    if volume["content_type"] != "iso" {
        return Err("Windows network driver volume must be an ISO".into());
    }
    Ok(true)
}

fn driver_disk() -> Value {
    json!({"type":"disk","pool":"workspaces","source":DRIVER_VOLUME,"io.bus":"usb","readonly":"true"})
}

pub(crate) fn is_pilot(instance: &Value) -> bool {
    instance["type"] == "virtual-machine"
        && instance["expanded_config"]["image.os"] == "Windows"
        && instance["config"]["user.vegetableos.windows-pilot"] == "true"
}

fn devices(name: &str, root: &str) -> Value {
    json!({
        "root":{"type":"disk","pool":"workspaces","path":"/","size":root,"io.bus":"nvme"},
        "data":data_disk(name),
        "vtpm":{"type":"tpm"}
    })
}

pub(crate) fn data_disk(name: &str) -> Value {
    json!({"type":"disk","pool":"workspaces","source":format!("{name}-data"),"io.bus":"nvme"})
}

fn network_devices(name: &str, root: &str, address: &str) -> Value {
    let mut expected = devices(name, root);
    expected["eth0"] = workspace::network_device(&format!("windows:{name}"), address);
    expected
}

fn valid_devices(
    actual: &Value,
    name: &str,
    root: &str,
    address: Option<&str>,
    instance: &Value,
) -> Result<bool, String> {
    if actual == &devices(name, root) {
        return Ok(true);
    }
    let Some(address) = address else {
        return Ok(false);
    };
    let mut expected = network_devices(name, root, address);
    if actual[DRIVER_DEVICE] == driver_disk() {
        expected[DRIVER_DEVICE] = driver_disk();
    }
    if windows_setup::enabled(instance) && !actual[windows_setup::DEVICE].is_null() {
        expected[windows_setup::DEVICE] = windows_setup::device(instance)?;
    }
    if !actual[crate::windows_context::DEVICE].is_null() {
        expected[crate::windows_context::DEVICE] = crate::windows_context::device(instance)?;
    }
    Ok(actual == &expected && (actual[DRIVER_DEVICE].is_null() || driver_media()?))
}

pub(crate) fn reserved_address(name: &str) -> Result<Option<String>, String> {
    let address = workspace::windows_allocations()?
        .into_iter()
        .find_map(|(workspace, ip)| (workspace == name).then_some(ip));
    if let Some(ip) = &address
        && workspace::allocations()?
            .iter()
            .any(|(_, ubuntu)| ubuntu == ip)
    {
        return Err("Windows IPv4 reservation conflicts with Ubuntu".into());
    }
    Ok(address)
}

pub(crate) fn validate(instance: &Value, name: &str, address: Option<&str>) -> Result<(), String> {
    workspace::validate_name(name)?;
    let config = &instance["expanded_config"];
    windows_setup::completed(instance)?;
    let root = instance["expanded_devices"]["root"]["size"]
        .as_str()
        .ok_or("Windows system disk size is missing")?;
    if name.starts_with("ws-")
        || instance["name"] != name
        || instance["architecture"] != "x86_64"
        || instance["ephemeral"] != false
        || !is_pilot(instance)
        || config["security.secureboot"] != "true"
        || config["security.guestapi"] != "false"
        || !config["boot.autostart"].is_null() && config["boot.autostart"] != "false"
        || !config["limits.cpu"]
            .as_str()
            .and_then(|v| v.parse::<u16>().ok())
            .is_some_and(|v| (2..=64).contains(&v))
        || !config["limits.memory"]
            .as_str()
            .and_then(|v| workspace::size_gib(v).ok())
            .is_some_and(|v| (4..=256).contains(&v))
        || workspace::size_gib(root)? < 64
        || !valid_devices(&instance["expanded_devices"], name, root, address, instance)?
        || config.as_object().is_none_or(|c| {
            c.keys().any(|key| {
                !key.starts_with("image.")
                    && !key.starts_with("volatile.")
                    && !matches!(
                        key.as_str(),
                        "security.secureboot"
                            | "security.guestapi"
                            | "limits.cpu"
                            | "limits.memory"
                            | "boot.autostart"
                            | "user.vegetableos.windows-pilot"
                            | windows_setup::CONFIG
                            | windows_setup::COMPLETE
                            | windows_setup::LICENSE_REVIEWED
                            | crate::windows_context::REVISION
                    )
            })
        })
    {
        return Err("Windows workspace isolation configuration changed".into());
    }
    Ok(())
}

pub(crate) struct PrivateImage {
    pub fingerprint: String,
    pub unattended: bool,
}

pub(crate) fn image() -> Result<Option<PrivateImage>, String> {
    let Some(alias) = api("GET", &format!("/images/aliases/{TEMPLATE}"), None, true)? else {
        return Ok(None);
    };
    let fingerprint = alias["target"]
        .as_str()
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Windows image fingerprint invalid")?;
    let image = api("GET", &format!("/images/{fingerprint}"), None, true)?
        .ok_or("Windows image is missing")?;
    if image["public"] != false
        || image["type"] != "virtual-machine"
        || image["architecture"] != "x86_64"
        || image["properties"]["os"] != "Windows"
        || image["properties"]["release"] != "11-Pro"
    {
        return Err("Windows image must be a private Windows x64 VM".into());
    }
    Ok(Some(PrivateImage {
        fingerprint: fingerprint.into(),
        unattended: image["properties"]["vegetableos_setup"] == windows_setup::VERSION,
    }))
}

/// Owner creation is serialized by the control dispatcher.
pub(crate) fn create_locked(request: &crate::start_work::Request) -> Result<Value, String> {
    let (Some(cpu @ 2..=64), Some(memory @ 4..=256), Some(size @ 1..=1024)) =
        (request.vcpu, request.memory_gib, request.size_gib)
    else {
        return Err(
            "Windows requires custom resources: at least 2 vCPU, 4 GiB RAM, and a data disk".into(),
        );
    };
    workspace::validate_name(&request.name)?;
    let name = format!("win-{}", request.name);
    workspace::validate_name(&name)?;
    if request.t3_connect == Some(true) || request.whole_machine == Some(true) {
        return Err("Windows requires custom resources without T3 Connect".into());
    }

    crate::panic::allow_operations()?;
    crate::vsock::check()?;
    let rows = crate::start_work::instances()?;
    crate::start_work::check_exclusive(&rows, false, None)?;
    let (cpu_left, memory_left) = crate::start_work::whole_capacity(&rows)?;
    if cpu > cpu_left || memory > memory_left {
        return Err("This machine cannot provide the requested CPU or memory.".into());
    }
    let image = image()?.ok_or("Private Windows image is unavailable on this machine")?;
    if image.unattended && !request.windows_license_reviewed {
        return Err(
            "Review and accept the Windows license terms before creating this workspace.".into(),
        );
    }
    let instance_path = format!("/instances/{name}");
    let data = format!("{name}-data");
    let data_path = format!("/storage-pools/workspaces/volumes/custom/{data}");
    if api("GET", &instance_path, None, true)?.is_some() {
        return Err("Windows workspace or its data disk already exists".into());
    }
    let config = json!({"size":format!("{size}GiB"),"user.vegetableos.windows-workspace":name});
    let pending = api("GET", &data_path, None, true)?;
    if let Some(volume) = &pending
        && (volume["content_type"] != "block"
            || volume["config"]["size"] != config["size"]
            || volume["config"]["user.vegetableos.windows-workspace"] != name
            || !volume["used_by"].as_array().is_some_and(Vec::is_empty))
    {
        return Err("Windows workspace or its data disk already exists".into());
    }
    crate::pool::workspace_admit(ROOT_GIB + if pending.is_none() { size } else { 0 })
        .map_err(|_| "Insufficient workspace storage for the Windows system and data disks")?;
    if pending.is_none() {
        api(
            "POST",
            "/storage-pools/workspaces/volumes/custom",
            Some(&json!({"name":data,"type":"custom","content_type":"block","config":config})),
            false,
        )?;
    }
    let mut spec = json!({
        "name":name,"type":"virtual-machine","architecture":"x86_64","profiles":[],
        "config":{
            "user.vegetableos.windows-pilot":"true","image.os":"Windows","boot.autostart":"false",
            "security.secureboot":"true","security.guestapi":"false",
            "limits.cpu":cpu.to_string(),"limits.memory":format!("{memory}GiB")
        },
        "devices":devices(&name, &format!("{ROOT_GIB}GiB")),
        "source":{"type":"image","fingerprint":image.fingerprint}
    });
    if image.unattended {
        spec["config"][windows_setup::CONFIG] = json!(windows_setup::VERSION);
        spec["config"][windows_setup::LICENSE_REVIEWED] = json!("true");
    }
    api("POST", "/instances", Some(&spec), false)?;
    let result = api("GET", &instance_path, None, false)?
        .ok_or("Windows workspace missing after creation")?;
    if validate(&result, &name, None).is_err() {
        // This POST created the marked, stopped VM while we hold the lifecycle lock.
        // Keep the empty marked data volume so an owner can retry.
        if is_pilot(&result) && result["status_code"] == 102 {
            api("DELETE", &instance_path, None, false)?;
        }
        return Err("Windows image produced an invalid VM configuration".into());
    }
    Ok(json!({"status":"created","workspace":name,"t3_connect":false}))
}

pub(crate) fn lifecycle(action: &str, name: &str) -> Result<Value, String> {
    workspace::validate_name(name)?;
    let start = action == "start";
    let result = (|| -> Result<&str, String> {
        let _lock = workspace::operation_lock()?;
        let path = format!("/instances/{name}");
        let Some(instance) = api("GET", &path, None, true)? else {
            return Ok("not_found");
        };
        if !is_pilot(&instance) {
            return Ok("not_found");
        }
        if !start {
            crate::workspace_return::forget(name);
        }
        let mut pending_setup = false;
        if start {
            let address = reserved_address(name)?;
            if validate(&instance, name, address.as_deref()).is_err() {
                return Ok("isolation_changed");
            }
            crate::panic::allow_operations()?;
            crate::pool::run(&["admit".into()])?;
            crate::vsock::check()?;
        }
        match (start, instance["status_code"].as_u64()) {
            (true, Some(103)) => {
                stop_requested(name, false)?;
                return Ok("already_running");
            }
            (false, Some(102)) => {
                stop_requested(name, true)?;
                return Ok("ok");
            }
            (true, Some(102)) | (false, Some(103)) => (),
            _ => return Ok("busy"),
        }
        if start {
            let address = workspace::reserve_windows_address(name)?;
            crate::workspace_network::ensure_windows_grant(name)?;
            let root = instance["expanded_devices"]["root"]["size"]
                .as_str()
                .ok_or("Windows system disk size is missing")?;
            let mut expected = network_devices(name, root, &address);
            if driver_media()? {
                expected[DRIVER_DEVICE] = driver_disk();
            }
            if !instance["expanded_devices"][crate::windows_context::DEVICE].is_null() {
                expected[crate::windows_context::DEVICE] =
                    crate::windows_context::device(&instance)?;
            }
            if windows_setup::enabled(&instance)
                && !windows_setup::discard_finished_media(name, &instance)?
            {
                windows_setup::ensure_media(&instance, &address)?;
                expected[windows_setup::DEVICE] = windows_setup::device(&instance)?;
                pending_setup = true;
            }
            if instance["expanded_devices"] != expected {
                api("PATCH", &path, Some(&json!({"devices":expected})), false)?;
            }
            if let Err(error) = crate::windows_context::deliver(name, &instance) {
                eprintln!("Windows instructions delivery for {name}: {error}");
            }
            crate::net::ensure()?;
        }
        if action == "power-off" {
            power_off(name)?;
        } else if let Err(error) = set_state(name, start) {
            let now = api("GET", &path, None, true).ok().flatten();
            if !start && now.is_some_and(|i| i["status_code"] == 103) {
                eprintln!("Windows workspace {name} did not shut down: {error}");
                // It is in use again: it may restart itself, and a late shutdown still ends it.
                stop_requested(name, false)?;
                return Ok("still_running");
            }
            return Err(error);
        }
        if pending_setup {
            let unit = format!("vegetableos-windows-setup@{name}.service");
            if let Err(error) = workspace::command_status(
                "/usr/bin/systemctl",
                &["start", "--no-block", &unit],
                None,
            ) {
                eprintln!("Windows setup watcher for {name}: {error}");
            }
        }
        if start {
            crate::workspace_return::forget(name);
        }
        Ok("ok")
    })();
    let status = match result {
        Ok(status) => status,
        Err(error) if error == workspace::BUSY => "busy",
        Err(error) => {
            eprintln!("Windows workspace {name} power action refused: {error}");
            "refused"
        }
    };
    Ok(json!({"status":status,"workspace":name}))
}

pub(crate) fn running() -> Result<Vec<String>, String> {
    if !crate::pool::exists() {
        return Ok(Vec::new());
    }
    let rows = api("GET", "/instances?recursion=1", None, false)?.ok_or("missing instances")?;
    let mut names = Vec::new();
    for instance in rows.as_array().ok_or("invalid instances")? {
        if !is_pilot(instance) || instance["status_code"] == 102 {
            continue;
        }
        if instance["status_code"] != 103 {
            return Err(
                "Windows workspace must exit its current operation before updating the machine"
                    .into(),
            );
        }
        let name = instance["name"]
            .as_str()
            .ok_or("missing Windows workspace name")?;
        workspace::validate_name(name)?;
        names.push(name.to_owned());
    }
    Ok(names)
}

// Called with the workspace operation lock. Incus shuts down the guest cleanly.
pub(crate) fn set_state(name: &str, start: bool) -> Result<(), String> {
    workspace::validate_name(name)?;
    if start {
        crate::panic::allow_operations()?;
    }
    stop_requested(name, !start)?;
    // Windows may install its own updates before it shuts down.
    let (action, seconds) = if start { ("start", 60) } else { ("stop", 300) };
    api(
        "PUT",
        &format!("/instances/{name}/state"),
        Some(&json!({"action":action,"timeout":seconds,"force":false,"stateful":false})),
        false,
    )?;
    Ok(())
}

/// Cuts the power of a Windows that does not hear a request to shut down. For its owner only.
fn power_off(name: &str) -> Result<(), String> {
    stop_requested(name, true)?;
    api(
        "PUT",
        &format!("/instances/{name}/state"),
        Some(&json!({"action":"stop","timeout":0,"force":true,"stateful":false})),
        false,
    )?;
    Ok(())
}

fn stop_request_path(name: &str) -> Result<std::path::PathBuf, String> {
    workspace::validate_name(name)?;
    Ok(workspace::runtime_directory()?.join(format!("windows-stop-{name}")))
}

fn stop_requested(name: &str, requested: bool) -> Result<(), String> {
    let path = stop_request_path(name)?;
    if requested {
        std::fs::write(path, b"").map_err(|error| error.to_string())
    } else {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

pub(crate) fn guest_restart_check(name: &str) -> Result<(), String> {
    crate::panic::allow_operations()?;
    if stop_request_path(name)?
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        return Err("Windows workspace stop requested".into());
    }
    Ok(())
}

#[test]
fn windows_start_refuses_host_mounts_and_network_devices() {
    let name = "win11-pilot";
    let mut instance = json!({
        "name":name,"architecture":"x86_64","type":"virtual-machine","ephemeral":false,
        "config":{"user.vegetableos.windows-pilot":"true"},
        "expanded_config":{"image.os":"Windows","security.secureboot":"true","security.guestapi":"false","limits.cpu":"2","limits.memory":"6GiB"},
        "expanded_devices":devices(name,"72GiB")
    });
    validate(&instance, name, None).unwrap();
    for device in [
        json!({"type":"disk","source":"/","path":"C:\\"}),
        json!({"type":"nic","nictype":"bridged","parent":"vegbr-ws"}),
    ] {
        instance["expanded_devices"]["extra"] = device;
        assert!(validate(&instance, name, None).is_err());
    }
    instance["expanded_devices"] = network_devices(name, "72GiB", "10.231.91.5");
    assert!(validate(&instance, name, None).is_err());
    assert!(validate(&instance, name, Some("10.231.91.6")).is_err());
    validate(&instance, name, Some("10.231.91.5")).unwrap();
    instance["expanded_devices"]["eth0"]["security.ipv4_filtering"] = json!("false");
    assert!(validate(&instance, name, Some("10.231.91.5")).is_err());
}

#[test]
fn running_pilot_with_drift_can_be_stopped() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("var/lib/incus/storage-pools/workspaces")).unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let instance = json!({
        "name":"win11-pilot","type":"virtual-machine","status_code":103,
        "config":{"user.vegetableos.windows-pilot":"true"},"expanded_config":{"image.os":"Windows"},
        "expanded_devices":{"unexpected":{"type":"nic"}}
    });
    let hangs = std::rc::Rc::new(std::cell::Cell::new(false));
    let hung = hangs.clone();
    crate::incus::TEST_API.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |method, path| match (method, path) {
            ("GET", "/instances?recursion=1") => Ok(Some(json!([instance]))),
            ("GET", "/instances/win11-pilot") => Ok(Some(instance.clone())),
            ("PUT", "/instances/win11-pilot/state") if hung.get() => {
                Err("context deadline exceeded".into())
            }
            ("PUT", "/instances/win11-pilot/state") => Ok(Some(json!({}))),
            _ => panic!("unexpected Incus request: {method} {path}"),
        }));
    });
    assert_eq!(running().unwrap(), ["win11-pilot"]);
    assert_eq!(
        lifecycle("start", "win11-pilot").unwrap()["status"],
        "isolation_changed"
    );
    assert_eq!(lifecycle("stop", "win11-pilot").unwrap()["status"], "ok");
    assert_eq!(
        guest_restart_check("win11-pilot").unwrap_err(),
        "Windows workspace stop requested"
    );
    assert!(guest_restart_check("other-workspace").is_ok());
    stop_requested("win11-pilot", false).unwrap();
    assert!(guest_restart_check("win11-pilot").is_ok());
    // A cut-off Windows stays off as well, and one that did not shut down says so.
    assert_eq!(
        lifecycle("power-off", "win11-pilot").unwrap()["status"],
        "ok"
    );
    let cut = json!({"action":"stop","timeout":0,"force":true,"stateful":false});
    assert_eq!(crate::incus::TEST_BODY.take(), Some(cut));
    assert!(guest_restart_check("win11-pilot").is_err());
    hangs.set(true);
    assert_eq!(
        lifecycle("stop", "win11-pilot").unwrap()["status"],
        "still_running"
    );
    assert!(guest_restart_check("win11-pilot").is_ok());
    assert_eq!(
        lifecycle("power-off", "win11-pilot").unwrap()["status"],
        "refused"
    );
    crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
