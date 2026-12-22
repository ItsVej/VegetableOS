//! Narrow owner workspace requests. Root computes limits; the node consumes approval.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Write, os::unix::fs::PermissionsExt};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    pub name: String,
    pub template: String,
    pub size_gib: u64,
    pub vcpu: u16,
    pub memory_gib: u16,
    pub t3_connect: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_machine: bool,
}
/// Owner-session creation (decision 79). Omitted sizes mean the whole machine;
/// explicit sizes keep custom allocation. T3 Connect defaults on.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub name: String,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub size_gib: Option<u64>,
    #[serde(default)]
    pub vcpu: Option<u16>,
    #[serde(default)]
    pub memory_gib: Option<u16>,
    #[serde(default)]
    pub t3_connect: Option<bool>,
    #[serde(default)]
    pub whole_machine: Option<bool>,
    #[serde(default)]
    pub windows_license_reviewed: bool,
}
impl Request {
    pub(crate) fn into_create(self) -> Result<Create, String> {
        let custom = [
            self.size_gib.is_some(),
            self.vcpu.is_some(),
            self.memory_gib.is_some(),
        ];
        let whole_machine = self.whole_machine.unwrap_or(!custom.contains(&true));
        if !whole_machine && custom.contains(&false) {
            return Err("invalid workspace request".into());
        }
        let create = Create {
            name: self.name,
            template: self
                .template
                .unwrap_or_else(|| crate::workspace::TEMPLATE.into()),
            // Whole-machine sizes are always computed by root; typed values are ignored.
            size_gib: self.size_gib.unwrap_or(1),
            vcpu: self.vcpu.unwrap_or(1),
            memory_gib: self.memory_gib.unwrap_or(MIN_MEMORY_GIB),
            t3_connect: self.t3_connect.unwrap_or(true),
            whole_machine,
        };
        if !create.valid() {
            return Err("invalid workspace request".into());
        }
        Ok(create)
    }
}
/// Create directly for the signed-in owner session; no passkey (decision 79).
pub(crate) fn create_direct(body: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(body).map_err(|_| "invalid workspace request")?;
    if request.template.as_deref() == Some(crate::windows_workspace::TEMPLATE) {
        return crate::windows_workspace::create_locked(&request);
    }
    let mut create = request.into_create()?;
    create.compute()?;
    create.admit()?;
    create.create()
}
impl Create {
    pub(crate) fn valid(&self) -> bool {
        crate::workspace::validate_name(&self.name).is_ok()
            && self.template == crate::workspace::TEMPLATE
            && self.size_gib >= 1
            && (self.whole_machine || self.size_gib <= 1024)
            && self.vcpu >= 1
            && (self.whole_machine || self.vcpu <= 64)
            && self.memory_gib >= MIN_MEMORY_GIB
            && (self.whole_machine || self.memory_gib <= 256)
    }
    pub(crate) fn parameters(&self) -> Result<BTreeMap<String, String>, String> {
        if !self.valid() {
            return Err("invalid workspace request".into());
        }
        let mut parameters = BTreeMap::from([(
            "workspace".into(),
            serde_json::to_string(self).map_err(|_| "invalid workspace request")?,
        )]);
        if self.t3_connect {
            parameters.insert(
                "t3_connect_policy".into(),
                crate::t3_connect::creation_policy(),
            );
        }
        Ok(parameters)
    }
    pub(crate) fn compute(&mut self) -> Result<(), String> {
        if self.whole_machine {
            let rows = instances()?;
            check_exclusive(&rows, true, None)?;
            (self.vcpu, self.memory_gib) = whole_capacity(&rows)?;
            self.size_gib = crate::pool::whole_machine_size()?;
        }
        Ok(())
    }
    pub(crate) fn admit(&self) -> Result<(), String> {
        crate::t3_connect::require_fresh(&self.name)?;
        #[cfg(test)]
        if let Some(result) = crate::panic::effect("workspace-admit", json!(self)) {
            return result.map(|_| ());
        }
        self.parameters()?;
        let instances = instances()?;
        check_exclusive(&instances, self.whole_machine, None)?;
        self.check_remaining(whole_capacity(&instances).map_err(|_| {
            "This machine does not have that much CPU or memory free. Choose a smaller size or delete a workspace."
        })?)?;
        crate::workspace::template_fingerprint()
            .map_err(|e| veg_common::validation::workspace_prepare_message(&e).to_owned())?;
        crate::panic::allow_operations().map_err(|e| {
            if e.contains("panic") {
                "Frost is active on this machine. Use your passkey to thaw it before creating a workspace.".to_owned()
            } else {
                veg_common::validation::workspace_prepare_message(&e).to_owned()
            }
        })?;
        if crate::workspace::get_instance(&self.name).map_err(|_| "Workspace storage is unavailable. Check this machine's storage pool and try again.")?.is_some()
            || crate::changes_vm::workspace_profile(&self.name).map_err(|_| "Workspace storage is unavailable. Check this machine's storage pool and try again.")?.is_some()
        {
            return Err(format!("Workspace '{}' already exists. Find it under Workspaces.", self.name));
        }
        crate::pool::workspace_admit(self.size_gib).map_err(|e| {
            if self.whole_machine && e.contains("requested storage headroom") {
                "Storage changed since preparation. Create the whole-machine approval again."
                    .to_owned()
            } else {
                pool_message(&e).to_owned()
            }
        })
    }
    fn check_remaining(&self, (cpu, memory): (u16, u16)) -> Result<(), String> {
        if self.whole_machine && (self.vcpu != cpu || self.memory_gib != memory) {
            return Err("Machine resources changed. Create the approval again.".into());
        }
        if self.vcpu > cpu || self.memory_gib > memory {
            return Err("This machine does not have that much CPU or memory free. Choose a smaller size or delete a workspace.".into());
        }
        Ok(())
    }
    pub(crate) fn create(&self) -> Result<Value, String> {
        #[cfg(test)]
        if let Some(result) = crate::panic::effect("workspace-create", json!(self)) {
            return result;
        }
        if self.whole_machine {
            crate::changes_vm::write_whole_machine(self)?;
        } else {
            crate::changes_vm::write_workspace_profile(&self.name, self.vcpu, self.memory_gib)?;
        }
        if let Err(error) = crate::workspace::lifecycle_size("create", &self.name, self.size_gib) {
            if crate::workspace::get_instance(&self.name)?.is_none() {
                crate::changes_vm::remove_workspace_profile(&self.name)?;
            }
            return Err(error);
        }
        crate::t3_connect::configure_created(&self.name, self.t3_connect).map_err(|e| format!("Workspace created but T3 Connect setup failed: {e}. Keep it stopped and inspect its state; use Settings → Enable T3 Connect to retry."))?;
        Ok(json!({"status":"created","workspace":self.name,"t3_connect":self.t3_connect}))
    }
}
pub(crate) fn capacity() -> Result<(u16, u16), String> {
    let cpu = u16::try_from(
        std::thread::available_parallelism()
            .map_err(|_| "CPU capacity unavailable")?
            .get(),
    )
    .map_err(|_| "CPU capacity unavailable")?;
    let memory = fs::read_to_string("/proc/meminfo").map_err(|_| "memory capacity unavailable")?;
    let kib = memory
        .lines()
        .find_map(|l| {
            l.strip_prefix("MemTotal:")
                .and_then(|s| s.split_whitespace().next())
                .and_then(|s| s.parse::<u64>().ok())
        })
        .ok_or("memory capacity unavailable")?;
    Ok((
        cpu,
        u16::try_from(kib / 1024 / 1024).map_err(|_| "memory capacity overflow")?,
    ))
}
fn no_storage(reserved: bool) -> &'static str {
    if reserved {
        "Workspace storage was not set up on this machine. Its own screen shows the reason."
    } else {
        "This machine was installed without workspace storage. Install it again on a drive of 120 GB or more."
    }
}
fn availability_reason(resource: &str, error: &str) -> String {
    if resource == "storage" {
        if error.contains("Volume group") && error.contains("not found") {
            // The installer leaves this behind when it reserved room for workspaces.
            no_storage(std::path::Path::new("/var/lib/vegetableos/installer-pool").exists())
        } else if error.contains("minimum 1 GiB") || error.contains("POOL-REFUSED") {
            "No workspace disk capacity remains after storage safety headroom. Free storage and refresh availability."
        } else {
            "Workspace storage availability could not be measured. Check the storage pool in machine settings and refresh availability."
        }
    } else if error.contains("minimum 1 CPU") {
        "No CPU or memory capacity remains after host reserves and existing VM allocations. Reduce or delete existing VM allocations and refresh availability; stopping a VM does not release its allocation."
    } else {
        "CPU or memory availability could not be measured. Check the machine role and existing VMs’ fixed resource limits, then refresh availability."
    }.into()
}

#[test]
fn custom_admission_rechecks_competing_and_stopped_allocations() {
    let request: Create = serde_json::from_value(json!({"name":"demo","template":crate::workspace::TEMPLATE,"size_gib":64,"vcpu":4,"memory_gib":8,"t3_connect":false})).unwrap();
    request
        .check_remaining(reserved_capacity(8, 32, true, 0, 0).unwrap())
        .unwrap();
    // Stopped VMs still commit their configured limits, across every Incus project.
    let rows = json!([{"status":"Stopped","project":"other","expanded_config":{"limits.cpu":"3","limits.memory":"20GiB"}}]);
    let remaining = whole_capacity_for(&rows, 8, 32, true).unwrap();
    assert_eq!(remaining, (3, 7));
    assert!(
        request
            .check_remaining(remaining)
            .unwrap_err()
            .contains("Choose a smaller size")
    );
    assert!(request.check_remaining((6, 7)).is_err());
}
#[test]
fn availability_failures_are_specific_and_do_not_expose_raw_errors() {
    assert!(availability_reason("compute", "minimum 1 CPU").contains("No CPU or memory"));
    assert!(availability_reason("storage", "minimum 1 GiB").contains("No workspace disk"));
    assert!(
        availability_reason("compute", "private socket path").contains("could not be measured")
    );
    assert!(!availability_reason("storage", "secret path").contains("secret"));
    let missing = "lvs failed (exit status: 5): Volume group \"veg-workspaces\" not found";
    assert_eq!(availability_reason("storage", missing), no_storage(false));
    assert!(no_storage(false).contains("120 GB") && !no_storage(true).contains("drive"));
}

pub(crate) fn status() -> Result<Value, String> {
    let (cpu, memory) = capacity()?;
    let resources = crate::incus::resources();
    // Presentation only: admission recomputes these values before preparing approval.
    let sizing = (|| -> Result<Value, String> {
        // The kernel registers this device only when the processor and firmware allow it.
        if !std::path::Path::new("/sys/class/misc/kvm").exists() {
            return Err("Virtualisation is off on this machine. Restart it, open its firmware setup (often F2 or Del) and turn on Intel VT-x or AMD SVM.".into());
        }
        let rows = instances().map_err(|_| "VM availability could not be read. Check the machine’s VM service, then refresh availability.")?;
        let (available_cpu, available_memory) =
            whole_capacity(&rows).map_err(|e| availability_reason("compute", &e))?;
        let disk = crate::pool::available_workspace_size()
            .map_err(|e| availability_reason("storage", &e))?;
        let role = fs::read_to_string("/etc/vegetableos/role").map_err(|_| "Machine role could not be read. Check the node configuration and refresh availability.")?;
        let reserve = if role.trim() == "hub" {
            HUB_RESERVE
        } else {
            NODE_RESERVE
        };
        Ok(
            json!({"size_gib":disk,"vcpu":available_cpu,"memory_gib":available_memory,
            "host_vcpu":reserve.0,"host_memory_gib":reserve.1,
            "total_vcpu":cpu,"total_memory_gib":memory,
            "single_workspace_available":check_exclusive(&rows, true, None).is_ok()}),
        )
    })();
    let availability_error = sizing.as_ref().err().cloned();
    let sizing = sizing.ok();
    let free = sizing
        .as_ref()
        .and_then(|v| v["size_gib"].as_u64())
        .unwrap_or(0);
    let available_cpu = sizing
        .as_ref()
        .and_then(|v| v["vcpu"].as_u64())
        .unwrap_or(0);
    let available_memory = sizing
        .as_ref()
        .and_then(|v| v["memory_gib"].as_u64())
        .unwrap_or(0);
    let listing = crate::incus::api("GET", "/instances?recursion=1", None, false);
    let windows_pilots = listing
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .map(list_windows_pilots);
    let workspaces = workspace_listing(listing, &mut |name| {
        crate::incus::api(
            "GET",
            &format!("/storage-pools/workspaces/volumes/custom/ws-{name}"),
            None,
            true,
        )
    });
    let whole_machine = crate::changes_vm::whole_machine_names().ok();
    let has_workspaces = workspaces.as_ref().is_some_and(|rows| !rows.is_empty())
        || windows_pilots.as_ref().is_some_and(|rows| !rows.is_empty());
    let windows_template = crate::windows_workspace::image()
        .ok()
        .flatten()
        .map(|image| {
            json!({
                "id": crate::windows_workspace::TEMPLATE,
                "system_disk_gib": crate::windows_workspace::ROOT_GIB,
                "unattended": image.unattended,
                "license_review": image.unattended
            })
        });
    // Installs from before the dedicated broker directory keep a config the broker no longer reads.
    let legacy_model = legacy_broker(
        std::path::Path::new("/etc/vegetableos/broker.json").exists(),
        std::path::Path::new("/etc/vegetableos/broker/config.json").exists(),
    );
    let model = fs::read("/etc/vegetableos/broker/config.json")
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let model_configured = model.as_ref().is_some_and(|v| {
        v["route"] == "subscription"
            && ["http://127.0.0.1:8317", "http://127.0.0.1:8318"]
                .contains(&v["upstream"].as_str().unwrap_or_default())
    });
    let adapter = if model
        .as_ref()
        .is_some_and(|v| v["upstream"] == "http://127.0.0.1:8318")
    {
        "vegetableos-model-relay.service"
    } else {
        "cliproxyapi.service"
    };
    let model_ready = model_configured
        && [adapter, "veg-broker.service"].iter().all(|unit| {
            std::process::Command::new("/usr/bin/systemctl")
                .args(["is-active", "--quiet", unit])
                .status()
                .is_ok_and(|s| s.success())
        });
    // A presentation hint from the last validated login. The checker writes expected.json;
    // keep polling side-effect free and revalidate the store in prepare/apply instead.
    let signed_in = std::path::Path::new("/var/lib/vegetableos/cliproxyapi/ready").is_file();
    let template_status = crate::workspace::template_fingerprint();
    let installing = template_status.is_err() && crate::template::kick();
    // No keys, token files, or device codes cross this boundary.
    Ok(
        json!({"frozen":crate::panic::frozen_status(),"template":crate::workspace::TEMPLATE,"resource_availability":sizing,"availability_error":availability_error,"defaults":{"size_gib":64.min(free),"vcpu":4.min(available_cpu),"memory_gib":8.min(available_memory)},"capacity":{"size_gib":free.min(1024),"vcpu":available_cpu.min(64),"memory_gib":available_memory.min(256)},"whole_machine":whole_machine.as_ref().and_then(|names| names.first()),"whole_machine_available":sizing.as_ref().is_some_and(|v| v["single_workspace_available"] == true) && workspaces.as_ref().is_some_and(Vec::is_empty) && whole_machine.as_ref().is_some_and(Vec::is_empty),"workspaces":workspaces,"windows_pilots":windows_pilots,"windows_template":windows_template,"workspace_listing":if workspaces.is_some(){"available"}else{"unavailable"},"workspace_status":workspace_status(has_workspaces, resources.is_ok(), template_status.as_ref().err().map(String::as_str), installing),"chatgpt":model_status(model.as_ref(), model_configured.then_some(model_ready), legacy_model, signed_in),"t3":{"state":if has_workspaces {"in progress"}else{"not started"},"reason":"Open the workspace’s Set up tab to connect with T3 Code."}}),
    )
}
fn workspace_listing(
    instances: Result<Option<Value>, String>,
    volume: &mut impl FnMut(&str) -> Result<Option<Value>, String>,
) -> Option<Vec<Value>> {
    instances
        .ok()
        .flatten()
        .and_then(|rows| list_workspaces(&rows, volume).ok())
}

// Owner inventory only. Pilot VMs keep their Incus identity and lifecycle.
fn list_windows_pilots(instances: &Value) -> Vec<Value> {
    instances
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|instance| {
            let name = instance["name"].as_str()?;
            let config = &instance["expanded_config"];
            if !crate::windows_workspace::is_pilot(instance)
                || name.starts_with("ws-")
                || crate::workspace::validate_name(name).is_err()
            {
                return None;
            }
            Some(json!({
                "name": name,
                "state": if instance["config"][crate::windows_delete::PENDING].is_null() {
                    instance["status"].as_str()?
                } else {
                    "Deletion incomplete"
                },
                "cpus": config["limits.cpu"].as_str(),
                "memory": config["limits.memory"].as_str(),
                "unattended": crate::windows_setup::enabled(instance),
                "context_supported": crate::windows_setup::identity(instance).is_ok(),
                "delete_supported": true,
                "network_attached": instance["expanded_devices"].as_object()
                    .map(|devices| devices.values().any(|device| device["type"] == "nic"))
            }))
        })
        .collect()
}
#[test]
fn unavailable_incus_keeps_workspace_status_available() {
    let rows = workspace_listing(Err("private socket error".into()), &mut |_| {
        panic!("no volumes without Incus")
    });
    assert_eq!(json!(rows), Value::Null);
    let step = workspace_status(false, false, None, false);
    assert_eq!(step["state"], "unavailable");
    assert!(
        step["reason"]
            .as_str()
            .unwrap()
            .contains("Provision or repair")
    );
}
#[test]
fn windows_pilot_listing_requires_explicit_opt_in_and_a_windows_vm() {
    let pilot = json!({
        "name": "win11-pilot",
        "type": "virtual-machine",
        "status": "Stopped",
        "config": {"user.vegetableos.windows-pilot": "true"},
        "expanded_devices": {"root":{"type":"disk"},"vtpm":{"type":"tpm"}},
        "expanded_config": {
            "image.os": "Windows",
            "user.vegetableos.windows-pilot": "true",
            "limits.cpu": "2",
            "limits.memory": "6GiB",
            "user.private-note": "never returned"
        }
    });
    let mut networked = pilot.clone();
    networked["name"] = json!("windows-with-nic");
    networked["expanded_devices"]["eth0"] = json!({"type":"nic"});
    networked["config"]["volatile.uuid"] = json!("ae994ccb-9a08-474f-a4fd-61549391c1b5");
    networked["config"][crate::windows_setup::CONFIG] = json!(crate::windows_setup::VERSION);
    let mut unlisted = pilot.clone();
    unlisted["config"] = json!({});
    let mut linux = pilot.clone();
    linux["expanded_config"]["image.os"] = json!("Ubuntu");
    let mut managed_workspace = pilot.clone();
    managed_workspace["name"] = json!("ws-windows");
    let mut container = pilot.clone();
    container["type"] = json!("container");
    let mut invalid_name = pilot.clone();
    invalid_name["name"] = json!("win11;other");

    assert_eq!(
        list_windows_pilots(&json!([
            pilot,
            networked,
            unlisted,
            linux,
            managed_workspace,
            container,
            invalid_name
        ])),
        vec![
            json!({"name":"win11-pilot","state":"Stopped","cpus":"2","memory":"6GiB","network_attached":false,"unattended":false,"context_supported":false,"delete_supported":true}),
            json!({"name":"windows-with-nic","state":"Stopped","cpus":"2","memory":"6GiB","network_attached":true,"unattended":true,"context_supported":true,"delete_supported":true})
        ]
    );
}

// Presentation only: incomplete instances remain visible without passing lifecycle validation.
fn list_workspaces(
    instances: &Value,
    volume: &mut impl FnMut(&str) -> Result<Option<Value>, String>,
) -> Result<Vec<Value>, String> {
    Ok(instances
        .as_array()
        .ok_or("invalid workspace listing")?
        .iter()
        .filter_map(|v| {
            let name = v["name"].as_str()?.strip_prefix("ws-")?;
            if crate::workspace::validate_name(name).is_err() {
                return None;
            }
            let config = &v["expanded_config"];
            let disk = volume(name).ok().flatten();
            let delete_blocked_reason = if v["created_at"].as_str().is_none_or(str::is_empty) {
                Some(format!("Workspace creation record missing: inspect it on the machine before using sudo veg-node workspace delete {name}. Deletion refuses isolation mismatches."))
            } else if crate::workspace::upgraded_instance(v, name).is_err() {
                Some(format!("Workspace isolation or template metadata invalid: inspect on the machine and repair before using sudo veg-node workspace delete {name}. Deletion refuses isolation mismatches."))
            } else if disk.as_ref().is_none_or(|d| crate::workspace::validate_volume(d, name).is_err() || d["config"]["size"].as_str().is_none()) {
                Some(format!("Workspace disk missing or invalid: repair or clean up on the machine with sudo veg-node workspace delete {name}."))
            } else { None };
            Some(json!({"delete_blocked_reason":delete_blocked_reason,"name":name,"whole_machine":crate::changes_vm::whole_machine(name).ok().flatten().is_some(),"t3_connect":crate::t3_connect::enabled(name),"mcp_delivery":crate::guest_mcp::status(name),"claude_delivery":crate::workspace_clis::status(name),"grok_delivery":crate::workspace_clis::delivery(name,"grok"),"antigravity_delivery":crate::workspace_clis::delivery(name,"agy"),"muse_delivery":crate::workspace_clis::delivery(name,"muse"),"state":v["status"],
            "size":disk.as_ref().map(|d| &d["config"]["size"]),
            "cpus":config["limits.cpu"],"memory":config["limits.memory"],
            "template":config["user.vegetableos.template"],"created_at":v["created_at"]}))
        })
        .collect::<Vec<_>>())
}
fn workspace_status(
    has_workspaces: bool,
    storage_ready: bool,
    template_error: Option<&str>,
    installing: bool,
) -> Value {
    let installing_reason = "New workspaces need the template. The workspace template is being installed on this machine.";
    json!({"state": if has_workspaces {"done"} else if !storage_ready || (template_error.is_some() && !installing) {"unavailable"} else if installing {"in progress"} else {"not started"},
        "reason": if !storage_ready {"Workspace storage is unavailable. Provision or repair it in machine settings.".to_owned()} else if installing {installing_reason.to_owned()} else if let Some(error) = template_error {format!("New workspaces need the template. {}", veg_common::validation::workspace_prepare_message(error))} else {String::new()}})
}
#[test]
fn existing_workspaces_stay_done_without_template() {
    let status = workspace_status(true, true, Some("workspace template missing"), false);
    assert_eq!(status["state"], "done");
    assert!(
        status["reason"]
            .as_str()
            .unwrap()
            .contains("New workspaces need the template")
    );
    assert_eq!(
        workspace_status(false, true, Some("missing"), false)["state"],
        "unavailable"
    );
    let installing = workspace_status(
        false,
        true,
        Some("versioned template is not imported"),
        true,
    );
    assert_eq!(installing["state"], "in progress");
    assert_eq!(
        installing["reason"],
        "New workspaces need the template. The workspace template is being installed on this machine."
    );
    assert_eq!(
        workspace_status(true, true, Some("versioned template is not imported"), true)["state"],
        "done"
    );
}
fn model_status(
    config: Option<&Value>,
    running: Option<bool>,
    legacy: bool,
    signed_in: bool,
) -> Value {
    if config.is_some_and(|v| v["upstream"] == "http://127.0.0.1:8318") {
        return json!({"managed_by_hub":true,"state":if running==Some(true){"done"}else{"unavailable"},"reason":if running==Some(true){"Uses the shared hub subscriptions. Sign in to providers once on the hub."}else{"The hub model relay is not running. Provider sign-in belongs on the hub, not this machine."}});
    }
    chatgpt_status(running, legacy, signed_in)
}

fn chatgpt_status(model_running: Option<bool>, legacy_model: bool, signed_in: bool) -> Value {
    json!({"state":if model_running == Some(true) {"done"} else if model_running == Some(false) && !signed_in && !legacy_model {"not started"} else if legacy_model || model_running.is_some() {"unavailable"} else if signed_in {"in progress"} else {"not started"},"reason":if legacy_model {"An older ChatGPT setup was found at /etc/vegetableos/broker.json. Move it to /etc/vegetableos/broker/config.json on the machine, then restart veg-broker."} else if model_running == Some(true) {"Connected. Canopy does not check whether your subscription is active."} else if model_running == Some(false) && !signed_in {"Sign in again to connect ChatGPT."} else if model_running == Some(false) {"ChatGPT is configured but not running. cliproxyapi.service or veg-broker.service is inactive. Check vegetableos-model-route.service on the machine and restart it after resolving any skipped condition or service error."} else if signed_in {"Signed in. Turn it on with your passkey."} else {"Sign in to connect ChatGPT."}})
}
#[test]
fn model_changes_do_not_require_another_approval() {
    let stale = json!({"models":["gpt-5-codex"]});
    assert_eq!(
        model_status(Some(&stale), Some(true), false, true)["state"],
        "done"
    );
    for (running, signed_in, state) in [
        (Some(false), false, "not started"),
        (Some(false), true, "unavailable"),
        (None, true, "in progress"),
    ] {
        let status = model_status(Some(&stale), running, false, signed_in);
        assert!(status.get("update_required").is_none());
        assert_eq!(status["state"], state);
    }
}
#[test]
fn signed_in_is_distinct_from_enabled() {
    assert_eq!(chatgpt_status(None, false, true)["state"], "in progress");
    assert_eq!(chatgpt_status(None, false, false)["state"], "not started");
    assert_eq!(chatgpt_status(Some(true), false, true)["state"], "done");
    assert_eq!(chatgpt_status(None, true, true)["state"], "unavailable");
}

/// A pre-directory install keeps `/etc/vegetableos/broker.json`, which the broker no longer reads.
fn legacy_broker(old_config: bool, new_config: bool) -> bool {
    old_config && !new_config
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_broker_config_is_reported_only_without_the_new_one() {
        assert!(legacy_broker(true, false));
        assert!(!legacy_broker(true, true));
        assert!(!legacy_broker(false, false));
        assert!(!legacy_broker(false, true));
    }
    #[test]
    fn closed_workspace_request_and_size_bounds() {
        let good = json!({"name":"demo","template":crate::workspace::TEMPLATE,"size_gib":64,"vcpu":4,"memory_gib":8,"t3_connect":true});
        assert!(
            serde_json::from_value::<Create>(good.clone())
                .unwrap()
                .valid()
        );
        for (key, value) in [
            ("name", json!("../bad")),
            ("template", json!("remote:latest")),
            ("size_gib", json!(0)),
            ("size_gib", json!(1025)),
            ("vcpu", json!(0)),
            ("memory_gib", json!(257)),
            ("assertion", json!({})),
        ] {
            let mut bad = good.clone();
            bad[key] = value;
            assert!(serde_json::from_value::<Create>(bad).map_or(true, |r| !r.valid()));
        }
        assert_eq!(crate::workspace::DEFAULT_SIZE_GIB, 64);
    }
}

fn route_parameters(
    bytes: Option<&[u8]>,
    epoch_day: u64,
) -> Result<BTreeMap<String, String>, String> {
    // Absent is a domain-separated state, never the digest of empty file bytes.
    let previous_digest = bytes.map_or_else(
        || veg_common::identity::digest_hex(b"vegetableos:model-route:previous-state:absent:v1"),
        veg_common::identity::digest_hex,
    );
    let mut config: Value = match bytes {
        Some(bytes) => {
            serde_json::from_slice(bytes).map_err(|_| "broker configuration unavailable")?
        }
        None => json!({
            "state_dir":"/var/lib/vegetableos/broker",
            "workspace_dir":"/var/lib/vegetableos/snapshots",
            "epoch_day":epoch_day,
            "listen":format!("{}:{}", veg_common::egress::HOST, veg_common::egress::BROKER_PORT),
            "guest_bridge_address":veg_common::egress::HOST,
            "header_readers_per_peer":4,
            "max_workspaces":16,
        }),
    };
    let object = config
        .as_object_mut()
        .ok_or("broker configuration unavailable")?;
    for key in [
        "task_limit",
        "day_limit",
        "models",
        "catalog_providers",
        "max_input_tokens",
        "max_output_tokens",
        "default_output_tokens",
        "workspace_concurrency",
        "upstream_total_seconds",
    ] {
        object.remove(key);
    }
    config["route"] = json!("subscription");
    config["upstream"] = json!("http://127.0.0.1:8317");
    config["credential_file"] = json!("/var/lib/vegetableos/cliproxyapi/broker-key");
    config["price_micros"] = json!(0);
    let mut parameters = BTreeMap::from([
        ("previous_digest".into(), previous_digest),
        ("broker_config".into(), config.to_string()),
    ]);
    if bytes.is_none() {
        parameters.insert("previous_state".into(), "absent".into());
    }
    Ok(parameters)
}
pub(crate) fn require_model_route(
    op: &veg_common::authz::Operation,
    current: &BTreeMap<String, String>,
) -> Result<(), String> {
    if op.target != "node" || &op.parameters != current {
        return Err("model route drift".into());
    }
    Ok(())
}
pub(crate) fn model_route() -> Result<BTreeMap<String, String>, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("model-rebuild", Value::Null) {
        return serde_json::from_value(result?).map_err(|e| e.to_string());
    }
    model_route_at(
        std::path::Path::new("/etc/vegetableos/broker/config.json"),
        std::path::Path::new("/etc/vegetableos/broker.json"),
        &crate::panic::broker_state(),
    )
}
fn model_route_at(
    path: &std::path::Path,
    legacy: &std::path::Path,
    state: &std::path::Path,
) -> Result<BTreeMap<String, String>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // A legacy config must be migrated, never silently replaced with fresh quotas.
            match fs::symlink_metadata(legacy) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    match fs::symlink_metadata(state) {
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            route_parameters(None, veg_broker::now() / 86400)
                        }
                        _ => Err(
                            "existing broker state requires restoring its configuration first"
                                .into(),
                        ),
                    }
                }
                _ => Err("migrate legacy broker configuration first".into()),
            }
        }
        _ => {
            crate::init::sole_private_file(path)?;
            route_parameters(
                Some(&fs::read(path).map_err(|_| "broker configuration unavailable")?),
                veg_broker::now() / 86400,
            )
        }
    }
}
pub(crate) fn check_model_containment() -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("network-check", Value::Null) {
        return result.map(|_| ());
    }
    crate::net::check()
}
pub(crate) fn check_model() -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("model-store", Value::Null) {
        return result.map(|_| ());
    }
    if !std::path::Path::new("/var/lib/vegetableos/cliproxyapi/ready").is_file() {
        return Err("sign in first".into());
    }
    if !std::process::Command::new("/usr/libexec/vegetableos-cliproxyapi-check")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("model store validation failed".into());
    }
    Ok(())
}
pub(crate) fn apply_model(
    op: &veg_common::authz::Operation,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    #[cfg(test)]
    if let Some(stage) = crate::panic::effect("model-stage", json!(op)) {
        stage?;
        require_model_route(op, &model_route()?)?;
        consume()?;
        crate::panic::allow_operations()?;
        crate::panic::effect("model-replace", json!(op)).unwrap()?;
        return activate_model();
    }
    install_model_at(
        std::path::Path::new("/etc/vegetableos/broker"),
        op,
        (0, 0),
        || {
            require_model_route(op, &model_route()?)?;
            consume()?;
            // dispatch holds the operation lock; panic barriers are checked after consumption.
            crate::panic::allow_operations()
        },
    )?;
    activate_model()
}
/// Stage and validate before the final drift/approval check, then install atomically.
fn install_model_at(
    directory: &std::path::Path,
    op: &veg_common::authz::Operation,
    owner: (u32, u32),
    before_install: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(|_| "route write failed")?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| "route write failed")?;
    temp.write_all(op.parameters["broker_config"].as_bytes())
        .map_err(|_| "route write failed")?;
    temp.as_file()
        .sync_all()
        .map_err(|_| "route write failed")?;
    let config = veg_broker::Config::load_owned(temp.path(), owner)?;
    veg_broker::proxy::validate_upstream(&config, owner)?;
    config.validate_policy()?;
    before_install()?;
    let destination = directory.join("config.json");
    if op
        .parameters
        .get("previous_state")
        .is_some_and(|s| s == "absent")
    {
        temp.persist_noclobber(destination)
            .map_err(|_| "route write failed or model route drift")?;
    } else {
        temp.persist(destination)
            .map_err(|_| "route write failed")?;
    }
    fs::File::open(directory)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "route directory sync failed".into())
}
fn activate_model() -> Result<Value, String> {
    for args in [
        vec!["daemon-reload"],
        vec!["start", "cliproxyapi.service"],
        vec!["start", "veg-broker.service"],
        vec!["restart", "veg-broker.service"],
    ] {
        #[cfg(test)]
        if let Some(result) = crate::panic::effect("model-start", json!(args)) {
            result?;
            continue;
        }
        if !std::process::Command::new("/usr/bin/systemctl")
            .args(args)
            .status()
            .is_ok_and(|s| s.success())
        {
            return Err("route configured; service activation failed".into());
        }
    }
    Ok(json!({"status":"configured and active","subscription_health_checked":false}))
}
#[test]
fn absent_route_has_exact_canonical_config_and_valid_broker_policy() {
    let day = veg_broker::now() / 86400;
    let parameters = route_parameters(None, day).unwrap();
    let expected = json!({
        "state_dir":"/var/lib/vegetableos/broker",
        "workspace_dir":"/var/lib/vegetableos/snapshots",
        "epoch_day":day,
        "listen":"10.231.0.1:8444",
        "guest_bridge_address":"10.231.0.1",
        "header_readers_per_peer":4,"max_workspaces":16,
        "route":"subscription","upstream":"http://127.0.0.1:8317",
        "credential_file":"/var/lib/vegetableos/cliproxyapi/broker-key",
        "price_micros":0
    });
    assert_eq!(
        parameters,
        BTreeMap::from([
            ("previous_state".into(), "absent".into()),
            (
                "previous_digest".into(),
                veg_common::identity::digest_hex(
                    b"vegetableos:model-route:previous-state:absent:v1"
                )
            ),
            ("broker_config".into(), expected.to_string()),
        ])
    );
    let config: veg_broker::Config = serde_json::from_str(&parameters["broker_config"]).unwrap();
    config.validate_policy().unwrap();
    veg_broker::route::subscription_origin(&config).unwrap();
    assert!(config.valid_listen());
    assert_ne!(
        parameters["previous_digest"],
        veg_common::identity::digest_hex(b"")
    );
}
#[test]
fn absent_route_refuses_appearing_config_and_day_or_limit_drift() {
    let parameters = route_parameters(None, 20757).unwrap();
    let op = veg_common::authz::Operation {
        kind: "model-route".into(),
        node: "a".into(),
        target: "node".into(),
        parameters: parameters.clone(),
        id: [1; 32],
        expires: 100,
    };
    require_model_route(&op, &route_parameters(None, 20757).unwrap()).unwrap();
    let bytes = parameters["broker_config"].as_bytes();
    assert!(require_model_route(&op, &route_parameters(Some(bytes), 20757).unwrap()).is_err());
    let mut changed: Value = serde_json::from_slice(bytes).unwrap();
    changed["task_limit"]["tokens"] = json!(42);
    assert!(
        require_model_route(
            &op,
            &route_parameters(Some(changed.to_string().as_bytes()), 20757).unwrap()
        )
        .is_err()
    );
    assert!(require_model_route(&op, &route_parameters(None, 20758).unwrap()).is_err());
    let mut no_absent = parameters.clone();
    no_absent.remove("previous_state");
    assert!(require_model_route(&op, &no_absent).is_err());
    // Existing configuration drops retired model/request policy.
    let existing = route_parameters(Some(changed.to_string().as_bytes()), 20758).unwrap();
    assert_eq!(existing.len(), 2);
    changed.as_object_mut().unwrap().remove("task_limit");
    changed.as_object_mut().unwrap().remove("day_limit");
    for key in [
        "models",
        "catalog_providers",
        "max_input_tokens",
        "max_output_tokens",
        "default_output_tokens",
        "workspace_concurrency",
        "upstream_total_seconds",
    ] {
        changed.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(existing["broker_config"], changed.to_string());
}
#[test]
fn route_binds_previous_bytes_and_removes_legacy_limits() {
    let a=br#"{"task_limit":{"tokens":5},"day_limit":{"tokens":10},"max_output_tokens":100,"max_input_tokens":1000}"#;
    let p = route_parameters(Some(a), 1).unwrap();
    let c: Value = serde_json::from_str(&p["broker_config"]).unwrap();
    assert!(c.get("task_limit").is_none());
    assert!(c.get("max_input_tokens").is_none());
    assert_eq!(
        serde_json::from_slice::<Value>(a).unwrap()["max_input_tokens"],
        1000
    );
    assert_eq!(c["upstream"], "http://127.0.0.1:8317");
    let mut b = a.to_vec();
    b.push(b' ');
    assert_ne!(p, route_parameters(Some(&b), 1).unwrap());
    assert!(route_parameters(Some(b"[]"), 1).is_err());
}
#[test]
fn route_refuses_config_digest_and_target_drift() {
    let bytes = br#"{"task_limit":{},"day_limit":{},"max_output_tokens":10,"max_input_tokens":20}"#;
    let parameters = route_parameters(Some(bytes), 1).unwrap();
    let op = veg_common::authz::Operation {
        kind: "model-route".into(),
        node: "a".into(),
        target: "node".into(),
        parameters: parameters.clone(),
        id: [1; 32],
        expires: 100,
    };
    assert!(require_model_route(&op, &parameters).is_ok());
    for key in ["previous_digest", "broker_config"] {
        let mut changed = op.clone();
        changed.parameters.insert(key.into(), "tampered".into());
        assert!(require_model_route(&changed, &parameters).is_err());
    }
    let mut changed = op;
    changed.target = "other".into();
    assert!(require_model_route(&changed, &parameters).is_err());
}

fn pool_message(error: &str) -> &'static str {
    if error.starts_with("POOL-REFUSED:") {
        "There is not enough safe storage capacity for this workspace. Free space or choose a smaller size."
    } else {
        "Workspace storage is unavailable. Check this machine's storage pool and try again."
    }
}
#[test]
fn workspace_pool_failures_are_safe_and_actionable() {
    for error in [
        "POOL-REFUSED: requested storage headroom would reach 85%",
        "POOL-REFUSED: data=90%; threshold 85%",
        "failed /internal/path secret",
        "workspace pool has not been provisioned",
    ] {
        let message = pool_message(error);
        assert_eq!(
            veg_common::validation::workspace_prepare_message(message),
            message
        );
        assert_eq!(
            message.contains("not enough"),
            error.starts_with("POOL-REFUSED:")
        );
        assert!(!message.contains("/internal/path"));
    }
}

#[test]
fn bootstrap_requires_truly_absent_state_and_reinstalled_config_keeps_epoch() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.json");
    let legacy = dir.path().join("legacy.json");
    let state = dir.path().join("state");
    assert_eq!(
        model_route_at(&config, &legacy, &state).unwrap()["previous_state"],
        "absent"
    );
    fs::create_dir(&state).unwrap();
    fs::write(state.join("tokens.json"), "{}").unwrap();
    assert!(model_route_at(&config, &legacy, &state).is_err());
    // Canonical replacement removes retired limits and preserves the epoch.
    let mut old: Value =
        serde_json::from_str(&route_parameters(None, 123).unwrap()["broker_config"]).unwrap();
    old["task_limit"]["tokens"] = json!(234_567);
    let params = route_parameters(Some(old.to_string().as_bytes()), 456).unwrap();
    assert!(!params.contains_key("previous_state"));
    let new: Value = serde_json::from_str(&params["broker_config"]).unwrap();
    assert!(new.get("task_limit").is_none());
    assert_eq!(new["epoch_day"], 123);
}

#[test]
fn absent_config_with_leftover_epoch_refuses_before_approval() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("broker");
    fs::create_dir(&state).unwrap();
    for epoch in ["123", "invalid"] {
        fs::write(state.join("epoch"), epoch).unwrap();
        assert_eq!(
            model_route_at(
                &dir.path().join("config.json"),
                &dir.path().join("legacy.json"),
                &state
            ),
            Err("existing broker state requires restoring its configuration first".into())
        );
    }
}

#[test]
fn staged_model_install_validates_and_preserves_atomic_install_semantics() {
    use std::os::unix::fs::MetadataExt;
    // The real loader rejects group/world-writable ancestors, including /tmp.
    let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let metadata = fs::metadata(dir.path()).unwrap();
    let owner = (metadata.uid(), metadata.gid());
    let mut config: Value =
        serde_json::from_str(&route_parameters(None, 0).unwrap()["broker_config"]).unwrap();
    // No credentials are opened by this test.
    config["credential_file"] = Value::Null;
    let mut op = veg_common::authz::Operation {
        kind: "model-route".into(),
        node: "a".into(),
        target: "node".into(),
        parameters: BTreeMap::from([
            ("previous_state".into(), "absent".into()),
            ("broker_config".into(), config.to_string()),
        ]),
        id: [1; 32],
        expires: 100,
    };
    let destination = dir.path().join("config.json");
    install_model_at(dir.path(), &op, owner, || Ok(())).unwrap();
    assert_eq!(
        fs::read_to_string(&destination).unwrap(),
        config.to_string()
    );
    assert_eq!(fs::metadata(&destination).unwrap().mode() & 0o777, 0o600);
    fs::remove_file(&destination).unwrap();
    // A concurrent creator wins even after the final drift check succeeds.
    assert!(
        install_model_at(dir.path(), &op, owner, || {
            fs::write(&destination, "concurrent config").unwrap();
            Ok(())
        })
        .is_err()
    );
    assert_eq!(
        fs::read_to_string(&destination).unwrap(),
        "concurrent config"
    );
    op.parameters.remove("previous_state");
    install_model_at(dir.path(), &op, owner, || Ok(())).unwrap();
    assert_eq!(
        fs::read_to_string(&destination).unwrap(),
        config.to_string()
    );
    // Each staged validation must fail before the approval callback or replacement.
    for invalid in [
        "not JSON".to_owned(),
        {
            let mut c = config.clone();
            c["upstream"] = json!("https://example.com");
            c.to_string()
        },
        {
            let mut c = config.clone();
            c["guest_bridge_address"] = json!("::ffff:127.0.0.1");
            c.to_string()
        },
    ] {
        op.parameters.insert("broker_config".into(), invalid);
        assert!(
            install_model_at(dir.path(), &op, owner, || panic!(
                "invalid config consumed approval"
            ))
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(&destination).unwrap(),
            config.to_string()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    // File ownership validation is also applied to the staged config.
    op.parameters
        .insert("broker_config".into(), config.to_string());
    assert!(
        install_model_at(dir.path(), &op, (owner.0 + 1, owner.1), || panic!(
            "unsafe file consumed approval"
        ))
        .is_err()
    );
}

#[test]
fn listing_includes_incomplete_stopped_workspaces_with_runtime_limits() {
    let rows = list_workspaces(&json!([
        {"name":"ws-test","status":"Stopped","created_at":"2026-11-03T10:00:00Z", "expanded_config":{"limits.cpu":"4","limits.memory":"8GiB","user.vegetableos.template":"test-template"}},
        {"name":"op-operator"}, {"name":"ws-partial","status":"Stopped"}
    ]), &mut |name| {
        if name == "test" { Ok(Some(json!({"config":{"size":"64GiB"}}))) } else { Err("missing volume".into()) }
    }).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        json!({"delete_blocked_reason":"Workspace isolation or template metadata invalid: inspect on the machine and repair before using sudo veg-node workspace delete test. Deletion refuses isolation mismatches.","name":"test","whole_machine":false,"state":"Stopped","t3_connect":false,"mcp_delivery":"unchecked","claude_delivery":"unchecked","grok_delivery":"unchecked","antigravity_delivery":"unchecked","muse_delivery":"unchecked","size":"64GiB","cpus":"4","memory":"8GiB","template":"test-template","created_at":"2026-11-03T10:00:00Z"})
    );
    assert_eq!(rows[1]["name"], "partial");
    assert!(rows[1]["size"].is_null());
    assert_eq!(
        rows[1]["delete_blocked_reason"],
        "Workspace creation record missing: inspect it on the machine before using sudo veg-node workspace delete partial. Deletion refuses isolation mismatches."
    );
}

#[test]
fn configured_model_requires_both_services_running() {
    let status = chatgpt_status(Some(false), false, true);
    assert_eq!(status["state"], "unavailable");
    assert!(
        status["reason"]
            .as_str()
            .unwrap()
            .contains("configured but not running")
    );
    assert!(
        status["reason"]
            .as_str()
            .unwrap()
            .contains("veg-broker.service")
    );
    assert_eq!(chatgpt_status(Some(true), false, true)["state"], "done");
}

#[test]
fn configured_model_without_ready_marker_prompts_sign_in_again() {
    let status = chatgpt_status(Some(false), false, false);
    assert_eq!(status["state"], "not started");
    assert_eq!(status["reason"], "Sign in again to connect ChatGPT.");
}

#[test]
fn existing_connection_automatically_uses_adapter_models_without_legacy_caps() {
    let mut old: Value =
        serde_json::from_str(&route_parameters(None, 123).unwrap()["broker_config"]).unwrap();
    old["models"] = json!(["gpt-5-codex"]);
    old["task_limit"]["tokens"] = json!(234_567);
    let status = model_status(Some(&old), Some(true), false, true);
    assert_eq!(status["state"], "done");
    assert!(status.get("update_required").is_none());
    let bytes = old.to_string();
    let parameters = route_parameters(Some(bytes.as_bytes()), 456).unwrap();
    assert_eq!(
        parameters["previous_digest"],
        veg_common::identity::digest_hex(bytes.as_bytes())
    );
    let new: Value = serde_json::from_str(&parameters["broker_config"]).unwrap();
    for key in [
        "models",
        "catalog_providers",
        "max_input_tokens",
        "max_output_tokens",
    ] {
        assert!(new.get(key).is_none());
    }
    assert_eq!(new["epoch_day"], old["epoch_day"]);
    assert_eq!(
        model_status(Some(&new), Some(true), false, true)["state"],
        "done"
    );
    let op = veg_common::authz::Operation {
        kind: "model-route".into(),
        node: "a".into(),
        target: "node".into(),
        parameters: parameters.clone(),
        id: [1; 32],
        expires: 100,
    };
    require_model_route(&op, &parameters).unwrap();
    let mut no_catalog = new.clone();
    no_catalog["upstream"] = json!("http://127.0.0.1:9999");
    let mut old_approval = op.clone();
    old_approval
        .parameters
        .insert("broker_config".into(), no_catalog.to_string());
    assert!(require_model_route(&old_approval, &parameters).is_err());
    assert!(
        require_model_route(
            &op,
            &route_parameters(Some(new.to_string().as_bytes()), 456).unwrap()
        )
        .is_err()
    );
}

#[test]
fn deletion_availability_validates_instance_template_and_disk() {
    let mut instance = crate::workspace::desired("demo");
    instance["created_at"] = json!("2026-01-01");
    let disk = json!({"name":"ws-demo","type":"custom","content_type":"block","config":{"size":"64GiB","user.vegetableos.project":"demo"}});
    let rows = list_workspaces(&json!([instance]), &mut |_| Ok(Some(disk.clone()))).unwrap();
    assert!(rows[0]["delete_blocked_reason"].is_null());
    let mut older = crate::workspace::desired("demo");
    older["created_at"] = json!("2026-01-01");
    older["expanded_config"]["user.vegetableos.template"] = json!("ubuntu-26.04-3.2.0");
    let rows = list_workspaces(&json!([older]), &mut |_| Ok(Some(disk.clone()))).unwrap();
    assert!(rows[0]["delete_blocked_reason"].is_null());
    for missing in [true, false] {
        let mut instance = crate::workspace::desired("demo");
        instance["created_at"] = json!("2026-01-01");
        if !missing {
            instance["expanded_config"]["user.vegetableos.template"] = json!("old");
        }
        let rows = list_workspaces(&json!([instance]), &mut |_| {
            Ok(if missing { None } else { Some(disk.clone()) })
        })
        .unwrap();
        assert!(
            rows[0]["delete_blocked_reason"]
                .as_str()
                .unwrap()
                .contains("sudo veg-node workspace delete demo")
        );
    }
}

#[test]
fn owner_request_defaults_to_whole_machine_and_t3_connect() {
    let create = serde_json::from_value::<Request>(json!({"name":"demo"}))
        .unwrap()
        .into_create()
        .unwrap();
    assert!(create.whole_machine && create.t3_connect);
    assert_eq!(create.template, crate::workspace::TEMPLATE);
    let custom = serde_json::from_value::<Request>(
        json!({"name":"demo","size_gib":64,"vcpu":4,"memory_gib":8,"t3_connect":false}),
    )
    .unwrap()
    .into_create()
    .unwrap();
    assert!(!custom.whole_machine && !custom.t3_connect);
    assert_eq!(
        (custom.size_gib, custom.vcpu, custom.memory_gib),
        (64, 4, 8)
    );
    for body in [
        json!({"name":"demo","vcpu":4}),
        json!({"name":"demo","whole_machine":false}),
        json!({"name":"../demo"}),
        json!({"name":"demo","template":"other"}),
    ] {
        assert!(
            serde_json::from_value::<Request>(body)
                .unwrap()
                .into_create()
                .is_err()
        );
    }
    assert!(serde_json::from_value::<Request>(json!({"name":"demo","extra":1})).is_err());
}

#[test]
fn creation_digest_binds_connect_choice_and_policy() {
    let mut request: Create = serde_json::from_value(json!({"name":"demo","template":crate::workspace::TEMPLATE,"size_gib":64,"vcpu":4,"memory_gib":8,"t3_connect":true})).unwrap();
    assert!(request.t3_connect);
    let mut missing = serde_json::to_value(&request).unwrap();
    missing.as_object_mut().unwrap().remove("t3_connect");
    assert!(serde_json::from_value::<Create>(missing).is_err());
    let mut op = veg_common::authz::Operation {
        kind: "workspace-create".into(),
        node: "node".into(),
        target: "demo".into(),
        parameters: request.parameters().unwrap(),
        id: [0; 32],
        expires: 123,
    };
    assert_eq!(
        op.parameters["t3_connect_policy"],
        crate::t3_connect::creation_policy()
    );
    let enabled = op.digest();
    request.t3_connect = false;
    op.parameters = request.parameters().unwrap();
    assert!(!op.parameters.contains_key("t3_connect_policy"));
    assert_ne!(enabled, op.digest());
    let roundtrip: Create = serde_json::from_str(&op.parameters["workspace"]).unwrap();
    assert!(!roundtrip.t3_connect);
}

#[test]
fn stale_connect_state_refuses_creation_before_admission_for_both_choices() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let dir = root.path().join("t3-connect");
    fs::create_dir_all(&dir).unwrap();
    for artifact in ["demo.json", "demo.provisioned"] {
        fs::write(dir.join(artifact), "stale").unwrap();
        for enabled in [false, true] {
            let request: Create = serde_json::from_value(json!({"name":"demo","template":crate::workspace::TEMPLATE,"size_gib":64,"vcpu":4,"memory_gib":8,"t3_connect":enabled})).unwrap();
            assert!(request.admit().unwrap_err().contains("stale T3 Connect"));
        }
        fs::remove_file(dir.join(artifact)).unwrap();
    }
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

// Host reserves for whole-machine creation, in CPU threads and GiB. Sizes never auto-resize.
pub(crate) const NODE_RESERVE: (u16, u16) = (1, 3);
pub(crate) const HUB_RESERVE: (u16, u16) = (2, 5);
/// With 1 GiB the workspace's kernel runs out of memory before it has started.
const MIN_MEMORY_GIB: u16 = 2;
pub(crate) fn instances() -> Result<Value, String> {
    crate::incus::api(
        "GET",
        "/instances?recursion=1&all-projects=true",
        None,
        false,
    )?
    .ok_or("Machine workspace listing unavailable".into())
}
pub(crate) fn check_exclusive(
    rows: &Value,
    whole: bool,
    except: Option<&str>,
) -> Result<(), String> {
    if crate::changes_vm::whole_machine_names()?
        .iter()
        .any(|name| except != Some(name.as_str()))
    {
        return Err("This machine is reserved for a whole-machine workspace. Delete it before creating another.".into());
    }
    for row in rows.as_array().ok_or("Invalid machine workspace listing")? {
        if row["project"]
            .as_str()
            .is_some_and(|project| project != "default")
        {
            continue;
        }
        if whole && crate::windows_workspace::is_pilot(row) {
            return Err(
                "Use the whole machine requires a machine with no other workspaces.".into(),
            );
        }
        if let Some(name) = row["name"].as_str().and_then(|n| n.strip_prefix("ws-")) {
            if except == Some(name) {
                continue;
            }
            if whole {
                return Err(
                    "Use the whole machine requires a machine with no other workspaces.".into(),
                );
            }
            if crate::changes_vm::whole_machine(name)?.is_some() {
                return Err("This machine is reserved for a whole-machine workspace. Delete it before creating another.".into());
            }
        }
    }
    Ok(())
}
fn reserved_capacity(
    cpu: u16,
    memory: u16,
    hub: bool,
    used_cpu: u16,
    used_memory: u16,
) -> Result<(u16, u16), String> {
    let reserve = if hub { HUB_RESERVE } else { NODE_RESERVE };
    let cpu = cpu.saturating_sub(reserve.0).saturating_sub(used_cpu);
    let memory = memory.saturating_sub(reserve.1).saturating_sub(used_memory);
    if cpu < 1 || memory < MIN_MEMORY_GIB {
        return Err("Machine is too small: host reserve leaves less than the minimum 1 CPU and 2 GiB memory.".into());
    }
    Ok((cpu, memory))
}
pub(crate) fn whole_capacity(rows: &Value) -> Result<(u16, u16), String> {
    let (cpu, memory) = capacity()?;
    let role =
        fs::read_to_string("/etc/vegetableos/role").map_err(|_| "Machine role unavailable")?;
    if !matches!(role.trim(), "hub" | "node") {
        return Err("Unknown machine role".into());
    }
    whole_capacity_for(rows, cpu, memory, role.trim() == "hub")
}
fn whole_capacity_for(
    rows: &Value,
    cpu: u16,
    memory: u16,
    hub: bool,
) -> Result<(u16, u16), String> {
    let mut used_cpu = 0_u16;
    let mut used_memory = 0_u64;
    for row in rows.as_array().ok_or("Invalid machine instance listing")? {
        if row["name"] == "template-unpacker" {
            continue;
        }
        let config = &row["expanded_config"];
        // Across every Incus project, including stopped and unmanaged VMs and CI runners.
        used_cpu = used_cpu
            .checked_add(
                config["limits.cpu"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .filter(|value| *value > 0)
                    .ok_or("Cannot size whole machine: an existing VM has no fixed CPU limit")?,
            )
            .ok_or("CPU commitment overflow")?;
        used_memory = used_memory
            .checked_add(
                config["limits.memory"]
                    .as_str()
                    .and_then(memory_limit)
                    .filter(|value| *value > 0)
                    .ok_or("Cannot size whole machine: an existing VM has no fixed memory limit")?,
            )
            .ok_or("Memory commitment overflow")?;
    }
    // Round the sum up so byte/MiB/GB limits never under-reserve a fractional GiB.
    let used_memory = u16::try_from(used_memory.div_ceil(1024_u64.pow(3)))
        .map_err(|_| "Memory commitment overflow")?;
    reserved_capacity(cpu, memory, hub, used_cpu, used_memory)
}

fn memory_limit(s: &str) -> Option<u64> {
    for (suffix, multiplier) in [
        ("GiB", 1024_u64.pow(3)),
        ("MiB", 1024_u64.pow(2)),
        ("GB", 1000_u64.pow(3)),
        ("MB", 1000_u64.pow(2)),
        ("", 1),
    ] {
        if let Some(n) = s.strip_suffix(suffix).and_then(|v| v.parse::<u64>().ok()) {
            return n.checked_mul(multiplier);
        }
    }
    None
}

#[test]
fn memory_limits_fail_closed() {
    assert_eq!(memory_limit("2GiB"), Some(2 * 1024_u64.pow(3)));
    assert_eq!(memory_limit("2GB"), Some(2_000_000_000));
    assert_eq!(memory_limit("512MB"), Some(512_000_000));
    assert_eq!(memory_limit("50%"), None);
    assert_eq!(memory_limit("18446744073709551615GiB"), None);
}

#[test]
fn whole_machine_reserves_and_minimum() {
    let dir = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
    assert_eq!(reserved_capacity(16, 30, false, 0, 0).unwrap(), (15, 27));
    assert_eq!(reserved_capacity(16, 30, true, 0, 0).unwrap(), (14, 25));
    assert_eq!(reserved_capacity(16, 30, true, 2, 3).unwrap(), (12, 22));
    assert!(reserved_capacity(1, 3, false, 0, 0).is_err());
    assert!(reserved_capacity(2, 5, true, 0, 0).is_err());
    for (cpu, memory) in [("0", "1GiB"), ("1", "0GiB")] {
        assert!(
            whole_capacity_for(
                &json!([{"expanded_config":{"limits.cpu":cpu,"limits.memory":memory}}]),
                16,
                30,
                true
            )
            .unwrap_err()
            .contains("no fixed")
        );
    }
    assert!(check_exclusive(&json!([{"name":"ws-demo"}]), true, None).is_err());
    assert!(check_exclusive(&json!([{"name":"op-operator"}]), true, None).is_ok());
    let runner = json!([{"project":"vegetableos-ci","name":"ws-runner","expanded_config":{"limits.cpu":"2","limits.memory":"4096MiB"}}]);
    assert_eq!(whole_capacity_for(&runner, 16, 30, true).unwrap(), (12, 21));
    assert!(check_exclusive(&runner, true, None).is_ok());
    assert_eq!(
        whole_capacity_for(
            &json!([{"expanded_config":{"limits.cpu":"2","limits.memory":"3500MB"}}]),
            16,
            30,
            true
        )
        .unwrap(),
        (12, 21)
    );
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn whole_record_binds_sizes_validates_and_blocks_second_workspace() {
    let dir = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
    let mut request: Create = serde_json::from_value(json!({"name":"demo","template":crate::workspace::TEMPLATE,"size_gib":2000,"vcpu":15,"memory_gib":27,"t3_connect":false,"whole_machine":true})).unwrap();
    let original = request.parameters().unwrap();
    request.whole_machine = false;
    request.size_gib = 64;
    assert_ne!(original, request.parameters().unwrap());
    request.whole_machine = true;
    request.size_gib = 2000;
    crate::changes_vm::write_whole_machine(&request).unwrap();
    assert!(crate::workspace::require_recorded_size("demo", 64).is_err());
    assert!(crate::workspace::require_recorded_size("demo", 2000).is_ok());
    assert!(check_exclusive(&json!([]), false, None).is_err());
    assert!(check_exclusive(&json!([]), true, None).is_err());
    let mut stored = serde_json::to_value(&request).unwrap();
    stored["template"] = json!("ubuntu-26.04-3.4.0");
    fs::write(
        dir.path().join("runtime-profiles/demo.whole.json"),
        serde_json::to_vec(&stored).unwrap(),
    )
    .unwrap();
    let mut vm = crate::workspace::desired("demo");
    vm["expanded_config"]["limits.cpu"] = json!("15");
    vm["expanded_config"]["limits.memory"] = json!("27GiB");
    // A whole-machine root takes the same allocation; an older 15 GiB root asks for upgrade.
    assert!(
        crate::workspace::validate_instance(&vm, "demo")
            .unwrap_err()
            .contains("root disk needs growth")
    );
    vm["expanded_devices"]["root"]["size"] = json!("2000GiB");
    assert!(crate::workspace::validate_instance(&vm, "demo").is_ok());
    vm["expanded_config"]["limits.cpu"] = json!("14");
    assert!(crate::workspace::validate_instance(&vm, "demo").is_err());
    let volume = json!({"name":"ws-demo","type":"custom","content_type":"block","config":{"size":"2000GiB","user.vegetableos.project":"demo"}});
    assert!(crate::workspace::validate_volume(&volume, "demo").is_ok());
    assert!(
        check_exclusive(&json!([{"name":"ws-demo"}]), false, None)
            .unwrap_err()
            .contains("reserved for a whole-machine workspace")
    );
    crate::changes_vm::remove_workspace_profile("demo").unwrap();
    assert!(crate::changes_vm::whole_machine("demo").unwrap().is_none());
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn creation_digest_binds_whole_machine_and_each_size() {
    let value = json!({"name":"demo","template":crate::workspace::TEMPLATE,"size_gib":64,"vcpu":4,"memory_gib":8,"t3_connect":false,"whole_machine":true});
    let request: Create = serde_json::from_value(value.clone()).unwrap();
    let mut operation = veg_common::authz::Operation {
        kind: "workspace-create".into(),
        node: "node".into(),
        target: "demo".into(),
        parameters: request.parameters().unwrap(),
        id: [0; 32],
        expires: 123,
    };
    let original = operation.digest();
    for (field, changed) in [
        ("whole_machine", json!(false)),
        ("size_gib", json!(63)),
        ("vcpu", json!(3)),
        ("memory_gib", json!(7)),
    ] {
        let mut modified = value.clone();
        modified[field] = changed;
        let request: Create = serde_json::from_value(modified).unwrap();
        operation.parameters = request.parameters().unwrap();
        assert_ne!(original, operation.digest(), "{field}");
    }
}

/// An adopted spoke uses the hub connection, never a copied provider credential.
pub(crate) fn remote_model_setup() -> Result<(), String> {
    if crate::init::effective_uid()? != "0"
        || fs::read_to_string("/etc/vegetableos/role")
            .map_err(|_| "node role unavailable")?
            .trim()
            != "node"
    {
        return Err("model relay setup requires an adopted node".into());
    }
    // The required activation service has already verified the committed receipt.
    crate::init::safe_path(std::path::Path::new("/var/lib/vegetableos/tls/local.json"))?;
    let directory = std::path::Path::new("/etc/vegetableos/broker");
    fs::create_dir_all(directory).map_err(|_| "broker directory unavailable")?;
    let path = directory.join("config.json");
    let previous = fs::read(&path).ok();
    let parameters = route_parameters(previous.as_deref(), veg_broker::now() / 86400)?;
    let mut config: Value = serde_json::from_str(&parameters["broker_config"])
        .map_err(|_| "broker configuration unavailable")?;
    config["upstream"] = json!("http://127.0.0.1:8318");
    config["credential_file"] = Value::Null;
    if previous.is_some() {
        let existing = veg_broker::Config::load(&path)?;
        if existing.upstream.as_deref() != Some("http://127.0.0.1:8318")
            || existing.credential_file.is_some()
        {
            return Err(
                "existing node model route needs migration; credentials were not changed".into(),
            );
        }
        return Ok(());
    }
    let mut file = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "model relay configuration failed")?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| "model relay configuration failed")?;
    file.write_all(config.to_string().as_bytes())
        .map_err(|_| "model relay configuration failed")?;
    file.as_file()
        .sync_all()
        .map_err(|_| "model relay configuration failed")?;
    veg_broker::Config::load(file.path())?.validate_policy()?;
    file.persist_noclobber(path)
        .map_err(|_| "model relay configuration changed")?;
    fs::File::open(directory)
        .and_then(|d| d.sync_all())
        .map_err(|_| "model relay configuration failed".into())
}
