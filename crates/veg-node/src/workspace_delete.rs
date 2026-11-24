//! Owner-only irreversible deletion, bound to the current Incus instance.
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use veg_common::authz::Operation;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub workspace: String,
    #[serde(default)]
    pub windows: bool,
}
pub(crate) fn parameters(instance: &Value) -> Result<BTreeMap<String, String>, String> {
    let created = instance["created_at"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("workspace identity unavailable")?;
    let mut config = instance["config"].clone();
    if let Some(config) = config.as_object_mut() {
        // Incus runtime state changes on boot/stop. Retain UUID and provenance,
        // and bind all non-volatile owner configuration and devices.
        config.retain(|key, _| {
            !key.starts_with("volatile.")
                || matches!(key.as_str(), "volatile.uuid" | "volatile.base_image")
        });
    }
    let identity = json!({"created_at":created,"config":config,"devices":instance["devices"]});
    Ok(BTreeMap::from([
        (
            "identity".into(),
            veg_common::identity::digest_hex(identity.to_string().as_bytes()),
        ),
        ("created_at".into(), created.into()),
    ]))
}
fn binding(name: &str) -> Result<BTreeMap<String, String>, String> {
    crate::workspace::validate_name(name)?;
    let instance = crate::workspace::get_instance(name)?.ok_or("workspace missing")?;
    crate::workspace::upgraded_instance(&instance, name)?;
    let mut params = parameters(&instance)?;
    // Bind the disk as well as the VM, including its actual size for the approval card.
    let disk = crate::workspace::get_volume(name)?.ok_or("workspace disk missing")?;
    crate::workspace::validate_volume(&disk, name)?;
    params.insert("disk_identity".into(), disk_identity(&disk));
    params.insert(
        "size".into(),
        disk["config"]["size"]
            .as_str()
            .ok_or("workspace size unavailable")?
            .into(),
    );
    Ok(params)
}
pub(crate) fn disk_identity(disk: &Value) -> String {
    veg_common::identity::digest_hex(
        json!({"config":disk["config"],"created_at":disk["created_at"]})
            .to_string()
            .as_bytes(),
    )
}
fn gate(name: &str) -> Result<(), String> {
    crate::repository_binding::delete_allowed(name)?;
    crate::panic::allow_operations()?;
    crate::snapshot::allow_start(name)
}
pub(crate) fn prepare(body: &str) -> Result<Value, String> {
    let request: Request =
        serde_json::from_str(body).map_err(|_| "invalid workspace delete request")?;
    crate::workspace::validate_name(&request.workspace)?;
    let parameters = if request.windows {
        crate::panic::allow_operations()?;
        crate::windows_delete::parameters(&request.workspace)?
    } else {
        gate(&request.workspace)?;
        binding(&request.workspace)?
    };
    let op = crate::approve::enrolled_store()?
        .issue(
            "workspace-delete",
            &request.workspace,
            parameters,
            veg_common::authz::DEFAULT_TTL,
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({"digest":veg_common::identity::hex(&op.digest()),"operation":op}))
}
pub(crate) fn apply(
    op: &Operation,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    crate::workspace::validate_name(&op.target)?;
    if op.kind == "workspace-delete" && op.parameters.get("windows").is_some_and(|v| v == "true") {
        return crate::windows_delete::apply(op, consume);
    }
    gate(&op.target)?;
    if op.kind != "workspace-delete" || op.parameters != binding(&op.target)? {
        return Err("workspace delete identity drift".into());
    }
    consume()?;
    gate(&op.target)?;
    // Caller holds the global operation lock across binding, consumption, stop and delete.
    stop_then_delete(
        || {
            let instance =
                crate::workspace::get_instance(&op.target)?.ok_or("workspace missing")?;
            if instance["status_code"] == 102 {
                return Ok(());
            }
            crate::workspace::stop_bounded(&op.target, &mut crate::workspace::command)
        },
        || {
            #[cfg(test)]
            if let Some(result) = crate::panic::effect("workspace-delete", json!(op.target)) {
                return result.map(|_| ());
            }
            crate::workspace::lifecycle("delete", &op.target)
        },
    )?;
    Ok(json!({"status":"applied"}))
}
fn stop_then_delete(
    stop: impl FnOnce() -> Result<(), String>,
    delete: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    stop()?;
    delete()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recreated_workspace_changes_approval_binding() {
        let first = json!({"created_at":"2026-01-01T00:00:00Z","config":{},"devices":{}});
        let mut replacement = first.clone();
        replacement["created_at"] = json!("2026-02-01T00:00:00Z");
        assert_ne!(
            parameters(&first).unwrap(),
            parameters(&replacement).unwrap()
        );
        assert!(parameters(&json!({})).is_err());
    }
    #[test]
    fn windows_delete_resolves_the_windows_instance_before_consuming() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |method, path| {
                assert_eq!(method, "GET");
                assert_eq!(path, "/instances/win11-pilot");
                Ok(None)
            }));
        });
        let op = Operation {
            kind: "workspace-delete".into(),
            node: "node".into(),
            target: "win11-pilot".into(),
            parameters: BTreeMap::from([("windows".into(), "true".into())]),
            id: [0; 32],
            expires: 300,
        };
        assert_eq!(
            apply(&op, || panic!("consumed deletion for a missing VM")).unwrap_err(),
            "workspace missing"
        );
        crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn apply_refuses_recreated_instance_before_consuming_or_stopping() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().join("snapshots")));
        let mut instance = crate::workspace::desired("demo");
        instance["created_at"] = json!("2026-01-01T00:00:00Z");
        instance["status_code"] = json!(102);
        let instance = std::rc::Rc::new(std::cell::RefCell::new(instance));
        let current = instance.clone();
        crate::incus::TEST_API.with(|f| *f.borrow_mut() = Some(Box::new(move |method, path| {
            assert_eq!(method, "GET", "drift must never mutate Incus");
            if path.starts_with("/instances/") { Ok(Some(current.borrow().clone())) }
            else { Ok(Some(json!({"name":"ws-demo","type":"custom","content_type":"block","config":{"size":"64GiB","user.vegetableos.project":"demo"}}))) }
        })));
        let op = Operation {
            kind: "workspace-delete".into(),
            node: "node".into(),
            target: "demo".into(),
            parameters: binding("demo").unwrap(),
            id: [0; 32],
            expires: 300,
        };
        instance.borrow_mut()["created_at"] = json!("2026-02-01T00:00:00Z");
        assert_eq!(
            apply(&op, || panic!("consumed stale approval")).unwrap_err(),
            "workspace delete identity drift"
        );
        crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn stop_precedes_delete_and_failure_prevents_delete() {
        let calls = std::cell::RefCell::new(Vec::new());
        stop_then_delete(
            || {
                calls.borrow_mut().push("stop");
                Ok(())
            },
            || {
                calls.borrow_mut().push("delete");
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(*calls.borrow(), ["stop", "delete"]);
        assert!(
            stop_then_delete(
                || Err("stop failed".into()),
                || panic!("deleted running VM")
            )
            .is_err()
        );
    }
    #[test]
    fn panic_and_restore_refuse_deletion() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        std::fs::write(root.path().join("panic.json"), "{}").unwrap();
        assert!(gate("demo").is_err());
        std::fs::remove_file(root.path().join("panic.json")).unwrap();
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().join("snapshots")));
        std::fs::create_dir_all(root.path().join("snapshots/demo")).unwrap();
        std::fs::write(root.path().join("snapshots/demo/restore.json"), "{}").unwrap();
        assert!(gate("demo").is_err());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
}

#[cfg(test)]
mod apply_tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    struct Fixture {
        root: tempfile::TempDir,
        instance: Rc<RefCell<Value>>,
        disk: Rc<RefCell<Value>>,
        calls: Rc<RefCell<Vec<String>>>,
    }
    impl Fixture {
        fn new(status: u64) -> Self {
            let root = tempfile::tempdir().unwrap();
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
            crate::snapshot::TEST_ROOT
                .with(|r| *r.borrow_mut() = Some(root.path().join("snapshots")));
            let mut instance = crate::workspace::desired("demo");
            instance["created_at"] = json!("2026-01-01");
            instance["status_code"] = json!(status);
            let instance = Rc::new(RefCell::new(instance));
            let disk = Rc::new(RefCell::new(
                json!({"name":"ws-demo","type":"custom","content_type":"block","config":{"size":"64GiB","user.vegetableos.project":"demo"}}),
            ));
            let calls = Rc::new(RefCell::new(Vec::new()));
            let (i, d, c) = (instance.clone(), disk.clone(), calls.clone());
            crate::incus::TEST_API.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |method, path| {
                    assert_eq!(method, "GET");
                    c.borrow_mut().push(
                        if path.starts_with("/instances/") {
                            "instance"
                        } else {
                            "disk"
                        }
                        .into(),
                    );
                    Ok(Some(if path.starts_with("/instances/") {
                        i.borrow().clone()
                    } else {
                        d.borrow().clone()
                    }))
                }));
            });
            let c = calls.clone();
            crate::panic::EFFECT.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |name, value| match name {
                    "panic_status" => {
                        c.borrow_mut().push("gate".into());
                        Ok(json!("clear"))
                    }
                    "drop-status" => Ok(json!(false)),
                    "workspace-command" => {
                        assert_eq!(value[0], "/usr/bin/incus");
                        assert_eq!(value[1], json!(["stop", "ws-demo", "--timeout=10"]));
                        c.borrow_mut().push("stop".into());
                        Ok(json!({"success":true}))
                    }
                    "workspace-delete" => {
                        c.borrow_mut().push("delete".into());
                        Ok(Value::Null)
                    }
                    _ => panic!("unexpected effect {name}"),
                }));
            });
            Self {
                root,
                instance,
                disk,
                calls,
            }
        }
        fn operation(&self) -> Operation {
            let op = Operation {
                kind: "workspace-delete".into(),
                node: "node".into(),
                target: "demo".into(),
                parameters: binding("demo").unwrap(),
                id: [0; 32],
                expires: 300,
            };
            self.calls.borrow_mut().clear();
            op
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            crate::incus::TEST_API.with(|f| *f.borrow_mut() = None);
            crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
            crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
            crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        }
    }
    #[test]
    fn older_template_delete_binds_original_identity_and_refuses_isolation_drift() {
        let fixture = Fixture::new(102);
        fixture.instance.borrow_mut()["expanded_config"]["user.vegetableos.template"] =
            json!("ubuntu-26.04-3.2.0");
        let op = fixture.operation();
        assert_eq!(apply(&op, || Ok(())).unwrap()["status"], "applied");
        assert_eq!(
            fixture.instance.borrow()["expanded_config"]["user.vegetableos.template"],
            "ubuntu-26.04-3.2.0"
        );
        fixture.instance.borrow_mut()["expanded_config"]["security.secureboot"] = json!("true");
        assert!(binding("demo").is_err());
        assert!(apply(&op, || panic!("consumed isolation drift")).is_err());
    }
    #[test]
    fn apply_orders_binding_consume_second_gate_stop_and_delete() {
        for status in [102, 103] {
            let fixture = Fixture::new(status);
            let op = fixture.operation();
            assert_eq!(
                apply(&op, || {
                    fixture.calls.borrow_mut().push("consume".into());
                    Ok(())
                })
                .unwrap()["status"],
                "applied"
            );
            let mut expected = vec!["gate", "instance", "disk", "consume", "gate", "instance"];
            if status != 102 {
                expected.push("stop");
            }
            expected.push("delete");
            assert_eq!(*fixture.calls.borrow(), expected);
        }
    }
    #[test]
    fn apply_refuses_disk_config_and_device_drift_before_consume() {
        for change in ["disk", "config", "devices"] {
            let fixture = Fixture::new(102);
            let op = fixture.operation();
            match change {
                "disk" => fixture.disk.borrow_mut()["created_at"] = json!("replacement"),
                "config" => fixture.instance.borrow_mut()["config"]["user.changed"] = json!("yes"),
                _ => fixture.instance.borrow_mut()["devices"] = json!({"changed":{}}),
            }
            assert_eq!(
                apply(&op, || panic!("consumed drift")).unwrap_err(),
                "workspace delete identity drift"
            );
            assert_eq!(*fixture.calls.borrow(), ["gate", "instance", "disk"]);
        }
    }
    #[test]
    fn apply_refuses_panic_or_restore_after_consume_before_any_effect() {
        for marker in ["panic.json", "snapshots/demo/restore.json"] {
            let fixture = Fixture::new(103);
            let op = fixture.operation();
            assert!(
                apply(&op, || {
                    fixture.calls.borrow_mut().push("consume".into());
                    let path = fixture.root.path().join(marker);
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, "{}").unwrap();
                    Ok(())
                })
                .is_err()
            );
            assert!(
                !fixture
                    .calls
                    .borrow()
                    .iter()
                    .any(|c| c == "stop" || c == "delete")
            );
        }
    }
    #[test]
    fn start_stop_runtime_state_is_not_identity_drift_but_uuid_is() {
        let fixture = Fixture::new(102);
        fixture.instance.borrow_mut()["config"] =
            json!({"volatile.uuid":"stable", "volatile.last_state.power":"STOPPED"});
        let op = fixture.operation();
        fixture.instance.borrow_mut()["status_code"] = json!(103);
        fixture.instance.borrow_mut()["config"]["volatile.last_state.power"] = json!("RUNNING");
        fixture.instance.borrow_mut()["config"]["volatile.last_state.ready"] = json!("true");
        fixture.instance.borrow_mut()["config"]["volatile.eth0.host_name"] = json!("tap-new");
        apply(&op, || Ok(())).unwrap();
        fixture.instance.borrow_mut()["config"]["volatile.uuid"] = json!("replacement");
        assert_eq!(
            apply(&op, || panic!("consumed new uuid")).unwrap_err(),
            "workspace delete identity drift"
        );
    }
}
