//! Host-only completion of the pinned, passkey-approved operator recipe.
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
use veg_common::identity::digest_hex;
const ROOT: &str = "/var/lib/vegetableos/assistant";
const PASSWORD: &str = "/etc/vegetableos/assistant/password";
const CHECK: &str = include_str!("../assistant-check.py");
const CHANNEL: &[u8] =
    include_bytes!("../../../image/rootfs/usr/libexec/veg-operator-chat-channel");
const RENEW_UNIT: &str =
    include_str!("../../../image/rootfs/usr/lib/systemd/system/veg-assistant-renew.service");
const RENEW_TIMER: &str =
    include_str!("../../../image/rootfs/usr/lib/systemd/system/veg-assistant-renew.timer");
fn channel_unit() -> String {
    include_str!("../../../image/rootfs/usr/lib/systemd/system/veg-operator-chat-channel.service")
        .into()
}
fn path(p: &str) -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join(p.trim_start_matches('/'));
    }
    p.into()
}
fn safe_path(p: &Path) -> Result<(), String> {
    #[cfg(test)]
    if crate::panic::test_root().is_some_and(|root| p.starts_with(root)) {
        return Ok(());
    }
    crate::init::safe_path(p)
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn command(args: &[&str], input: Option<&str>) -> Result<String, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("assistant-incus", json!(args)) {
        return result.and_then(|v| {
            if v.get("success").is_some() {
                crate::workspace::command_output(
                    "/usr/bin/incus",
                    v["success"] == true,
                    v["stdout"].as_str().unwrap_or_default().as_bytes(),
                    v["stderr"].as_str().unwrap_or_default().as_bytes(),
                    false,
                )
            } else {
                Ok(v.as_str().unwrap_or_default().into())
            }
        });
    }
    crate::workspace::command("/usr/bin/incus", args, input)
}
fn command_status(args: &[&str], input: Option<&str>) -> Result<String, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("assistant-incus", json!(args)) {
        return result.and_then(|v| {
            if v.get("success").is_some() {
                crate::workspace::command_output(
                    "/usr/bin/incus",
                    v["success"] == true,
                    v["stdout"].as_str().unwrap_or_default().as_bytes(),
                    v["stderr"].as_str().unwrap_or_default().as_bytes(),
                    true,
                )
            } else {
                Ok(v.as_str().unwrap_or_default().into())
            }
        });
    }
    crate::workspace::command_status("/usr/bin/incus", args, input)
}
const FLEET: &str = "/etc/vegetableos/operator-fleet.json";
const UNITS: [&str; 3] = [
    "veg-operator-proxy@fleet.service",
    "veg-operator-proxy@model.service",
    "veg-operator-chat-channel.service",
];
fn run(args: &[&str]) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("assistant-systemctl", json!(args)) {
        // A test may delegate to the real runner while still intercepting its command.
        if !result
            .as_ref()
            .is_ok_and(|value| value == "workspace-command")
        {
            return result.map(|_| ());
        }
    }
    // systemctl's exit status is authoritative; enable/disable report "Created symlink" and
    // "Removed" on stderr even on success.
    crate::workspace::command_status("/usr/bin/systemctl", args, None)
        .map(|_| ())
        .map_err(|_| "assistant service activation failed".into())
}
fn hub() -> Result<(), String> {
    if fs::read_to_string(path("/etc/vegetableos/role"))
        .ok()
        .as_deref()
        .map(str::trim)
        != Some("hub")
    {
        return Err("assistant requires the hub".into());
    }
    Ok(())
}
fn ensure_directory() -> Result<(), String> {
    safe_path(&path(ROOT))?;
    fs::create_dir_all(path(ROOT)).map_err(|_| "assistant directory unavailable")?;
    // Public executable code is shipped in /usr; this is private state/cache.
    fs::set_permissions(path(ROOT), fs::Permissions::from_mode(0o700))
        .map_err(|_| "assistant directory unavailable".into())
}
pub(crate) fn catalog_entry() -> Result<veg_node::changes::Entry, String> {
    const MANIFEST: &[u8] = include_bytes!("../../../recipes/opencode-operator/manifest.json");
    let expected = include_str!("../../../recipes/opencode-operator/manifest.sha256").trim();
    catalog_entry_with(MANIFEST, expected)
}
fn catalog_entry_with(bytes: &[u8], expected: &str) -> Result<veg_node::changes::Entry, String> {
    let manifest = veg_node::recipe::parse(bytes, expected)?;
    ensure_directory()?;
    let directory = path(ROOT).join("recipe");
    safe_path(&directory)?;
    fs::create_dir_all(&directory).map_err(|_| "operator cache unavailable")?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
        .map_err(|_| "operator cache unavailable")?;
    let local: BTreeMap<&str, &[u8]> = BTreeMap::from([
        (
            "host-proxy.py",
            include_bytes!("../../../recipes/opencode-operator/host-proxy.py").as_slice(),
        ),
        (
            "host-proxy.service",
            include_bytes!("../../../recipes/opencode-operator/host-proxy.service").as_slice(),
        ),
        (
            "install.py",
            include_bytes!("../../../recipes/opencode-operator/install.py").as_slice(),
        ),
        (
            "launch.py",
            include_bytes!("../../../recipes/opencode-operator/launch.py").as_slice(),
        ),
        (
            "opencode.LICENSE",
            include_bytes!("../../../recipes/opencode-operator/opencode.LICENSE").as_slice(),
        ),
        (
            "opencode.json",
            include_bytes!("../../../recipes/opencode-operator/opencode.json").as_slice(),
        ),
        (
            "opencode.service",
            include_bytes!("../../../recipes/opencode-operator/opencode.service").as_slice(),
        ),
    ]);
    for artifact in &manifest.artifacts {
        let path = directory.join(&artifact.name);
        if let Some(bytes) = local.get(artifact.name.as_str()) {
            if digest_hex(bytes) != artifact.sha256 {
                return Err("built-in recipe drift".into());
            }
            atomic(&path, bytes, 0o600)?;
        } else if fs::read(&path).is_ok_and(|b| digest_hex(&b) == artifact.sha256) {
            // The digest-pinned private cache is already complete.
        } else {
            let file = tempfile::NamedTempFile::new_in(&directory)
                .map_err(|_| "operator download unavailable")?;
            crate::workspace::command(
                "/usr/bin/curl",
                &[
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--proto",
                    "=https",
                    "--max-time",
                    "90",
                    "--max-filesize",
                    "268435456",
                    "--output",
                    file.path().to_str().ok_or("invalid cache path")?,
                    artifact.url.as_deref().ok_or("missing artifact URL")?,
                ],
                None,
            )
            .map_err(|_| "operator download failed")?;
            if digest_hex(&fs::read(file.path()).map_err(|_| "operator download unavailable")?)
                != artifact.sha256
            {
                return Err("operator artifact digest mismatch".into());
            }
            file.persist(path)
                .map_err(|_| "operator cache write failed")?;
        }
    }
    atomic(&directory.join("manifest.json"), bytes, 0o600)?;
    Ok(veg_node::changes::Entry {
        path: directory,
        sha256: expected.into(),
    })
}
pub(crate) fn binding() -> Result<Value, String> {
    hub()?;
    crate::start_work::check_model()?;
    let config_path = path("/etc/vegetableos/broker/config.json");
    let config_file = config_path.as_path();
    veg_publisher::private_file(config_file)?;
    let bytes = fs::read(config_file).map_err(|_| "model route unavailable")?;
    let config: veg_broker::Config =
        veg_broker::Config::decode(&bytes).map_err(|_| "model route unavailable")?;
    if veg_broker::route::subscription_origin(&config)? != Some("http://127.0.0.1:8317")
        || config.models != [veg_common::DEFAULT_MODEL]
    {
        return Err("assistant needs the current ChatGPT route: run Update ChatGPT first".into());
    }
    // Access service tokens cannot be minted by a node: require the existing host identity.
    veg_publisher::private_file(&path(FLEET))
        .map_err(|_| "assistant fleet identity needs owner provisioning")?;
    let fleet: Value = serde_json::from_slice(
        &fs::read(path(FLEET)).map_err(|_| "assistant fleet identity unavailable")?,
    )
    .map_err(|_| "assistant fleet identity unavailable")?;
    if fleet["kind"] != "fleet"
        || ["bearer", "access_client_id", "access_client_secret"]
            .iter()
            .any(|k| fleet[*k].as_str().is_none_or(str::is_empty))
    {
        return Err("assistant fleet identity needs owner provisioning".into());
    }
    Ok(contract(&digest_hex(&bytes)))
}
fn contract(model_digest: &str) -> Value {
    json!({"proxy_sha256":digest_hex(include_bytes!("../../../image/rootfs/usr/libexec/veg-operator-host-proxy")),
        "proxy_unit_sha256":digest_hex(include_bytes!("../../../image/rootfs/usr/lib/systemd/system/veg-operator-proxy@.service")),
        "fleet_override_sha256":digest_hex(include_bytes!("../../../image/rootfs/usr/lib/systemd/system/veg-operator-proxy@fleet.service.d/credential.conf")),
        "version":1,"channel_sha256":digest_hex(CHANNEL),"unit_sha256":digest_hex(channel_unit().as_bytes()),"renew_unit_sha256":digest_hex(RENEW_UNIT.as_bytes()),"renew_timer_sha256":digest_hex(RENEW_TIMER.as_bytes()),"host_directory":ROOT,"host_directory_mode":"0700","check_sha256":digest_hex(CHECK.as_bytes()),
        "broker_config_sha256":model_digest,"model":veg_common::DEFAULT_MODEL,"task":"assistant","ttl_seconds":86400,
        "password":{"path":PASSWORD,"generate":"csprng-32-bytes-hex","mode":"0600","owner":"root"},
        "fleet_credential_reference":FLEET,"services":UNITS,"hub_reload":"delayed-systemd-restart","renewal":"five-minute-check-rotate-under-two-hours-exact-model-digest"})
}
pub(crate) fn progress(phase: &str) -> Result<(), String> {
    ensure_directory()?;
    atomic(
        path(ROOT).join("status.json").as_path(),
        json!({"state":"setting up","reason":phase})
            .to_string()
            .as_bytes(),
        0o600,
    )
}
fn atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    safe_path(path)?;
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("assistant destination unavailable")?)
            .map_err(|_| "assistant write failed")?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|_| "assistant write failed")?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| "assistant write failed")?;
    file.persist(path).map_err(|_| "assistant write failed")?;
    fs::File::open(path.parent().ok_or("assistant destination unavailable")?)
        .and_then(|f| f.sync_all())
        .map_err(|_| "assistant sync failed".into())
}
// No secret is returned, formatted in an error, or passed through a command's argv/output.
fn password(path: &Path, uid: u32) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            if !m.is_file() || m.uid() != uid || m.mode() & 0o777 != 0o600 {
                return Err("unsafe assistant password".into());
            }
            let b = fs::read(path).map_err(|_| "assistant password unavailable")?;
            if !(32..=256).contains(&b.len()) || !b.iter().all(u8::is_ascii_graphic) {
                return Err("invalid assistant password".into());
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut random = [0u8; 32];
            ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random)
                .map_err(|_| "assistant randomness unavailable")?;
            let mut file = tempfile::NamedTempFile::new_in(
                path.parent()
                    .ok_or("assistant password directory unavailable")?,
            )
            .map_err(|_| "assistant password write failed")?;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(|_| "assistant password write failed")?;
            file.write_all(veg_common::identity::hex(&random).as_bytes())
                .and_then(|()| file.as_file().sync_all())
                .map_err(|_| "assistant password write failed")?;
            file.persist_noclobber(path)
                .map_err(|_| "assistant password write failed")?;
            fs::File::open(
                path.parent()
                    .ok_or("assistant password directory unavailable")?,
            )
            .and_then(|f| f.sync_all())
            .map_err(|_| "assistant password sync failed".into())
        }
        Err(_) => Err("assistant password unavailable".into()),
    }
}
fn repair_password(path: &Path, uid: u32) -> Result<(), String> {
    if password(path, uid).is_ok() {
        return Ok(());
    }
    let m = fs::symlink_metadata(path).map_err(|_| "assistant password unavailable")?;
    if !m.is_file() || m.uid() != uid || m.nlink() != 1 {
        return Err("unsafe assistant password; replace file".into());
    }
    let mut random = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random)
        .map_err(|_| "assistant randomness unavailable")?;
    atomic(path, veg_common::identity::hex(&random).as_bytes(), 0o600)
}
fn enable_proxies() -> Result<(), String> {
    run(&["daemon-reload"])?;
    for unit in &UNITS[..2] {
        run(&["enable", "--now", unit])?;
    }
    Ok(())
}
pub(crate) fn reload_hub() -> Result<(), String> {
    let args = [
        // Quiet: the shared runner treats any stderr (the "Running timer" notice) as failure.
        "--quiet",
        "--unit=veg-assistant-hub-reload",
        "--collect",
        "--on-active=10s",
        "/usr/bin/systemctl",
        "restart",
        "vegetableos-hub.service",
    ];
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("assistant-reload", json!(args)) {
        return result.map(|_| ());
    }
    crate::workspace::command("/usr/bin/systemd-run", &args, None)
        .map(|_| ())
        .map_err(|_| "hub credential reload failed".into())
}
pub(crate) fn activate(payload: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let result = activate_inner(payload);
    if result.is_err() {
        let _ = failed();
    }
    result
}
fn activate_inner(_payload: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    progress("installing host services")?;
    // Repair disables ingress until all acceptance probes pass again.
    run(&["disable", "--now", UNITS[2]])?;
    if let Err(error) = fs::remove_file(path(ROOT).join("accepted"))
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err("assistant acceptance cleanup failed".into());
    }
    let directory = path("/etc/vegetableos/assistant");
    safe_path(&directory)?;
    fs::create_dir_all(&directory).map_err(|_| "assistant directory unavailable")?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
        .map_err(|_| "assistant directory unavailable")?;
    atomic(
        &directory.join("model.json"),
        br#"{"kind":"model","upstream":"http://10.231.0.1:8444"}"#,
        0o600,
    )?;
    repair_password(&path(PASSWORD), 0)?;
    enable_proxies()?;
    progress("starting operator")?;
    let route = fs::read(path("/etc/vegetableos/broker/config.json"))
        .map_err(|_| "model route unavailable")?;
    atomic(
        &path(ROOT).join("model-digest"),
        digest_hex(&route).as_bytes(),
        0o600,
    )?;
    let _ = fs::remove_file(path(ROOT).join("token-expires"));
    renew()?;
    progress("checking operator API and isolation")?;
    crate::net::check_operator()?;
    command(&["exec", "op-operator", "--", "python3", "-c", CHECK], None)
        .map_err(|_| "operator API, fleet or model check failed")?;
    atomic(
        &path(ROOT).join("accepted"),
        b"api-and-fence-checked",
        0o600,
    )?;
    run(&["enable", "--now", UNITS[2]])?;
    run(&["enable", "--now", "veg-assistant-renew.timer"])?;
    progress("loading hub credential")?;

    Ok(())
}
pub(crate) fn renew_locked() -> Result<(), String> {
    // Keep the lock through failure handling: never revoke an apply's new capability.
    let Some(_lock) = crate::workspace::periodic_lock("assistant-renew")? else {
        return Ok(());
    };
    match renew() {
        Err(e)
            if e == "assistant model route drift; prepare again"
                || e == "operator contract violation" =>
        {
            failed()?;
            Err(e)
        }
        // Broker/Incus startup, timeouts and containment are retryable.
        _ => Ok(()),
    }
}
pub(crate) fn renew() -> Result<(), String> {
    hub()?;
    // Only a completed approved installation creates this root-private marker.
    let expected =
        fs::read(path(ROOT).join("model-digest")).map_err(|_| "assistant not installed")?;
    let config = fs::read(path("/etc/vegetableos/broker/config.json"))
        .map_err(|_| "model route unavailable")?;
    if expected != digest_hex(&config).as_bytes() {
        return Err("assistant model route drift; prepare again".into());
    }
    crate::panic::allow_operations()?;
    if !crate::net::assistant_contract_valid()? {
        return Err("operator contract violation".into());
    }
    operator("ensure_operator")?;
    operator("start_operator")?;
    revoke_previous()?;
    let expiry = fs::read_to_string(path(ROOT).join("token-expires"))
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if expiry > now().saturating_add(7200) && token_live()? {
        let present = command(
            &[
                "exec",
                "op-operator",
                "--",
                "sh",
                "-c",
                "if [ -s /run/veg-task-token ]; then printf present; else printf absent; fi",
            ],
            None,
        )?;
        if present == "present" {
            return start_adapters();
        }
        if present != "absent" {
            return Err("operator capability state unavailable".into());
        }
    }
    let token = crate::panic::broker_request(
        &json!({"command":"issue_first_party","workspace":"assistant","task":"assistant","ttl":86400}),
    )?;
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err("invalid operator capability".into());
    }
    deliver_token(&token)?;
    // issue() does not supersede earlier tokens. Revoke only the previous hash,
    // after the new capability has reached the operator. Never invalidate the workspace.
    let old = fs::read_to_string(path(ROOT).join("token-hash")).ok();
    if let Some(hash) = old {
        atomic(
            &path(ROOT).join("previous-token-hash"),
            hash.as_bytes(),
            0o600,
        )?;
    }
    atomic(
        &path(ROOT).join("token-hash"),
        digest_hex(token.as_bytes()).as_bytes(),
        0o600,
    )?;
    atomic(
        &path(ROOT).join("token-expires"),
        (now() + 86400).to_string().as_bytes(),
        0o600,
    )?;
    revoke_previous()?;
    start_adapters()
}
fn start_adapters() -> Result<(), String> {
    for unit in &UNITS[..2] {
        run(&["start", unit])?;
    }
    if path(ROOT).join("accepted").exists() {
        run(&["start", UNITS[2]])?;
    }
    Ok(())
}
fn deliver_token(token: &str) -> Result<(), String> {
    command(
        &[
            "file",
            "push",
            "--uid=1000",
            "--gid=1000",
            "--mode=0600",
            "-",
            "op-operator/run/veg-task-token",
        ],
        Some(token),
    )
    .map_err(|_| "operator capability delivery failed")?;
    command_status(
        &[
            "exec",
            "op-operator",
            "--",
            "systemctl",
            "enable",
            "veg-operator.service",
        ],
        None,
    )
    .map_err(|_| "operator enablement failed")?;
    command_status(
        &[
            "exec",
            "op-operator",
            "--",
            "systemctl",
            "restart",
            "veg-operator.service",
        ],
        None,
    )
    .map_err(|_| "operator startup failed")?;
    Ok(())
}
fn operator(action: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(action, Value::Null) {
        return result.map(|_| ());
    }
    match action {
        "ensure_operator" => crate::net::ensure_operator(),
        "start_operator" => crate::net::start_operator(),
        _ => Err("invalid operator action".into()),
    }
}
fn token_live() -> Result<bool, String> {
    let Ok(hash) = fs::read_to_string(path(ROOT).join("token-hash")) else {
        return Ok(false);
    };
    match crate::panic::broker_request(
        &json!({"command":"binding_hash_live","workspace":"assistant","task":"assistant","hash":hash}),
    )?.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err("operator capability state unavailable".into()),
    }
}
fn revoke_previous() -> Result<(), String> {
    let p = path(ROOT).join("previous-token-hash");
    if let Ok(hash) = fs::read_to_string(&p) {
        crate::panic::broker_request(&json!({"command":"revoke","hash":hash}))?;
        fs::remove_file(p).map_err(|_| "capability cleanup failed")?;
    }
    Ok(())
}
pub(crate) fn failed() -> Result<(), String> {
    let _ = run(&["disable", "--now", "veg-assistant-renew.timer"]);
    let _ = fs::remove_file(path(ROOT).join("model-digest"));
    let _ = fs::remove_file(path(ROOT).join("accepted"));
    let _ = fs::remove_file(path(ROOT).join("token-expires"));
    for unit in UNITS {
        let _ = run(&["disable", "--now", unit]);
    }
    let _ = crate::panic::broker_request(
        &json!({"command":"invalidate_workspace","workspace":"assistant"}),
    );
    progress("setup failed")?;
    atomic(
        &path(ROOT).join("status.json"),
        br#"{"state":"failed","reason":"setup failed; prepare again to repair"}"#,
        0o600,
    )
}
#[allow(clippy::unnecessary_wraps)] // Closed node-control handler signature.
pub(crate) fn status() -> Result<Value, String> {
    if hub().is_err() {
        return Ok(
            json!({"role":"node","state":"not set up","reason":"Assistant runs on the hub"}),
        );
    }
    for candidate in [if path(PASSWORD).exists() {
        path(PASSWORD)
    } else {
        path("/etc/vegetableos/operator-chat-password")
    }] {
        if candidate.exists() && password(&candidate, 0).is_err() {
            return Ok(
                json!({"role":"hub","state":"failed","reason":"unsafe assistant password; Set up to repair"}),
            );
        }
    }
    let mut saved = fs::read(path(ROOT).join("status.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    if let Some(v) = saved.as_mut() {
        v["role"] = json!("hub");
    }
    let age = fs::metadata(path(ROOT).join("status.json"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map_or(0, |t| t.as_secs());
    if saved
        .as_ref()
        .is_some_and(|v| v["reason"] == "loading hub credential")
    {
        let matching_route = fs::read(path(ROOT).join("model-digest"))
            .ok()
            .zip(fs::read(path("/etc/vegetableos/broker/config.json")).ok())
            .is_some_and(|(expected, bytes)| expected == digest_hex(&bytes).as_bytes());
        if path(ROOT).join("accepted").exists()
            && matching_route
            && token_live().unwrap_or(false)
            && UNITS
                .iter()
                .all(|u| run(&["is-active", "--quiet", u]).is_ok())
            && command(
                &[
                    "exec",
                    "op-operator",
                    "--",
                    "systemctl",
                    "is-active",
                    "--quiet",
                    "veg-operator.service",
                ],
                None,
            )
            .is_ok()
        {
            return Ok(
                json!({"role":"hub","state":"ready","reason":"Assistant is ready","setup_age_seconds":age}),
            );
        }
    }
    if path(ROOT).join("accepted").exists() {
        return Ok(
            json!({"role":"hub","state":"setting up","reason":"starting/recovering, retrying","repair_allowed":age >= 1800}),
        );
    }
    if saved.as_ref().is_some_and(|v| v["state"] == "setting up")
        && fs::metadata(path(ROOT).join("status.json"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|t| t.as_secs() > 900)
    {
        return Ok(
            json!({"role":"hub","state":"failed","reason":"setup interrupted; prepare again to repair"}),
        );
    }
    Ok(saved.unwrap_or_else(
        || json!({"role":"hub","state":"not set up","reason":"Set up the Assistant with your passkey"}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn systemctl_success_is_judged_by_exit_status_not_stderr() {
        // enable/disable print "Created symlink"/"Removed" on stderr even on success.
        for success in [true, false] {
            let _fixture = Fixture::new();
            crate::panic::EFFECT.with(|r| {
                *r.borrow_mut() = Some(Box::new(move |name, args| {
                    if name == "assistant-systemctl" {
                        return Ok(json!("workspace-command"));
                    }
                    assert_eq!(name, "workspace-command");
                    assert_eq!(args[0], "/usr/bin/systemctl");
                    Ok(json!({"success":success,"stderr":"Created symlink"}))
                }));
            });
            assert_eq!(run(&["enable", UNITS[0]]).is_ok(), success);
        }
        assert!(CHECK.contains(veg_common::DEFAULT_MODEL));
    }
    #[test]
    fn catalog_digest_and_local_artifact_drift_refusal() {
        let _fixture = Fixture::new();
        let mut manifest: Value = serde_json::from_slice(include_bytes!(
            "../../../recipes/opencode-operator/manifest.json"
        ))
        .unwrap();
        manifest["artifacts"]
            .as_array_mut()
            .unwrap()
            .retain(|a| a["url"].is_null());
        let bytes = serde_json::to_vec(&manifest).unwrap();
        let digest = digest_hex(&bytes);
        let entry = catalog_entry_with(&bytes, &digest).unwrap();
        assert_eq!(entry.sha256, digest);
        assert_eq!(fs::read(entry.path.join("manifest.json")).unwrap(), bytes);
        assert!(catalog_entry_with(&bytes, &"0".repeat(64)).is_err());
        manifest["artifacts"][0]["sha256"] = json!("0".repeat(64));
        let drift = serde_json::to_vec(&manifest).unwrap();
        assert_eq!(
            catalog_entry_with(&drift, &digest_hex(&drift)).unwrap_err(),
            "built-in recipe drift"
        );
    }
    #[test]
    fn delivery_systemctl_warnings_require_success_and_check_fails_closed() {
        for failed_command in ["", "enable", "restart"] {
            let _fixture = Fixture::new();
            crate::panic::EFFECT.with(|r| {
                *r.borrow_mut() = Some(Box::new(move |name, args| {
                    assert_eq!(name, "assistant-incus");
                    if args[0] == "file" {
                        return Ok(json!(""));
                    }
                    let success = args[4] != failed_command;
                    Ok(json!({"success":success,"stderr":"Created symlink"}))
                }));
            });
            assert_eq!(
                deliver_token("synthetic").is_ok(),
                failed_command.is_empty()
            );
            assert!(command(&["exec", "op-operator", "--", "python3", "-c", CHECK], None).is_err());
        }
        // The acceptance probe also rejects a nonzero exit without diagnostics.
        let _fixture = Fixture::new();
        crate::panic::EFFECT
            .with(|r| *r.borrow_mut() = Some(Box::new(|_, _| Ok(json!({"success":false})))));
        assert!(command(&["exec", "op-operator", "--", "python3", "-c", CHECK], None).is_err());
    }

    struct Fixture(tempfile::TempDir);
    impl Fixture {
        fn new() -> Self {
            let d = tempfile::tempdir().unwrap();
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(d.path().into()));
            fs::create_dir_all(path("/etc/vegetableos/broker")).unwrap();
            fs::write(path("/etc/vegetableos/role"), "hub").unwrap();
            fs::write(path("/etc/vegetableos/broker/config.json"), b"route").unwrap();
            progress("installing").unwrap();
            atomic(
                &path(ROOT).join("model-digest"),
                digest_hex(b"route").as_bytes(),
                0o600,
            )
            .unwrap();
            fs::write(path(ROOT).join("token-hash"), "current-hash").unwrap();
            Self(d)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            assert!(self.0.path().exists());
            crate::panic::EFFECT.with(|r| *r.borrow_mut() = None);
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        }
    }
    fn effects(fail: &'static str) -> std::rc::Rc<std::cell::RefCell<Vec<(String, Value)>>> {
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let captured = calls.clone();
        crate::panic::EFFECT.with(|r| {
            *r.borrow_mut() = Some(Box::new(move |name, args| {
                captured.borrow_mut().push((name.into(), args.clone()));
                if name == fail
                    || (name == "assistant-incus"
                        && args.to_string().contains("python3")
                        && ["API", "fleet", "Codex"].contains(&fail))
                {
                    return Err("transient".into());
                }
                Ok(match name {
                    "assistant-contract" => json!(fail != "violation"),
                    "drop-status" => json!(false),
                    "assistant-incus" => json!("present"),
                    "broker-request" if args["command"] == "binding_hash_live" => json!("true"),
                    "broker-request" if args["command"] == "issue_first_party" => {
                        json!("new-token")
                    }
                    "broker-request" => json!("ok"),
                    _ => Value::Null,
                })
            }));
        });
        calls
    }
    #[test]
    fn activation_probes_gate_ingress_and_failure_revokes() {
        for probe in ["API", "fleet", "Codex", ""] {
            let _fixture = Fixture::new();
            fs::write(path(ROOT).join("accepted"), b"previous acceptance").unwrap();
            let calls = effects(probe);
            let result = activate(&BTreeMap::new());
            assert_eq!(result.is_ok(), probe.is_empty());
            let calls = calls.borrow();
            let enabled = calls.iter().any(|(n, v)| {
                n == "assistant-systemctl" && *v == json!(["enable", "--now", UNITS[2]])
            });
            assert_eq!(enabled, probe.is_empty());
            let revoked = calls
                .iter()
                .any(|(n, v)| n == "broker-request" && v["command"] == "invalidate_workspace");
            assert_eq!(revoked, !probe.is_empty());
            assert_eq!(path(ROOT).join("accepted").exists(), probe.is_empty());
            assert!(!calls.iter().any(|(n, _)| n == "assistant-reload"));
        }
    }
    #[test]
    fn renewal_busy_and_transient_conditions_preserve_working_install() {
        let _fixture = Fixture::new();
        let calls = effects("");
        let lock = crate::workspace::operation_lock().unwrap();
        renew_locked().unwrap();
        assert!(calls.borrow().is_empty());
        drop(lock);
        for fail in [
            "broker-request",
            "ensure_operator",
            "start_operator",
            "assistant-contract",
            "assistant-incus",
        ] {
            let calls = effects(fail);
            renew_locked().unwrap();
            assert!(path(ROOT).join("model-digest").exists());
            assert!(
                !calls
                    .borrow()
                    .iter()
                    .any(|(n, v)| n == "broker-request" && v["command"] == "invalidate_workspace")
            );
        }
        fs::write(crate::panic::test_root().unwrap().join("panic.json"), b"{}").unwrap();
        let calls = effects("");
        renew_locked().unwrap();
        assert!(path(ROOT).join("model-digest").exists());
        assert!(calls.borrow().is_empty());
    }
    #[test]
    fn renewal_only_near_expiry_replaces_and_revokes_previous_hash() {
        let _fixture = Fixture::new();
        let calls = effects("");
        fs::write(path(ROOT).join("token-expires"), (now() + 7201).to_string()).unwrap();
        renew().unwrap();
        assert!(!calls.borrow().iter().any(|(n, v)| (n == "assistant-incus"
            && v.to_string().contains("restart"))
            || (n == "broker-request" && v["command"] == "issue_first_party")));
        for unit in &UNITS[..2] {
            assert!(
                calls
                    .borrow()
                    .iter()
                    .any(|(n, v)| n == "assistant-systemctl" && *v == json!(["start", unit]))
            );
        }
        fs::write(path(ROOT).join("token-expires"), (now() + 7199).to_string()).unwrap();
        fs::write(path(ROOT).join("token-hash"), "old-hash").unwrap();
        renew().unwrap();
        let calls = calls.borrow();
        let delivered = calls
            .iter()
            .position(|(n, v)| n == "assistant-incus" && v[0] == "file")
            .unwrap();
        let revoked = calls
            .iter()
            .position(|(n, v)| {
                n == "broker-request" && v == &json!({"command":"revoke","hash":"old-hash"})
            })
            .unwrap();
        assert!(revoked > delivered);
        assert_eq!(
            fs::read_to_string(path(ROOT).join("token-hash")).unwrap(),
            digest_hex(b"new-token")
        );
    }
    #[test]
    fn panic_revoked_token_recovers_on_next_renewal_despite_future_expiry() {
        let _fixture = Fixture::new();
        progress("loading hub credential").unwrap();
        fs::write(path(ROOT).join("accepted"), b"checked").unwrap();
        fs::write(
            path(ROOT).join("token-expires"),
            (now() + 86400).to_string(),
        )
        .unwrap();
        // Panic then thaw leaves the guest file/expiry intact but clears broker bindings.
        let live = std::rc::Rc::new(std::cell::Cell::new(false));
        let issued = std::rc::Rc::new(std::cell::Cell::new(0));
        let (bound, count) = (live.clone(), issued.clone());
        crate::panic::EFFECT.with(|r| {
            *r.borrow_mut() = Some(Box::new(move |name, args| {
                Ok(match name {
                    "assistant-contract" => json!(true),
                    "drop-status" => json!(false),
                    "assistant-incus" => json!("present"),
                    "broker-request" if args["command"] == "binding_hash_live" => {
                        json!(bound.get().to_string())
                    }
                    "broker-request" if args["command"] == "issue_first_party" => {
                        count.set(count.get() + 1);
                        bound.set(true);
                        json!("replacement-token")
                    }
                    "broker-request" => json!("ok"),
                    _ => Value::Null,
                })
            }));
        });
        assert_eq!(status().unwrap()["reason"], "starting/recovering, retrying");
        renew_locked().unwrap();
        assert_eq!(issued.get(), 1);
        assert_eq!(
            fs::read_to_string(path(ROOT).join("token-hash")).unwrap(),
            digest_hex(b"replacement-token")
        );
        assert_eq!(status().unwrap()["state"], "ready");
        renew_locked().unwrap();
        assert_eq!(issued.get(), 1);
    }
    #[test]
    fn deferred_revocation_retries_without_restarting_new_operator() {
        let _fixture = Fixture::new();
        fs::write(
            path(ROOT).join("token-expires"),
            (now() + 86400).to_string(),
        )
        .unwrap();
        fs::write(path(ROOT).join("previous-token-hash"), "old-hash").unwrap();
        effects("broker-request");
        renew_locked().unwrap();
        assert!(path(ROOT).join("previous-token-hash").exists());
        assert!(path(ROOT).join("model-digest").exists());
        let calls = effects("");
        renew_locked().unwrap();
        assert!(!path(ROOT).join("previous-token-hash").exists());
        assert!(
            !calls
                .borrow()
                .iter()
                .any(|(n, v)| n == "assistant-incus" && v.to_string().contains("restart"))
        );
    }
    #[test]
    fn proven_drift_fails_closed() {
        for violation in ["violation", "digest"] {
            let _fixture = Fixture::new();
            let calls = effects(violation);
            if violation == "digest" {
                fs::write(path("/etc/vegetableos/broker/config.json"), b"changed").unwrap();
            }
            assert!(renew_locked().is_err());
            for unit in UNITS.into_iter().chain(["veg-assistant-renew.timer"]) {
                assert!(
                    calls
                        .borrow()
                        .iter()
                        .any(|(n, v)| n == "assistant-systemctl"
                            && *v == json!(["disable", "--now", unit]))
                );
            }
            assert!(!path(ROOT).join("model-digest").exists());
            assert_eq!(status().unwrap()["state"], "failed");
            assert!(
                calls
                    .borrow()
                    .iter()
                    .any(|(n, v)| n == "broker-request" && v["command"] == "invalidate_workspace")
            );
        }
    }
    #[test]
    fn status_deadline_roles_and_ready_gate() {
        let _fixture = Fixture::new();
        effects("");
        fs::remove_file(path(ROOT).join("status.json")).unwrap();
        assert_eq!(status().unwrap()["state"], "not set up");
        progress("installing").unwrap();
        assert_eq!(status().unwrap()["state"], "setting up");
        let file = fs::File::open(path(ROOT).join("status.json")).unwrap();
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(901))
            .unwrap();
        assert_eq!(status().unwrap()["state"], "failed");
        progress("loading hub credential").unwrap();
        // A status marker alone is insufficient without the accepted probes marker.
        assert_eq!(status().unwrap()["state"], "setting up");
        fs::write(path(ROOT).join("accepted"), b"checked").unwrap();
        assert_eq!(status().unwrap()["state"], "ready");
        let file = fs::File::open(path(ROOT).join("status.json")).unwrap();
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_hours(24))
            .unwrap();
        for failure in ["assistant-systemctl", "assistant-incus", "broker-request"] {
            effects(failure);
            let recovering = status().unwrap();
            assert_eq!(recovering["state"], "setting up");
            assert_eq!(recovering["reason"], "starting/recovering, retrying");
            assert!(recovering.get("setup_age_seconds").is_none());
            assert_eq!(recovering["repair_allowed"], true);
        }
        fs::write(path("/etc/vegetableos/role"), "node").unwrap();
        assert_eq!(status().unwrap()["role"], "node");
    }
    #[test]
    fn interrupted_repair_clears_acceptance_before_renewal() {
        let _fixture = Fixture::new();
        fs::write(path(ROOT).join("accepted"), b"checked").unwrap();
        let calls = effects("API");
        assert!(activate_inner(&BTreeMap::new()).is_err());
        assert!(!path(ROOT).join("accepted").exists());
        assert!(
            !calls
                .borrow()
                .iter()
                .any(|(n, v)| n == "assistant-systemctl"
                    && (*v == json!(["enable", "--now", UNITS[2]])
                        || *v == json!(["start", UNITS[2]])))
        );
        progress("starting operator").unwrap();
        fs::File::open(path(ROOT).join("status.json"))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(901))
            .unwrap();
        assert_eq!(status().unwrap()["state"], "failed");
    }
    #[test]
    fn accepted_recovery_allows_repair_after_thirty_minutes() {
        let _fixture = Fixture::new();
        fs::write(path(ROOT).join("accepted"), b"checked").unwrap();
        progress("loading hub credential").unwrap();
        effects("assistant-incus");
        for (age, allowed) in [(0, false), (1799, false), (1800, true), (86400, true)] {
            fs::File::open(path(ROOT).join("status.json"))
                .unwrap()
                .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age))
                .unwrap();
            let value = status().unwrap();
            assert_eq!(value["state"], "setting up");
            assert_eq!(value["repair_allowed"], allowed);
        }
    }
    #[test]
    fn invalid_password_has_closed_reason_and_repair_replaces_it() {
        let _fixture = Fixture::new();
        let directory = path("/etc/vegetableos/assistant");
        fs::create_dir_all(&directory).unwrap();
        let p = path(PASSWORD);
        fs::write(&p, b"synthetic-invalid-secret").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        let reason = status().unwrap()["reason"].as_str().unwrap().to_owned();
        assert_eq!(reason, "unsafe assistant password; Set up to repair");
        repair_password(&p, fs::metadata(&p).unwrap().uid()).unwrap();
        assert_eq!(fs::metadata(&p).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read(&p).unwrap().len(), 64);
        fs::write(&p, b"bad").unwrap();
        repair_password(&p, fs::metadata(&p).unwrap().uid()).unwrap();
        assert_eq!(fs::read(&p).unwrap().len(), 64);
    }
    #[test]
    fn enables_channel_and_proxies_and_schedules_credential_reload() {
        let expected = [
            ("assistant-systemctl", json!(["daemon-reload"])),
            ("assistant-systemctl", json!(["enable", "--now", UNITS[0]])),
            ("assistant-systemctl", json!(["enable", "--now", UNITS[1]])),
            ("assistant-systemctl", json!(["enable", "--now", UNITS[2]])),
            (
                "assistant-reload",
                json!([
                    "--quiet",
                    "--unit=veg-assistant-hub-reload",
                    "--collect",
                    "--on-active=10s",
                    "/usr/bin/systemctl",
                    "restart",
                    "vegetableos-hub.service"
                ]),
            ),
        ];
        let mut index = 0;
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, args| {
                assert_eq!((name, args), (expected[index].0, expected[index].1.clone()));
                index += 1;
                Ok(Value::Null)
            }));
        });
        enable_proxies().unwrap();
        run(&["enable", "--now", UNITS[2]]).unwrap();
        reload_hub().unwrap();
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn signed_contract_binds_route_assets_credentials_and_lifecycle() {
        let c = contract("config-digest");
        assert_eq!(c["model"], veg_common::DEFAULT_MODEL);
        assert_eq!(c["task"], "assistant");
        assert_eq!(c["ttl_seconds"], 86400);
        assert_eq!(c["channel_sha256"], digest_hex(CHANNEL));
        assert_eq!(c["unit_sha256"], digest_hex(channel_unit().as_bytes()));
        assert_eq!(c["renew_unit_sha256"], digest_hex(RENEW_UNIT.as_bytes()));
        assert_eq!(c["renew_timer_sha256"], digest_hex(RENEW_TIMER.as_bytes()));
        assert_eq!(c["host_directory"], ROOT);
        assert_eq!(c["host_directory_mode"], "0700");
        assert_eq!(c["check_sha256"], digest_hex(CHECK.as_bytes()));
        assert_eq!(
            c["password"],
            json!({"path":PASSWORD,"generate":"csprng-32-bytes-hex","mode":"0600","owner":"root"})
        );
        assert_eq!(c["services"], json!(UNITS));
        assert_eq!(c["hub_reload"], "delayed-systemd-restart");
        assert_eq!(
            c["renewal"],
            "five-minute-check-rotate-under-two-hours-exact-model-digest"
        );
        assert_eq!(c["fleet_credential_reference"], FLEET);
        assert_ne!(c, contract("changed-config-digest"));
        assert_eq!(c.as_object().unwrap().len(), 20);
        assert!(!c.to_string().contains("access_client_secret"));
    }
    #[test]
    fn canonical_operation_parameters_include_every_host_binding_and_drift() {
        let mut p = veg_node::changes::Prepared { diff: serde_json::from_value(json!({"workspace":"assistant","recipe":"opencode-operator","recipe_digest":"pin","egress":[],"ports":[4096],"runtime":null,"egress_expires_utc":null,"credential_types":["broker-task-token"],"skills":[],"mcp":["fleet"],"previous":"prior","provisioning":{"assistant":contract("old")}})).unwrap(), recipe:None, skills:BTreeMap::new(), free:false };
        let before = p.parameters().unwrap();
        assert_eq!(before.len(), 2);
        assert_eq!(
            serde_json::from_str::<Value>(&before["request"]).unwrap(),
            json!({"workspace":"assistant","recipe":"opencode-operator","skill":null})
        );
        let diff: Value = serde_json::from_str(&before["canonical_diff"]).unwrap();
        assert_eq!(diff["provisioning"]["assistant"], contract("old"));
        p.diff.provisioning = Some(json!({"assistant":contract("changed")}));
        assert_ne!(before, p.parameters().unwrap());
        p.diff.provisioning = None;
        assert_ne!(before, p.parameters().unwrap());
    }
    #[test]
    fn password_is_private_random_persistent_and_never_returned() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("password");
        let uid = fs::metadata(d.path()).unwrap().uid();
        assert_eq!(password(&p, uid), Ok(()));
        let a = fs::read(&p).unwrap();
        assert_eq!(a.len(), 64);
        assert_eq!(fs::metadata(&p).unwrap().mode() & 0o777, 0o600);
        password(&p, uid).unwrap();
        assert_eq!(a, fs::read(&p).unwrap());
        let q = d.path().join("other");
        password(&q, uid).unwrap();
        assert_ne!(a, fs::read(q).unwrap());
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(password(&p, uid).unwrap_err(), "unsafe assistant password");
    }
}
