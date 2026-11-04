//! Root-owned update state. No executable, registry or egress input comes from a guest.
use crate::workspace as ws;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
use veg_common::{authz::Operation, updates::Target};
const STATE: &str = "/var/lib/vegetableos/update.json";
fn command(program: &str, args: &[&str]) -> Result<String, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(program, json!(args)) {
        return result?
            .as_str()
            .map(str::to_owned)
            .ok_or("invalid test output".into());
    }
    let output = std::process::Command::new("/usr/bin/timeout")
        .args(["--signal=KILL", "840", program])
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
fn booted() -> Result<String, String> {
    let status: Value = serde_json::from_str(&command("/usr/bin/bootc", &["status", "--json"])?)
        .map_err(|e| e.to_string())?;
    Ok(veg_common::updates::booted_digest(&status)?.into())
}
fn state_path() -> Result<std::path::PathBuf, String> {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return Ok(root.join("update.json"));
    }
    crate::init::safe_path(Path::new(STATE))?;
    Ok(Path::new(STATE).into())
}
fn read() -> Result<Value, String> {
    let path = state_path()?;
    if !path.exists() {
        return Ok(json!({"state":"available"}));
    }
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
fn save(value: &Value) -> Result<(), String> {
    let path = state_path()?;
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
    let status: Value = serde_json::from_str(&command("/usr/bin/bootc", &["status", "--json"])?)
        .map_err(|e| e.to_string())?;
    let current = veg_common::updates::booted_digest(&status)?;
    let current_version = status
        .pointer("/status/booted/image/version")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    Ok(
        json!({"current_digest":current,"current_version":current_version,"available":current!=target.image_digest,"target":target,"progress":read()?,"checked_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs()}),
    )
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
    let _lock = ws::operation_lock()?;
    crate::panic::allow_operations()?;
    if read()?["pending_health"] == true {
        return Err("previous update health is still pending".into());
    }
    let target = verified_target()?;
    matching(&a.operation, &target)?;
    if booted()? == target.image_digest {
        return Err("no OS update available on this node".into());
    }
    crate::approve::enrolled_store()?
        .consume_update(
            &a.operation,
            &serde_json::from_value(a.assertion).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    record_consumed(&target, &a.operation)
}
fn record_consumed(target: &Target, operation: &Operation) -> Result<Value, String> {
    let mut record = json!({"state":"consumed","target":target,"operation_digest":veg_common::identity::hex(&operation.digest())});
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
    command(
        "/usr/bin/systemctl",
        &["start", "vegetableos-update-stage.service"],
    )?;
    read()
}
pub(crate) fn undo() -> Result<Value, String> {
    command(
        "/usr/bin/systemctl",
        &["start", "vegetableos-update-undo.service"],
    )?;
    read()
}
pub(crate) fn apply() -> Result<Value, String> {
    let _lock = ws::operation_lock()?;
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
fn stage_target(target: &Target) -> Result<(), String> {
    command("/usr/bin/bootc", &["switch", &target.image]).map(|_| ())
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
pub(crate) fn worker(action: &str) -> Result<(), String> {
    let _lock = ws::operation_lock_within(std::time::Duration::from_secs(20))?;
    let mut record = read()?;
    let result = (|| {
        match action {
            "stage" if record["state"] == "approved" => {
                let target = verified_target()?;
                if serde_json::to_value(&target).map_err(|e| e.to_string())? != record["target"] {
                    return Err("release changed after approval".into());
                }
                // Write tracking before bootc can create a deployment (including ambiguous errors).
                record["pending_health"] = json!(true);
                record["boot_id"] = json!(
                    fs::read_to_string("/proc/sys/kernel/random/boot_id")
                        .map_err(|e| e.to_string())?
                );
                save(&record)?;
                stage_target(&target)?;
                record["state"] = json!("staged");
            }
            "undo" if record["pending_health"] == true || record["state"] == "approved" => {
                if record["pending_health"] == true {
                    // bootc 1.17.1 exposes no verified composefs discard-only command.
                    // rollback also changes boot ordering; never substitute it for undo.
                    return Err("cannot discard staged composefs deployment with bootc 1.17.1; pending health retained; operator inspection required".into());
                }
                record["pending_health"] = json!(false);
                record["state"] = json!("stage_undone");
            }
            "apply" if record["state"] == "restarting" => {
                // Invalidate task bindings before a clean shutdown; no task may resume automatically.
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
                for (project, _) in allocations {
                    crate::panic::broker_request(
                        &json!({"command":"pause_workspace","workspace":project}),
                    )?;
                }
                for (project, instance) in running {
                    ws::maintenance_stop(&project, &instance)?;
                }
                record["boot_id"] = json!(
                    fs::read_to_string("/proc/sys/kernel/random/boot_id")
                        .map_err(|e| e.to_string())?
                );
                record["pending_health"] = json!(true);
                save(&record)?;
                audit(
                    "restarting",
                    record["operation_digest"].as_str().map(str::to_owned),
                )?;
                command("/usr/bin/systemctl", &["reboot"])?;
                return Ok(());
            }
            _ => return Err("update worker state refused".into()),
        }
        save(&record)?;
        audit(
            record["state"].as_str().ok_or("missing state")?,
            record["operation_digest"].as_str().map(str::to_owned),
        )
    })();
    if let Err(e) = &result {
        record["error"] = json!(e);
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
fn critical_units_active() -> bool {
    // is-active with several units succeeds if ANY unit is active.
    [
        "incus.service",
        "veg-broker.service",
        "vegetableos-fleet-agent.service",
        "vegetableos-node-control.socket",
    ]
    .iter()
    .all(|unit| command("/usr/bin/systemctl", &["is-active", unit]).is_ok())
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
pub(crate) fn health() -> Result<(), String> {
    let _lock = ws::operation_lock_within(std::time::Duration::from_secs(20))?;
    let mut record = read()?;
    if record["pending_health"] != true {
        return Ok(());
    }
    let id = fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())?;
    if record["boot_id"] == id {
        return Ok(());
    }
    let rollback = record["state"] == "rollback_requested"
        || (record["previous_digest"] != record["target"]["image_digest"]
            && booted().is_ok_and(|d| record["previous_digest"] == d));
    let expected = if rollback {
        &record["previous_digest"]
    } else {
        &record["target"]["image_digest"]
    };
    let deadline = std::time::Instant::now()
        + if cfg!(test) {
            std::time::Duration::ZERO
        } else {
            std::time::Duration::from_secs(300)
        };
    let healthy = loop {
        if booted().is_ok_and(|d| *expected == d) && critical_units_active() {
            break true;
        }
        if std::time::Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    };
    if rollback {
        record["state"] = json!(if healthy { "rolled_back" } else { "failed" });
    } else if healthy {
        if let Err(e) = command("/usr/lib/systemd/systemd-bless-boot", &["good"]) {
            eprintln!("update healthy; bless-boot unavailable: {e}");
            record["bless_boot_warning"] = json!(e);
            audit("bless_boot_unavailable", None)?;
        }
        record["state"] = json!("healthy");
    } else {
        record["state"] = json!("rollback_requested");
        record["boot_id"] = json!(id);
        save(&record)?;
        audit("rollback_requested", None)?;
        command("/usr/bin/bootc", &["rollback"])?;
        command("/usr/bin/systemctl", &["reboot"])?;
        return Err("Unhealthy update boot; rollback reboot queued; blessing blocked".into());
    }
    record["pending_health"] = json!(false);
    save(&record)?;
    audit(record["state"].as_str().ok_or("missing state")?, None)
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
pub(crate) fn status() -> Result<Value, String> {
    read()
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
    fn fleet_update_stage_worker_apply_health_end_to_end() {
        for outcome in ["healthy", "rollback", "already_previous", "already_target"] {
            let dir = tempfile::tempdir().unwrap();
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
            let target = fixture_target();
            let previous = if outcome == "already_target" {
                target.image_digest.clone()
            } else {
                format!("sha256:{}", "c".repeat(64))
            };
            let current = std::rc::Rc::new(std::cell::RefCell::new(target.image_digest.clone()));
            let boot = current.clone();
            let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let observed = calls.clone();
            let release = target.clone();
            crate::panic::EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |name, args| {
                    observed.borrow_mut().push((name.to_owned(), args.clone()));
                    match name {
                        "verified-target" => Ok(json!(release)),
                        "/usr/bin/bootc" if args[0] == "status" => Ok(json!(
                            json!({"status":{"booted":{"image":{"imageDigest":*boot.borrow()}}}})
                                .to_string()
                        )),
                        "/usr/bin/systemctl" if args[0] == "is-active" && outcome == "rollback" => {
                            Err("unhealthy service".into())
                        }
                        "/usr/lib/systemd/systemd-bless-boot" => {
                            Err("boot counting unavailable".into())
                        }
                        _ => Ok(json!("")),
                    }
                }));
            });
            save(&json!({"state":"approved","target":target,"previous_digest":previous})).unwrap();
            stage().unwrap(); // systemd transport is stubbed; execute the real worker next.
            worker("stage").unwrap();
            assert_eq!(read().unwrap()["state"], "staged");
            assert_eq!(read().unwrap()["pending_health"], true);
            apply().unwrap();
            worker("apply").unwrap();
            assert!(
                calls
                    .borrow()
                    .iter()
                    .any(|(n, a)| n == "/usr/bin/systemctl" && *a == json!(["reboot"]))
            );
            let mut record = read().unwrap();
            record["boot_id"] = json!("previous boot");
            save(&record).unwrap();
            if outcome == "already_previous" {
                *current.borrow_mut() = previous.clone();
            }
            calls.borrow_mut().clear();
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
                assert!(
                    !calls
                        .borrow()
                        .iter()
                        .any(|(n, a)| n == "/usr/bin/bootc" && *a == json!(["rollback"]))
                );
            }
            let record = read().unwrap();
            assert_eq!(
                record["state"],
                if matches!(outcome, "healthy" | "already_target") {
                    "healthy"
                } else if outcome == "rollback" {
                    "failed"
                } else {
                    "rolled_back"
                }
            );
            assert_eq!(record["pending_health"], false);
            if matches!(outcome, "healthy" | "already_target") {
                assert!(record["bless_boot_warning"].is_string());
            }
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
            crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
        }
    }
    #[test]
    fn both_rollback_branches_require_critical_units() {
        for requested in [false, true] {
            for active in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
                crate::panic::EFFECT.with(|f| *f.borrow_mut() = Some(Box::new(move |name, args| {
                    assert_ne!(name, "/usr/bin/systemd-bless-boot");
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
    fn fleet_update_undo_failure_retains_health_tracking_and_error() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(|name, _| {
                assert_ne!(name, "/usr/bin/bootc");
                assert_ne!(name, "/usr/bin/ostree");
                Ok(json!(""))
            }));
        });
        save(&json!({"state":"staged","pending_health":true})).unwrap();
        assert!(worker("undo").is_err());
        let record = read().unwrap();
        assert_eq!(record["state"], "undo_failed");
        assert_eq!(record["pending_health"], true);
        assert!(
            record["error"]
                .as_str()
                .unwrap()
                .contains("cannot discard staged composefs")
        );
        save(&json!({"state":"approved","pending_health":false})).unwrap();
        worker("undo").unwrap();
        assert_eq!(read().unwrap()["state"], "stage_undone");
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
        assert!(record_consumed(&fixture_target(), &operation).is_err());
        assert_eq!(read().unwrap()["state"], "failed");
        assert_eq!(read().unwrap()["error"], "status failed");
        assert!(read().unwrap()["operation_digest"].is_string());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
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
        assert!(health().unwrap_err().contains("blessing blocked"));
        assert!(
            !calls
                .borrow()
                .iter()
                .any(|(name, _)| name == "/usr/lib/systemd/systemd-bless-boot")
        );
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
