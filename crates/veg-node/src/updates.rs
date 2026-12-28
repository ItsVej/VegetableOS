//! Root-owned update state. No executable, registry or egress input comes from a guest.
use crate::workspace as ws;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
use veg_common::{authz::Operation, updates::Target};
const STATE: &str = "/var/lib/vegetableos/update.json";
const STAGE: &str = "vegetableos-update-stage.service";
pub(crate) fn command(program: &str, args: &[&str]) -> Result<String, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(program, json!(args)) {
        return result?
            .as_str()
            .map(str::to_owned)
            .ok_or("invalid test output".into());
    }
    let limit = match args {
        // A question that gets no answer must not use up the time for a verdict on an update.
        ["status" | "is-active", ..] => "60",
        // Some gigabytes over a slow connection.
        ["switch", ..] => "10800",
        _ => "840",
    };
    let output = std::process::Command::new("/usr/bin/timeout")
        .args(["--signal=KILL", limit, program])
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin")
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!("update command failed: {program}"));
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}
fn verified_target() -> Result<Target, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("verified-target", Value::Null) {
        return serde_json::from_value(result?).map_err(|e| e.to_string());
    }
    veg_common::updates::check(&source()?)
}
fn source() -> Result<String, String> {
    let path = Path::new("/etc/vegetableos/update-source");
    if !path.exists() {
        return Ok(veg_common::updates::DEFAULT_SOURCE.into());
    }
    crate::init::safe_path(path)?;
    Ok(fs::read_to_string(path)
        .map_err(|e| e.to_string())?
        .trim()
        .into())
}
fn bootc_status() -> Result<Value, String> {
    serde_json::from_str(&command("/usr/bin/bootc", &["status", "--json"])?)
        .map_err(|e| e.to_string())
}
fn booted() -> Result<String, String> {
    Ok(veg_common::updates::booted_digest(&bootc_status()?)?.into())
}
fn state_path(name: &str) -> Result<std::path::PathBuf, String> {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return Ok(root.join(name));
    }
    let path = Path::new(STATE).with_file_name(name);
    crate::init::safe_path(&path)?;
    Ok(path)
}
fn read() -> Result<Value, String> {
    let path = state_path("update.json")?;
    if !path.exists() {
        return Ok(json!({"state":"available"}));
    }
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
fn save(value: &Value) -> Result<(), String> {
    save_at("update.json", value)
}
fn save_at(name: &str, value: &Value) -> Result<(), String> {
    let path = state_path(name)?;
    let parent = path.parent().ok_or("missing parent")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(value.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(&path).map_err(|e| e.to_string())?;
    fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
// Compare arbitrary-size numeric identifiers without integer overflow.
fn numeric_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}
fn semver(tag: &str) -> Option<([&str; 3], Vec<&str>)> {
    let version = tag.strip_prefix('v')?;
    let identifiers = |s: &str| {
        !s.is_empty()
            && s.split('.').all(|id| {
                !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
    };
    let version = if let Some((v, build)) = version.split_once('+') {
        if !identifiers(build) {
            return None;
        }
        v
    } else {
        version
    };
    let (core, pre) = version
        .split_once('-')
        .map_or((version, None), |(v, p)| (v, Some(p)));
    let core: [&str; 3] = core.split('.').collect::<Vec<_>>().try_into().ok()?;
    let number = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if !core
        .iter()
        .all(|s| number(s) && (s.len() == 1 || !s.starts_with('0')))
    {
        return None;
    }
    let pre = match pre {
        Some(p) if identifiers(p) => p.split('.').collect::<Vec<_>>(),
        Some(_) => return None,
        None => Vec::new(),
    };
    if pre
        .iter()
        .any(|s| number(s) && s.len() > 1 && s.starts_with('0'))
    {
        return None;
    }
    Some((core, pre))
}
fn version_cmp(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let (ac, ap) = semver(a)?;
    let (bc, bp) = semver(b)?;
    for (a, b) in ac.iter().zip(bc.iter()) {
        let c = numeric_cmp(a, b);
        if c != Ordering::Equal {
            return Some(c);
        }
    }
    if ap.is_empty() || bp.is_empty() {
        return Some(ap.is_empty().cmp(&bp.is_empty()));
    }
    for (a, b) in ap.iter().zip(bp.iter()) {
        let an = a.bytes().all(|c| c.is_ascii_digit());
        let bn = b.bytes().all(|c| c.is_ascii_digit());
        let c = match (an, bn) {
            (true, true) => numeric_cmp(a, b),
            (false, false) => a.cmp(b),
            _ => bn.cmp(&an),
        };
        if c != Ordering::Equal {
            return Some(c);
        }
    }
    Some(ap.len().cmp(&bp.len()))
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct InstalledRelease {
    tag: String,
    image_digest: String,
    created: String,
}
fn installed_release() -> Result<Option<InstalledRelease>, String> {
    let path = state_path("installed-release.json")?;
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
// Only called with a locally verified target and an observed matching booted digest.
fn remembered(target: &Target) -> Result<bool, String> {
    // A republished tag for the same image must never lower the known version floor.
    Ok(installed_release()?.is_some_and(|old| {
        old.image_digest == target.image_digest
            && !(semver(&old.tag).is_none() && semver(&target.version).is_some())
            && version_cmp(&target.version, &old.tag) != Some(std::cmp::Ordering::Greater)
    }))
}
fn remember_release(target: &Target) -> Result<(), String> {
    if remembered(target)? {
        return Ok(());
    }
    save_at(
        "installed-release.json",
        &json!(InstalledRelease {
            tag: target.version.clone(),
            image_digest: target.image_digest.clone(),
            created: target.created.clone(),
        }),
    )
}
fn refusal(target: &Target, status: &Value) -> Result<Option<&'static str>, String> {
    let current = veg_common::updates::booted_digest(status)?;
    if current == target.image_digest {
        return Ok(Some("already installed"));
    }
    if let Some(installed) = installed_release()?.filter(|r| r.image_digest == current) {
        return Ok(match version_cmp(&target.version, &installed.tag) {
            Some(std::cmp::Ordering::Greater) => None,
            Some(std::cmp::Ordering::Less) => Some("older than the installed release"),
            Some(std::cmp::Ordering::Equal) => Some("same version as the installed release"),
            None => Some("cannot parse release version"),
        });
    }
    let timestamp = status
        .pointer("/status/booted/image/timestamp")
        .and_then(Value::as_str);
    if !target.newer_than(timestamp) {
        return Ok(Some(
            if timestamp.is_none_or(|t| !veg_common::release::valid_created(t)) {
                "cannot read this machine's image time"
            } else {
                "not newer than this machine's image"
            },
        ));
    }
    Ok(None)
}
fn require_newer(target: &Target) -> Result<(), String> {
    let status: Value = serde_json::from_str(&command("/usr/bin/bootc", &["status", "--json"])?)
        .map_err(|e| e.to_string())?;
    match refusal(target, &status)? {
        Some(reason) => Err(reason.into()),
        None => Ok(()),
    }
}
fn audit(step: &str, digest: Option<String>) -> Result<(), String> {
    use veg_common::ledger::{DecisionOutcome, Ledger, Payload, RuleCode, Trust};
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("audit", json!({"step":step,"digest":digest})) {
        return result.map(|_| ());
    }
    let node = crate::approve::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?;
    Ledger::open(Path::new(veg_common::ledger::DEFAULT_PATH))?.append(
        &node,
        "updates",
        Trust::Trusted,
        Payload::Decision {
            task: "host".into(),
            outcome: if step.ends_with("failed") || step.ends_with("refused") {
                DecisionOutcome::Deny
            } else {
                DecisionOutcome::Allow
            },
            rule: RuleCode::WithinPolicy,
            detail: Some(step.into()),
            reservation: None,
            request: "fleet-update".into(),
            operation_digest: digest,
        },
        None,
    )?;
    Ok(())
}
pub(crate) fn check() -> Result<Value, String> {
    let target = verified_target()?;
    let status = bootc_status()?;
    let current = veg_common::updates::booted_digest(&status)?;
    let current_version = status
        .pointer("/status/booted/image/version")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    if current == target.image_digest && !remembered(&target)? {
        match ws::operation_lock() {
            Ok(_lock) => remember_release(&target)?,
            Err(e) if e == ws::BUSY => {} // Retry recording on the next idle check.
            Err(e) => return Err(e),
        }
    }
    let reason = refusal(&target, &status)?;
    let progress = read()?;
    let mut result = json!({"current_digest":current,"current_version":current_version,"available":reason.is_none(),"reason":reason,"target":target,"progress":progress,"checked_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs()});
    if reason.is_none() {
        result["preflight"] = preflight();
    }
    Ok(result)
}
/// Advisory, lock-free view of what the restart would refuse or interrupt. The
/// apply worker still enforces the real checks; this only lets the owner see a
/// blocker before spending a passkey approval.
fn preflight() -> Value {
    preflight_from(
        ws::allocations().map(|a| a.into_iter().map(|(name, _)| name).collect()),
        ws::get_instance,
        crate::windows_workspace::running(),
        crate::panic::allow_operations().is_err(),
    )
}
fn preflight_from(
    allocations: Result<Vec<String>, String>,
    mut inspect: impl FnMut(&str) -> Result<Option<Value>, String>,
    windows: Result<Vec<String>, String>,
    frozen_node: bool,
) -> Value {
    let (mut blockers, mut will_stop) = (Vec::new(), Vec::new());
    match allocations {
        Ok(allocations) => {
            for workspace in allocations {
                let code = match inspect(&workspace) {
                    Ok(None) => continue,
                    Ok(Some(instance)) => match instance["status_code"].as_u64() {
                        Some(102) => continue,
                        Some(103) => {
                            will_stop.push(workspace);
                            continue;
                        }
                        Some(110) => "workspace_frozen",
                        _ => "workspace_busy",
                    },
                    Err(_) => "workspace_unreadable",
                };
                blockers.push(json!({"code":code,"workspace":workspace}));
            }
        }
        Err(_) => blockers.push(json!({"code":"workspaces_unreadable"})),
    }
    match windows {
        Ok(names) => will_stop.extend(names),
        Err(_) => blockers.push(json!({"code":"windows_busy"})),
    }
    if frozen_node {
        blockers.push(json!({"code":"frost"}));
    }
    json!({"blockers":blockers,"will_stop":will_stop})
}
#[test]
fn preflight_reports_blockers_and_workspaces_that_will_stop() {
    let names = || {
        Ok(["gone", "idle", "busy", "cold", "moving", "broken"]
            .map(String::from)
            .to_vec())
    };
    let inspect = |name: &str| match name {
        "gone" => Ok(None),
        "idle" => Ok(Some(json!({"status_code":102}))),
        "busy" => Ok(Some(json!({"status_code":103}))),
        "cold" => Ok(Some(json!({"status_code":110}))),
        "moving" => Ok(Some(json!({"status_code":106}))),
        _ => Err("incus unavailable".into()),
    };
    let report = preflight_from(names(), inspect, Ok(vec!["win".into()]), false);
    assert_eq!(report["will_stop"], json!(["busy", "win"]));
    assert_eq!(
        report["blockers"],
        json!([
            {"code":"workspace_frozen","workspace":"cold"},
            {"code":"workspace_busy","workspace":"moving"},
            {"code":"workspace_unreadable","workspace":"broken"}
        ])
    );
    let report = preflight_from(Err("x".into()), inspect, Err("y".into()), true);
    assert_eq!(
        report["blockers"],
        json!([{"code":"workspaces_unreadable"},{"code":"windows_busy"},{"code":"frost"}])
    );
}
pub(crate) fn prepare(nodes: &[String]) -> Result<Value, String> {
    if nodes.is_empty()
        || nodes.len() > 64
        || nodes.windows(2).any(|w| w[0] >= w[1])
        || nodes.iter().any(|n| !veg_common::validation::valid_team(n))
    {
        return Err("invalid update selection".into());
    }
    let target = verified_target()?;
    let parameters = BTreeMap::from([
        (
            "nodes".into(),
            serde_json::to_string(nodes).map_err(|e| e.to_string())?,
        ),
        ("version".into(), target.version),
        ("manifest_digest".into(), target.manifest_digest),
        ("image_digest".into(), target.image_digest),
    ]);
    let op = crate::approve::enrolled_store()?
        .issue_update(parameters)
        .map_err(|e| e.to_string())?;
    audit(
        "approval_requested",
        Some(veg_common::identity::hex(&op.digest())),
    )?;
    Ok(json!({"operation":op,"digest":veg_common::identity::hex(&op.digest())}))
}
fn matching(op: &Operation, target: &Target) -> Result<(), String> {
    if op.parameters.len() != 4
        || op.parameters.get("version") != Some(&target.version)
        || op.parameters.get("manifest_digest") != Some(&target.manifest_digest)
        || op.parameters.get("image_digest") != Some(&target.image_digest)
    {
        return Err("approved release does not match verified manifest".into());
    }
    Ok(())
}
pub(crate) fn consume(body: &str) -> Result<Value, String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Approval {
        operation: Operation,
        assertion: Value,
    }
    let a: Approval = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let _lock = ws::operation_lock_within(std::time::Duration::from_secs(20))?;
    crate::panic::allow_operations()?;
    let current = read()?;
    let target = verified_target()?;
    // An update that ended early can be replaced, but not a download or a restart that goes on.
    let ended = matches!(
        current["state"].as_str(),
        Some("staged" | "failed" | "undo_failed")
    );
    if current["pending_health"] == true && !(ended && current["boot_id"] == boot_id()?) {
        return Err("previous update health is still pending".into());
    }
    matching(&a.operation, &target)?;
    require_newer(&target)?;
    let mut record = json!({});
    if let Some(stopped) = current.get(RESTART) {
        record[RESTART] = stopped.clone(); // The earlier attempt already stopped these.
    }
    consume_assertion(&a.operation, &a.assertion)?;
    // From here on no health check waits for it, so no restart may activate it.
    discard("staged")?;
    record_consumed(record, &target, &a.operation)
}
fn consume_assertion(operation: &Operation, assertion: &Value) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(
        "consume-update",
        json!({"operation":operation,"assertion":assertion}),
    ) {
        return result.map(|_| ());
    }
    crate::approve::enrolled_store()?
        .consume_update(
            operation,
            &serde_json::from_value(assertion.clone()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
}
fn record_consumed(
    mut record: Value,
    target: &Target,
    operation: &Operation,
) -> Result<Value, String> {
    record["state"] = json!("consumed");
    record["target"] = json!(target);
    record["operation_digest"] = json!(veg_common::identity::hex(&operation.digest()));
    // Persist consumption even if bootc status fails after the assertion is spent.
    save(&record)?;
    audit(
        "approved",
        record["operation_digest"].as_str().map(str::to_owned),
    )?;
    match booted() {
        Ok(digest) => {
            record["previous_digest"] = json!(digest);
            record["state"] = json!("approved");
        }
        Err(e) => {
            record["state"] = json!("failed");
            record["error"] = json!(e);
            save(&record)?;
            audit("consume_failed", None)?;
            return Err(e);
        }
    }
    save(&record)?;
    Ok(record)
}
pub(crate) fn stage() -> Result<Value, String> {
    let done = command("/usr/bin/systemctl", &["start", STAGE]);
    let record = read()?;
    // A long download goes on without holding up this machine's other work; the hub looks again.
    if record["state"] == "approved" && record["pending_health"] == true {
        return Ok(record);
    }
    done.map(|_| record)
}
pub(crate) fn undo() -> Result<Value, String> {
    command(
        "/usr/bin/systemctl",
        &["start", "vegetableos-update-undo.service"],
    )?;
    read()
}
pub(crate) fn apply() -> Result<Value, String> {
    // Periodic jobs hold the lifecycle lock for seconds. Refusing immediately left a
    // freshly staged machine stuck until an unplanned reboot.
    let _lock = ws::operation_lock_within(std::time::Duration::from_secs(20))?;
    let mut record = read()?;
    if record["state"] != "staged" {
        return Err("no approved staged update".into());
    }
    record["state"] = json!("restarting");
    save(&record)?;
    audit(
        "apply_requested",
        record["operation_digest"].as_str().map(str::to_owned),
    )?;
    command(
        "/usr/bin/systemctl",
        &["start", "--no-block", "vegetableos-update-apply.service"],
    )?;
    Ok(json!({"state":"restarting"}))
}
fn holds(target: &Target, slot: &str) -> bool {
    bootc_status()
        .is_ok_and(|status| status["status"][slot]["image"]["imageDigest"] == target.image_digest)
}
/// Remove a version that this machine has but does not run, if there is one. `bootc rollback`
/// also drops a staged version, but changes the boot order.
fn discard(slot: &str) -> Result<(), String> {
    let version = || -> Result<Value, String> {
        let status = bootc_status()?;
        let version = status["status"].get(slot);
        version.cloned().ok_or("staged version unknown".into())
    };
    let found = version()?;
    if found.is_null() {
        return Ok(());
    }
    let id = found["composefs"]["verity"].as_str();
    let id = id.ok_or("staged version unknown")?;
    // An approval on the hub comes here from a sandbox in which bootc cannot write.
    let outside = ["--quiet", "--wait", "--collect", "/usr/bin/bootc"];
    let result = command(
        "/usr/bin/systemd-run",
        &[&outside[..], &["delete-deployment", id]].concat(),
    );
    // It can still fail to tidy up once the version itself is gone.
    match result {
        Err(_) if version().is_ok_and(|left| left.is_null()) => Ok(()),
        result => result.map(drop),
    }
}
fn stage_target(target: &Target) -> Result<(), String> {
    if holds(target, "rollback") {
        // This machine went back from it. bootc refuses to download it again, and starting the
        // old copy would also bring back the settings of that day.
        discard("rollback")?;
    }
    // bootc keeps the layers it has, so trying again goes on where a bad connection broke off.
    let (started, mut attempts) = (std::time::Instant::now(), 5);
    loop {
        let result = command("/usr/bin/bootc", &["switch", &target.image]).map(drop);
        attempts -= 1;
        let tired = attempts == 0 || started.elapsed() >= std::time::Duration::from_hours(1);
        // It can still fail to tidy up once the new version is in place, and then refuses it.
        if result.is_ok() || holds(target, "staged") {
            return Ok(());
        }
        if tired {
            return result;
        }
        #[cfg(not(test))]
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}
/// Whether the next restart leaves this machine as it is.
fn nothing_staged() -> bool {
    bootc_status().is_ok_and(|status| status["status"].get("staged").is_some_and(Value::is_null))
}
// Preflight the whole allocation before pausing any task. Old templates are
// expected between OS updates; missing/stopped VMs need no shutdown.
fn running_for_reboot(
    allocations: Vec<(String, String)>,
    mut inspect: impl FnMut(&str) -> Result<Option<Value>, String>,
) -> Result<Vec<(String, Value)>, String> {
    let mut running = Vec::new();
    for (project, _) in allocations {
        if let Some(instance) = inspect(&project)? {
            match instance["status_code"].as_u64() {
                Some(103) => running.push((project, instance)),
                Some(102) => {}
                Some(110) => return Err("workspace is frozen; thaw it first".into()),
                _ => return Err("workspace is neither stopped nor running; inspect it".into()),
            }
        }
    }
    Ok(running)
}
#[test]
fn reboot_preflight_accepts_missing_stopped_and_old_running_templates() {
    let allocations = || {
        ["missing", "stopped", "old"]
            .map(|p| (p.into(), String::new()))
            .to_vec()
    };
    let running = running_for_reboot(allocations(), |p| {
        Ok(match p {
            "missing" => None,
            "stopped" => Some(json!({"status_code":102})),
            _ => Some(json!({"status_code":103,"config":{"user.veg.template":"old"}})),
        })
    })
    .unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].0, "old");
    assert_eq!(
        running_for_reboot(allocations(), |_| Ok(Some(json!({"status_code":110})))).unwrap_err(),
        "workspace is frozen; thaw it first"
    );
    assert!(running_for_reboot(allocations(), |_| Err("invalid instance".into())).is_err());
}
/// Stop every workspace cleanly, remember what was running and reboot.
fn apply_reboot(record: &mut Value) -> Result<(), String> {
    // Invalidate task bindings before a clean shutdown. Restarted workspaces get fresh ones.
    let allocations = ws::allocations()?;
    let running = running_for_reboot(allocations.clone(), |project| {
        let Some(instance) = ws::get_instance(project)? else {
            return Ok(None);
        };
        if instance["status_code"] == 103 {
            return ws::checked_refresh_instance(project).map(Some);
        }
        Ok(Some(instance))
    })?;
    let windows = crate::windows_workspace::running()?;
    // Remember what this update stops so health can start it again. A
    // retried apply keeps workspaces an earlier attempt already stopped.
    remember_restarts(
        record,
        running.iter().map(|(project, _)| project.clone()).collect(),
        windows.clone(),
    );
    save(record)?;
    for name in windows {
        crate::windows_workspace::set_state(&name, false)?;
    }
    for (project, _) in allocations {
        crate::panic::broker_request(
            &json!({"command":"invalidate_workspace","workspace":project}),
        )?;
    }
    for (project, instance) in running {
        ws::maintenance_stop(&project, &instance)?;
    }
    record["boot_id"] = json!(boot_id()?);
    record["pending_health"] = json!(true);
    save(record)?;
    audit(
        "restarting",
        record["operation_digest"].as_str().map(str::to_owned),
    )?;
    command("/usr/bin/systemctl", &["reboot"])?;
    Ok(())
}
/// The unlocked write below is safe: every other writer holds the lock, the save
/// is an atomic rename, and the hub never undoes the node it is restarting.
fn worker_lock(action: &str) -> Result<ws::OperationLock, String> {
    let wait = std::time::Duration::from_secs(if action == "apply" { 120 } else { 20 });
    ws::operation_lock_within(wait).inspect_err(|e| {
        // A download or restart that never started must not look busy forever;
        // record it so a fresh approval can finish the update.
        let busy = match action {
            "apply" => "restarting",
            "stage" | "undo" => "approved", // Undo has already stopped the download.
            _ => return,
        };
        if let Ok(mut record) = read()
            && record["state"] == busy
        {
            record["state"] = json!("failed");
            record["failed_step"] = json!(action);
            record["error"] = json!(e);
            let _ = save(&record);
        }
    })
}
pub(crate) fn worker(action: &str) -> Result<(), String> {
    let mut lock = Some(worker_lock(action)?);
    let mut record = read()?;
    let result = (|| {
        match action {
            "stage" if record["state"] == "approved" => {
                let target = verified_target()?;
                if serde_json::to_value(&target).map_err(|e| e.to_string())? != record["target"] {
                    return Err("release changed after approval".into());
                }
                require_newer(&target)?;
                // Write tracking before bootc can create a deployment (including ambiguous errors).
                record["pending_health"] = json!(true);
                record["boot_id"] = json!(boot_id()?);
                save(&record)?;
                // Workspaces need not wait for the download. Approvals and restarts refuse until it
                // ends, and undo stops it first. Only the list of workspaces to start can change.
                lock.take();
                let staged = stage_target(&target);
                record = read()?;
                staged?;
                record["state"] = json!("staged");
            }
            // The hub undoes every machine of a failed rollout, also one whose attempt is over.
            "undo"
                if record["pending_health"] != true
                    && record["state"] != "approved"
                    && !(record["state"] == "failed" && record["failed_step"] == "stage") =>
            {
                return Ok(());
            }
            "undo" => {
                if record["pending_health"] == true {
                    if matches!(
                        record["state"].as_str(),
                        Some("restarting" | "rollback_requested")
                    ) {
                        return Err("this machine is already restarting".into());
                    }
                    discard("staged")?;
                }
                record["pending_health"] = json!(false);
                record["state"] = json!("stage_undone");
            }
            "apply" if record["state"] == "restarting" => return apply_reboot(&mut record),
            _ => return Err("update worker state refused".into()),
        }
        save(&record)?;
        audit(
            record["state"].as_str().ok_or("missing state")?,
            record["operation_digest"].as_str().map(str::to_owned),
        )
    })();
    if let Err(e) = &result {
        if action == "stage" && record["state"] == "approved" && nothing_staged() {
            // The download failed: nothing waits for a restart, and the owner can simply try again.
            record["pending_health"] = json!(false);
        }
        record["error"] = json!(e);
        record["failed_step"] = json!(action);
        record["state"] = json!(if action == "undo" {
            "undo_failed"
        } else {
            "failed"
        });
        save(&record)?;
        audit("failed", None)?;
    }
    result
}
/// Whether the hub's model route should be up. It never starts before the owner signs in to it,
/// or while the safety switch is on (vegetableos-model-route.service).
fn models_ready() -> bool {
    let root = crate::trial::root();
    root.join("var/lib/vegetableos/cliproxyapi/ready").exists()
        && !root.join("var/lib/vegetableos/panic.json").exists()
        && fs::read(root.join("etc/vegetableos/broker/config.json"))
            .ok()
            .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
            .is_some_and(|config| config["route"] == "subscription")
}
fn critical_units_active() -> bool {
    let hub = crate::t3_access::is_hub();
    // Incus never starts without a workspace pool, and the broker listens on its bridge.
    let workspaces = crate::pool::exists();
    // is-active with several units succeeds if ANY unit is active.
    [
        ("vegetableos-fleet-agent.service", true),
        ("vegetableos-node-control.socket", true),
        ("incus.service", workspaces),
        ("veg-broker.service", workspaces && (!hub || models_ready())),
        // Active means that the hub passed its own check (Type=notify).
        ("vegetableos-hub.service", hub),
    ]
    .iter()
    .all(|(unit, needed)| !needed || command("/usr/bin/systemctl", &["is-active", unit]).is_ok())
}
#[test]
fn a_machine_without_workspaces_can_be_updated() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    crate::panic::EFFECT.with(|f| {
        *f.borrow_mut() = Some(Box::new(|_, args| match args[1].as_str() {
            Some("incus.service" | "veg-broker.service") => Err("inactive".into()),
            _ => Ok(json!("active")),
        }));
    });
    // Nothing answers for Incus here, and nothing needs to.
    assert_eq!(crate::windows_workspace::running(), Ok(Vec::new()));
    assert!(critical_units_active());
    fs::create_dir_all(root.path().join("var/lib/incus/storage-pools/workspaces")).unwrap();
    assert!(crate::windows_workspace::running().is_err());
    assert!(!critical_units_active());
    crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
#[test]
fn a_hub_needs_its_own_service_and_the_model_route_only_once_it_has_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.into()));
    let down = std::rc::Rc::new(std::cell::RefCell::new("veg-broker.service"));
    let inactive = down.clone();
    crate::panic::EFFECT.with(|f| {
        *f.borrow_mut() = Some(Box::new(move |_, args| {
            if args[1] == *inactive.borrow() {
                return Err("inactive".into());
            }
            Ok(json!("active"))
        }));
    });
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    fs::create_dir_all(root.join("var/lib/incus/storage-pools/workspaces")).unwrap();
    assert!(!critical_units_active(), "a member's workspaces need it");
    write("etc/vegetableos/role", "hub\n");
    assert!(critical_units_active(), "nobody signed in to a model yet");
    write(
        "etc/vegetableos/broker/config.json",
        r#"{"route":"subscription"}"#,
    );
    write("var/lib/vegetableos/cliproxyapi/ready", "");
    assert!(!critical_units_active());
    write("var/lib/vegetableos/panic.json", "{}");
    assert!(critical_units_active(), "the safety switch keeps it off");
    *down.borrow_mut() = "vegetableos-hub.service";
    assert!(!critical_units_active());
    crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
#[test]
fn one_inactive_critical_unit_refuses_healthy_rollback() {
    crate::panic::EFFECT.with(|f| {
        *f.borrow_mut() = Some(Box::new(|name, args| {
            assert_eq!(name, "/usr/bin/systemctl");
            if args == json!(["is-active", "vegetableos-node-control.socket"]) {
                Err("inactive socket".into())
            } else {
                Ok(json!("active"))
            }
        }));
    });
    assert!(!critical_units_active());
    crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
}
/// Whether this machine does its job: its services run, and it can reach the hub.
fn working() -> bool {
    critical_units_active() && crate::hub_watch::answers()
}
/// Wait until a check passes and keeps passing: a service that crashes in a loop is up at times.
fn settles(mut check: impl FnMut() -> bool) -> bool {
    use std::time::{Duration, Instant};
    let (hold, patience) = if cfg!(test) {
        (Duration::ZERO, Duration::ZERO)
    } else {
        (Duration::from_mins(1), Duration::from_mins(10))
    };
    let deadline = Instant::now() + patience;
    let mut passing: Option<Instant> = None;
    loop {
        if check() {
            if passing.get_or_insert_with(Instant::now).elapsed() >= hold {
                return true;
            }
        } else if Instant::now() >= deadline {
            return false;
        } else {
            passing = None;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}
fn boot_id() -> Result<String, String> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())
}
/// Whether the next start is a new version's first. Only the start that staged a version may
/// give it one: after a failed trial, this machine is back on the old version and stays there.
pub(crate) fn awaits_first_boot() -> Result<bool, String> {
    let record = read()?;
    Ok(record["pending_health"] == true
        && record["state"] != "rollback_requested"
        && record["boot_id"] == boot_id()?)
}
/// Leave a version that does not work. Nothing that goes wrong on the way may keep it running.
fn go_back(record: &Value) -> Result<(), String> {
    let log = |result: Result<(), String>| {
        if let Err(e) = result {
            eprintln!("veg-node: update-health: {e}");
        }
    };
    log(save(record));
    log(audit("rollback_requested", None));
    // Asking bootc twice would select the failed version again.
    if !crate::trial::armed()
        && !bootc_status().is_ok_and(|status| status["status"]["rollbackQueued"] == true)
    {
        log(command("/usr/bin/bootc", &["rollback"]).map(drop));
    }
    command("/usr/bin/systemctl", &["reboot"])?;
    // An error, so that systemd asks again if this machine is still running in a while.
    Err("Unhealthy update boot; returning to the previous version".into())
}
pub(crate) fn health() -> Result<(), String> {
    // Most starts follow no update. Whatever is wrong then, going back would not help.
    if match read() {
        Ok(record) => record["pending_health"] != true,
        Err(_) => !crate::trial::armed(),
    } {
        return Ok(());
    }
    // Busy with a workspace: systemd asks again. Never restart in the middle of that.
    let _lock = ws::operation_lock_within(std::time::Duration::from_mins(5))?;
    let mut record = read()?;
    if record["pending_health"] != true {
        return Ok(());
    }
    let id = boot_id()?;
    if record["boot_id"] == id {
        return if record["state"] == "rollback_requested" {
            go_back(&record)
        } else {
            Ok(())
        };
    }
    let rollback = record["state"] == "rollback_requested"
        || (record["previous_digest"] != record["target"]["image_digest"]
            && booted().is_ok_and(|d| record["previous_digest"] == d));
    if rollback {
        // The hub may be down for the same reason, and there is nothing older to return to.
        let healthy = settles(|| {
            booted().is_ok_and(|d| record["previous_digest"] == d) && critical_units_active()
        });
        let status = bootc_status()?;
        if status["status"]["rollbackQueued"] == true
            && veg_common::updates::booted_digest(&status)
                .is_ok_and(|d| record["previous_digest"] == d)
        {
            // The boot loader fell back by itself; make bootc agree, or the next start would
            // try the failed version again.
            command("/usr/bin/bootc", &["rollback"])?;
        }
        if booted().is_ok_and(|d| record["previous_digest"] == d) {
            crate::trial::settle()?;
        } else {
            record["error"] = json!("could not return to the previous version");
        }
        record["state"] = json!(if healthy { "rolled_back" } else { "failed" });
        if !healthy && let Some(fields) = record.as_object_mut() {
            // An unhealthy machine leaves its workspaces stopped for inspection.
            fields.remove(RESTART);
        }
    } else if settles(|| booted().is_ok_and(|d| record["target"]["image_digest"] == d) && working())
    {
        crate::trial::settle()?;
        let remembered = (|| {
            // This root-only target was verified at consume and again at stage.
            // The update source need not still serve it after reboot.
            let target: Target =
                serde_json::from_value(record["target"].clone()).map_err(|e| e.to_string())?;
            if booted()? != target.image_digest {
                return Err("booted image changed".into());
            }
            remember_release(&target)
        })();
        if let Err(e) = remembered {
            record["installed_release_warning"] = json!(e);
        }
        record["state"] = json!("healthy");
    } else {
        record["state"] = json!("rollback_requested");
        record["boot_id"] = json!(id);
        return go_back(&record);
    }
    record["pending_health"] = json!(false);
    save(&record)?;
    audit(record["state"].as_str().ok_or("missing state")?, None)
}
const RESTART: &str = "restart_after_update";
fn remember_restarts(record: &mut Value, workspaces: Vec<String>, windows: Vec<String>) {
    let merge = |key: &str, added: Vec<String>| {
        let mut all = names(&record[RESTART], key);
        for name in added {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        json!(all)
    };
    let (workspaces, windows) = (merge("workspaces", workspaces), merge("windows", windows));
    // Nothing was running: leave no list, so the boot after the update has nothing to do.
    if workspaces.as_array().is_some_and(Vec::is_empty)
        && windows.as_array().is_some_and(Vec::is_empty)
    {
        return;
    }
    record[RESTART] = json!({"workspaces":workspaces,"windows":windows});
}
/// At every boot, after the health check. Each start is the owner start path, with its lock
/// and refusals.
pub(crate) fn resume() -> Result<(), String> {
    let updated = resume_updated();
    resume_running().and(updated)
}
/// Start the workspaces that ran when the machine lost power or was restarted. Incus keeps
/// that; one that the owner, frost or an update stopped is recorded as stopped.
fn resume_running() -> Result<(), String> {
    if !crate::pool::exists() || about_to_restart() {
        return Ok(());
    }
    let instances = crate::incus::api("GET", "/instances?recursion=1", None, false)?;
    let mut waiting: Vec<_> = instances
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter(|instance| {
            // Or its virtual machine died, and the machine restarted before it could start again.
            instance["status_code"] == 102
                && (instance["config"]["volatile.last_state.power"] == "RUNNING"
                    || instance["name"]
                        .as_str()
                        .is_some_and(crate::workspace_return::pending))
        })
        .collect();
    // Once more after the others: a computer that slept meanwhile, or was very busy, can use up
    // the time of a start that has nothing wrong with it.
    for _ in 0..2 {
        waiting.retain(|instance| {
            let name = instance["name"].as_str().unwrap_or_default();
            let Some(status) = start_again(instance, &|| true) else {
                return false;
            };
            eprintln!("veg-node: {name} was running before the restart: start {status}");
            let settled = ["ok", "already_running", "not_found"];
            if settled.iter().any(|s| status == *s) {
                crate::workspace_return::forget(name);
                return false;
            }
            true
        });
    }
    if crate::panic::allow_operations().is_ok() {
        for name in waiting.iter().filter_map(|i| i["name"].as_str()) {
            crate::workspace_return::give_up(name);
        }
    }
    Ok(())
}
pub(crate) fn about_to_restart() -> bool {
    read().is_ok_and(|r| r["state"] == "restarting" || r["state"] == "rollback_requested")
}
/// Refuse automatic workspace upgrades while an OS update is restarting,
/// awaiting its first-boot health check, or rolling back.
pub(crate) fn allow_workspace_upgrade() -> Result<(), String> {
    let record = read()?;
    if record["pending_health"] == true
        || matches!(
            record["state"].as_str(),
            Some("restarting" | "rollback_requested")
        )
    {
        return Err(
            "OS update health check is still pending; refusing automatic workspace upgrade".into(),
        );
    }
    Ok(())
}
/// The owner start path, with its lock and refusals. None for a virtual machine that is not ours.
pub(crate) fn start_again(instance: &Value, wanted: &dyn Fn() -> bool) -> Option<Value> {
    let name = instance["name"].as_str()?;
    let windows = crate::windows_workspace::is_pilot(instance);
    let project = if windows {
        name
    } else {
        name.strip_prefix("ws-")?
    };
    Some(start_patiently(&|| {
        if !wanted() {
            Ok(json!({"status":"withdrawn"}))
        } else if windows {
            crate::windows_workspace::lifecycle("start", project)
        } else {
            ws::lifecycle_if("start", project, wanted)
        }
    }))
}
/// Just after boot the lifecycle lock is often taken, and the model broker may not answer yet.
/// Those pass within half a minute. A workspace that starts and fails must not keep the others off.
fn start_patiently(start: &dyn Fn() -> Result<Value, String>) -> Value {
    let started = std::time::Instant::now();
    let mut status = json!("busy");
    for _ in 0..10 {
        status = start().map_or_else(|_| json!("failed"), |v| v["status"].clone());
        if status != "busy" && status != "refused" && status != "failed"
            || status != "busy" && started.elapsed() >= std::time::Duration::from_secs(30)
        {
            break;
        }
        #[cfg(not(test))]
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    status
}
/// Start the workspaces an update stopped, also if that update never came to its restart.
/// Does nothing without a list; `health()` drops it on a machine that is not well.
fn resume_updated() -> Result<(), String> {
    let lock = || ws::operation_lock_within(std::time::Duration::from_secs(120));
    let (digest, restart) = {
        let _lock = lock()?;
        let mut record = read()?;
        let waiting = matches!(
            record["state"].as_str(),
            Some("restarting" | "rollback_requested")
        );
        if record["pending_health"] == true || waiting || record.get(RESTART).is_none() {
            return Ok(());
        }
        let restart = record[RESTART].clone();
        record["restarted"] = ["workspaces", "windows"]
            .iter()
            .flat_map(|key| names(&restart, key))
            .map(|name| (name, json!("pending")))
            .collect::<serde_json::Map<_, _>>()
            .into();
        save(&record)?;
        (record["operation_digest"].clone(), restart)
    };
    // Only what was tried leaves the list: after a power cut here, the next start does the rest.
    let report = |key: &str, name: &str, status: Value| -> Result<(), String> {
        let _lock = lock()?;
        let mut record = read()?;
        if let Some(list) = record[RESTART][key].as_array_mut() {
            list.retain(|other| other != name);
        }
        if ["workspaces", "windows"]
            .iter()
            .all(|key| names(&record[RESTART], key).is_empty())
            && let Some(fields) = record.as_object_mut()
        {
            fields.remove(RESTART);
        }
        // A later approval owns the record now; never mix this update's results in.
        if record["operation_digest"] == digest && record["restarted"].is_object() {
            record["restarted"][name] = status;
        }
        save(&record)
    };
    for key in ["workspaces", "windows"] {
        for name in names(&restart, key) {
            let status = if key == "windows" {
                start_patiently(&|| crate::windows_workspace::lifecycle("start", &name))
            } else {
                start_patiently(&|| ws::owner_lifecycle("start", &name))
            };
            // One unsaved result must not keep the remaining workspaces stopped.
            if let Err(e) = report(key, &name, status) {
                eprintln!("veg-node: update-resume: {name}: result not saved: {e}");
            }
        }
    }
    audit("workspaces_restarted", digest.as_str().map(str::to_owned))
}
fn names(restart: &Value, key: &str) -> Vec<String> {
    restart[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}
pub(crate) fn packages(project: &str, force: bool) -> Result<Value, String> {
    ws::validate_name(project)?;
    let _lock = ws::operation_lock()?;
    crate::panic::allow_operations()?;
    let target = verified_target()?;
    let template = target
        .workspace_template
        .ok_or("signed release has no workspace template")?;
    let instance = ws::checked_refresh_instance(project)?;
    let binding = crate::snapshot::directory(project)?.join("delivered-binding.json");
    require_idle(binding.exists(), force)?;
    ws::validate_refresh_template(&template)?;
    package_steps(
        || {
            crate::snapshot::capture_for_refresh(
                project,
                if instance["status_code"] == 103 {
                    crate::snapshot::Kind::Change
                } else {
                    crate::snapshot::Kind::Clean
                },
            )?
            .ok_or("checkpoint unavailable")?;
            audit("workspace_checkpoint", None)
        },
        || {
            crate::panic::broker_request(
                &json!({"command":"pause_workspace","workspace":project}),
            )?;
            ws::maintenance_stop(project, &instance)?;
            ws::refresh_template(project, &template)?;
            audit("workspace_packages_updated", None)
        },
    )?;
    Ok(json!({"workspace":project,"state":"healthy","template":template}))
}
fn require_idle(active: bool, force: bool) -> Result<(), String> {
    if active && !force {
        return Err(
            "workspace has active task bindings; stop tasks or force template refresh".into(),
        );
    }
    Ok(())
}
fn package_steps(
    checkpoint: impl FnOnce() -> Result<(), String>,
    upgrade: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    checkpoint()?;
    upgrade()
}
/// The relay treats a top-level `error` as a refused command, so a failed
/// record reports its reason as `last_error` and stays readable data.
pub(crate) fn status() -> Result<Value, String> {
    let mut record = read()?;
    if let Some(error) = record.as_object_mut().and_then(|r| r.remove("error")) {
        record["last_error"] = error;
    }
    Ok(record)
}
#[test]
fn status_reports_failures_as_data() {
    let dir = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
    save(&json!({"state":"failed","error":"workspace is frozen; thaw it first"})).unwrap();
    let record = status().unwrap();
    assert!(record.get("error").is_none());
    assert_eq!(record["last_error"], "workspace is frozen; thaw it first");
    assert_eq!(
        read().unwrap()["error"],
        "workspace is frozen; thaw it first"
    );
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

pub(crate) fn all_packages(force: bool) -> Result<Value, String> {
    let mut rows = Vec::new();
    for (workspace, _) in ws::allocations()? {
        rows.push(match packages(&workspace, force) {
            Ok(v) => v,
            Err(e) => json!({"workspace":workspace,"state":"failed","error":e}),
        });
    }
    Ok(json!(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture_target() -> Target {
        let keys: Vec<veg_common::release::ReleaseKey> =
            serde_json::from_str(include_str!("../../../fixtures/releases/keys.json")).unwrap();
        Target::verified(
            &keys,
            include_bytes!("../../../fixtures/releases/good.json"),
            include_str!("../../../fixtures/releases/good.sig"),
        )
        .unwrap()
    }
    #[test]
    fn semver_precedence_and_validation() {
        use std::cmp::Ordering::{Equal, Less};
        let ordered = [
            "v0.1.0-alpha",
            "v0.1.0-alpha.1",
            "v0.1.0-alpha.beta",
            "v0.1.0-beta",
            "v0.1.0-beta.2",
            "v0.1.0-beta.10",
            "v0.1.0-rc.1",
            "v0.1.0",
            "v0.1.1",
            "v0.2.0",
            "v1.0.0",
        ];
        for (i, a) in ordered.iter().enumerate() {
            assert_eq!(version_cmp(a, a), Some(Equal));
            for b in &ordered[i + 1..] {
                assert_eq!(version_cmp(a, b), Some(Less));
                assert_eq!(version_cmp(b, a), Some(std::cmp::Ordering::Greater));
            }
        }
        assert_eq!(version_cmp("v1.0.0+one", "v1.0.0+two"), Some(Equal));
        assert_eq!(
            version_cmp("v1.0.0-999999999999999999999999999", "v1.0.0-a"),
            Some(Less)
        );
        assert_eq!(
            version_cmp("v999999999999999999999.0.0", "v9999999999999999999999.0.0"),
            Some(Less)
        );
        assert_eq!(version_cmp("v1.0.0-9", "v1.0.0-10"), Some(Less));
        for bad in [
            "1.0.0",
            "v1",
            "v1.0",
            "v1.0.0.0",
            "v01.0.0",
            "v1.00.0",
            "v1.0.00",
            "v1.0.0-01",
            "v1.0.0-",
            "v1.0.0-a..b",
            "v1.0.0+",
            "v1.0.0+a+b",
            "v1.0.0-ä",
            "v1.0.0 a",
            "v1.0.0+..",
        ] {
            assert_eq!(version_cmp(bad, "v1.0.0"), None, "{bad}");
            assert_eq!(version_cmp("v1.0.0", bad), None, "{bad}");
        }
    }
    #[test]
    #[allow(clippy::too_many_lines)] // One fixture exercises all entry points for each refusal.
    fn installed_record_and_update_refusals() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let mut target = fixture_target();
        target.version = "v0.1.0-beta.10".into();
        let mut installed = target.clone();
        installed.version = "v0.1.0-beta.2".into();
        let old_digest = format!("sha256:{}", "c".repeat(64));
        installed.image_digest = old_digest.clone();
        assert!(installed_release().unwrap().is_none());
        remember_release(&installed).unwrap();
        assert_eq!(installed_release().unwrap().unwrap().tag, installed.version);
        assert_eq!(
            fs::metadata(state_path("installed-release.json").unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        let mut malformed = installed.clone();
        malformed.version = "v0.1".into();
        save_at(
            "installed-release.json",
            &json!(InstalledRelease {
                tag: malformed.version,
                image_digest: malformed.image_digest,
                created: malformed.created
            }),
        )
        .unwrap();
        remember_release(&installed).unwrap();
        let held = ws::operation_lock().unwrap();
        let release = installed.clone();
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |name, _| match name {
                "verified-target" => Ok(json!(release)),
                "/usr/bin/bootc" => Ok(json!(
                    json!({"status":{"booted":{"image":{"imageDigest":release.image_digest}}}})
                        .to_string()
                )),
                _ => panic!("unexpected effect: {name}"),
            }));
        });
        assert_eq!(check().unwrap()["reason"], "already installed");
        drop(held);
        let mut lower = installed.clone();
        lower.version = "v0.1.0-beta.1".into();
        remember_release(&lower).unwrap();
        assert_eq!(installed_release().unwrap().unwrap().tag, installed.version);
        // Even a freshly published older tag must refuse by version.
        for (version, digest, timestamp, reason) in [
            (
                "v0.1.0-beta.1",
                old_digest.clone(),
                Some("2000-01-01T00:00:00Z"),
                Some("older than the installed release"),
            ),
            (
                "v0.1.0-beta.2",
                old_digest.clone(),
                None,
                Some("same version as the installed release"),
            ),
            ("v0.1.0-beta.10", old_digest.clone(), None, None),
            (
                "invalid",
                old_digest.clone(),
                None,
                Some("cannot parse release version"),
            ),
            (
                "v0.1.0-beta.10",
                "sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd".into(),
                None,
                Some("cannot read this machine's image time"),
            ),
            (
                "v0.1.0-beta.10",
                "sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd".into(),
                Some("2099-01-01T00:00:00Z"),
                Some("not newer than this machine's image"),
            ),
            (
                "v0.1.0-beta.10",
                target.image_digest.clone(),
                None,
                Some("already installed"),
            ),
        ] {
            target.version = version.into();
            let release = target.clone();
            let status =
                json!({"status":{"booted":{"image":{"imageDigest":digest,"timestamp":timestamp}}}});
            crate::panic::EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |name, args| match name {
                    "verified-target" => Ok(json!(release)),
                    "/usr/bin/bootc" if args == json!(["status", "--json"]) => {
                        Ok(json!(status.to_string()))
                    }
                    "panic_status" => Ok(json!("clear")),
                    "drop-status" => Ok(json!(false)),
                    "audit" => Ok(Value::Null),
                    _ => panic!("unexpected effect before refusal: {name} {args}"),
                }));
            });
            let result = check().unwrap();
            assert_eq!(result["available"], reason.is_none());
            assert_eq!(result["reason"], json!(reason));
            if let Some(reason) = reason {
                let operation = Operation {
                    kind: "os-update".into(),
                    node: "batch".into(),
                    target: "fleet".into(),
                    id: [0; 32],
                    expires: 0,
                    parameters: BTreeMap::from([
                        ("nodes".into(), "[]".into()),
                        ("version".into(), target.version.clone()),
                        ("manifest_digest".into(), target.manifest_digest.clone()),
                        ("image_digest".into(), target.image_digest.clone()),
                    ]),
                };
                // An invalid assertion and no enrolled authz store: reaching consume_update
                // would produce a different error (and could spend a real assertion).
                assert_eq!(
                    consume(&json!({"operation":operation,"assertion":null}).to_string())
                        .unwrap_err(),
                    reason
                );
                save(&json!({"state":"approved","target":target})).unwrap();
                assert_eq!(worker("stage").unwrap_err(), reason);
                assert_ne!(read().unwrap()["pending_health"], true);
            }
        }
        assert_eq!(
            installed_release().unwrap().unwrap().image_digest,
            target.image_digest
        );
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    #[allow(clippy::too_many_lines)] // Keep the stage/reboot/health sequence together.
    fn fleet_update_stage_worker_apply_health_end_to_end() {
        for outcome in [
            "healthy",
            "record_failed",
            "rollback",
            "already_previous",
            "already_target",
        ] {
            let dir = tempfile::tempdir().unwrap();
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
            fs::create_dir_all(dir.path().join("var/lib/incus/storage-pools/workspaces")).unwrap();
            let target = fixture_target();
            let previous = if outcome == "already_target" {
                target.image_digest.clone()
            } else {
                format!("sha256:{}", "c".repeat(64))
            };
            let current = std::rc::Rc::new(std::cell::RefCell::new(format!(
                "sha256:{}",
                "c".repeat(64)
            )));
            let boot = current.clone();
            let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let observed = calls.clone();
            let release = target.clone();
            crate::panic::EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |name, args| {
                    observed.borrow_mut().push((name.to_owned(), args.clone()));
                    match name {
                        "verified-target" => Ok(json!(release)),
                        "panic_status" => Ok(json!("clear")),
                        "drop-status" => Ok(json!(false)),
                        "/usr/bin/bootc" if args[0] == "status" => Ok(json!(
                            json!({"status":{"staged":null,"booted":{"image":{"imageDigest":*boot.borrow(),"timestamp":"2099-01-01T00:00:00Z"}}}})
                                .to_string()
                        )),
                        "/usr/bin/systemctl" if args[0] == "is-active" && outcome == "rollback" => {
                            Err("unhealthy service".into())
                        }
                        _ => Ok(json!("")),
                    }
                }));
            });
            let mut installed = target.clone();
            installed.version = "v0.0.0-alpha".into();
            installed.image_digest = current.borrow().clone();
            remember_release(&installed).unwrap();
            let operation = Operation {
                kind: "os-update".into(),
                node: "batch".into(),
                target: "fleet".into(),
                id: [0; 32],
                expires: 0,
                parameters: BTreeMap::from([
                    ("nodes".into(), "[]".into()),
                    ("version".into(), target.version.clone()),
                    ("manifest_digest".into(), target.manifest_digest.clone()),
                    ("image_digest".into(), target.image_digest.clone()),
                ]),
            };
            consume(&json!({"operation":operation,"assertion":null}).to_string()).unwrap();
            assert_eq!(
                calls
                    .borrow()
                    .iter()
                    .filter(|(name, _)| name == "consume-update")
                    .count(),
                1
            );
            let mut record = read().unwrap();
            record["previous_digest"] = json!(previous);
            save(&record).unwrap();
            stage().unwrap(); // systemd transport is stubbed; execute the real worker next.
            worker("stage").unwrap();
            assert_eq!(read().unwrap()["state"], "staged");
            assert_eq!(read().unwrap()["pending_health"], true);
            apply().unwrap();
            let asked = std::rc::Rc::new(std::cell::Cell::new(false));
            crate::incus::TEST_API.with(|slot| {
                let asked = asked.clone();
                *slot.borrow_mut() = Some(Box::new(move |method, path| {
                    assert_eq!((method, path), ("GET", "/instances?recursion=1"));
                    asked.set(true);
                    Ok(Some(json!([])))
                }));
            });
            worker("apply").unwrap();
            assert!(
                asked.get(),
                "running Windows workspaces must be stopped cleanly"
            );
            crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
            assert!(
                calls
                    .borrow()
                    .iter()
                    .any(|(n, a)| n == "/usr/bin/systemctl" && *a == json!(["reboot"]))
            );
            let mut record = read().unwrap();
            // Nothing was running, so apply left no list; stand in for one that was.
            assert!(record.get(RESTART).is_none());
            record[RESTART] = json!({"workspaces":["demo"],"windows":[]});
            record["boot_id"] = json!("previous boot");
            save(&record).unwrap();
            *current.borrow_mut() = target.image_digest.clone();
            if outcome == "already_previous" {
                *current.borrow_mut() = previous.clone();
            }
            calls.borrow_mut().clear();
            if outcome != "rollback" {
                crate::trial::test_boot(dir.path(), "new", "bootc_fedora-44-0.conf");
            }
            if outcome == "record_failed" {
                let path = state_path("installed-release.json").unwrap();
                fs::remove_file(&path).unwrap();
                fs::create_dir(&path).unwrap();
            }
            let health_result = health();
            assert_eq!(health_result.is_err(), outcome == "rollback");
            if outcome == "rollback" {
                assert_eq!(read().unwrap()["state"], "rollback_requested");
                assert!(
                    calls
                        .borrow()
                        .iter()
                        .any(|(n, a)| n == "/usr/bin/bootc" && *a == json!(["rollback"]))
                );
                *current.borrow_mut() = previous.clone();
                let mut record = read().unwrap();
                record["boot_id"] = json!("rollback boot");
                save(&record).unwrap();
                health().unwrap();
            } else {
                let calls = calls.borrow();
                let called =
                    |name: &str, args: &Value| calls.iter().any(|(n, a)| n == name && a == args);
                assert!(!called("/usr/bin/bootc", &json!(["rollback"])));
                assert!(called("/usr/bin/bootctl", &json!(["set-default", ""])));
            }
            let record = read().unwrap();
            assert_eq!(
                record["state"],
                if matches!(outcome, "healthy" | "record_failed" | "already_target") {
                    "healthy"
                } else if outcome == "rollback" {
                    "failed"
                } else {
                    "rolled_back"
                }
            );
            assert_eq!(record["pending_health"], false);
            // Only a healthy or rolled-back machine starts its stopped workspaces.
            let restarts = outcome != "rollback";
            assert_eq!(record.get(RESTART).is_some(), restarts);
            if matches!(outcome, "healthy" | "already_target") {
                let installed = installed_release().unwrap().unwrap();
                assert_eq!(installed.tag, target.version);
                assert_eq!(installed.image_digest, target.image_digest);
                assert_eq!(installed.created, target.created);
            } else if outcome == "record_failed" {
                assert!(record["installed_release_warning"].is_string());
            } else {
                assert_eq!(installed_release().unwrap().unwrap().tag, "v0.0.0-alpha");
            }
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
            crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
        }
    }
    #[test]
    fn retried_apply_keeps_every_workspace_it_stopped() {
        let mut record = json!({"state":"restarting"});
        remember_restarts(&mut record, vec!["a".into(), "b".into()], vec!["w".into()]);
        remember_restarts(&mut record, vec!["b".into(), "c".into()], vec![]);
        assert_eq!(
            record[RESTART],
            json!({"workspaces":["a","b","c"],"windows":["w"]})
        );
        let mut idle = json!({"state":"restarting"});
        remember_restarts(&mut idle, vec![], vec![]);
        assert!(idle.get(RESTART).is_none());
    }
    #[test]
    fn a_start_that_comes_too_early_is_tried_again() {
        let answers = std::cell::RefCell::new(vec!["never asked", "ok", "refused", "busy"]);
        let start = || Ok(json!({"status": answers.borrow_mut().pop()}));
        assert_eq!(start_patiently(&start), "ok");
        assert_eq!(answers.borrow().len(), 1);
        assert_eq!(
            start_patiently(&|| Ok(json!({"status":"refused"}))),
            "refused"
        );
    }
    #[test]
    fn a_restart_brings_back_only_what_was_running() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        fs::create_dir_all(dir.path().join("var/lib/incus/storage-pools/workspaces")).unwrap();
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = asked.clone();
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |_, path| {
                if path != "/instances?recursion=1" {
                    seen.borrow_mut().push(path.to_owned());
                    return Ok(None);
                }
                let instance = |name: &str, status: u64, before: &str| {
                    json!({"name":name,"status_code":status,"config":{"volatile.last_state.power":before}})
                };
                Ok(Some(json!([
                    instance("ws-cut-off", 102, "RUNNING"),
                    instance("ws-stopped", 102, "STOPPED"),
                    instance("ws-started", 103, "RUNNING"),
                    instance("other", 102, "RUNNING"),
                ])))
            }));
        });
        resume().unwrap();
        assert!(!asked.borrow().is_empty());
        assert!(
            asked
                .borrow()
                .iter()
                .all(|path| path.contains("ws-cut-off"))
        );
        // This version failed its check, and the machine is about to leave it.
        asked.borrow_mut().clear();
        save(&json!({"state":"rollback_requested","pending_health":true})).unwrap();
        resume().unwrap();
        assert!(asked.borrow().is_empty());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    }
    #[test]
    fn a_start_that_ran_out_of_time_is_tried_again_after_the_others() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        fs::create_dir_all(dir.path().join("var/lib/incus/storage-pools/workspaces")).unwrap();
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = asked.clone();
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |_, path| {
                if path == "/instances?recursion=1" {
                    return Ok(Some(json!(["ws-slow", "ws-next"].map(|name| {
                        json!({"name":name,"status_code":102,"config":{"volatile.last_state.power":"RUNNING"}})
                    }))));
                }
                let slow = path.contains("ws-slow");
                let mut seen = seen.borrow_mut();
                // Out of time as long as the other one has not been asked for.
                let next = seen.contains(&false);
                if seen.last() != Some(&slow) {
                    seen.push(slow);
                }
                if slow && !next { Err("asleep".into()) } else { Ok(None) }
            }));
        });
        resume().unwrap();
        assert_eq!(*asked.borrow(), [true, false, true]);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    }
    #[test]
    fn resume_starts_stopped_workspaces_once_after_a_settled_boot() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = Some(Box::new(|_, _| Ok(json!("")))));
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(|method, path| {
                assert_eq!(method, "GET");
                assert!(path.starts_with("/instances/"), "{path}");
                Ok(None)
            }));
        });
        let restart = json!({"workspaces":["gone"],"windows":["gone-win"]});
        for state in ["restarting", "rollback_requested", "staged"] {
            save(&json!({"state":state,"pending_health":true,RESTART:restart})).unwrap();
            resume().unwrap();
            assert_eq!(read().unwrap()[RESTART], restart);
            assert!(read().unwrap().get("restarted").is_none());
        }
        // The last three: approved again after an update that stopped them, then a power cut.
        for state in [
            "healthy",
            "rolled_back",
            "approved",
            "failed",
            "stage_undone",
        ] {
            save(&json!({"state":state,"pending_health":false,RESTART:restart})).unwrap();
            resume().unwrap();
            let record = read().unwrap();
            assert!(record.get(RESTART).is_none());
            assert_eq!(
                record["restarted"],
                json!({"gone":"not_found","gone-win":"not_found"})
            );
            assert!(record.get("restarted").is_some());
            // The list is spent: a second run starts nothing.
            resume().unwrap();
            assert_eq!(read().unwrap(), record);
        }
        // Power fails while the first one starts: the next boot still knows both.
        save(&json!({"state":"healthy","pending_health":false,RESTART:restart})).unwrap();
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(|_, _| panic!("power cut")));
        });
        assert!(std::panic::catch_unwind(resume).is_err());
        assert_eq!(read().unwrap()[RESTART], restart);
        // A start that finds a newer approval's record leaves that record alone.
        save(&json!({"state":"healthy","pending_health":false,"operation_digest":"old",RESTART:restart})).unwrap();
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(|_, _| {
                save(&json!({"state":"consumed","operation_digest":"new"})).unwrap();
                Ok(None)
            }));
        });
        resume().unwrap();
        assert_eq!(
            read().unwrap(),
            json!({"state":"consumed","operation_digest":"new"})
        );
        crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn both_rollback_branches_require_critical_units() {
        for requested in [false, true] {
            for active in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
                crate::panic::EFFECT.with(|f| *f.borrow_mut() = Some(Box::new(move |name, args| {
                    assert!(!(name == "/usr/bin/bootc" && args[0] == "rollback"));
                    if name == "/usr/bin/bootc" && args[0] == "status" {
                        return Ok(json!(json!({"status":{"booted":{"image":{"imageDigest":format!("sha256:{}", "a".repeat(64))}}}}).to_string()));
                    }
                    if name == "/usr/bin/systemctl" && args[0] == "is-active" && !active {
                        return Err("inactive".into());
                    }
                    Ok(json!("active"))
                })));
                save(&json!({"state":if requested {"rollback_requested"} else {"restarting"},"pending_health":true,"boot_id":"old-boot","previous_digest":format!("sha256:{}","a".repeat(64)),"target":{"image_digest":format!("sha256:{}","b".repeat(64))}})).unwrap();
                health().unwrap();
                assert_eq!(
                    read().unwrap()["state"],
                    if active { "rolled_back" } else { "failed" }
                );
                crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
                crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
            }
        }
    }
    #[test]
    fn a_failed_download_can_simply_be_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let (attempts, staged) = (
            std::rc::Rc::new(std::cell::Cell::new(0)),
            std::rc::Rc::new(std::cell::Cell::new(false)),
        );
        let (tried, kept) = (attempts.clone(), staged.clone());
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |name, args| match name {
                "verified-target" => Ok(json!(fixture_target())),
                "/usr/bin/bootc" if args[0] == "switch" => {
                    tried.set(tried.get() + 1);
                    Err("connection reset".into())
                }
                "/usr/bin/bootc" => {
                    let staged = kept.get().then(|| json!({"image":null}));
                    let old = format!("sha256:{}", "c".repeat(64));
                    let booted =
                        json!({"image":{"imageDigest":old,"timestamp":"2020-01-01T00:00:00Z"}});
                    Ok(json!(
                        json!({"status":{"booted":booted,"staged":staged}}).to_string()
                    ))
                }
                _ => Ok(json!("")),
            }));
        });
        for (kept, state) in [(false, "stage_undone"), (true, "undo_failed")] {
            staged.set(kept);
            attempts.set(0);
            save(&json!({"state":"approved","target":fixture_target()})).unwrap();
            let error = worker("stage").unwrap_err();
            assert_eq!(attempts.get(), 5, "{error}");
            let record = read().unwrap();
            assert_eq!(record["state"], "failed");
            // While a version still waits for a restart, its health check must too.
            assert_eq!(record["pending_health"], kept);
            assert_eq!(worker("undo").is_err(), kept);
            assert_eq!(read().unwrap()["state"], state);
        }
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn a_machine_that_restarted_during_its_download_can_be_updated_again() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|name, _| {
                assert_eq!(name, "none", "there is nothing left to undo");
                Ok(json!(""))
            }));
        });
        // The start after it found the old version running and ended the attempt. The hub, which
        // was still waiting for the download, then undoes every machine.
        let ended = json!({"state":"rolled_back","pending_health":false});
        save(&ended).unwrap();
        worker("undo").unwrap();
        assert_eq!(read().unwrap(), ended);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn a_download_that_only_failed_to_tidy_up_is_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let tries = std::cell::Cell::new(0);
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |name, args| match name {
                "verified-target" => Ok(json!(fixture_target())),
                "/usr/bin/bootc" if args[0] == "switch" => {
                    tries.set(tries.get() + 1);
                    // Meanwhile the last workspace of an earlier attempt runs again.
                    let mut record = read().unwrap();
                    record.as_object_mut().unwrap().remove(RESTART);
                    save(&record).unwrap();
                    Err("garbage collection".into())
                }
                "/usr/bin/bootc" => {
                    let old = format!("sha256:{}", "c".repeat(64));
                    let booted =
                        json!({"image":{"imageDigest":old,"timestamp":"2020-01-01T00:00:00Z"}});
                    // Only the last try gets that far.
                    let staged = (tries.get() == 5)
                        .then(|| json!({"image":{"imageDigest":fixture_target().image_digest}}));
                    Ok(json!(
                        json!({"status":{"booted":booted,"staged":staged}}).to_string()
                    ))
                }
                _ => Ok(json!("")),
            }));
        });
        save(&json!({"state":"approved","target":fixture_target(),
            RESTART:{"workspaces":["carrot"]}}))
        .unwrap();
        worker("stage").unwrap();
        let record = read().unwrap();
        assert_eq!(record["state"], "staged");
        assert!(
            record.get(RESTART).is_none(),
            "the owner may have stopped it since"
        );
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn a_start_without_an_update_never_waits_for_a_verdict() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::trial::test_boot(dir.path(), "old", "");
        let busy = ws::operation_lock().unwrap();
        health().unwrap();
        save(&json!({"state":"healthy","pending_health":false})).unwrap();
        health().unwrap();
        // Nothing can be told from a damaged record, but no version is on trial either.
        fs::write(state_path("update.json").unwrap(), "{").unwrap();
        health().unwrap();
        // The old version is the default while the new one runs: that is a trial.
        crate::trial::test_boot(dir.path(), "new", "bootc_fedora-44-0.conf");
        drop(busy);
        assert!(health().is_err());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn a_release_that_went_back_can_be_approved_again() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        // This machine runs the old version and still has the new one.
        crate::trial::test_boot(dir.path(), "old", "");
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = calls.clone();
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |name, args| match name {
                "verified-target" => Ok(json!(fixture_target())),
                "/usr/bin/bootc" if args[0] == "status" => {
                    let old = format!("sha256:{}", "c".repeat(64));
                    let booted =
                        json!({"image":{"imageDigest":old,"timestamp":"2020-01-01T00:00:00Z"}});
                    let kept = json!({"image":{"imageDigest":fixture_target().image_digest},
                        "composefs":{"verity":"kept"}});
                    let status = json!({"status":{"booted":booted,"staged":null,"rollback":kept}});
                    Ok(json!(status.to_string()))
                }
                "/usr/bin/bootc" | "/usr/bin/systemd-run" => {
                    let words: Vec<_> = args
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|a| a.as_str().unwrap())
                        .collect();
                    seen.borrow_mut().push(words.join(" "));
                    Ok(json!(""))
                }
                "/usr/bin/systemctl" if args[0] == "reboot" => {
                    seen.borrow_mut().push("reboot".into());
                    Ok(json!(""))
                }
                _ => Ok(json!("")),
            }));
        });
        save(&json!({"state":"approved","target":fixture_target()})).unwrap();
        worker("stage").unwrap();
        apply().unwrap();
        worker("apply").unwrap();
        // The copy that it still has would start with the settings of that day.
        let fresh = format!("switch {}", fixture_target().image);
        assert_eq!(
            *calls.borrow(),
            [
                "--quiet --wait --collect /usr/bin/bootc delete-deployment kept",
                fresh.as_str(),
                "reboot"
            ]
        );
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn fleet_update_undo_failure_retains_health_tracking_and_error() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|name, args| {
                assert_ne!(name, "/usr/bin/ostree");
                if name == "/usr/bin/bootc" {
                    assert_eq!(args[0], "status", "undo must not touch the boot order");
                    return Ok(json!(r#"{"status":{"staged":{"image":null}}}"#));
                }
                Ok(json!(""))
            }));
        });
        save(&json!({"state":"staged","pending_health":true})).unwrap();
        assert!(worker("undo").is_err());
        let record = read().unwrap();
        assert_eq!(record["state"], "undo_failed");
        assert_eq!(record["pending_health"], true);
        assert_eq!(record["error"], "staged version unknown");
        assert!(worker("undo").is_err());
        save(&json!({"state":"approved","pending_health":false})).unwrap();
        worker("undo").unwrap();
        assert_eq!(read().unwrap()["state"], "stage_undone");
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    #[allow(clippy::too_many_lines)] // One machine's way from a cancelled update to the next one.
    fn a_cancelled_update_is_not_activated_and_the_next_one_takes_its_place() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let target = fixture_target();
        let broken = format!("sha256:{}", "d".repeat(64));
        let staged = std::rc::Rc::new(std::cell::RefCell::new(json!(broken)));
        let online = std::rc::Rc::new(std::cell::Cell::new(false));
        let working = std::rc::Rc::new(std::cell::Cell::new(true));
        let (release, now, up) = (target.clone(), staged.clone(), online.clone());
        let works = working.clone();
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |name, args| match name {
                "verified-target" => Ok(json!(release)),
                "/usr/bin/bootc" if args[0] == "switch" => {
                    if !up.get() {
                        return Err("connection reset".into());
                    }
                    *now.borrow_mut() = json!(release.image_digest);
                    Ok(json!(""))
                }
                "/usr/bin/systemd-run" => {
                    if !works.get() {
                        return Err("read-only file system".into());
                    }
                    assert_eq!(args[4], "delete-deployment");
                    assert_eq!(args[5], now.replace(Value::Null), "only the staged one");
                    // The version is gone, also when bootc cannot tidy up behind it.
                    Err("no space left on device".into())
                }
                "/usr/bin/bootc" => {
                    assert_eq!(args[0], "status", "undo must not touch the boot order");
                    let old = format!("sha256:{}", "c".repeat(64));
                    let staged = match &*now.borrow() {
                        Value::Null => Value::Null,
                        digest => {
                            json!({"image":{"imageDigest":digest},"composefs":{"verity":digest}})
                        }
                    };
                    Ok(json!(
                        json!({"status":{"staged":staged,"booted":
                        {"image":{"imageDigest":old,"timestamp":"2000-01-01T00:00:00Z"}}}})
                        .to_string()
                    ))
                }
                "panic_status" => Ok(json!("clear")),
                "drop-status" => Ok(json!(false)),
                _ => Ok(json!("")),
            }));
        });
        let operation = Operation {
            kind: "os-update".into(),
            node: "batch".into(),
            target: "fleet".into(),
            id: [0; 32],
            expires: 0,
            parameters: BTreeMap::from([
                ("nodes".into(), "[]".into()),
                ("version".into(), target.version.clone()),
                ("manifest_digest".into(), target.manifest_digest.clone()),
                ("image_digest".into(), target.image_digest.clone()),
            ]),
        };
        let body = json!({"operation":operation,"assertion":null}).to_string();
        let mut release = json!(target);
        release["image_digest"] = json!(broken);
        let waiting = json!({"state":"staged","pending_health":true,"boot_id":boot_id().unwrap(),"target":release});
        save(&waiting).unwrap();

        // Another machine could not run it. The next restart must not activate it here.
        working.set(false);
        assert!(worker("undo").is_err());
        let record = read().unwrap();
        assert_eq!(record["state"], "undo_failed");
        assert_eq!(record["pending_health"], true, "it could still start");
        assert!(consume(&body).is_err());
        assert_eq!(read().unwrap(), record, "and its health check must stay");
        working.set(true);
        for _ in 0..2 {
            worker("undo").unwrap();
            assert!(staged.borrow().is_null());
            let record = read().unwrap();
            assert_eq!(record["state"], "stage_undone");
            assert_eq!(record["pending_health"], false);
        }

        // An update that ended without an undo, for example because the hub died, is replaced.
        // The workspaces that its restart already stopped still come back.
        let stopped = json!({"workspaces":["demo"],"windows":[]});
        for (state, accepted) in [
            ("staged", true),
            ("failed", true),
            ("undo_failed", true),
            ("approved", false),
            ("restarting", false),
            ("rollback_requested", false),
        ] {
            *staged.borrow_mut() = json!(broken);
            let mut left = waiting.clone();
            left["state"] = json!(state);
            left[RESTART] = stopped.clone();
            save(&left).unwrap();
            assert_eq!(consume(&body).is_ok(), accepted, "{state}");
            assert_eq!(staged.borrow().is_null(), accepted, "{state}");
            assert_eq!(read().unwrap()[RESTART], stopped);
        }
        assert!(worker("undo").is_err(), "too late to stop a restart");
        assert_eq!(*staged.borrow(), broken);

        // A failed download leaves nothing behind either, and can be tried again.
        save(&waiting).unwrap();
        consume(&body).unwrap();
        worker("stage").unwrap_err();
        assert_eq!(read().unwrap()["pending_health"], false);
        online.set(true);
        consume(&body).unwrap();
        worker("stage").unwrap();
        assert_eq!(read().unwrap()["state"], "staged");
        assert_eq!(*staged.borrow(), target.image_digest);

        let mut earlier = waiting.clone();
        earlier["boot_id"] = json!("an earlier boot");
        save(&earlier).unwrap();
        assert!(consume(&body).is_err(), "its health check comes first");
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn fleet_update_booted_failure_after_consume_is_durable() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|name, _| {
                if name == "/usr/bin/bootc" {
                    Err("status failed".into())
                } else {
                    Ok(json!(""))
                }
            }));
        });
        let operation: Operation = serde_json::from_value(json!({"kind":"os-update","node":"batch","target":"fleet","id":vec![0;32],"expires":0,"parameters":{}})).unwrap();
        assert!(record_consumed(json!({}), &fixture_target(), &operation).is_err());
        assert_eq!(read().unwrap()["state"], "failed");
        assert_eq!(read().unwrap()["error"], "status failed");
        assert!(read().unwrap()["operation_digest"].is_string());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    /// The hub, and reaching it, count as much as the machine's own services.
    #[test]
    fn a_version_that_loses_the_hub_returns_to_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let sha = |c: &str| format!("sha256:{}", c.repeat(64));
        let booted = std::rc::Rc::new(std::cell::RefCell::new(sha("b")));
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (seen, running, old) = (calls.clone(), booted.clone(), sha("a"));
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |name, args| match name {
                "hub-answers" => Err("silent".into()),
                "/usr/bin/bootc" if args[0] == "status" => {
                    let running = running.borrow().clone();
                    let queued = running == old;
                    let status = json!({"status":{"booted":{"image":{"imageDigest":running}},"rollbackQueued":queued}});
                    Ok(json!(status.to_string()))
                }
                _ => {
                    if name.starts_with("/usr/") && args[0] != "is-active" {
                        seen.borrow_mut().push(format!("{name} {args}"));
                    }
                    Ok(json!(""))
                }
            }));
        });
        // The boot loader already goes back by itself after this one start.
        crate::trial::test_boot(dir.path(), "new", "bootc_fedora-44-0.conf");
        save(&json!({"state":"restarting","pending_health":true,"boot_id":"before","previous_digest":sha("a"),"target":{"image_digest":sha("b")}})).unwrap();
        assert!(health().is_err());
        assert_eq!(*calls.borrow(), [r#"/usr/bin/systemctl ["reboot"]"#]);
        // Still here because the restart was lost: ask again.
        assert!(health().is_err());
        assert_eq!(calls.borrow().len(), 2);
        calls.borrow_mut().clear();
        *booted.borrow_mut() = sha("a");
        let mut record = read().unwrap();
        record["boot_id"] = json!("failed boot");
        save(&record).unwrap();
        health().unwrap();
        assert_eq!(read().unwrap()["state"], "rolled_back");
        assert_eq!(
            *calls.borrow(),
            [
                r#"/usr/bin/bootc ["rollback"]"#,
                r#"/usr/bin/bootctl ["set-default",""]"#
            ]
        );
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn fleet_update_unhealthy_boot_rolls_back_once_and_records_outcome() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed = calls.clone();
        let digest = std::rc::Rc::new(std::cell::RefCell::new("b".repeat(64)));
        let boot_digest = digest.clone();
        crate::panic::EFFECT.with(|f| *f.borrow_mut()=Some(Box::new(move |name,args| {
            observed.borrow_mut().push((name.to_owned(),args.clone()));
            if name=="/usr/bin/bootc" && args==json!(["status","--json"]) {
                return Ok(json!(json!({"status":{"booted":{"image":{"imageDigest":format!("sha256:{}",boot_digest.borrow())}}}}).to_string()));
            }
            if name == "/usr/bin/systemctl" && args[0] == "is-active" { return Err("unhealthy".into()); }
            Ok(json!(""))
        })));
        save(&json!({"state":"restarting","pending_health":true,"boot_id":"previous-boot","previous_digest":format!("sha256:{}","a".repeat(64)),"target":{"image_digest":format!("sha256:{}","b".repeat(64))}})).unwrap();
        assert!(health().is_err());
        assert_eq!(read().unwrap()["state"], "rollback_requested");
        assert!(
            calls
                .borrow()
                .iter()
                .any(|(name, args)| name == "/usr/bin/bootc" && *args == json!(["rollback"]))
        );
        assert!(
            calls
                .borrow()
                .iter()
                .any(|(name, args)| name == "/usr/bin/systemctl" && *args == json!(["reboot"]))
        );
        *digest.borrow_mut() = "a".repeat(64);
        let mut next = read().unwrap();
        next["boot_id"] = json!("another-boot");
        save(&next).unwrap();
        health().unwrap();
        // The previous digest alone cannot prove a healthy rollback while units remain inactive.
        assert_eq!(read().unwrap()["state"], "failed");
        calls.borrow_mut().clear();
        health().unwrap();
        assert!(calls.borrow().is_empty());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn fleet_update_stubbed_bootc_receives_digest_and_never_reboots_on_stage() {
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|name, args| {
                assert_eq!(name, "/usr/bin/bootc");
                if args[0] == "status" {
                    return Ok(json!("{}"));
                }
                assert_eq!(
                    args,
                    json!([
                        "switch",
                        format!("ghcr.io/itsvej/vegetableos@sha256:{}", "a".repeat(64))
                    ])
                );
                Ok(json!(""))
            }));
        });
        stage_target(&Target {
            workspace_template: None,
            version: "v1".into(),
            manifest_digest: "b".repeat(64),
            image_digest: format!("sha256:{}", "a".repeat(64)),
            image: format!("ghcr.io/itsvej/vegetableos@sha256:{}", "a".repeat(64)),
            created: "2026-11-05T00:00:00Z".into(),
        })
        .unwrap();
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
    }
    #[test]
    fn fleet_update_active_bindings_require_explicit_force_even_when_stopped() {
        assert!(require_idle(true, false).is_err());
        assert!(require_idle(true, true).is_ok());
        assert!(require_idle(false, false).is_ok());
    }
    #[test]
    fn fleet_update_checkpoint_precedes_packages_and_failure_blocks() {
        let order = std::cell::RefCell::new(Vec::new());
        package_steps(
            || {
                order.borrow_mut().push("snapshot");
                Ok(())
            },
            || {
                order.borrow_mut().push("upgrade");
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(*order.borrow(), ["snapshot", "upgrade"]);
        assert!(
            package_steps(
                || Err("snapshot failed".into()),
                || panic!("must not upgrade")
            )
            .is_err()
        );
    }
    #[test]
    fn fleet_update_reconstructs_exact_release() {
        let target = Target {
            workspace_template: None,
            version: "v1".into(),
            manifest_digest: "a".repeat(64),
            image_digest: format!("sha256:{}", "b".repeat(64)),
            image: "unused".into(),
            created: "2026-11-05T00:00:00Z".into(),
        };
        let mut op = Operation {
            kind: "os-update".into(),
            node: "batch".into(),
            target: "fleet".into(),
            id: [0; 32],
            expires: 0,
            parameters: BTreeMap::from([
                ("version".into(), target.version.clone()),
                ("manifest_digest".into(), target.manifest_digest.clone()),
                ("image_digest".into(), target.image_digest.clone()),
                ("nodes".into(), "[]".into()),
            ]),
        };
        matching(&op, &target).unwrap();
        op.parameters.insert("image_digest".into(), "tag".into());
        assert!(matching(&op, &target).is_err());
    }
}
