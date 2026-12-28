//! Root-only project VM lifecycle and fixed guest network provisioning.

use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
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

/// As Incus calls it: an Ubuntu workspace has `ws-` before its name.
pub(crate) fn validate_instance_name(name: &str) -> Result<(), String> {
    validate_name(name.strip_prefix("ws-").unwrap_or(name))
}

pub(crate) fn runtime_directory() -> Result<std::path::PathBuf, String> {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return Ok(root);
    }
    let dir = Path::new("/run/vegetableos");
    crate::init::safe_path(dir)?;
    match fs::DirBuilder::new().mode(0o755).create(dir) {
        Ok(()) => fs::set_permissions(dir, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.to_string()),
    }
    let metadata = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o777 != 0o755 {
        return Err("insecure /run/vegetableos lock directory".into());
    }
    Ok(dir.into())
}

/// Sandboxed root services cannot write `/root/.config` (`ProtectHome`), and the Incus
/// client would otherwise try to create it. The image ships this read-only config.
pub(crate) const INCUS_CONF: (&str, &str) = ("INCUS_CONF", "/usr/share/vegetableos/incus-client");
pub(crate) fn incus_environment(command: &mut std::process::Command) -> &mut std::process::Command {
    command.env(INCUS_CONF.0, INCUS_CONF.1)
}
pub(crate) fn stop_bounded(
    workspace: &str,
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<(), String> {
    stop_bounded_instance(&format!("ws-{workspace}"), run)
}
pub(crate) fn stop_bounded_instance(
    instance: &str,
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<(), String> {
    if run("/usr/bin/incus", &["stop", instance, "--timeout=10"], None).is_err() {
        run("/usr/bin/incus", &["stop", instance, "--force"], None)?;
    }
    Ok(())
}

pub fn command(program: &str, args: &[&str], input: Option<&str>) -> Result<String, String> {
    command_inner(program, args, input, false)
}

// Use only when exit status is authoritative and successful stderr warnings are harmless.
// Keep command() for parsed probes or commands whose diagnostics must fail closed.
pub(crate) fn command_status(
    program: &str,
    args: &[&str],
    input: Option<&str>,
) -> Result<String, String> {
    command_inner(program, args, input, true)
}

fn command_inner(
    program: &str,
    args: &[&str],
    input: Option<&str>,
    allow_stderr: bool,
) -> Result<String, String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("workspace-command", json!([program, args])) {
        let v = result?;
        return command_output(
            program,
            v["success"] == true,
            v["stdout"].as_str().unwrap_or_default().as_bytes(),
            v["stderr"].as_str().unwrap_or_default().as_bytes(),
            allow_stderr,
        );
    }
    let mut command = Command::new("/usr/bin/timeout");
    let mut child = incus_environment(&mut command)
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
    if !output.status.success() {
        // Keep the real exit status in diagnostics (no secrets: stderr only).
        return Err(format!(
            "{program} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    command_output(
        program,
        output.status.success(),
        &output.stdout,
        &output.stderr,
        allow_stderr,
    )
}
pub(crate) fn command_output(
    program: &str,
    success: bool,
    stdout: &[u8],
    stderr: &[u8],
    allow_stderr: bool,
) -> Result<String, String> {
    if !success || (!allow_stderr && !stderr.is_empty()) {
        return Err(format!(
            "{program} failed (success={success}): {}",
            String::from_utf8_lossy(stderr)
        ));
    }
    String::from_utf8(stdout.to_vec()).map_err(|e| e.to_string())
}

use serde_json::{Value, json};
pub(crate) const TEMPLATE: &str = veg_common::template_store::ALIAS;
fn tap_name(project: &str) -> String {
    // IFNAMSIZ is 16 including NUL. Incus refuses a name already in use; a
    // truncated-digest collision fails creation rather than sharing a port.
    format!(
        "ws-{}",
        &veg_common::identity::digest_hex(project.as_bytes())[..12]
    )
}
pub(crate) fn network_device(identity: &str, address: &str) -> Value {
    json!({"type":"nic", "network":"vegbr-ws", "name":"eth0", "host_name":tap_name(identity), "security.mac_filtering":"true", "security.ipv4_filtering":"true", "security.ipv6_filtering":"true", "security.port_isolation":"true", "ipv4.address":address, "ipv6.address":"none"})
}
fn devices(project: &str, address: &str) -> Value {
    json!({
        "root": {"type":"disk", "path":"/", "pool":"workspaces", "size":"15GiB"},
        "workspace": {"type":"disk", "pool":"workspaces", "source":format!("ws-{project}"), "io.bus":"virtio-blk"},
        "eth0": network_device(project, address)
    })
}
fn config(project: &str) -> Value {
    json!({"user.vegetableos.project":project, "user.vegetableos.template":TEMPLATE,
        "security.secureboot":"false", "security.guestapi":"false", "boot.autostart":"false", "limits.cpu":"2", "limits.memory":"2GiB"})
}
/// Explicitly release the lock before closing the descriptor. A concurrent fork
/// can retain the open file description until exec, so close alone is not enough.
#[derive(Debug)]
pub(crate) struct OperationLock(fs::File);

impl Drop for OperationLock {
    fn drop(&mut self) {
        // Closing remains a fallback if the kernel rejects the explicit unlock.
        let _ = self.0.unlock();
    }
}

/// Shared by lifecycle, capture, restore, panic and thaw. Never acquire authz first.
pub(crate) fn operation_lock() -> Result<OperationLock, String> {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return lock_file(&root.join("workspace.lock"));
    }
    let dir = runtime_directory()?;
    let path = dir.join("workspace.lock");
    crate::init::safe_path(&path)?;
    lock_file(&path)
}

/// Wait briefly for the lifecycle lock. Short node operations (a start, the
/// assistant renewal, a skills sync) hold it for seconds; a caller that would
/// otherwise see a spurious "already running" refusal may wait this long.
pub(crate) fn operation_lock_within(limit: std::time::Duration) -> Result<OperationLock, String> {
    let deadline = std::time::Instant::now() + limit;
    loop {
        match operation_lock() {
            Ok(lock) => return Ok(lock),
            Err(error) if error == BUSY && std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Jobs in the background hold the lock for seconds; an owner's click must not fail on them.
pub(crate) fn owner_lock() -> Result<OperationLock, String> {
    operation_lock_within(std::time::Duration::from_secs(if cfg!(test) {
        0
    } else {
        20
    }))
}

/// Timer callers invoke this once per cycle, so contention emits one journal
/// line at most. Only contention is a successful skip; filesystem errors fail.
pub(crate) fn periodic_lock(job: &str) -> Result<Option<OperationLock>, String> {
    match operation_lock() {
        Ok(lock) => Ok(Some(lock)),
        Err(error) if error == BUSY => {
            eprintln!("veg-node: {job}: skipping this cycle: {BUSY}");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The one refusal that means "another operation holds the lock".
pub(crate) const BUSY: &str = "workspace operation already running: locked";

pub(crate) fn lock_file(path: &Path) -> Result<OperationLock, String> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    match lock.try_lock() {
        Ok(()) => Ok(OperationLock(lock)),
        Err(fs::TryLockError::WouldBlock) => Err(BUSY.into()),
        Err(fs::TryLockError::Error(e)) => Err(format!("workspace lock failed: {e}")),
    }
}

#[cfg(test)]
pub(crate) fn desired(project: &str) -> Value {
    desired_at(project, &veg_common::egress::workspace_address(project))
}
fn desired_at(project: &str, address: &str) -> Value {
    json!({"name":format!("ws-{project}"), "type":"virtual-machine", "profiles":[],
        "expanded_devices":devices(project, address), "expanded_config":config(project)})
}
pub(crate) fn validate_instance(instance: &Value, project: &str) -> Result<(), String> {
    let mut expected = desired_at(project, &network_address(project)?);
    apply_profile(
        project,
        &mut expected,
        "expanded_config",
        "expanded_devices",
    )?;
    if root_size_gib(&instance["expanded_devices"]["root"]["size"])
        .and_then(|source| {
            root_size_gib(&expected["expanded_devices"]["root"]["size"])
                .map(|target| (source, target))
        })
        .is_ok_and(|(source, target)| source < target)
    {
        let mut grown = instance.clone();
        grown["expanded_devices"]["root"]["size"] =
            expected["expanded_devices"]["root"]["size"].clone();
        if grown["expanded_devices"] == expected["expanded_devices"] {
            validate_instance(&grown, project)?;
            return Err(format!(
                "workspace root disk needs growth; stop it with veg-node workspace stop {project}, then run veg-node workspace upgrade {project} explicitly"
            ));
        }
    }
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
            if key == "user.vegetableos.template" {
                return Err(format!(
                    "workspace template differs from {TEMPLATE}; run veg-node workspace upgrade {project} explicitly"
                ));
            }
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
pub(crate) const DEFAULT_SIZE_GIB: u64 = 64;
pub(crate) fn size_gib(text: &str) -> Result<u64, String> {
    let size = text
        .strip_suffix("GiB")
        .and_then(|n| n.parse::<u64>().ok())
        .filter(|n| (1..=1024).contains(n) && format!("{n}GiB") == text)
        .ok_or("workspace size must be a whole 1–1024 GiB, written as e.g. 8GiB")?;
    Ok(size)
}
#[cfg(test)]
pub(crate) fn volume_config(project: &str) -> Value {
    volume_config_size(project, DEFAULT_SIZE_GIB)
}
fn volume_config_size(project: &str, size: u64) -> Value {
    json!({"size":format!("{size}GiB"), "user.vegetableos.project":project})
}
pub(crate) fn validate_volume(volume: &Value, project: &str) -> Result<(), String> {
    let whole = crate::changes_vm::whole_machine(project)?;
    if volume["name"] != format!("ws-{project}")
        || volume["type"] != "custom"
        || volume["content_type"] != "block"
        || !volume["config"].as_object().is_some_and(|config| {
            let Some(size) = config.get("size").and_then(Value::as_str).and_then(|s| {
                if let Some(whole) = &whole {
                    (s == format!("{}GiB", whole.size_gib)).then_some(whole.size_gib)
                } else {
                    size_gib(s).ok()
                }
            }) else {
                return false;
            };
            let expected = volume_config_size(project, size);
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
pub(crate) fn get_instance(project: &str) -> Result<Option<Value>, String> {
    crate::incus::api("GET", &instance_path(project), None, true)
}
pub(crate) fn get_volume(project: &str) -> Result<Option<Value>, String> {
    crate::incus::api("GET", &volume_path(project), None, true)
}
pub(crate) fn checked_instance(project: &str) -> Result<Value, String> {
    checked_instance_version(project, false)
}
// Template maintenance and deletion may accept an older canonical version. Keep all
// isolation, disk and live tap checks, and return the original image identity.
pub(crate) fn checked_refresh_instance(project: &str) -> Result<Value, String> {
    checked_instance_version(project, true)
}
fn checked_instance_version(project: &str, allow_upgrade: bool) -> Result<Value, String> {
    let instance = get_instance(project)?.ok_or("workspace does not exist; create it first")?;
    if allow_upgrade {
        upgraded_instance(&instance, project)?;
    } else {
        validate_instance(&instance, project)?;
    }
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
    if matches!(action, "start" | "unfreeze") {
        crate::panic::allow_operations()?;
    }
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(action, json!(project)) {
        return result.map(|_| ());
    }
    change_state(project, action, 120, false)
}
fn change_state(project: &str, action: &str, timeout: u8, force: bool) -> Result<(), String> {
    crate::incus::api(
        "PUT",
        &format!("{}/state", instance_path(project)),
        Some(&json!({"action":action,"timeout":timeout,"force":force,"stateful":false})),
        false,
    )?;
    Ok(())
}
/// Only for a workspace that never became ready: it may not hear a request to shut down, and
/// left alone it would run half prepared. Never cut the power of a workspace that is at work,
/// unless the owner presses Frost, which cannot wait.
fn stop_unready(project: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("stop-unready", json!(project)) {
        return result.map(|_| ());
    }
    if crate::panic::allow_narrowing().is_ok() {
        if change_state(project, "stop", 30, false).is_ok() {
            return Ok(());
        }
        if guest_answers(project, &["/usr/bin/mountpoint", "-q", "/workspace"]) {
            return state(project, "stop");
        }
    }
    change_state(project, "stop", 0, true)
}
pub(crate) fn network_address(project: &str) -> Result<String, String> {
    network_address_with(
        project,
        Path::new("/var/lib/vegetableos-egress"),
        &windows_allocations()?,
    )
}
#[cfg(test)]
fn network_address_in(project: &str, directory: &Path) -> Result<String, String> {
    network_address_with(project, directory, &[])
}
fn network_address_with(
    project: &str,
    directory: &Path,
    windows: &[(String, String)],
) -> Result<String, String> {
    for probe in 0..254 * 254 {
        let address = veg_common::egress::address_candidate(project, probe);
        let path = directory.join(format!("{address}.json"));
        match fs::read_to_string(path) {
            Ok(text) => {
                let identity: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                if identity["workspace"] == project {
                    if windows.iter().any(|(_, reserved)| reserved == &address) {
                        return Err("workspace IPv4 reservation conflicts with Windows".into());
                    }
                    return Ok(address);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !windows.iter().any(|(_, reserved)| reserved == &address) {
                    return Ok(address);
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("workspace IPv4 pool exhausted".into())
}

#[test]
fn ubuntu_probes_past_an_address_reserved_for_windows() {
    let dir = tempfile::tempdir().unwrap();
    let first = veg_common::egress::address_candidate("demo", 0);
    let next = veg_common::egress::address_candidate("demo", 1);
    let windows = [("demo".to_owned(), first)];
    assert_eq!(
        network_address_with("demo", dir.path(), &windows).unwrap(),
        next
    );
}

fn windows_allocation_directory() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join("windows-addresses");
    }
    "/var/lib/vegetableos/windows-addresses".into()
}
pub(crate) fn windows_allocations() -> Result<Vec<(String, String)>, String> {
    allocations_in(&windows_allocation_directory())
}

/// Called under the workspace operation lock. Keep Windows addresses reserved
/// even while stopped, independently of similarly named Ubuntu workspaces.
pub(crate) fn reserve_windows_address(name: &str) -> Result<String, String> {
    validate_name(name)?;
    let windows = windows_allocations()?;
    let ubuntu = allocations()?;
    if let Some((_, address)) = windows.iter().find(|(workspace, _)| workspace == name) {
        if ubuntu.iter().any(|(_, reserved)| reserved == address) {
            return Err("Windows IPv4 reservation conflicts with Ubuntu".into());
        }
        return Ok(address.to_owned());
    }
    let identity = format!("windows:{name}");
    let address = (0..254 * 254)
        .map(|probe| veg_common::egress::address_candidate(&identity, probe))
        .find(|candidate| {
            ubuntu
                .iter()
                .chain(&windows)
                .all(|(_, reserved)| reserved != candidate)
        })
        .ok_or("workspace IPv4 pool exhausted")?;
    let dir = windows_allocation_directory();
    crate::init::safe_path(&dir)?;
    fs::DirBuilder::new()
        .mode(0o755)
        .create(&dir)
        .or_else(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Ok(())
            } else {
                Err(e)
            }
        })
        .map_err(|e| e.to_string())?;
    crate::init::write_changed(
        &dir.join(format!("{address}.json")),
        &json!({"workspace":name}).to_string(),
        0o644,
        false,
    )?;
    Ok(address)
}

/// Read actual reservations, including collision probes. Never recompute an SSH target.
pub(crate) fn allocations() -> Result<Vec<(String, String)>, String> {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return allocations_in(&root.join("allocations"));
    }
    allocations_in(Path::new("/var/lib/vegetableos-egress"))
}
fn allocations_in(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let mut result = Vec::new();
    if dir.exists() {
        let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err("insecure workspace identity directory".into());
        }
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(result),
        Err(e) => return Err(e.to_string()),
    };
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.mode() & 0o022 != 0 || meta.uid() != 0 {
            return Err("insecure workspace reservation".into());
        }
        let address = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid reservation")?;
        if path.extension().is_none_or(|s| s != "json")
            || !veg_common::egress::valid_workspace_address(address)
        {
            return Err("invalid reservation address".into());
        }
        let value: Value =
            serde_json::from_str(&fs::read_to_string(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let name = value["workspace"].as_str().ok_or("missing workspace")?;
        validate_name(name)?;
        if result.iter().any(|(n, _)| n == name) {
            return Err("duplicate workspace reservation".into());
        }
        result.push((name.to_owned(), address.to_owned()));
    }
    result.sort();
    Ok(result)
}

/// The egress-policy template the proxy enforces for this workspace: its
/// reservation keeps the original version across template upgrades.
pub(crate) fn reserved_template(project: &str) -> Result<Option<String>, String> {
    validate_name(project)?;
    let dir = Path::new("/var/lib/vegetableos-egress");
    #[cfg(test)]
    let dir = &crate::panic::test_root().map_or(dir.to_path_buf(), |r| r.join("egress"));
    let path = dir.join(format!(
        "{}.json",
        network_address_with(project, dir, &windows_allocations()?)?
    ));
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !reservation_matches(&text, project, true)? {
        return Err("workspace IPv4 reservation changed; refusing".into());
    }
    let identity: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(identity["template"].as_str().map(str::to_owned))
}

fn register_network(project: &str, allow_old: bool) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("register_network", json!(project)) {
        return result.map(|_| ());
    }
    let dir = Path::new("/var/lib/vegetableos-egress");
    match fs::DirBuilder::new().mode(0o755).create(dir) {
        Ok(()) => fs::set_permissions(dir, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.to_string()),
    }
    let metadata = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o777 != 0o755 {
        return Err("insecure public workspace identity directory".into());
    }
    let address = network_address(project)?;
    let path = dir.join(format!("{address}.json"));
    let value = json!({"workspace":project,"template":TEMPLATE}).to_string();
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&path)
    {
        Ok(mut f) => {
            use std::io::Write;
            f.set_permissions(fs::Permissions::from_mode(0o644))
                .map_err(|e| e.to_string())?;
            f.write_all(value.as_bytes())
                .and_then(|()| f.sync_all())
                .map_err(|e| e.to_string())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let saved = fs::read_to_string(path).map_err(|e| e.to_string())?;
            if allow_old {
                let identity: Value = serde_json::from_str(&saved).map_err(|e| e.to_string())?;
                let template = identity["template"]
                    .as_str()
                    .ok_or("missing reservation template")?;
                if template != TEMPLATE {
                    crate::snapshot::require_reserved_upgrade(project, template)?;
                }
            }
            if !reservation_matches(&saved, project, allow_old)? {
                return Err("workspace IPv4 reservation changed; refusing".into());
            }
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

// A reservation retains its original egress-policy version across workspace
// upgrades. Updating VM metadata must not silently select another allowlist.
fn reservation_matches(text: &str, project: &str, allow_old: bool) -> Result<bool, String> {
    let identity: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let template = identity["template"]
        .as_str()
        .ok_or("missing reservation template")?;
    if !template.starts_with("ubuntu-26.04-")
        || template.len() > 80
        || !template
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b))
    {
        return Err("invalid reservation template".into());
    }
    Ok((allow_old || template == TEMPLATE)
        && identity == json!({"workspace":project,"template":template}))
}

fn network_script(address: &str, internet: bool) -> String {
    let resolvers = if internet { "1.1.1.1, 9.9.9.9" } else { "" };
    // netplan apply can return before networkd assigns the static address.
    format!(
        "set -eu; mkdir -p /etc/netplan /etc/cloud/cloud.cfg.d; printf '%s\n' 'network:' '  config: disabled' > /etc/cloud/cloud.cfg.d/99-vegetableos-network.cfg; rm -f /etc/netplan/50-cloud-init.yaml; printf '%s\n' 'network:' '  version: 2' '  ethernets:' '    veg:' '      match:' '        name: \"e*\"' '      optional: true' '      dhcp4: false' '      dhcp6: false' '      accept-ra: false' '      link-local: []' '      addresses: [{address}/32]' '      nameservers:' '        addresses: [{resolvers}]' '      routes:' '        - to: default' '          via: 10.231.0.1' '          on-link: true' > /etc/netplan/99-vegetableos.yaml; chmod 600 /etc/netplan/99-vegetableos.yaml; netplan apply > /run/vegetableos-network.log 2>&1; ip -4 -o addr show | grep -Fq 'inet {address}/32 '"
    )
}

// T3 Connect, shell prompts and logs show the guest hostname; make it the workspace
// name instead of the image's "ubuntu". cloud-init must not reset it at boot.
fn hostname_script(project: &str) -> Result<String, String> {
    validate_name(project)?;
    Ok(format!(
        "mkdir -p /etc/cloud/cloud.cfg.d; printf '%s\\n' 'preserve_hostname: true' > /etc/cloud/cloud.cfg.d/99-vegetableos-hostname.cfg; printf '%s\\n' {project} > /etc/hostname; hostname {project}; sed -i '/^127\\.0\\.1\\.1[[:space:]]/d' /etc/hosts; printf '%s\\n' '127.0.1.1 {project}' >> /etc/hosts"
    ))
}

/// The template mounts /workspace beside the owner's own services, which then may not find their
/// files. This makes them wait. The guest reads it when it boots, so it works from the next start.
const DISK_FIRST: &str = "d=/etc/systemd/system/veg-workspace-volume.service.d; mkdir -p $d; printf '%s\\n' '[Unit]' DefaultDependencies=no After=systemd-remount-fs.service 'Before=local-fs.target shutdown.target' Conflicts=shutdown.target > $d/50-disk-first.conf";

/// For the guest: a workspace restarts after its kernel crashes.
const RESTART_AFTER_CRASH: &str =
    include_str!("../../../templates/ubuntu-26.04/restart-after-crash.sh");

fn configure_network(project: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("configure_network", json!(project)) {
        return result.map(|_| ());
    }
    // Incus agent over decision-44 vsock, no DHCP, DNS, cloud-init or new
    // guest listener. The root-owned netplan survives guest reboot.
    // Remove cloud-init's earlier matching definition and prevent its regeneration.
    let address = network_address(project)?;
    let policy = crate::workspace_network::read(project)?;
    let status = serde_json::to_string(&policy).map_err(|e| e.to_string())?;
    let script = format!(
        "set -eu; {}; {DISK_FIRST}; {}; {RESTART_AFTER_CRASH}\nmkdir -p /etc/vegetableos; printf '%s\\n' '{status}' > /etc/vegetableos/network-policy.json; chmod 644 /etc/vegetableos/network-policy.json",
        hostname_script(project)?,
        network_script(&address, policy.internet)
    );
    let name = format!("ws-{project}");
    let deadline = std::time::Instant::now() + GUEST_BOOT_LIMIT;
    loop {
        if command(
            "/usr/bin/incus",
            &["exec", &name, "--", "/bin/sh", "-ec", &script],
            None,
        )
        .is_ok()
        {
            return command_status(
                "/usr/bin/incus",
                &[
                    "exec",
                    &name,
                    "--",
                    "/usr/bin/python3",
                    "-I",
                    "-c",
                    include_str!("../../../templates/ubuntu-26.04/mise-environment.py"),
                ],
                None,
            )
            .map(|_| ());
        }
        if !keep_waiting(deadline)? {
            return Err(
                "guest hostname or static network provisioning failed; workspace remains fenced"
                    .into(),
            );
        }
    }
}
/// Frost must not wait for a workspace that boots: without the lock it stops every workspace
/// instead of freezing them.
fn keep_waiting(deadline: std::time::Instant) -> Result<bool, String> {
    crate::panic::allow_narrowing()?;
    std::thread::sleep(std::time::Duration::from_secs(1));
    Ok(std::time::Instant::now() < deadline)
}

pub(crate) fn template_fingerprint() -> Result<String, String> {
    // Until it is unpacked, the first workspace would take as long as the unpacking.
    if crate::template::unpacking()? {
        return Err("versioned template is not imported".into());
    }
    template_fingerprint_with(|path| crate::incus::api("GET", path, None, true))
}
fn template_fingerprint_with(
    mut get: impl FnMut(&str) -> Result<Option<Value>, String>,
) -> Result<String, String> {
    let alias =
        get(&format!("/images/aliases/{TEMPLATE}"))?.ok_or("versioned template is not imported")?;
    let fingerprint = alias["target"]
        .as_str()
        .ok_or("template alias has no fingerprint")?;
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid local template fingerprint".into());
    }
    let image = get(&format!("/images/{fingerprint}"))?.ok_or("template image missing")?;
    if image["type"] != "virtual-machine"
        || image["properties"]["version"] != TEMPLATE.trim_start_matches("ubuntu-26.04-")
        || image["properties"]["os"] != "Ubuntu"
    {
        return Err("versioned template identity mismatch".into());
    }
    Ok(fingerprint.to_owned())
}
pub(crate) fn require_recorded_size(project: &str, size: u64) -> Result<(), String> {
    if crate::changes_vm::whole_machine(project)?.is_some_and(|record| record.size_gib != size) {
        return Err("Whole-machine disk size differs from the approved creation record. Inspect partial creation before retrying.".into());
    }
    Ok(())
}
fn create(project: &str, size: u64) -> Result<(), String> {
    require_recorded_size(project, size)?;
    if get_instance(project)?.is_some() {
        checked_instance(project)?;
        let volume = get_volume(project)?.ok_or("missing workspace volume")?;
        if volume["config"]["size"] != format!("{size}GiB") {
            return Err("existing workspace size differs; create never resizes a volume".into());
        }
        crate::t3_access::sync()?;
        crate::net::ensure()?;
        println!("WORKSPACE-UNCHANGED: {project} already exists");
        return Ok(());
    }
    crate::start_work::check_exclusive(&crate::start_work::instances()?, false, Some(project))?;
    crate::snapshot::require_no_guest_image(project)?;
    if get_volume(project)?.is_some() {
        return Err(
            "workspace volume already exists without VM; inspect partial creation before retry"
                .into(),
        );
    }
    crate::pool::workspace_admit(size)?;
    register_network(project, false)?;
    // Resolve a local immutable image fingerprint before allocating anything.
    // An alias is never followed remotely and no Incus remote is consulted.
    let fingerprint = template_fingerprint()?;
    let new_profile = crate::changes_vm::workspace_profile(project)?.is_none()
        && crate::changes_vm::whole_machine(project)?.is_none();
    if new_profile {
        let (cpu, memory) = crate::start_work::capacity()?;
        crate::changes_vm::write_workspace_profile(project, 4.min(cpu), 8.min(memory))?;
    }
    let result = (|| {
        crate::incus::api(
            "POST",
            "/storage-pools/workspaces/volumes/custom",
            Some(
                &json!({"name":format!("ws-{project}"),"type":"custom","content_type":"block","config":volume_config_size(project, size)}),
            ),
            false,
        )?;
        // On interruption, retain partial state rather than deleting an object we
        // cannot prove we created. A rerun reports it for explicit operator cleanup.
        let mut spec = json!({"name":format!("ws-{project}"),"type":"virtual-machine","profiles":[],"config":config(project),"devices":devices(project, &network_address(project)?),"source":{"type":"image","fingerprint":fingerprint}});
        apply_profile(project, &mut spec, "config", "devices")?;
        crate::incus::api("POST", "/instances", Some(&spec), false)?;
        let instance = checked_instance(project)?;
        crate::snapshot::guest_image(project, &instance)?;
        crate::t3_access::sync()?;
        crate::net::ensure()?;
        println!("WORKSPACE-CREATED: {project} (stopped; /workspace is guest-local btrfs)");
        Ok(())
    })();
    if result.is_err() && new_profile && get_instance(project)?.is_none() {
        crate::changes_vm::remove_workspace_profile(project)?;
    }
    result
}
fn guest_answers(project: &str, args: &[&str]) -> bool {
    let name = format!("ws-{project}");
    let mut full = vec!["--signal=KILL", "10", "/usr/bin/incus", "exec", &name, "--"];
    full.extend_from_slice(args);
    command_status("/usr/bin/timeout", &full, None).is_ok()
}
/// An old hard disk can need minutes to boot a workspace. A start that gives up sooner stops
/// a machine that was about to be ready.
const GUEST_BOOT_LIMIT: std::time::Duration = std::time::Duration::from_mins(5);

/// Wait for the Incus agent and the workspace disk before any guest configuration.
/// Only workspace VMs use this path; runtime instances have no workspace disk.
pub(crate) fn wait_guest_ready(project: &str) -> Result<(), String> {
    validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("wait-guest-ready", json!(project)) {
        return result.map(|_| ());
    }
    let deadline = std::time::Instant::now() + GUEST_BOOT_LIMIT;
    // Provisioning scripts call systemctl, which needs the guest's system bus. Wait for
    // the bus only, not the whole boot: slow unrelated units must not refuse a start.
    for (args, missing) in [
        (
            ["/usr/bin/mountpoint", "-q", "/workspace"].as_slice(),
            "agent or disk",
        ),
        (
            ["/usr/bin/systemctl", "show-environment"].as_slice(),
            "system bus",
        ),
    ] {
        while !guest_answers(project, args) {
            if !keep_waiting(deadline)? {
                return Err(format!(
                    "workspace {missing} not ready after {} seconds",
                    GUEST_BOOT_LIMIT.as_secs()
                ));
            }
        }
    }
    Ok(())
}

fn finish_start(project: &str, ready: bool, result: Result<(), String>) -> Result<(), String> {
    if let Err(error) = result {
        let cleanup = crate::task_token::failed_start(project);
        let stopped = if ready {
            state(project, "stop")
        } else {
            stop_unready(project)
        };
        return Err(format!(
            "task start refused: {error}; token cleanup: {cleanup:?}; VM stop: {stopped:?}"
        ));
    }
    Ok(())
}

// Repeat starts refresh owner keys too. Provisioning failures deliberately use
// finish_start: revoke the delivered binding and stop even an already running VM.
fn provision_start(project: &str, running: bool) -> Result<(), String> {
    let mut replaced = false;
    let mut ready = running;
    let result = (|| {
        register_network(project, true)?;
        configure_network(project)?;
        // Guest provisioning calls systemctl; it needs the guest's own boot finished first.
        wait_guest_ready(project)?;
        ready = true;
        crate::t3_access::provision(project)?;
        if let Err(error) = crate::workspace_ssh::provision(project) {
            eprintln!("Workspace SSH setup unavailable; workspace can still start: {error}");
        }
        crate::workspace_clis::provision(project)?;
        crate::t3_runtime::provision(project);
        crate::guest_mcp::provision(project)?;
        crate::instructions::provision(project)?;
        replaced = crate::task_token::start(project, running)?;
        Ok(())
    })();
    finish_start(project, ready, result)?;
    if running {
        let status = if replaced { "replaced" } else { "unchanged" };
        println!("WORKSPACE-UNCHANGED: {project} already running; token {status}");
    } else {
        println!("WORKSPACE-STARTED: {project}; task token delivered");
    }
    Ok(())
}

fn terminate(project: &str, instance: &Value) -> Result<(), String> {
    let cleanup = crate::task_token::stop(project, instance["status_code"] == 103);
    if let Err(error) = maintenance_stop(project, instance) {
        // It was asked to shut down and went on running.
        let running = |now: Value| now["status_code"] == 103;
        if get_instance(project).is_ok_and(|now| now.is_some_and(running)) {
            eprintln!("veg-node: stop {project}: {error}");
            return Err(STILL_RUNNING.into());
        }
        return Err(error);
    }
    if instance["status_code"] == 103 {
        println!("WORKSPACE-STOPPED: {project}");
    } else {
        println!("WORKSPACE-UNCHANGED: {project} already stopped");
    }
    cleanup
}

// Restore must stop the VM without terminating its broker task bindings.
pub(crate) fn maintenance_stop(project: &str, instance: &Value) -> Result<(), String> {
    match instance["status_code"].as_u64() {
        Some(103) => state(project, "stop"),
        Some(102) => Ok(()),
        _ => Err("workspace is neither stopped nor running; inspect it".into()),
    }
}

fn default_create_size(volume: Option<&Value>) -> Result<u64, String> {
    volume.map_or(Ok(DEFAULT_SIZE_GIB), |v| {
        size_gib(
            v["config"]["size"]
                .as_str()
                .ok_or("invalid existing size")?,
        )
    })
}
#[test]
fn omitted_create_size_preserves_legacy_volumes() {
    assert_eq!(default_create_size(None).unwrap(), 64);
    for size in [4, 64, 128] {
        let volume = json!({"config":{"size":format!("{size}GiB")}});
        assert_eq!(default_create_size(Some(&volume)).unwrap(), size);
    }
    assert!(default_create_size(Some(&json!({}))).is_err());
}
pub(crate) fn lifecycle(action: &str, project: &str) -> Result<(), String> {
    let size = if action == "create" {
        default_create_size(get_volume(project)?.as_ref())?
    } else {
        DEFAULT_SIZE_GIB
    };
    lifecycle_size(action, project, size)
}
pub(crate) fn lifecycle_size(action: &str, project: &str, size: u64) -> Result<(), String> {
    if matches!(action, "create" | "start" | "unfreeze") {
        crate::panic::allow_operations()?;
    }
    let starting = if action == "start" {
        let instance = checked_instance(project)?;
        if instance["status_code"] == 102 {
            crate::snapshot::recover_stopped(project)?;
        }
        crate::snapshot::allow_start(project)?;
        crate::task_token::check_start(project, instance["status_code"] == 103)?;
        Some(instance)
    } else {
        None
    };
    if action == "create" || starting.is_some() {
        crate::pool::run(&["admit".into()])?;
        crate::vsock::check()?;
        crate::t3_access::sync()?;
        crate::net::ensure()?;
    }
    match action {
        "create" => create(project, size),
        "upgrade" => upgrade(project),
        "start" => {
            let instance = starting.ok_or("missing workspace start preflight")?;
            // A stopped VM must not boot with a changed or unapproved-template reservation (#VOBP5T7).
            // A running VM skips this guard so provision_start's failure path revokes and stops it.
            if instance["status_code"].as_u64() == Some(102) {
                register_network(project, true)?;
            }
            crate::net::check()?;
            crate::vsock::check()?;
            let running = match instance["status_code"].as_u64() {
                Some(103) => true,
                Some(102) => {
                    state(project, "start")?;
                    false
                }
                _ => return Err("workspace is neither stopped nor running; inspect it".into()),
            };
            provision_start(project, running)?;
            crate::workspace_return::forget(&format!("ws-{project}"));
            Ok(())
        }
        "stop" => {
            crate::workspace_return::forget(&format!("ws-{project}"));
            let instance = checked_refresh_instance(project)?;
            terminate(project, &instance)
        }
        "delete" => {
            validate_name(project)?;
            let exists = get_instance(project)?.is_some();
            if exists {
                let instance = checked_refresh_instance(project)?;
                if instance["status_code"] != 102 {
                    return Err("stop workspace before deleting it".into());
                }
            }
            if exists || get_volume(project)?.is_some() {
                crate::task_token::stop(project, false)?;
            }
            if exists {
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
            crate::changes_runtime::forget(project)?;
            crate::changes_vm::remove_workspace_profile(project)?;
            crate::t3_connect::forget(project)?;
            crate::workspace_network::forget(project)?;
            crate::workspace_return::forget(&format!("ws-{project}"));
            // Reservations are permanent tombstones: holes break linear probing.
            crate::t3_access::sync()?;
            crate::net::ensure()?;
            Ok(())
        }
        "status" => {
            let instance = get_instance(project)?.ok_or("workspace does not exist")?;
            println!("{project}: {}", instance["status"]);
            println!("{}", crate::snapshot::image_status(project, &instance)?);
            Ok(())
        }
        "verify" => {
            let instance = checked_instance(project)?;
            println!("{}", crate::snapshot::image_status(project, &instance)?);
            crate::net::check()?;
            crate::vsock::check()?;
            println!("WORKSPACE-ISOLATION PASS: {project}");
            Ok(())
        }
        _ => Err("unknown workspace action".into()),
    }
}

fn template_version(template: &str) -> Result<[u64; 3], String> {
    let parts: Vec<_> = template
        .strip_prefix("ubuntu-26.04-")
        .ok_or("invalid source template version")?
        .split('.')
        .collect();
    if parts.len() != 3 {
        return Err("invalid source template version".into());
    }
    let mut version = [0; 3];
    for (i, part) in parts.iter().enumerate() {
        version[i] = part
            .parse::<u64>()
            .map_err(|_| "invalid source template version")?;
        if version[i].to_string() != *part {
            return Err("invalid source template version".into());
        }
    }
    Ok(version)
}
pub(crate) fn upgrade_direction(source: &str) -> Result<&'static str, String> {
    match template_version(source)?.cmp(&template_version(TEMPLATE)?) {
        std::cmp::Ordering::Greater => {
            Err("template downgrade refused; use a node supporting the newer config version".into())
        }
        std::cmp::Ordering::Equal => Ok("unchanged"),
        std::cmp::Ordering::Less => Ok("upgrade"),
    }
}

fn root_size_gib(value: &Value) -> Result<u16, String> {
    let text = value.as_str().ok_or("missing root size")?;
    text.strip_suffix("GiB")
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|n| (12..=2048).contains(n) && format!("{n}GiB") == text)
        .ok_or("unsupported root size".into())
}

/// Only version metadata and a root disk increase may differ. All other
/// isolation settings must match exactly; guest disk contents are preserved.
pub(crate) fn upgraded_instance(instance: &Value, project: &str) -> Result<Value, String> {
    upgrade_direction(
        instance["expanded_config"]["user.vegetableos.template"]
            .as_str()
            .unwrap_or(""),
    )?;
    let mut upgraded = instance.clone();
    upgraded["expanded_config"]["user.vegetableos.template"] = json!(TEMPLATE);
    let mut expected = desired_at(project, &network_address(project)?);
    apply_profile(
        project,
        &mut expected,
        "expanded_config",
        "expanded_devices",
    )?;
    let target = &expected["expanded_devices"]["root"]["size"];
    if root_size_gib(&instance["expanded_devices"]["root"]["size"])? > root_size_gib(target)? {
        return Err("root disk shrink or unsupported source size refused".into());
    }
    upgraded["expanded_devices"]["root"]["size"] = target.clone();
    validate_instance(&upgraded, project)?;
    Ok(upgraded)
}
pub(crate) fn apply_template(project: &str, instance: &Value) -> Result<(), String> {
    apply_template_with(project, instance, |method, path, body| {
        crate::incus::api(method, path, Some(body), false).map(|_| ())
    })
}
fn apply_template_with(
    project: &str,
    instance: &Value,
    send: impl FnOnce(&str, &str, &Value) -> Result<(), String>,
) -> Result<(), String> {
    if instance["status_code"] != 102 {
        return Err("stop workspace before root disk upgrade".into());
    }
    let upgraded = upgraded_instance(instance, project)?;
    send(
        "PATCH",
        &instance_path(project),
        &json!({"config":{"user.vegetableos.template":upgraded["expanded_config"]["user.vegetableos.template"]}, "devices":upgraded["expanded_devices"]}),
    )?;
    Ok(())
}
fn upgrade(project: &str) -> Result<(), String> {
    crate::snapshot::allow_recovery_barriers(project)?;
    let instance = get_instance(project)?.ok_or("workspace does not exist")?;
    if instance["status_code"] != 102 {
        return Err("stop workspace before explicit template upgrade (use local Incus if the old version refuses stop)".into());
    }
    upgraded_instance(&instance, project)?;
    validate_volume(
        &get_volume(project)?.ok_or("missing workspace volume")?,
        project,
    )?;
    crate::snapshot::recover_stopped(project)?;
    crate::snapshot::allow_start(project)?;
    crate::snapshot::guest_image(project, &instance)?;
    crate::snapshot::authorize_upgrade(
        project,
        instance["expanded_config"]["user.vegetableos.template"]
            .as_str()
            .ok_or("missing source template version")?,
    )?;
    crate::panic::allow_operations()?;
    apply_template(project, &instance)?;
    checked_instance(project)?;
    println!(
        "WORKSPACE-UPGRADED: {project} to {TEMPLATE}; root disk grown if needed, guest software unchanged"
    );
    Ok(())
}

/// Reuse the explicit config-upgrade validation and snapshot authorization before
/// refreshing only the root disk. The separately attached /workspace volume stays.
pub(crate) fn validate_refresh_template(
    template: &veg_common::release::WorkspaceTemplate,
) -> Result<(), String> {
    if !template.valid() || template.version != TEMPLATE {
        return Err("release template is unsupported by this node; update the OS first".into());
    }
    let fingerprint = template.digest.trim_start_matches("sha256:");
    let image = crate::incus::api("GET", &format!("/images/{fingerprint}"), None, false)?
        .ok_or("signed workspace template must be imported locally first")?;
    if image["type"] != "virtual-machine"
        || image["properties"]["version"] != TEMPLATE.trim_start_matches("ubuntu-26.04-")
        || image["properties"]["os"] != "Ubuntu"
    {
        return Err("signed template identity mismatch".into());
    }
    Ok(())
}
pub(crate) fn refresh_template(
    project: &str,
    template: &veg_common::release::WorkspaceTemplate,
) -> Result<(), String> {
    validate_refresh_template(template)?;
    upgrade(project)?;
    let dir = crate::snapshot::directory(project)?;
    crate::snapshot::begin_template_refresh(&dir, template)?;
    let fingerprint = template.digest.trim_start_matches("sha256:");
    // Incus rebuild refuses instances with snapshots. Copy-refresh the root
    // only from a stopped, networkless image instance so checkpoint pairs survive.
    refresh_root(project, fingerprint, |method, path, body| {
        crate::incus::api(method, path, body, false).map(|_| ())
    })?;
    let instance = checked_instance(project)?;
    if instance["expanded_config"]["volatile.base_image"] != fingerprint {
        return Err("refreshed root image mismatch; workspace stays blocked".into());
    }
    crate::snapshot::finish_template_refresh(&dir, template)?;
    Ok(())
}

fn refresh_root(
    project: &str,
    fingerprint: &str,
    mut send: impl FnMut(&str, &str, Option<&Value>) -> Result<(), String>,
) -> Result<(), String> {
    let source = format!(
        "template-refresh-{}",
        &veg_common::identity::digest_hex(format!("{project}-{fingerprint}").as_bytes())[..40]
    );
    send(
        "POST",
        "/instances",
        Some(&json!({
            "name":source, "type":"virtual-machine", "profiles":[],
            "config":{"security.secureboot":"false","security.guestapi":"false","boot.autostart":"false","limits.cpu":"2","limits.memory":"2GiB"},
            "devices":{"root":{"type":"disk","path":"/","pool":"workspaces","size":"15GiB"}},
            "source":{"type":"image","fingerprint":fingerprint}
        })),
    )?;
    // Any ambiguous failure retains the source and journal for operator recovery.
    send(
        "POST",
        "/instances",
        Some(&json!({
            "name":format!("ws-{project}"), "source":{"type":"copy","source":source,"refresh":true,"instance_only":true}
        })),
    )?;
    send(
        "PATCH",
        &instance_path(project),
        Some(&json!({"config":{
            "volatile.base_image":fingerprint,"image.version":TEMPLATE.trim_start_matches("ubuntu-26.04-")
        }})),
    )?;
    send("DELETE", &format!("/instances/{source}"), None)
}

// Snapshot recovery can resume a VM; those resumes also check the full guard in state().
pub(crate) fn allow_command(args: &[String]) -> Result<(), String> {
    // `snapshot <p> --stop` restarts the VM afterwards, so it needs the full check up front.
    if args
        .first()
        .is_some_and(|a| matches!(a.as_str(), "create" | "start" | "upgrade"))
        || matches!(args, [action, _, _, flag, _] if action == "restore" && flag == "--approval")
        || matches!(args, [action, _, flag] if action == "snapshot" && flag == "--stop")
    {
        crate::panic::allow_operations()
    } else {
        crate::panic::allow_narrowing()
    }
}

fn ssh_identity(address: &str, keys: &str) -> Result<String, String> {
    if keys.len() > 96 * 1024 {
        return Err("workspace host keys too large".into());
    }
    let mut identity = veg_common::workspace_ssh::Identity {
        version: 1,
        address: address.into(),
        host_keys: keys
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_string)
            .collect(),
    };
    identity.validate()?;
    serde_json::to_string(&identity).map_err(|e| e.to_string())
}

fn workspace_host_keys(
    project: &str,
    mut run: impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<String, String> {
    let mut keys = String::new();
    // Read via Incus's host socket, with host-enforced response limits. A guest
    // cannot override curl or make a symlink send us host-side private files.
    for kind in ["ed25519", "ecdsa", "rsa"] {
        let url = format!(
            "http://localhost/1.0/instances/ws-{project}/files?path=/etc/ssh/ssh_host_{kind}_key.pub"
        );
        let response = run(
            "/usr/bin/curl",
            &[
                "-q",
                "--silent",
                "--show-error",
                "--noproxy",
                "*",
                "--unix-socket",
                "/run/incus/unix.socket",
                "--max-time",
                "10",
                "--max-filesize",
                "16384",
                "--write-out",
                "\\n%{http_code}",
                &url,
            ],
            None,
        )?;
        let (body, status) = response
            .rsplit_once('\n')
            .ok_or("missing Incus file status")?;
        match status {
            "200" => {
                keys.push_str(body);
                keys.push('\n');
            }
            "404" => (),
            _ => {
                return Err(format!(
                    "cannot read workspace host key through Incus (HTTP {status}); start the workspace and retry"
                ));
            }
        }
    }
    Ok(keys)
}

fn prepare_whole_machine(
    project: &str,
    prepare: impl FnOnce(&[String]) -> Result<Value, String>,
    publish: impl FnOnce(&Value) -> Result<(), String>,
) -> Result<Value, String> {
    let pending = prepare(&["prepare-workspace".into(), json!({"name":project,"template":TEMPLATE,"size_gib":1,"vcpu":1,"memory_gib":1,"t3_connect":true,"whole_machine":true}).to_string()])?;
    publish(&pending).map_err(
        |_| "Approval could not reach Canopy. Check the hub connection and prepare it again.",
    )?;
    Ok(pending)
}
#[test]
fn whole_machine_cli_publishes_the_exact_prepared_approval() {
    let expected = json!({"operation":{"kind":"workspace-create"},"digest":"bound"});
    let result = prepare_whole_machine(
        "demo",
        |args| {
            assert_eq!(args[0], "prepare-workspace");
            let request: Value = serde_json::from_str(&args[1]).unwrap();
            assert_eq!(request["whole_machine"], true);
            assert_eq!(request["name"], "demo");
            Ok(expected.clone())
        },
        |pending| {
            assert_eq!(pending, &expected);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(result, expected);
    assert!(
        prepare_whole_machine("demo", |_| Ok(expected.clone()), |_| Err("offline".into())).is_err()
    );
}

pub fn run(args: &[String]) -> Result<(), String> {
    if let [action, project] = args
        && action == "ssh-config"
    {
        validate_name(project)?;
        let (_, address) = allocations()?
            .into_iter()
            .find(|(n, _)| n == project)
            .ok_or("workspace not allocated")?;
        let keys = workspace_host_keys(project, command)?;
        println!("{}", ssh_identity(&address, &keys)?);
        return Ok(());
    }
    if !cfg!(test) && crate::init::effective_uid()? != "0" {
        return Err("workspace requires effective uid 0 on the node".into());
    }
    if args == ["renew-tokens"] {
        return crate::task_token::renew_running();
    }
    if let [action, project, flag] = args
        && action == "create"
        && flag == "--whole-machine"
    {
        validate_name(project)?;
        println!(
            "{}",
            prepare_whole_machine(
                project,
                crate::panic::dispatch,
                crate::telemetry::submit_approval
            )?
        );
        return Ok(());
    }
    if args == ["list"] {
        let _lock = operation_lock()?;
        let instances = crate::incus::api("GET", "/instances?recursion=1", None, false)?
            .ok_or("missing instances")?;
        for instance in instances.as_array().ok_or("invalid instance list")? {
            if let Some(name @ ("op-operator" | "bot-rakazo")) = instance["name"].as_str() {
                println!(
                    "{name}: no longer managed. To delete this VM and its data: sudo incus delete --force {name}"
                );
                continue;
            }
            if let Some(project) = instance["expanded_config"]["user.vegetableos.project"].as_str()
            {
                validate_name(project)?;
                println!(
                    "{project}: {} {}",
                    instance["status"],
                    crate::snapshot::image_status(project, instance)?
                );
            }
        }
        return Ok(());
    }
    if !crate::snapshot::accepts(args)
        && !matches!(args, [action,_] if matches!(action.as_str(), "create"|"start"|"stop"|"delete"|"verify"|"status"|"upgrade"))
        && !matches!(args, [action,_,flag,_] if action == "create" && flag == "--size")
    {
        return Err("usage: veg-node workspace create <project> [--size <n>GiB]; upgrade|start|stop|delete|verify|status|snapshot|snapshots <project>; list; snapshot <project> [--stop]; restore <project> <snapshot> --prepare|--approval <file>|--break-glass; snapshot-tick; renew-tokens".into());
    }
    if args.len() > 1 {
        validate_name(&args[1])?;
    }
    let _lock = if args == ["snapshot-tick"] {
        let Some(lock) = periodic_lock("snapshot-tick")? else {
            return Ok(());
        };
        lock
    } else {
        operation_lock()?
    };
    allow_command(args)?;
    if crate::snapshot::accepts(args) {
        crate::snapshot::run(args)
    } else if args.len() == 4 {
        lifecycle_size(&args[0], &args[1], size_gib(&args[3])?)
    } else {
        lifecycle(&args[0], &args[1])
    }
}

// Root-owned approved envelope, written only after exact change-set authorization.
/// A whole-machine workspace's root may use the same thin allocation as its data
/// volume. Pool admission (85% of actual data) still keeps the host's headroom.
fn whole_machine_root_gib(size_gib: u64) -> u64 {
    size_gib.clamp(15, 2048)
}
fn apply_profile(
    project: &str,
    spec: &mut Value,
    config: &str,
    devices: &str,
) -> Result<(), String> {
    if let Some(whole) = crate::changes_vm::whole_machine(project)? {
        spec[config]["limits.cpu"] = json!(whole.vcpu.to_string());
        spec[config]["limits.memory"] = json!(format!("{}GiB", whole.memory_gib));
        spec[devices]["root"]["size"] =
            json!(format!("{}GiB", whole_machine_root_gib(whole.size_gib)));
    } else if let Some(runtime) = crate::changes_vm::workspace_profile(project)? {
        crate::changes_vm::profile_values(spec, &runtime, config, devices);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn whole_machine_root_matches_its_allocation() {
        assert_eq!(whole_machine_root_gib(279), 279);
        assert_eq!(whole_machine_root_gib(4), 15);
        assert_eq!(whole_machine_root_gib(5000), 2048);
    }
    #[test]
    fn incus_host_key_reads_bound_responses_and_handle_statuses() {
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let mut calls = 0;
        let keys = workspace_host_keys("alpha", |program, args, input| {
            calls += 1;
            assert_eq!(program, "/usr/bin/curl");
            assert!(input.is_none());
            assert!(args.windows(2).any(|w| w == ["--max-filesize", "16384"]));
            assert!(args.windows(2).any(|w| w == ["--max-time", "10"]));
            assert!(
                args.windows(2)
                    .any(|w| w == ["--unix-socket", "/run/incus/unix.socket"])
            );
            assert!(
                args.last()
                    .unwrap()
                    .contains("/instances/ws-alpha/files?path=/etc/ssh/ssh_host_")
            );
            Ok(if calls == 1 {
                format!("{key}\n200")
            } else {
                "missing\n404".into()
            })
        })
        .unwrap();
        assert_eq!(calls, 3);
        assert!(ssh_identity("10.231.2.3", &keys).is_ok());
        for response in ["error\n500", "stopped\n400", "no status"] {
            assert!(workspace_host_keys("alpha", |_, _, _| Ok(response.into())).is_err());
        }
        let absent = workspace_host_keys("alpha", |_, _, _| Ok("missing\n404".into())).unwrap();
        assert!(ssh_identity("10.231.2.3", &absent).is_err());
        assert!(workspace_host_keys("alpha", |_, _, _| Err("curl size limit".into())).is_err());
    }
    #[test]
    fn workspace_identity_output_is_versioned_and_roundtrips() {
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let text = ssh_identity("10.231.2.3", &format!("{key} guest comment\n")).unwrap();
        let identity = veg_common::workspace_ssh::Identity::parse(&text).unwrap();
        assert_eq!(identity.version, 1);
        assert_eq!(identity.address, "10.231.2.3");
        assert_eq!(identity.host_keys, [key]);
        assert!(ssh_identity("10.231.2.3", "").is_err());
        assert!(ssh_identity("10.231.2.3", "ssh-rsa invalid").is_err());
    }
    #[test]
    fn commands_use_the_read_only_incus_client_config() {
        let out = command("/usr/bin/env", &[], None).unwrap();
        assert!(
            out.lines()
                .any(|l| l == "INCUS_CONF=/usr/share/vegetableos/incus-client")
        );
        let shipped = fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../image/rootfs/usr/share/vegetableos/incus-client/config.yml"
        ))
        .unwrap();
        assert!(shipped.lines().any(|l| l == "default-remote: local"));
    }
    #[test]
    fn previous_template_can_refresh_to_current() {
        assert_eq!(TEMPLATE, "ubuntu-26.04-3.7.0");
        assert_eq!(upgrade_direction("ubuntu-26.04-3.2.0").unwrap(), "upgrade");
        let mut old = desired("alpha");
        old["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-3.2.0");
        old["expanded_devices"]["root"]["size"] = json!("12GiB");
        validate_instance(&upgraded_instance(&old, "alpha").unwrap(), "alpha").unwrap();
        old["status_code"] = json!(102);
        for drift in [false, true] {
            let mut instance = old.clone();
            if drift {
                instance["expanded_config"]["security.secureboot"] = json!("true");
            }
            crate::incus::TEST_API.with(|api| *api.borrow_mut() = Some(Box::new(move |method, path| {
                assert_eq!(method, "GET");
                Ok(Some(if path == "/instances/ws-alpha" {
                    instance.clone()
                } else {
                    json!({"name":"ws-alpha", "type":"custom", "content_type":"block", "config":volume_config("alpha")})
                }))
            })));
            assert!(checked_instance("alpha").is_err());
            let result = checked_refresh_instance("alpha");
            crate::incus::TEST_API.with(|api| *api.borrow_mut() = None);
            if drift {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap(), old);
            }
        }
    }
    #[test]
    fn fleet_update_root_refresh_preserves_data_and_snapshots() {
        let mut calls = Vec::new();
        refresh_root("alpha", &"a".repeat(64), |method, path, body| {
            calls.push((method.to_owned(), path.to_owned(), body.cloned()));
            Ok(())
        })
        .unwrap();
        let source = calls[0].2.as_ref().unwrap();
        assert_eq!(source["source"]["fingerprint"], "a".repeat(64));
        assert_eq!(source["devices"].as_object().unwrap().len(), 1);
        assert!(source["devices"]["eth0"].is_null());
        assert_eq!(source["config"]["boot.autostart"], "false");
        let refresh = calls[1].2.as_ref().unwrap();
        assert_eq!(refresh["name"], "ws-alpha");
        assert_eq!(refresh["source"]["instance_only"], true);
        assert_eq!(refresh["source"]["refresh"], true);
        assert!(refresh.get("devices").is_none()); // Existing /workspace and isolation stay.
        assert_eq!(calls[3].0, "DELETE");
        let mut attempts = 0;
        assert!(
            refresh_root("alpha", &"a".repeat(64), |_, _, _| {
                attempts += 1;
                if attempts == 2 {
                    Err("copy failed".into())
                } else {
                    Ok(())
                }
            })
            .is_err()
        );
        assert_eq!(attempts, 2); // Never delete ambiguous recovery artifacts.
    }
    #[test]
    fn operation_lock_releases_while_inherited_file_description_stays_open() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace.lock");
        let lock = lock_file(&path).unwrap();
        // A concurrent fork inherits this same open file description until exec,
        // even though Rust opens the descriptor with CLOEXEC.
        let inherited = lock.0.try_clone().unwrap();
        assert!(lock_file(&path).is_err());
        drop(lock);
        let next = lock_file(&path).unwrap();
        assert!(lock_file(&path).is_err());
        drop(inherited);
        assert!(lock_file(&path).is_err());
        drop(next);
        assert!(lock_file(&path).is_ok());
    }
    #[test]
    fn create_refuses_old_tombstone_but_start_preserves_policy() {
        let old = json!({"workspace":"alpha","template":"ubuntu-26.04-3.1.0"}).to_string();
        assert!(!reservation_matches(&old, "alpha", false).unwrap());
        assert!(reservation_matches(&old, "alpha", true).unwrap());
        let current = json!({"workspace":"alpha","template":TEMPLATE}).to_string();
        assert!(reservation_matches(&current, "alpha", false).unwrap());
    }
    #[test]
    fn upgrade_rejects_missing_malformed_and_newer_sources() {
        for version in [
            Value::Null,
            json!(""),
            json!("garbage"),
            json!("ubuntu-26.04-03.1.0"),
            json!("ubuntu-26.04-3.8.0"),
        ] {
            let mut instance = desired("alpha");
            instance["expanded_config"]["user.vegetableos.template"] = version;
            assert!(upgraded_instance(&instance, "alpha").is_err());
        }
        let mut instance = desired("alpha");
        instance["expanded_config"]
            .as_object_mut()
            .unwrap()
            .remove("user.vegetableos.template");
        assert!(upgraded_instance(&instance, "alpha").is_err());
    }
    #[test]
    fn workspace_template_accepts_previous_agent_templates() {
        for version in ["ubuntu-26.04-3.3.0", "ubuntu-26.04-3.4.0"] {
            let mut instance = desired("alpha");
            instance["expanded_config"]["user.vegetableos.template"] = json!(version);
            assert!(upgraded_instance(&instance, "alpha").is_ok());
        }
    }

    #[test]
    fn apply_template_sends_only_version_and_exact_devices() {
        let mut old = desired("alpha");
        old["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-3.1.0");
        old["status_code"] = json!(102);
        apply_template_with("alpha", &old, |method, path, body| {
            assert_eq!(method, "PATCH");
            assert_eq!(path, "/instances/ws-alpha");
            assert_eq!(
                *body,
                json!({"config":{"user.vegetableos.template":TEMPLATE}, "devices":old["expanded_devices"]})
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn root_upgrade_only_grows_and_refuses_other_device_drift() {
        let mut old = desired("alpha");
        assert_eq!(old["expanded_devices"]["root"]["size"], "15GiB");
        old["expanded_devices"]["root"]["size"] = json!("12GiB");
        old["status_code"] = json!(102);
        assert!(
            validate_instance(&old, "alpha")
                .unwrap_err()
                .contains("workspace upgrade alpha")
        );
        apply_template_with("alpha", &old, |_, _, body| {
            assert_eq!(body["devices"]["root"]["size"], "15GiB");
            assert_eq!(
                body["devices"]["workspace"],
                old["expanded_devices"]["workspace"]
            );
            Ok(())
        })
        .unwrap();
        old["status_code"] = json!(103);
        assert!(apply_template_with("alpha", &old, |_, _, _| panic!("running VM")).is_err());
        for size in ["16GiB", "32GiB", "8GiB", "12GB", "012GiB"] {
            let mut bad = old.clone();
            bad["expanded_devices"]["root"]["size"] = json!(size);
            assert!(upgraded_instance(&bad, "alpha").is_err());
        }
        for (device, key, value) in [
            ("root", "pool", "other"),
            ("root", "path", "/other"),
            ("workspace", "source", "ws-beta"),
            ("eth0", "network", "other"),
        ] {
            let mut bad = old.clone();
            bad["expanded_devices"][device][key] = json!(value);
            assert!(upgraded_instance(&bad, "alpha").is_err());
        }
    }

    #[test]
    fn template_upgrade_preserves_reservation_policy_and_exact_identity() {
        let old = json!({"workspace":"alpha","template":"ubuntu-26.04-3.1.0"}).to_string();
        assert!(reservation_matches(&old, "alpha", true).unwrap());
        assert!(!reservation_matches(&old, "beta", true).unwrap());
        assert!(
            !reservation_matches(
                &json!({"workspace":"alpha","template":TEMPLATE,"extra":true}).to_string(),
                "alpha",
                true
            )
            .unwrap()
        );
        assert!(
            reservation_matches(
                &json!({"workspace":"alpha","template":"../../policy"}).to_string(),
                "alpha",
                true
            )
            .is_err()
        );
    }
    #[test]
    fn bounded_sizes_and_explicit_metadata_upgrade() {
        for size in ["1GiB", "4GiB", "8GiB", "1024GiB"] {
            assert!(size_gib(size).is_ok());
        }
        for size in ["0GiB", "1025GiB", "04GiB", "4", "4GB", "-1GiB", "1.5GiB"] {
            assert!(size_gib(size).is_err());
        }
        let mut old = desired("alpha");
        old["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-3.1.0");
        assert!(
            validate_instance(&old, "alpha")
                .unwrap_err()
                .contains("upgrade alpha")
        );
        validate_instance(&upgraded_instance(&old, "alpha").unwrap(), "alpha").unwrap();
        for key in [
            "security.guestapi",
            "security.nesting",
            "raw.qemu",
            "raw.lxc",
            "cloud-init.user-data",
        ] {
            let mut bad = old.clone();
            bad["expanded_config"][key] = json!("true");
            assert!(upgraded_instance(&bad, "alpha").is_err(), "{key}");
        }
        old["expanded_devices"]["eth0"]["network"] = json!("other");
        assert!(upgraded_instance(&old, "alpha").is_err());
    }
    #[test]
    fn hostname_provisioning_names_the_guest_after_its_workspace() {
        assert!(hostname_script("Bad;name").is_err());
        let dir = tempfile::tempdir().unwrap();
        let etc = dir.path().join("etc");
        fs::create_dir(&etc).unwrap();
        fs::write(
            etc.join("hosts"),
            "127.0.0.1 localhost\n127.0.1.1 ubuntu\n::1 ip6-localhost\n",
        )
        .unwrap();
        let script = hostname_script("snoepje")
            .unwrap()
            .replace("/etc/", &format!("{}/", etc.display()));
        // Twice: every start reruns it, so it must stay idempotent.
        for _ in 0..2 {
            let status = std::process::Command::new("/bin/sh")
                .args([
                    "-ec",
                    &format!("hostname() {{ printf '%s' \"$1\" > \"$KERNEL\"; }}; {script}"),
                ])
                .env("KERNEL", dir.path().join("kernel"))
                .status()
                .unwrap();
            assert!(status.success());
        }
        assert_eq!(
            fs::read_to_string(dir.path().join("kernel")).unwrap(),
            "snoepje"
        );
        assert_eq!(
            fs::read_to_string(etc.join("hostname")).unwrap(),
            "snoepje\n"
        );
        assert_eq!(
            fs::read_to_string(etc.join("hosts")).unwrap(),
            "127.0.0.1 localhost\n::1 ip6-localhost\n127.0.1.1 snoepje\n"
        );
        assert_eq!(
            fs::read_to_string(etc.join("cloud/cloud.cfg.d/99-vegetableos-hostname.cfg")).unwrap(),
            "preserve_hostname: true\n"
        );
    }

    #[test]
    fn the_workspace_disk_is_mounted_before_the_services_that_live_on_it() {
        let dir = tempfile::tempdir().unwrap();
        let script = DISK_FIRST.replace("/etc/", &format!("{}/", dir.path().display()));
        for _ in 0..2 {
            assert!(
                std::process::Command::new("/bin/sh")
                    .args(["-euc", &script])
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let unit = "systemd/system/veg-workspace-volume.service.d/50-disk-first.conf";
        assert_eq!(
            fs::read_to_string(dir.path().join(unit)).unwrap(),
            "[Unit]\nDefaultDependencies=no\nAfter=systemd-remount-fs.service\n\
             Before=local-fs.target shutdown.target\nConflicts=shutdown.target\n"
        );
    }

    #[test]
    fn network_provisioning_waits_for_the_assigned_ipv4_address() {
        for (addresses, ready) in [
            ("", false),
            ("2: eth0 inet 10.231.0.20/16 scope global eth0", false),
            ("2: eth0 inet 10.231.0.2/32 scope global eth0", true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let script = network_script("10.231.0.2", false)
                .replace("/etc/", &format!("{}/etc/", dir.path().display()))
                .replace("/run/", &format!("{}/run/", dir.path().display()));
            fs::create_dir(dir.path().join("run")).unwrap();
            let status = std::process::Command::new("/bin/sh")
                .args([
                    "-ec",
                    &format!(
                        "netplan() {{ :; }}; ip() {{ printf '%s\\n' \"$TEST_ADDRESSES\"; }}; {script}"
                    ),
                ])
                .env("TEST_ADDRESSES", addresses)
                .status()
                .unwrap();
            assert_eq!(status.success(), ready, "addresses: {addresses}");
        }
    }

    #[test]
    fn instructions_start_wait_deliver_token_order_and_failure_cleanup() {
        use std::{cell::RefCell, rc::Rc};
        for fail in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
            fs::write(
                dir.path().join("instructions.json"),
                serde_json::to_vec(&veg_common::instructions::Config::default()).unwrap(),
            )
            .unwrap();
            let calls = Rc::new(RefCell::new(Vec::new()));
            let recorded = calls.clone();
            crate::panic::EFFECT.with(|e| {
                *e.borrow_mut() = Some(Box::new(move |name, value| {
                    recorded.borrow_mut().push(name.to_owned());
                    if name == "panic_status" {
                        return Ok(json!("clear"));
                    }
                    if name == "workspace-command" {
                        return Ok(
                            json!({"success":!fail,"stdout":"{}","stderr":"hostile guest error"}),
                        );
                    }
                    Ok(if value["command"] == "issue" {
                        json!("issued-token")
                    } else {
                        json!("ok")
                    })
                }));
            });
            state("demo", "start").unwrap();
            let result = provision_start("demo", false);
            assert_eq!(result.is_err(), fail, "{result:?}");
            let calls = calls.borrow();
            let pos = |name| calls.iter().position(|s| s == name).unwrap();
            assert!(pos("start") < pos("wait-guest-ready"));
            assert!(pos("wait-guest-ready") < pos("workspace-command"));
            if fail {
                assert!(pos("workspace-command") < pos("stop"));
            } else {
                assert!(pos("workspace-command") < pos("token-guest"));
            }
            crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        }
    }

    #[test]
    fn repeat_start_refreshes_network_and_t3_and_keeps_or_replaces_binding() {
        use std::{cell::RefCell, rc::Rc};
        for (live, ssh_available) in [(true, true), (false, true), (true, false), (false, false)] {
            let dir = tempfile::tempdir().unwrap();
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
            // A restored task may have a different ID from its workspace.
            let workspace = crate::snapshot::directory("demo").unwrap();
            fs::write(
                workspace.join("broker-tokens.json"),
                br#"{"original-task":"original-token"}"#,
            )
            .unwrap();
            let calls = Rc::new(RefCell::new(Vec::new()));
            let recorded = calls.clone();
            crate::panic::EFFECT.with(|e| {
                *e.borrow_mut() = Some(Box::new(move |name, value| {
                    recorded.borrow_mut().push((name.to_owned(), value.clone()));
                    Ok(match value["command"].as_str() {
                        Some("binding_live") => json!("true"),
                        _ => json!("ok"),
                    })
                }));
            });
            crate::task_token::start("demo", false).unwrap();
            calls.borrow_mut().clear();
            let recorded = calls.clone();
            crate::panic::EFFECT.with(|e| {
                *e.borrow_mut() = Some(Box::new(move |name, value| {
                    recorded.borrow_mut().push((name.to_owned(), value.clone()));
                    if name == "workspace-ssh-provision" && !ssh_available {
                        return Err("SSH setup needs repair".into());
                    }
                    if name == "workspace-command" {
                        return Ok(json!({"success":true,"stdout":"installed","stderr":""}));
                    }
                    Ok(match value["command"].as_str() {
                        Some("binding_live") => {
                            assert_eq!(value["task"], "original-task");
                            assert_eq!(value["token"], "original-token");
                            json!(live.to_string())
                        }
                        Some("issue") => {
                            assert_eq!(value["task"], "original-task");
                            json!("fresh-token")
                        }
                        Some(other) => panic!("unexpected broker command: {other}"),
                        None => json!("ok"),
                    })
                }));
            });
            provision_start("demo", true).unwrap();
            let calls = calls.borrow();
            assert_eq!(calls[0].0, "register_network");
            assert_eq!(calls[1].0, "configure_network");
            assert_eq!(calls[2].0, "wait-guest-ready");
            assert_eq!(calls[3].0, "t3-provision");
            assert_eq!(calls[4].0, "workspace-ssh-provision");
            let after_clis = 5 + crate::workspace_clis::CLIS.len();
            let clis: Vec<_> = calls[5..after_clis]
                .iter()
                .map(|c| (c.0.as_str(), c.1["cli"].clone()))
                .collect();
            let expected: Vec<_> = crate::workspace_clis::CLIS
                .iter()
                .map(|c| ("workspace-clis", json!(c.0)))
                .collect();
            assert_eq!(clis, expected);
            assert_eq!(calls[after_clis].0, "t3-provider-settings");
            assert_eq!(calls[after_clis + 1].0, "workspace-mcp");
            assert_eq!(calls[after_clis + 2].0, "workspace-command");
            assert_eq!(calls[after_clis + 3].1["command"], "binding_live");
            assert_eq!(
                calls
                    .iter()
                    .filter(|(_, v)| v["command"] == "issue")
                    .count(),
                usize::from(!live)
            );
            let expected = if live {
                "original-token"
            } else {
                "fresh-token"
            };
            assert_eq!(calls.last().unwrap().1["input"], expected);
            let stored: Value = serde_json::from_slice(
                &fs::read(workspace.join("delivered-binding.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(stored["original-task"], expected);
            assert_eq!(
                fs::metadata(workspace.join("delivered-binding.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            // New delivery records must not be interpreted as snapshot journals.
            crate::snapshot::delete_all("demo").unwrap();
            crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        }
    }

    #[test]
    fn operation_lock_within_waits_out_short_operations_only() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let held = operation_lock().unwrap();
        let limit = std::time::Duration::from_millis(300);
        let start = std::time::Instant::now();
        assert_eq!(operation_lock_within(limit).err().unwrap(), BUSY);
        // Bounded both ways: waits the limit, then gives up promptly.
        assert!(start.elapsed() >= limit);
        assert!(start.elapsed() < limit + std::time::Duration::from_millis(500));
        let path = dir.path().join("workspace.lock");
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
            path
        });
        assert!(operation_lock_within(std::time::Duration::from_secs(5)).is_ok());
        release.join().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn reserved_template_keeps_the_original_policy_version() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        assert_eq!(reserved_template("demo").unwrap(), None);
        fs::create_dir_all(dir.path().join("egress")).unwrap();
        let path = dir.path().join("egress").join(format!(
            "{}.json",
            network_address_in("demo", &dir.path().join("egress")).unwrap()
        ));
        fs::write(
            &path,
            r#"{"template":"ubuntu-26.04-3.2.0","workspace":"demo"}"#,
        )
        .unwrap();
        assert_eq!(
            reserved_template("demo").unwrap().as_deref(),
            Some("ubuntu-26.04-3.2.0")
        );
        // An invalid reservation for this workspace is refused, never trusted.
        fs::write(&path, r#"{"template":"evil/../x","workspace":"demo"}"#).unwrap();
        assert!(reserved_template("demo").is_err());
        // Another workspace's file is a collision: this one has no reservation yet.
        fs::write(
            &path,
            r#"{"template":"ubuntu-26.04-3.2.0","workspace":"other"}"#,
        )
        .unwrap();
        assert_eq!(reserved_template("demo").unwrap(), None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn repeat_start_provision_failure_revokes_before_stopping_running_vm() {
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let recorded = calls.clone();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, value| {
                recorded.borrow_mut().push((name.to_owned(), value));
                if name == "t3-provision" {
                    Err("provision failed".into())
                } else {
                    Ok(json!("ok"))
                }
            }));
        });
        assert!(
            provision_start("demo", true)
                .unwrap_err()
                .contains("VM stop: Ok")
        );
        let calls = calls.borrow();
        // The guest-ready wait now precedes T3 provisioning.
        assert_eq!(calls[2].0, "wait-guest-ready");
        assert_eq!(calls[4].1["command"], "invalidate_workspace");
        assert_eq!(calls[5].0, "token-guest");
        assert_eq!(calls[6].0, "stop");
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }

    #[test]
    fn failed_start_and_termination_stop_after_cleanup_but_restore_only_stops() {
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let recorded = calls.clone();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, value| {
                recorded.borrow_mut().push((name.to_owned(), value));
                if name == "broker-request" {
                    Err("broker down".into())
                } else {
                    Ok(json!("ok"))
                }
            }));
        });
        assert!(
            finish_start("demo", true, Err("provision failed".into()))
                .unwrap_err()
                .contains("VM stop: Ok")
        );
        assert_eq!(calls.borrow()[0].1["command"], "invalidate_workspace");
        assert_eq!(calls.borrow()[1].0, "token-guest");
        assert_eq!(calls.borrow()[2].0, "stop");
        calls.borrow_mut().clear();
        assert!(finish_start("demo", false, Err("never booted".into())).is_err());
        assert_eq!(calls.borrow()[2].0, "stop-unready");
        calls.borrow_mut().clear();
        assert!(terminate("demo", &json!({"status_code":103})).is_err());
        assert_eq!(calls.borrow()[0].1["command"], "invalidate_workspace");
        assert_eq!(calls.borrow()[2].0, "stop");
        calls.borrow_mut().clear();
        maintenance_stop("demo", &json!({"status_code":103})).unwrap();
        assert_eq!(*calls.borrow(), vec![("stop".to_owned(), json!("demo"))]);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }

    #[test]
    fn shipped_egress_policy_matches_the_workspace_template() {
        let policy = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../deploy/smokescreen")
            .join(format!("{TEMPLATE}.json"));
        let template: Value = serde_json::from_str(include_str!(
            "../../../templates/ubuntu-26.04/template.json"
        ))
        .unwrap();
        assert_eq!(
            TEMPLATE,
            format!("ubuntu-26.04-{}", template["version"].as_str().unwrap())
        );
        assert!(policy.is_file(), "missing {}", policy.display());
        let containerfile = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../image/Containerfile"),
        )
        .unwrap();
        assert!(containerfile.contains(&format!("deploy/smokescreen/{TEMPLATE}.json")));
    }
    use super::*;
    #[test]
    fn status_command_accepts_warnings_but_refuses_nonzero_exit() {
        let warning = &["-c", "printf ok; printf warning >&2"];
        assert_eq!(command_status("/bin/sh", warning, None).unwrap(), "ok");
        assert!(command("/bin/sh", warning, None).is_err());
        for script in ["exit 1", "printf warning >&2; exit 1"] {
            assert!(command_status("/bin/sh", &["-c", script], None).is_err());
        }
    }
    #[test]
    fn address_collisions_probe_and_keep_reservations() {
        let dir = tempfile::tempdir().unwrap();
        let first = veg_common::egress::address_candidate("alpha", 0);
        let second = veg_common::egress::address_candidate("alpha", 1);
        fs::write(
            dir.path().join(format!("{first}.json")),
            r#"{"workspace":"other"}"#,
        )
        .unwrap();
        assert_eq!(network_address_in("alpha", dir.path()).unwrap(), second);
        fs::write(
            dir.path().join(format!("{second}.json")),
            r#"{"workspace":"alpha"}"#,
        )
        .unwrap();
        assert_eq!(network_address_in("alpha", dir.path()).unwrap(), second);
        // Delete the first instance, not its reservation. Restart the collided
        // workspace: register_network must reuse its exact second slot.
        let mut instances = vec!["other", "alpha"];
        instances.retain(|name| *name != "other");
        assert_eq!(instances, ["alpha"]);
        let restart = network_address_in("alpha", dir.path()).unwrap();
        assert_eq!(restart, second);
        fs::write(
            dir.path().join(format!("{restart}.json")),
            r#"{"workspace":"alpha"}"#,
        )
        .unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        let alpha_reservations = fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| {
                let text = fs::read_to_string(e.as_ref().unwrap().path()).unwrap();
                serde_json::from_str::<Value>(&text).unwrap()["workspace"] == "alpha"
            })
            .count();
        assert_eq!(alpha_reservations, 1);
        assert_eq!(
            network_address_in("other", dir.path()).unwrap(),
            veg_common::egress::workspace_address("other")
        );
    }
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
        volume["config"]["size"] = "0GiB".into();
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

#[test]
fn missing_template_is_detected_without_allocations() {
    assert_eq!(
        template_fingerprint_with(|_| Ok(None)).unwrap_err(),
        "versioned template is not imported"
    );
    let fingerprint = "a".repeat(64);
    let mut paths = Vec::new();
    assert_eq!(template_fingerprint_with(|path| {
        paths.push(path.to_owned());
        Ok(Some(if path.contains("/aliases/") { json!({"target":fingerprint}) } else { json!({"type":"virtual-machine","properties":{"os":"Ubuntu","version":TEMPLATE.trim_start_matches("ubuntu-26.04-")}}) }))
    }).unwrap(), fingerprint);
    assert_eq!(paths.len(), 2);
}

// Owner-only control uses the same lock, policy checks and lifecycle as the CLI.
// Keep expected refusals in a closed result so local and enrolled relays agree.
// Only Canopy Start and post-update resume call this path; both may auto-upgrade
// safe stopped template/root drift.
pub(crate) fn owner_lifecycle(action: &str, project: &str) -> Result<Value, String> {
    lifecycle_if_with(action, project, &|| true, true, lifecycle)
}
/// Only if it is still `wanted` once nothing else is busy with a workspace.
/// Used by crash recovery and ordinary host reboot; never auto-upgrades config.
pub(crate) fn lifecycle_if(
    action: &str,
    project: &str,
    wanted: &dyn Fn() -> bool,
) -> Result<Value, String> {
    lifecycle_if_with(action, project, wanted, false, lifecycle)
}
fn lifecycle_if_with(
    action: &str,
    project: &str,
    wanted: &dyn Fn() -> bool,
    allow_upgrade: bool,
    run_lifecycle: impl FnOnce(&str, &str) -> Result<(), String>,
) -> Result<Value, String> {
    validate_name(project)?;
    let result = (|| {
        let _lock = owner_lock()?;
        if !wanted() {
            return Err(WITHDRAWN.into());
        }
        let instance = get_instance(project)?.ok_or("workspace not found")?;
        if action == "start" && instance["status_code"] == 103 {
            return Err("workspace already running".into());
        }
        allow_command(&[action.into(), project.into()])?;
        if action == "power-off" {
            return power_off(project, &instance);
        }
        // Owner-only start (Canopy and post-update resume) upgrades a stopped
        // workspace whose only drift is an older template version or smaller
        // root disk, keeping all isolation, update-health, snapshot, panic and
        // pause guards intact.
        if allow_upgrade
            && action == "start"
            && instance["status_code"] == 102
            && needs_config_upgrade(&instance, project)
        {
            crate::updates::allow_workspace_upgrade()?;
            crate::task_token::check_start(project, false)?;
            upgrade(project)?;
        }
        run_lifecycle(action, project)
    })();
    if let Err(reason) = &result {
        eprintln!("veg-node: {action} {project}: {reason}");
    }
    Ok(
        serde_json::json!({"status": owner_lifecycle_status(result.as_ref().err().map(String::as_str)), "workspace": project}),
    )
}
fn is_upgrade_required_error(error: &str) -> bool {
    error.starts_with("workspace template differs from ")
        || error.starts_with("workspace root disk needs growth;")
}
fn needs_config_upgrade(instance: &Value, project: &str) -> bool {
    matches!(
        validate_instance(instance, project).err().as_deref(),
        Some(error) if is_upgrade_required_error(error)
    )
}
/// Cuts the power of a workspace that does not hear a request to shut down. Only its owner may,
/// because work that is not on its disk is lost. Nothing here waits for the guest.
fn power_off(project: &str, instance: &Value) -> Result<(), String> {
    crate::workspace_return::forget(&format!("ws-{project}"));
    if instance["status_code"] == 102 {
        return Ok(());
    }
    let cleanup = crate::task_token::stop(project, false);
    change_state(project, "stop", 0, true)?;
    cleanup
}
const WITHDRAWN: &str = "no longer wanted";
pub(crate) const STILL_RUNNING: &str = "workspace did not shut down";
fn owner_lifecycle_status(error: Option<&str>) -> &'static str {
    match error {
        None => "ok",
        Some(STILL_RUNNING) => "still_running",
        Some(WITHDRAWN) => "withdrawn",
        Some(e) if e.starts_with("workspace operation already running:") => "busy",
        Some("workspace not found") => "not_found",
        Some("workspace already running") => "already_running",
        Some(crate::task_token::START_PAUSED) => "task_paused",
        Some(e) if is_upgrade_required_error(e) => "upgrade_required",
        Some(_) => "refused",
    }
}
#[test]
fn owner_lifecycle_errors_are_closed() {
    for (error, status) in [
        (None, "ok"),
        (Some("workspace operation already running: locked"), "busy"),
        (Some("workspace not found"), "not_found"),
        (Some("workspace already running"), "already_running"),
        (Some(STILL_RUNNING), "still_running"),
        (Some("workspace task is paused"), "task_paused"),
        (
            Some(
                "workspace template differs from ubuntu-26.04-3.7.0; run veg-node workspace upgrade demo explicitly",
            ),
            "upgrade_required",
        ),
        (
            Some("workspace root disk needs growth; stop it"),
            "upgrade_required",
        ),
        (Some("private path /etc/secret"), "refused"),
    ] {
        assert_eq!(owner_lifecycle_status(error), status);
    }
}

#[test]
fn owner_lifecycle_reports_busy_without_touching_incus() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let held = operation_lock().unwrap();
    for action in ["start", "stop", "power-off"] {
        assert_eq!(
            owner_lifecycle(action, "demo").unwrap(),
            json!({"status":"busy","workspace":"demo"})
        );
        assert!(owner_lifecycle(action, "../demo").is_err());
    }
    drop(held);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn only_a_power_off_cuts_a_workspace_that_does_not_shut_down() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let code = std::rc::Rc::new(std::cell::Cell::new(103));
    let seen = code.clone();
    crate::incus::TEST_API.with(|f| {
        *f.borrow_mut() = Some(Box::new(move |method, path| match method {
            "GET" => Ok(Some(json!({"status_code":seen.get()}))),
            "PUT" if path.ends_with("/ws-demo/state") => Ok(None),
            _ => panic!("unexpected Incus request: {method} {path}"),
        }));
    });
    let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let made = calls.clone();
    crate::panic::EFFECT.with(|e| {
        *e.borrow_mut() = Some(Box::new(move |name, _| {
            made.borrow_mut().push(name.to_owned());
            if name == "stop" {
                Err("context deadline exceeded".into())
            } else {
                Ok(json!("ok"))
            }
        }));
    });
    // It was asked, and went on running.
    let running = json!({"status_code":103});
    assert_eq!(terminate("demo", &running).unwrap_err(), STILL_RUNNING);
    assert!(calls.borrow().contains(&"stop".to_owned()));
    code.set(102);
    assert_ne!(terminate("demo", &running).unwrap_err(), STILL_RUNNING);
    code.set(103);
    calls.borrow_mut().clear();
    // One that is never asked, here for its unexpected configuration, is not said to hang.
    let status = |action| owner_lifecycle(action, "demo").unwrap()["status"].clone();
    assert_eq!(status("stop"), "refused");
    assert!(calls.borrow().is_empty());
    // Its broker access ends first, the guest is asked nothing, and its power is cut at once.
    assert_eq!(status("power-off"), "ok");
    assert_eq!(*calls.borrow(), ["broker-request"]);
    let cut = json!({"action":"stop","timeout":0,"force":true,"stateful":false});
    assert_eq!(crate::incus::TEST_BODY.take(), Some(cut));
    code.set(102);
    calls.borrow_mut().clear();
    assert_eq!(status("power-off"), "ok");
    assert!(calls.borrow().is_empty() && crate::incus::TEST_BODY.take().is_none());
    crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
    crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn workspace_delete_actually_forgets_t3_grant() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let grants = root.path().join("t3-connect");
    fs::create_dir(&grants).unwrap();
    fs::write(grants.join("demo.json"), "{}").unwrap();
    fs::write(grants.join("demo.provisioned"), "provisioned").unwrap();
    let mut old = desired("demo");
    old["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-3.2.0");
    old["status_code"] = json!(102);
    let instance = std::rc::Rc::new(std::cell::RefCell::new(old));
    let deleted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (current, removals) = (instance.clone(), deleted.clone());
    crate::incus::TEST_API.with(|f| {
        *f.borrow_mut() = Some(Box::new(move |method, path| {
            if method == "DELETE" {
                removals.borrow_mut().push(path.to_owned());
                return Ok(None);
            }
            assert_eq!(method, "GET");
            Ok(Some(if path.starts_with("/instances/") {
                current.borrow().clone()
            } else {
                json!({"name":"ws-demo","type":"custom","content_type":"block","used_by":[],"config":volume_config("demo")})
            }))
        }));
    });
    crate::panic::EFFECT.with(|e| {
        *e.borrow_mut() = Some(Box::new(|name, _| {
            if name == "broker-request" {
                return Ok(json!("ok"));
            }
            assert_eq!(name, "workspace-command");
            Err("stop test after cleanup".into())
        }));
    });
    instance.borrow_mut()["expanded_config"]["security.secureboot"] = json!("true");
    assert!(lifecycle("delete", "demo").is_err());
    assert!(deleted.borrow().is_empty());
    instance.borrow_mut()["expanded_config"]["security.secureboot"] = json!("false");
    // Stop at the first fence command after the real delete cleanup runs.
    let _ = lifecycle("delete", "demo");
    assert_eq!(
        *deleted.borrow(),
        [instance_path("demo"), volume_path("demo")]
    );
    assert!(!grants.join("demo.json").exists());
    assert!(!grants.join("demo.provisioned").exists());
    crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
    crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[cfg(test)]
pub(crate) fn access_test_instance(project: &str) -> Value {
    let mut value = desired_at(project, &network_address(project).unwrap());
    value["status_code"] = json!(103);
    value["created_at"] = json!("2026-01-01");
    value["expanded_config"]["volatile.uuid"] = json!("11111111-1111-1111-1111-111111111111");
    value
}

#[test]
#[allow(clippy::too_many_lines)] // Keep the refusal matrix and happy-path upgrades in one fixture.
fn owner_start_auto_upgrades_only_safe_stopped_config_drift() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));

    let make_instance = |template: &str, root_size: &str| {
        let mut old = desired("demo");
        old["status_code"] = json!(102);
        old["expanded_config"]["user.vegetableos.template"] = json!(template);
        old["expanded_config"]["image.version"] = json!("3.6.0");
        old["expanded_config"]["volatile.base_image"] = json!("a".repeat(64));
        old["expanded_devices"]["root"]["size"] = json!(root_size);
        old
    };
    let make_old = || make_instance("ubuntu-26.04-3.6.2", "12GiB");

    let instance = std::rc::Rc::new(std::cell::RefCell::new(make_old()));
    let patch_count = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let start_count = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let paused = std::rc::Rc::new(std::cell::Cell::new(false));
    let frosted = std::rc::Rc::new(std::cell::Cell::new(false));
    let frost_on_snapshot_get = std::rc::Rc::new(std::cell::Cell::new(false));
    let (current, seen_patches, frosted_snap, frost_trigger) = (
        instance.clone(),
        patch_count.clone(),
        frosted.clone(),
        frost_on_snapshot_get.clone(),
    );
    crate::incus::TEST_API.with(|f| {
        *f.borrow_mut() = Some(Box::new(move |method, path| match method {
            "GET" if path == instance_path("demo") => Ok(Some(current.borrow().clone())),
            "GET" if path == volume_path("demo") => Ok(Some(json!({
                "name": "ws-demo",
                "type": "custom",
                "content_type": "block",
                "used_by": [],
                "config": volume_config("demo")
            }))),
            "GET" if path.starts_with(&format!("{}/snapshots/", instance_path("demo"))) => {
                if frost_trigger.get() {
                    frosted_snap.set(true);
                }
                let snap = make_instance("ubuntu-26.04-3.6.2", "15GiB");
                Ok(Some(json!({
                    "profiles": snap["profiles"],
                    "config": snap["expanded_config"],
                    "devices": snap["expanded_devices"]
                })))
            }
            "GET" if path.starts_with(&format!("{}/snapshots/", volume_path("demo"))) => {
                Ok(Some(json!({
                    "content_type": "block",
                    "config": volume_config("demo")
                })))
            }
            "DELETE" if path.contains("/snapshots/") => Ok(None),
            "PATCH" if path == instance_path("demo") => {
                seen_patches.set(seen_patches.get() + 1);
                let mut cur = current.borrow_mut();
                cur["expanded_config"]["user.vegetableos.template"] = json!(TEMPLATE);
                cur["expanded_devices"]["root"]["size"] = json!("15GiB");
                Ok(None)
            }
            _ => panic!("unexpected Incus request: {method} {path}"),
        }));
    });
    let (paused_flag, frosted_flag) = (paused.clone(), frosted.clone());
    crate::panic::EFFECT.with(|e| {
        *e.borrow_mut() = Some(Box::new(move |name, _| match name {
            "panic_status" => Ok(json!(if frosted_flag.get() {
                "panicked"
            } else {
                "clear"
            })),
            "drop-status" => Ok(json!(false)),
            "broker-request" => Ok(json!(if paused_flag.get() {
                "[\"demo\"]"
            } else {
                "[]"
            })),
            other => panic!("unexpected effect: {other}"),
        }));
    });
    let owner_start = || {
        let starts = start_count.clone();
        lifecycle_if_with("start", "demo", &|| true, true, move |action, project| {
            assert_eq!((action, project), ("start", "demo"));
            checked_instance(project)?;
            starts.set(starts.get() + 1);
            Ok(())
        })
        .unwrap()
    };

    // Fleet/direct lifecycle("start") and crash/reboot lifecycle_if("start") still refuse
    // an older template without upgrading.
    assert!(
        lifecycle("start", "demo")
            .unwrap_err()
            .contains("workspace upgrade demo")
    );
    assert_eq!(
        lifecycle_if("start", "demo", &|| true).unwrap(),
        json!({"status": "upgrade_required", "workspace": "demo"})
    );
    assert_eq!(patch_count.get(), 0);

    // Unsettled OS trial boot refuses automatic upgrade without patching or authorizing.
    let update_file = root.path().join("update.json");
    for unsettled in [
        json!({"state": "healthy", "pending_health": true}),
        json!({"state": "restarting", "pending_health": false}),
        json!({"state": "rollback_requested", "pending_health": false}),
    ] {
        fs::write(&update_file, unsettled.to_string()).unwrap();
        assert_eq!(
            owner_start(),
            json!({"status": "refused", "workspace": "demo"})
        );
        assert_eq!(patch_count.get(), 0);
        assert_eq!(start_count.get(), 0);
        assert!(!root.path().join("demo/template-upgrade.json").exists());
    }
    fs::write(
        &update_file,
        json!({"state": "healthy", "pending_health": false}).to_string(),
    )
    .unwrap();

    // Frosted machine refuses without patching or authorizing upgrade.
    frosted.set(true);
    assert_eq!(
        owner_start(),
        json!({"status": "refused", "workspace": "demo"})
    );
    assert_eq!(patch_count.get(), 0);
    assert!(!root.path().join("demo/template-upgrade.json").exists());
    frosted.set(false);

    // Paused workspace refuses with task_paused without patching or authorizing upgrade.
    paused.set(true);
    assert_eq!(
        owner_start(),
        json!({"status": "task_paused", "workspace": "demo"})
    );
    assert_eq!(patch_count.get(), 0);
    assert!(!root.path().join("demo/template-upgrade.json").exists());
    paused.set(false);

    // Isolation drift, unexpected keys, template downgrade, and restore/refresh barriers refuse.
    for mutate in [
        |inst: &mut Value| inst["expanded_config"]["security.guestapi"] = json!("true"),
        |inst: &mut Value| inst["expanded_config"]["user.vegetableos.zzz"] = json!("extra"),
        |inst: &mut Value| {
            inst["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-99.0.0");
        },
    ] {
        *instance.borrow_mut() = make_old();
        mutate(&mut instance.borrow_mut());
        assert_eq!(
            owner_start(),
            json!({"status": "refused", "workspace": "demo"})
        );
        assert_eq!(patch_count.get(), 0);
    }
    fs::create_dir_all(root.path().join("demo")).unwrap();
    for barrier in ["restore.json", "template-refresh.json"] {
        *instance.borrow_mut() = make_old();
        let path = root.path().join("demo").join(barrier);
        fs::write(&path, "{}").unwrap();
        assert_eq!(
            owner_start(),
            json!({"status": "refused", "workspace": "demo"})
        );
        assert_eq!(patch_count.get(), 0);
        fs::remove_file(&path).unwrap();
    }

    // Frost arriving during snapshot inspection blocks both authorization and PATCH.
    *instance.borrow_mut() = make_old();
    let snap_journal = root.path().join("demo/clean-1-0.json");
    fs::write(
        &snap_journal,
        json!({
            "snapshot": {
                "name": "clean-1-0",
                "kind": "clean",
                "created": 1,
                "template": "ubuntu-26.04-3.6.2"
            },
            "ready": true,
            "mutation_started": true
        })
        .to_string(),
    )
    .unwrap();
    frost_on_snapshot_get.set(true);
    assert_eq!(
        owner_start(),
        json!({"status": "refused", "workspace": "demo"})
    );
    assert!(
        frosted.get(),
        "snapshot GET must have triggered mid-upgrade frost"
    );
    assert_eq!(patch_count.get(), 0);
    assert!(!root.path().join("demo/template-upgrade.json").exists());
    frost_on_snapshot_get.set(false);
    frosted.set(false);
    fs::remove_file(&snap_journal).unwrap();

    // Template-only drift + interrupted pending capture repairs capture, upgrades and starts.
    *instance.borrow_mut() = make_instance("ubuntu-26.04-3.6.2", "15GiB");
    let pending = root.path().join("demo/crash-2-0.json");
    fs::write(
        &pending,
        json!({
            "snapshot": {
                "name": "crash-2-0",
                "kind": "crash",
                "created": 2,
                "template": "ubuntu-26.04-3.6.2"
            },
            "ready": false,
            "mutation_started": true
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(owner_start(), json!({"status": "ok", "workspace": "demo"}));
    assert!(!pending.exists());
    assert_eq!(patch_count.get(), 1);
    assert_eq!(start_count.get(), 1);
    let patched = crate::incus::TEST_BODY.take().unwrap();
    assert_eq!(
        patched["config"],
        json!({"user.vegetableos.template": TEMPLATE})
    );
    assert_eq!(patched["devices"]["root"]["size"], json!("15GiB"));
    assert!(root.path().join("demo/template-upgrade.json").exists());

    // Root-only drift (current template, 12 GiB root) upgrades root size and starts cleanly.
    *instance.borrow_mut() = make_instance(TEMPLATE, "12GiB");
    assert_eq!(owner_start(), json!({"status": "ok", "workspace": "demo"}));
    assert_eq!(patch_count.get(), 2);
    assert_eq!(start_count.get(), 2);
    let patched = crate::incus::TEST_BODY.take().unwrap();
    assert_eq!(patched["devices"]["root"]["size"], json!("15GiB"));
    assert!(checked_instance("demo").is_ok());

    crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
    crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn periodic_jobs_skip_only_contention_without_touching_incus() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let held = operation_lock().unwrap();
    assert!(periodic_lock("test").unwrap().is_none());
    run(&["snapshot-tick".into()]).unwrap();
    assert_eq!(run(&["delete".into(), "demo".into()]).unwrap_err(), BUSY);
    drop(held);
    assert!(periodic_lock("test").unwrap().is_some());
    fs::remove_file(root.path().join("workspace.lock")).unwrap();
    fs::create_dir(root.path().join("workspace.lock")).unwrap();
    assert!(periodic_lock("test").is_err());
    assert!(run(&["snapshot-tick".into()]).is_err());
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
