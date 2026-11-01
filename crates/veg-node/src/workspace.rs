//! Root-only project VM lifecycle. No guest execution or network API.

use std::{
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub(crate) fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 40
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name.as_bytes()[name.len() - 1].is_ascii_alphanumeric()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("project must be 1–40 lowercase ASCII letters/digits/hyphens, starting with a letter and ending alphanumeric".into());
    }
    Ok(())
}

pub fn command(program: &str, args: &[&str], input: Option<&str>) -> Result<String, String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut child = Command::new("/usr/bin/timeout")
        .args(["--signal=KILL", "30", program])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(input) = input {
        child
            .stdin
            .take()
            .ok_or("missing command stdin")?
            .write_all(input.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(format!(
            "{program} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

use serde_json::{Value, json};
const TEMPLATE: &str = "ubuntu-26.04-3.0.0";
fn tap_name(project: &str) -> String {
    // IFNAMSIZ is 16 including NUL. Incus refuses a name already in use; a
    // truncated-digest collision fails creation rather than sharing a port.
    format!(
        "ws-{}",
        &veg_common::identity::digest_hex(project.as_bytes())[..12]
    )
}
fn devices(project: &str) -> Value {
    json!({
        "root": {"type":"disk", "path":"/", "pool":"workspaces", "size":"12GiB"},
        "workspace": {"type":"disk", "pool":"workspaces", "source":format!("ws-{project}"), "io.bus":"virtio-blk"},
        "eth0": {"type":"nic", "network":"vegbr-ws", "name":"eth0", "host_name":tap_name(project), "security.mac_filtering":"true", "security.ipv4_filtering":"true", "security.ipv6_filtering":"true", "security.port_isolation":"true", "ipv4.address":"none", "ipv6.address":"none"}
    })
}
fn config(project: &str) -> Value {
    json!({"user.vegetableos.project":project, "user.vegetableos.template":TEMPLATE,
        "security.secureboot":"false", "security.guestapi":"false", "boot.autostart":"false", "limits.cpu":"2", "limits.memory":"2GiB"})
}
pub(crate) fn desired(project: &str) -> Value {
    json!({"name":format!("ws-{project}"), "type":"virtual-machine", "profiles":[],
        "expanded_devices":devices(project), "expanded_config":config(project)})
}
pub(crate) fn validate_instance(instance: &Value, project: &str) -> Result<(), String> {
    let expected = desired(project);
    for key in ["name", "type", "profiles", "expanded_devices"] {
        if instance[key] != expected[key] {
            return Err(format!(
                "workspace isolation config mismatch: {key}; refusing"
            ));
        }
    }
    let config = instance["expanded_config"]
        .as_object()
        .ok_or("missing expanded config")?;
    for (key, value) in expected["expanded_config"]
        .as_object()
        .ok_or("expected config")?
    {
        if config.get(key) != Some(value) {
            return Err(format!("workspace config mismatch: {key}"));
        }
    }
    // Incus alone supplies volatile platform state and image provenance. No raw
    // QEMU, cloud-init, security overrides or inherited profile settings allowed.
    if config.keys().any(|key| {
        !expected["expanded_config"]
            .as_object()
            .is_some_and(|c| c.contains_key(key))
            && !key.starts_with("volatile.")
            && !key.starts_with("image.")
    }) {
        return Err("unexpected workspace config key; refusing".into());
    }
    Ok(())
}

pub(crate) fn instance_path(project: &str) -> String {
    format!("/instances/ws-{project}")
}
pub(crate) fn volume_path(project: &str) -> String {
    format!("/storage-pools/workspaces/volumes/custom/ws-{project}")
}
fn volume_config(project: &str) -> Value {
    json!({"size":"4GiB", "user.vegetableos.project":project})
}
pub(crate) fn validate_volume(volume: &Value, project: &str) -> Result<(), String> {
    if volume["name"] != format!("ws-{project}")
        || volume["type"] != "custom"
        || volume["content_type"] != "block"
        || !volume["config"].as_object().is_some_and(|config| {
            let expected = volume_config(project);
            expected.as_object().is_some_and(|expected| {
                expected.iter().all(|(k, v)| config.get(k) == Some(v))
                    && config
                        .keys()
                        .all(|k| expected.contains_key(k) || k.starts_with("volatile."))
            })
        })
    {
        return Err("workspace block volume identity/config mismatch; refusing".into());
    }
    Ok(())
}
fn get_instance(project: &str) -> Result<Option<Value>, String> {
    crate::incus::api("GET", &instance_path(project), None, true)
}
fn get_volume(project: &str) -> Result<Option<Value>, String> {
    crate::incus::api("GET", &volume_path(project), None, true)
}
pub(crate) fn checked_instance(project: &str) -> Result<Value, String> {
    let instance = get_instance(project)?.ok_or("workspace does not exist; create it first")?;
    validate_instance(&instance, project)?;
    validate_volume(
        &get_volume(project)?.ok_or("workspace block volume is missing")?,
        project,
    )?;
    if matches!(instance["status_code"].as_u64(), Some(103 | 110)) {
        let master = fs::read_link(format!("/sys/class/net/{}/master", tap_name(project)))
            .map_err(|e| format!("workspace tap identity: {e}"))?;
        if master.file_name().is_none_or(|n| n != "vegbr-ws") {
            return Err("workspace tap is not on vegbr-ws; refusing".into());
        }
    }
    Ok(instance)
}
pub(crate) fn state(project: &str, action: &str) -> Result<(), String> {
    crate::incus::api(
        "PUT",
        &format!("{}/state", instance_path(project)),
        Some(&json!({"action":action,"timeout":120,"force":false,"stateful":false})),
        false,
    )?;
    Ok(())
}
fn create(project: &str) -> Result<(), String> {
    if get_instance(project)?.is_some() {
        checked_instance(project)?;
        println!("WORKSPACE-UNCHANGED: {project} already exists");
        return Ok(());
    }
    if get_volume(project)?.is_some() {
        return Err(
            "workspace volume already exists without VM; inspect partial creation before retry"
                .into(),
        );
    }
    // Resolve a local immutable image fingerprint before allocating anything.
    // An alias is never followed remotely and no Incus remote is consulted.
    let alias = crate::incus::api("GET", &format!("/images/aliases/{TEMPLATE}"), None, false)?
        .ok_or("versioned template is not imported")?;
    let fingerprint = alias["target"]
        .as_str()
        .ok_or("template alias has no fingerprint")?;
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid local template fingerprint".into());
    }
    let image = crate::incus::api("GET", &format!("/images/{fingerprint}"), None, false)?
        .ok_or("template image missing")?;
    if image["type"] != "virtual-machine"
        || image["properties"]["version"] != "3.0.0"
        || image["properties"]["os"] != "Ubuntu"
    {
        return Err("versioned template identity mismatch".into());
    }
    crate::incus::api(
        "POST",
        "/storage-pools/workspaces/volumes/custom",
        Some(
            &json!({"name":format!("ws-{project}"),"type":"custom","content_type":"block","config":volume_config(project)}),
        ),
        false,
    )?;
    // On interruption, retain partial state rather than deleting an object we
    // cannot prove we created. A rerun reports it for explicit operator cleanup.
    crate::incus::api(
        "POST",
        "/instances",
        Some(
            &json!({"name":format!("ws-{project}"),"type":"virtual-machine","profiles":[],"config":config(project),"devices":devices(project),"source":{"type":"image","fingerprint":fingerprint}}),
        ),
        false,
    )?;
    checked_instance(project)?;
    println!("WORKSPACE-CREATED: {project} (stopped; /workspace is guest-local btrfs)");
    Ok(())
}
pub(crate) fn lifecycle(action: &str, project: &str) -> Result<(), String> {
    if action == "start" {
        crate::snapshot::allow_start(project)?;
    }
    if matches!(action, "create" | "start") {
        crate::pool::run(&["admit".into()])?;
        crate::vsock::check()?;
        crate::net::ensure()?;
    }
    match action {
        "create" => create(project),
        "start" => {
            let instance = checked_instance(project)?;
            crate::net::check()?;
            crate::vsock::check()?;
            match instance["status_code"].as_u64() {
                Some(103) => println!("WORKSPACE-UNCHANGED: {project} already running"),
                Some(102) => {
                    state(project, "start")?;
                    println!("WORKSPACE-STARTED: {project}");
                }
                _ => return Err("workspace is neither stopped nor running; inspect it".into()),
            }
            Ok(())
        }
        "stop" => {
            let instance = checked_instance(project)?;
            match instance["status_code"].as_u64() {
                Some(102) => println!("WORKSPACE-UNCHANGED: {project} already stopped"),
                Some(103) => {
                    state(project, "stop")?;
                    println!("WORKSPACE-STOPPED: {project}");
                }
                _ => return Err("workspace is neither stopped nor running; inspect it".into()),
            }
            Ok(())
        }
        "delete" => {
            if get_instance(project)?.is_some() {
                let instance = checked_instance(project)?;
                if instance["status_code"] != 102 {
                    return Err("stop workspace before deleting it".into());
                }
                crate::snapshot::delete_all(project)?;
                // Only our dedicated VM and its owned custom volume; Incus
                // removes the VM root/config volumes. Never force or cascade.
                crate::incus::api("DELETE", &instance_path(project), None, false)?;
            }
            if let Some(volume) = get_volume(project)? {
                validate_volume(&volume, project)?;
                if volume["used_by"].as_array().is_none_or(|v| !v.is_empty()) {
                    return Err("workspace volume is still in use; refusing deletion".into());
                }
                crate::incus::api("DELETE", &volume_path(project), None, false)?;
                crate::snapshot::forget(project)?;
                println!("WORKSPACE-DELETED: {project}");
            } else {
                crate::snapshot::forget(project)?;
                println!("WORKSPACE-UNCHANGED: {project} already absent");
            }
            Ok(())
        }
        "verify" => {
            checked_instance(project)?;
            crate::net::check()?;
            crate::vsock::check()?;
            println!("WORKSPACE-ISOLATION PASS: {project}");
            Ok(())
        }
        _ => Err("unknown workspace action".into()),
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("workspace requires effective uid 0 on the node".into());
    }
    if !crate::snapshot::accepts(args)
        && !matches!(args, [action,_] if matches!(action.as_str(), "create"|"start"|"stop"|"delete"|"verify"))
    {
        return Err("usage: veg-node workspace create|start|stop|delete|verify|snapshot|snapshots <project>; snapshot <project> [--stop]; restore <project> <snapshot>; snapshot-tick".into());
    }
    if args.len() > 1 {
        validate_name(&args[1])?;
    }
    let dir = Path::new("/run/vegetableos");
    crate::init::safe_path(dir)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("workspace.lock");
    crate::init::safe_path(&path)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|e| format!("workspace operation already running: {e}"))?;
    if crate::snapshot::accepts(args) {
        crate::snapshot::run(args)
    } else {
        lifecycle(&args[0], &args[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tap_names_fit_linux_and_the_fence_namespace() {
        for project in ["a", "demo", &"x".repeat(40)] {
            assert_eq!(tap_name(project).len(), 15);
            assert!(tap_name(project).starts_with("ws-"));
            assert_eq!(tap_name(project), tap_name(project));
        }
        assert_ne!(tap_name("alpha"), tap_name("beta"));
    }
    #[test]
    fn expanded_devices_reject_host_paths_and_every_extra_device() {
        let good = desired("demo");
        assert!(validate_instance(&good, "demo").is_ok());
        for (key, value) in [
            (
                "root",
                serde_json::json!({"type":"disk", "path":"/", "pool":"workspaces", "source":"/host"}),
            ),
            (
                "workspace",
                serde_json::json!({"type":"disk", "pool":"workspaces", "source":"/run/incus/unix.socket"}),
            ),
            (
                "eth0",
                serde_json::json!({"type":"nic", "network":"incusbr0"}),
            ),
        ] {
            let mut bad = good.clone();
            bad["expanded_devices"][key] = value;
            assert!(validate_instance(&bad, "demo").is_err());
        }
        for kind in [
            "disk",
            "proxy",
            "unix-char",
            "unix-block",
            "usb",
            "gpu",
            "pci",
            "nic",
        ] {
            let mut bad = good.clone();
            bad["expanded_devices"]["extra"] = serde_json::json!({"type":kind});
            assert!(validate_instance(&bad, "demo").is_err(), "{kind}");
        }
        for key in [
            "raw.qemu",
            "raw.qemu.conf",
            "security.privileged",
            "security.nesting",
            "user.user-data",
            "cloud-init.user-data",
        ] {
            let mut bad = good.clone();
            bad["expanded_config"][key] = "true".into();
            assert!(validate_instance(&bad, "demo").is_err(), "{key}");
        }
        for value in [json!("true"), Value::Null] {
            let mut bad = good.clone();
            bad["expanded_config"]["security.guestapi"] = value;
            assert!(validate_instance(&bad, "demo").is_err());
        }
        let mut bad = good;
        bad["type"] = "container".into();
        assert!(validate_instance(&bad, "demo").is_err());
    }
    #[test]
    fn volume_allows_only_expected_config_and_incus_volatile_state() {
        let mut volume = json!({"name":"ws-demo","type":"custom","content_type":"block",
            "config":volume_config("demo")});
        assert!(validate_volume(&volume, "demo").is_ok());
        volume["config"]["volatile.uuid"] = "incus-generated".into();
        assert!(validate_volume(&volume, "demo").is_ok());
        volume["config"]["security.unexpected"] = "true".into();
        assert!(validate_volume(&volume, "demo").is_err());
        volume["config"]
            .as_object_mut()
            .unwrap()
            .remove("security.unexpected");
        volume["config"]["size"] = "8GiB".into();
        assert!(validate_volume(&volume, "demo").is_err());
    }
    #[test]
    fn names_cannot_escape_the_project_namespace() {
        for name in ["a", "my-project", "project42"] {
            assert!(validate_name(name).is_ok());
        }
        for name in [
            "",
            "../x",
            "a/b",
            "-x",
            "x-",
            "A",
            "a_b",
            "a.b",
            "a\n",
            "x;id",
            "user.foo=x",
            &"a".repeat(41),
        ] {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
    }
}
