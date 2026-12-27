//! Task handles travel only on the host control socket and Incus stdin file channel.
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path, time::Duration};
use veg_broker::TASK_TTL;

const GUEST_FILE: &str = "/run/veg-task-token";
pub(crate) const START_PAUSED: &str = "workspace task is paused";

fn guest(project: &str, deliver: Option<&str>) -> Result<(), String> {
    let instance = format!("ws-{project}");
    let target = format!("{instance}{GUEST_FILE}");
    let args = match deliver {
        Some(_) => vec![
            "file",
            "push",
            "--uid=1000",
            "--gid=1000",
            "--mode=0600",
            "-",
            &target,
        ],
        None => vec!["exec", &instance, "--", "/usr/bin/rm", "-f", GUEST_FILE],
    };
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("token-guest", json!({"args":args,"input":deliver}))
    {
        return result.map(|_| ());
    }
    // Never include guest output in diagnostics: the payload is a capability.
    crate::workspace::command("/usr/bin/incus", &args, deliver)
        .map(|_| ())
        .map_err(|_| "guest task token file transfer failed".into())
}

fn start_bindings(dir: &Path, running: bool) -> Result<(bool, BTreeMap<String, String>), String> {
    let pending = dir.join("broker-tokens.json");
    let restored = pending.try_exists().map_err(|e| e.to_string())?;
    let delivered = dir.join("delivered-binding.json");
    let source = if restored { &pending } else { &delivered };
    let tokens: BTreeMap<String, String> =
        if restored || (running && delivered.try_exists().map_err(|e| e.to_string())?) {
            serde_json::from_slice(&fs::read(source).map_err(|e| e.to_string())?)
                .map_err(|_| "invalid host task token map")?
        } else {
            BTreeMap::new()
        };
    if tokens.len() > 1 {
        return Err("restore requires at most one active task for guest delivery".into());
    }
    Ok((restored, tokens))
}

// Caller holds workspace.lock. Never issue, push to a guest, or consume a restore
// map here. A guest with an old handle cannot ask to extend it.
fn renew(project: &str, running: bool) -> Result<(), String> {
    if !running {
        return Ok(());
    }
    crate::snapshot::allow_start(project)?;
    let dir = crate::snapshot::directory(project)?;
    #[cfg(not(test))]
    veg_broker::private_file(&dir.join("delivered-binding.json"), (0, 0))?;
    let (restored, tokens) = start_bindings(&dir, true)?;
    if restored {
        return Err("pending task delivery".into());
    }
    let (task, token) = tokens
        .first_key_value()
        .ok_or("missing delivered task binding")?;
    let hash = veg_common::identity::digest_hex(token.as_bytes());
    let renewed = crate::panic::broker_request(
        &json!({"command":"renew_binding","workspace":project,"task":task,"hash":hash}),
    )?;
    match renewed.as_str() {
        "true" => println!("renewed workspace task lease for {project}"),
        "false" => (),
        _ => return Err("invalid broker renewal response".into()),
    }
    Ok(())
}

pub(crate) fn renew_running() -> Result<(), String> {
    // Discover candidates without blocking the owner. Re-check each VM under
    // its own lifecycle lock interval before reading the delivered binding.
    let instances = crate::incus::within(Duration::from_secs(5), || {
        crate::incus::api("GET", "/instances?recursion=1", None, false)
    })?
    .ok_or("missing instances")?;
    let mut failed = false;
    for instance in instances.as_array().ok_or("invalid instance list")? {
        let Some(project) = instance["expanded_config"]["user.vegetableos.project"].as_str() else {
            continue;
        };
        if instance["status_code"] != 103 || instance["name"] != format!("ws-{project}") {
            continue;
        }
        if crate::workspace::validate_name(project).is_err() {
            failed = true;
            continue;
        }
        let Some(_lock) = crate::workspace::periodic_lock("renew-tokens")? else {
            break;
        };
        crate::panic::allow_operations()?;
        let result = crate::incus::within(Duration::from_secs(5), || {
            crate::workspace::checked_refresh_instance(project)
        })
        .map_err(|_| "workspace validation failed")
        .and_then(|checked| {
            renew(project, checked["status_code"] == 103)
                .map_err(|_| "check delivery, recovery barriers and broker binding")
        });
        if let Err(reason) = result {
            eprintln!("veg-node: task lease renewal failed for {project}: {reason}");
            failed = true;
        }
    }
    if failed {
        return Err("one or more task leases could not be renewed".into());
    }
    Ok(())
}

pub(crate) fn check_start(project: &str, running: bool) -> Result<(), String> {
    let dir = crate::snapshot::directory(project)?;
    let (_, tokens) = start_bindings(&dir, running)?;
    let task = tokens.keys().next().map_or(project, String::as_str);
    let paused = crate::panic::broker_request(&json!({"command":"paused_tasks"}))?;
    let paused: Vec<String> =
        serde_json::from_str(&paused).map_err(|_| "invalid broker pause state")?;
    if paused.iter().any(|name| name == task) {
        return Err(START_PAUSED.into());
    }
    Ok(())
}

pub(crate) fn start(project: &str, running: bool) -> Result<bool, String> {
    let dir = crate::snapshot::directory(project)?;
    let (restored, tokens) = start_bindings(&dir, running)?;
    let mut task = project.to_owned();
    let mut replaced = true;
    let token = if tokens.is_empty() {
        crate::panic::broker_request(
            &json!({"command":"invalidate_workspace","workspace":project}),
        )?;
        crate::panic::broker_request(
            &json!({"command":"issue","workspace":project,"task":project,"ttl":TASK_TTL}),
        )?
    } else {
        let (bound_task, token) = tokens
            .into_iter()
            .next()
            .ok_or("missing restored task token")?;
        task = bound_task;
        let live = crate::panic::broker_request(
            &json!({"command":"binding_live","workspace":project,"task":task,"token":token}),
        )?;
        match live.as_str() {
            "true" => {
                replaced = false;
                token
            }
            "false" => crate::panic::broker_request(
                &json!({"command":"issue","workspace":project,"task":task,"ttl":TASK_TTL}),
            )?,
            _ => return Err("invalid broker binding status".into()),
        }
    };
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err("invalid issued task token".into());
    }
    // Incus starts the VM before its agent is ready. No task launcher runs here;
    // report success only after the root-controlled file channel acknowledges.
    let mut delivered = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    for _ in 0..60 {
        if std::time::Instant::now() >= deadline {
            break;
        }
        if guest(project, Some(&token)).is_ok() {
            delivered = true;
            break;
        }
        #[cfg(not(test))]
        std::thread::sleep(Duration::from_secs(1));
    }
    if !delivered {
        return Err("task token delivery failed; task must remain stopped".into());
    }
    // Root-private host record, never guest-supplied: retain the exact task scope
    // and token for repeat-start liveness checks, including restored task IDs.
    crate::snapshot::durable(
        &dir,
        "delivered-binding.json",
        &serde_json::to_vec(&BTreeMap::from([(task, token)])).map_err(|e| e.to_string())?,
    )?;
    if restored {
        crate::snapshot::take_broker_tokens(&dir)?;
    }
    Ok(replaced)
}

// Preserve restored bindings and their private map until delivery succeeds. The
// VM is stopped by the caller, so no guest can use a retained binding on failure.
pub(crate) fn failed_start(project: &str) -> Result<(), String> {
    if crate::snapshot::directory(project)?
        .join("broker-tokens.json")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        guest(project, None)
    } else {
        stop(project, true)
    }
}

pub(crate) fn stop(project: &str, running: bool) -> Result<(), String> {
    // Revoke even if guest cleanup fails; report both so the caller cannot claim success.
    let revoked = crate::panic::broker_request(
        &json!({"command":"invalidate_workspace","workspace":project}),
    );
    let removed = if running {
        guest(project, None)
    } else {
        Ok(())
    };
    let dir = crate::snapshot::directory(project)?;
    if dir
        .join("broker-tokens.json")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        crate::snapshot::take_broker_tokens(&dir)?;
    }
    let delivered = dir.join("delivered-binding.json");
    if delivered.try_exists().map_err(|e| e.to_string())? {
        fs::remove_file(delivered).map_err(|e| e.to_string())?;
    }
    revoked?;
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn renewal_only_uses_the_running_workspaces_delivered_scope_and_hash() {
        let root = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        let dir = crate::snapshot::directory("demo").unwrap();
        let count = Rc::new(RefCell::new(0));
        let calls = count.clone();
        crate::panic::EFFECT.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |effect, args| {
                assert_eq!(effect, "broker-request");
                assert_eq!(
                    args,
                    json!({"command":"renew_binding","workspace":"demo","task":"original",
                    "hash":veg_common::identity::digest_hex(b"test-token")})
                );
                *calls.borrow_mut() += 1;
                Ok(json!("true"))
            }));
        });
        assert!(renew("demo", true).is_err());
        let path = dir.join("delivered-binding.json");
        let record = br#"{"original":"test-token"}"#;
        fs::write(&path, record).unwrap();
        renew("demo", false).unwrap();
        for marker in [
            "restore.json",
            "broker-tokens.json",
            "template-refresh.json",
        ] {
            fs::write(dir.join(marker), b"{}").unwrap();
            assert!(renew("demo", true).is_err());
            fs::remove_file(dir.join(marker)).unwrap();
        }
        assert_eq!(*count.borrow(), 0);
        renew("demo", true).unwrap();
        assert_eq!(*count.borrow(), 1);
        assert_eq!(fs::read(path).unwrap(), record);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }

    #[test]
    fn start_preflight_preserves_pause_for_the_restored_task() {
        let root = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        let dir = crate::snapshot::directory("demo").unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("broker-tokens.json"),
            br#"{"restored":"capability"}"#,
        )
        .unwrap();
        crate::panic::EFFECT.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(|effect, args| {
                assert_eq!(effect, "broker-request");
                assert_eq!(args, json!({"command":"paused_tasks"}));
                Ok(json!("[\"restored\"]"))
            }));
        });
        assert_eq!(
            check_start("demo", false).unwrap_err(),
            "workspace task is paused"
        );
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }

    #[test]
    fn delivery_uses_only_stdin_file_channel_and_stop_revokes() {
        let dir = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let recorded = calls.clone();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, value| {
                recorded.borrow_mut().push((name.to_owned(), value.clone()));
                Ok(if value["command"] == "issue" {
                    json!("test-token")
                } else {
                    json!("ok")
                })
            }));
        });
        start("demo", false).unwrap();
        stop("demo", true).unwrap();
        let calls = calls.borrow();
        assert_eq!(
            calls[1].1,
            json!({"command":"issue","workspace":"demo","task":"demo","ttl":86400})
        );
        assert_eq!(
            calls[2].1,
            json!({"args":["file","push","--uid=1000","--gid=1000","--mode=0600","-","ws-demo/run/veg-task-token"],"input":"test-token"})
        );
        assert_eq!(calls[3].1["command"], "invalidate_workspace");
        assert_eq!(
            calls[4].1["args"],
            json!([
                "exec",
                "ws-demo",
                "--",
                "/usr/bin/rm",
                "-f",
                "/run/veg-task-token"
            ])
        );
        assert_eq!(calls.len(), 5); // No instance config or environment mutation.
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }

    #[test]
    fn restored_map_survives_refusal_and_transient_failure() {
        let dir = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let workspace = crate::snapshot::directory("demo").unwrap();
        let pending = workspace.join("broker-tokens.json");
        fs::write(&pending, br#"{"task-a":"a","task-b":"b"}"#).unwrap();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, _| {
                assert_eq!(name, "token-guest");
                Ok(json!("ok"))
            }));
        });
        assert!(start("demo", false).unwrap_err().contains("at most one"));
        failed_start("demo").unwrap();
        assert!(pending.exists());
        crate::snapshot::take_broker_tokens(&workspace).unwrap();
        assert!(!pending.exists());

        fs::write(&pending, br#"{"original-task":"original-token"}"#).unwrap();
        let deliver = Rc::new(RefCell::new(false));
        let ready = deliver.clone();
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = Some(Box::new(move |name, value| {
            if name == "broker-request" {
                // No issue or revoke: the existing binding and absolute expiry
                // remain unchanged across failure and retry.
                assert_eq!(value, json!({"command":"binding_live","workspace":"demo","task":"original-task","token":"original-token"}));
                Ok(json!("true"))
            } else if value["input"].is_string() && !*ready.borrow() {
                Err("agent unavailable".into())
            } else {
                Ok(json!("ok"))
            }
        })));
        assert!(start("demo", false).is_err());
        failed_start("demo").unwrap();
        assert!(pending.exists());
        *deliver.borrow_mut() = true;
        start("demo", false).unwrap();
        assert!(!pending.exists());
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }

    #[test]
    fn dead_restored_binding_is_replaced_under_original_task_scope() {
        let dir = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let workspace = crate::snapshot::directory("demo").unwrap();
        fs::write(
            workspace.join("broker-tokens.json"),
            br#"{"original-task":"dead"}"#,
        )
        .unwrap();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, value| {
                if name == "token-guest" {
                    assert_eq!(value["input"], "fresh");
                    return Ok(json!("ok"));
                }
                match value["command"].as_str().unwrap() {
                    "binding_live" => Ok(json!("false")),
                    "issue" => {
                        assert_eq!(value["task"], "original-task");
                        Ok(json!("fresh"))
                    }
                    _ => panic!("unexpected broker mutation"),
                }
            }));
        });
        start("demo", false).unwrap();
        assert!(!workspace.join("broker-tokens.json").exists());
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }

    #[test]
    fn failed_issue_or_delivery_refuses_start_and_restore_replaces_file() {
        let dir = tempfile::tempdir().unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::panic::EFFECT
            .with(|e| *e.borrow_mut() = Some(Box::new(|_, _| Err("unavailable".into()))));
        assert!(start("demo", false).is_err());
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, value| {
                if name == "token-guest" {
                    Err("delivery unavailable".into())
                } else {
                    Ok(if value["command"] == "issue" {
                        json!("token")
                    } else {
                        json!("ok")
                    })
                }
            }));
        });
        assert!(
            start("demo", false)
                .unwrap_err()
                .contains("delivery failed")
        );
        let pending = dir.path().join("demo/broker-tokens.json");
        fs::write(&pending, br#"{"old-task":"replacement"}"#).unwrap();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, value| {
                if name == "broker-request" {
                    assert_eq!(value["command"], "binding_live");
                    return Ok(json!("true"));
                }
                assert_eq!(name, "token-guest");
                assert_eq!(value["input"], "replacement");
                Ok(json!("ok"))
            }));
        });
        start("demo", false).unwrap();
        assert!(!pending.exists());
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
}
