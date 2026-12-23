//! Delete a managed Windows workspace through the owner approval flow.
use crate::{incus::api, windows_setup, windows_workspace, workspace_delete};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use veg_common::authz::Operation;

// Keep the VM as a stopped, fenced target until its separate disk is gone.
// A fresh approval can resume a partial deletion without adopting a replacement disk.
pub(crate) const PENDING: &str = "user.vegetableos.windows-delete-disk";

struct Target {
    vm: Value,
    disk: Option<Value>,
    pending: Option<String>,
}

fn vm_path(name: &str) -> String {
    format!("/instances/{name}")
}
fn disk_path(name: &str) -> String {
    format!("/storage-pools/workspaces/volumes/custom/{name}-data")
}

impl Target {
    fn load(name: &str) -> Result<Self, String> {
        crate::workspace::validate_name(name)?;
        if name.starts_with("ws-") {
            return Err("invalid Windows workspace name".into());
        }
        let path = vm_path(name);
        let vm = api("GET", &path, None, true)?.ok_or("workspace missing")?;
        if !windows_workspace::is_pilot(&vm) {
            return Err("workspace missing".into());
        }
        let pending = vm["config"][PENDING].as_str().map(str::to_owned);
        let attached = !vm["expanded_devices"]["data"].is_null();
        if attached && vm["devices"]["data"] != windows_workspace::data_disk(name) {
            return Err("Windows workspace data disk identity changed".into());
        }
        let address = windows_workspace::reserved_address(name)?;
        if pending.is_some() {
            let mut original = vm.clone();
            original["expanded_config"]
                .as_object_mut()
                .ok_or("Windows workspace configuration unavailable")?
                .remove(PENDING);
            if !attached {
                original["expanded_devices"]["data"] = windows_workspace::data_disk(name);
            }
            windows_workspace::validate(&original, name, address.as_deref())?;
        } else {
            windows_workspace::validate(&vm, name, address.as_deref())?;
        }
        let disk = api("GET", &disk_path(name), None, true)?;
        match &disk {
            Some(disk) => {
                let owner = &disk["config"]["user.vegetableos.windows-workspace"];
                if disk["name"] != format!("{name}-data")
                    || disk["type"] != "custom"
                    || disk["content_type"] != "block"
                    || (!owner.is_null() && owner != name)
                    || disk["created_at"].as_str().is_none_or(str::is_empty)
                    || disk["used_by"]
                        != if attached {
                            json!([format!("/1.0{path}")])
                        } else {
                            json!([])
                        }
                    || pending
                        .as_ref()
                        .is_some_and(|id| id != &workspace_delete::disk_identity(disk))
                {
                    return Err("Windows workspace data disk identity changed".into());
                }
            }
            None if pending.is_some() && !attached => (),
            None => return Err("workspace disk missing".into()),
        }
        Ok(Self { vm, disk, pending })
    }

    fn parameters(&self) -> Result<BTreeMap<String, String>, String> {
        let mut params = workspace_delete::parameters(&self.vm)?;
        let identity = self.disk.as_ref().map(workspace_delete::disk_identity);
        params.insert("windows".into(), "true".into());
        params.insert(
            "disk_identity".into(),
            identity.unwrap_or_else(|| "removed".into()),
        );
        params.insert(
            "size".into(),
            match &self.disk {
                Some(disk) => disk["config"]["size"]
                    .as_str()
                    .ok_or("workspace size unavailable")?,
                None => "Data disk already removed",
            }
            .into(),
        );
        Ok(params)
    }
}

pub(crate) fn parameters(name: &str) -> Result<BTreeMap<String, String>, String> {
    Target::load(name)?.parameters()
}

pub(crate) fn apply(
    op: &Operation,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    let name = &op.target;
    crate::panic::allow_operations()?;
    let target = Target::load(name)?;
    if target.parameters()? != op.parameters {
        return Err("workspace delete identity drift".into());
    }
    consume()?;
    crate::panic::allow_operations()?;
    if target.vm["status_code"] != 102 {
        windows_workspace::set_state(name, false)?;
    }
    let target = Target::load(name)?;
    if target.vm["status_code"] != 102 || target.parameters()? != op.parameters {
        return Err("workspace delete identity drift".into());
    }
    let path = vm_path(name);
    if target.pending.is_none() {
        api(
            "PATCH",
            &path,
            Some(&json!({"config":{(PENDING):op.parameters["disk_identity"]}})),
            false,
        )?;
    }
    if !target.vm["expanded_devices"]["data"].is_null() {
        crate::workspace::command_status(
            "/usr/bin/incus",
            &["config", "device", "remove", name, "data"],
            None,
        )?;
    }
    let detached = Target::load(name)?;
    if detached.vm["status_code"] != 102
        || detached.vm["config"]["volatile.uuid"] != target.vm["config"]["volatile.uuid"]
        || detached.vm["created_at"] != target.vm["created_at"]
        || detached.pending.as_deref()
            != Some(
                target
                    .pending
                    .as_deref()
                    .unwrap_or(&op.parameters["disk_identity"]),
            )
        || !detached.vm["expanded_devices"]["data"].is_null()
    {
        return Err("workspace delete identity drift".into());
    }
    if detached.disk.is_some() {
        api("DELETE", &disk_path(name), None, false)?;
    }
    windows_setup::forget(name, &detached.vm)?;
    crate::windows_context::forget(name, &detached.vm)?;
    crate::workspace_network::forget_for(name, true)?;
    crate::workspace_return::forget(name);
    reconcile_network()?;
    api("DELETE", &path, None, false)?;
    Ok(json!({"status":"applied"}))
}

fn reconcile_network() -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("windows-delete-network", Value::Null) {
        return result.map(|_| ());
    }
    crate::net::ensure()
}

#[test]
fn interrupted_disk_deletion_keeps_vm_for_a_fresh_approval() {
    use std::{cell::RefCell, rc::Rc};
    let dir = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
    let name = "win11-pilot";
    let path = vm_path(name);
    let volume = disk_path(name);
    let devices = json!({
        "root":{"type":"disk","pool":"workspaces","path":"/","size":"72GiB","io.bus":"nvme"},
        "data":windows_workspace::data_disk(name),
        "vtpm":{"type":"tpm"}
    });
    let config = json!({
        "user.vegetableos.windows-pilot":"true","image.os":"Windows",
        "security.secureboot":"true","security.guestapi":"false","limits.cpu":"2","limits.memory":"6GiB"
    });
    let vm = Rc::new(RefCell::new(Some(json!({
        "name":name,"type":"virtual-machine","architecture":"x86_64","ephemeral":false,
        "status_code":102,"created_at":"2026-11-24T00:00:00Z",
        "config":config,"expanded_config":config,"devices":devices,"expanded_devices":devices
    }))));
    let disk = Rc::new(RefCell::new(Some(json!({
        "name":"win11-pilot-data","type":"custom","content_type":"block","config":{"size":"8GiB"},
        "created_at":"2026-11-24T00:00:01Z","used_by":[format!("/1.0{path}")]
    }))));
    let (test_vm, test_disk) = (vm.clone(), disk.clone());
    let identity = workspace_delete::disk_identity(disk.borrow().as_ref().unwrap());
    let mut fail = true;
    crate::incus::TEST_API.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |method, requested| {
            match (method, requested) {
                ("GET", request) if request == path => Ok(test_vm.borrow().clone()),
                ("GET", request) if request == volume => Ok(test_disk.borrow().clone()),
                ("PATCH", request) if request == path => {
                    let mut vm = test_vm.borrow_mut();
                    let vm = vm.as_mut().unwrap();
                    vm["config"][PENDING] = json!(identity);
                    vm["expanded_config"][PENDING] = json!(identity);
                    Ok(None)
                }
                ("DELETE", request) if request == volume => {
                    if std::mem::take(&mut fail) {
                        Err("storage unavailable".into())
                    } else {
                        test_disk.borrow_mut().take();
                        Ok(None)
                    }
                }
                ("DELETE", request) if request == path => {
                    assert!(test_disk.borrow().is_none());
                    test_vm.borrow_mut().take();
                    Ok(None)
                }
                _ => panic!("unexpected Incus request {method} {requested}"),
            }
        }));
    });
    let (test_vm, test_disk) = (vm.clone(), disk.clone());
    crate::panic::EFFECT.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move |effect, args| match effect {
            "panic_status" => Ok(json!("clear")),
            "drop-status" => Ok(json!(false)),
            "windows-delete-network" => Ok(Value::Null),
            "workspace-command" => {
                assert_eq!(args[1], json!(["config", "device", "remove", name, "data"]));
                let mut vm = test_vm.borrow_mut();
                let vm = vm.as_mut().unwrap();
                for key in ["devices", "expanded_devices"] {
                    vm[key].as_object_mut().unwrap().remove("data");
                }
                test_disk.borrow_mut().as_mut().unwrap()["used_by"] = json!([]);
                Ok(json!({"success":true}))
            }
            _ => panic!("unexpected effect {effect}"),
        }));
    });
    let mut op = Operation {
        kind: "workspace-delete".into(),
        node: "test-node".into(),
        target: name.into(),
        parameters: parameters(name).unwrap(),
        id: [1; 32],
        expires: 300,
    };
    assert_eq!(apply(&op, || Ok(())).unwrap_err(), "storage unavailable");
    assert!(disk.borrow().is_some());
    assert!(vm.borrow().as_ref().unwrap()["config"][PENDING].is_string());
    assert!(apply(&op, || panic!("consumed stale approval")).is_err());
    op.parameters = parameters(name).unwrap();
    let original = disk.borrow().as_ref().unwrap()["created_at"].clone();
    disk.borrow_mut().as_mut().unwrap()["created_at"] = json!("replacement");
    assert!(apply(&op, || panic!("consumed approval for a replaced disk")).is_err());
    disk.borrow_mut().as_mut().unwrap()["created_at"] = original;
    assert_eq!(apply(&op, || Ok(())).unwrap()["status"], "applied");
    assert!(vm.borrow().is_none());
    crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    crate::panic::EFFECT.with(|slot| *slot.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
