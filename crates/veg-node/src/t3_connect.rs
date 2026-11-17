//! Decisions 58/72: explicit, node-authorized per-workspace exception.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
use veg_common::authz::Operation;
const DIRECTORY: &str = "/etc/vegetableos/egress/workspaces/t3-connect";
pub(crate) const HOSTS: [&str; 5] = [
    "clerk.t3.codes",
    "relay.t3.codes",
    "github.com",
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
];
pub(crate) const INSTALL: [&str; 3] = ["api.github.com", "registry.npmjs.org", "t3.codes"];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub workspace: String,
    pub enabled: bool,
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Grant {
    address: String,
    install_until: u64,
}
fn directory() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join("t3-connect");
    }
    Path::new(DIRECTORY).into()
}
fn safe_path(path: &Path) -> Result<(), String> {
    #[cfg(test)]
    if crate::panic::test_root().is_some_and(|root| path.starts_with(root)) {
        return Ok(());
    }
    crate::init::safe_path(path)
}
fn path(workspace: &str) -> std::path::PathBuf {
    directory().join(format!("{workspace}.json"))
}
fn read(workspace: &str) -> Result<Option<Grant>, String> {
    let path = path(workspace);
    safe_path(&path)?;
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn forget(workspace: &str) -> Result<(), String> {
    crate::workspace::validate_name(workspace)?;
    let path = path(workspace);
    safe_path(&path)?;
    forget_at(&path)?;
    forget_at(&directory().join(format!("{workspace}.provisioned")))
}
fn forget_at(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn enabled(workspace: &str) -> bool {
    read(workspace).is_ok_and(|v| v.is_some())
}
// Reservations are root-controlled and available before Incus starts. Never query Incus here.
pub(crate) fn addresses() -> Result<Vec<String>, String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("t3-addresses", Value::Null) {
        return serde_json::from_value(result?).map_err(|e| e.to_string());
    }
    addresses_with(crate::workspace::allocations()?, read)
}
fn addresses_with(
    reservations: Vec<(String, String)>,
    mut read: impl FnMut(&str) -> Result<Option<Grant>, String>,
) -> Result<Vec<String>, String> {
    let mut result = Vec::new();
    for (workspace, address) in reservations {
        if let Some(grant) = read(&workspace)? {
            if grant.address != address {
                return Err("T3 Connect reservation drift".into());
            }
            result.push(address);
        }
    }
    result.sort();
    Ok(result)
}
fn parameters(
    request: &Request,
    address: &str,
    previous: &str,
    until: u64,
) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("enabled".into(), request.enabled.to_string()), ("address".into(), address.into()),
        ("previous".into(), previous.into()), ("install_until".into(), until.to_string()),
        ("policy".into(), json!({"hosts":HOSTS,"install":INSTALL,"edges":["198.41.192.0/24","198.41.200.0/24"],"tcp":7844,"transport":"host-dnat-tcp-relay-v1","dns":"argotunnel-only:5354","firewall_sha256":veg_common::identity::digest_hex(crate::net::connect_policy(address).to_string().as_bytes()),"script_sha256":veg_common::identity::digest_hex(include_bytes!("../../../templates/ubuntu-26.04/t3-connect.sh")),"env":include_str!("../../../templates/ubuntu-26.04/t3-service.env")}).to_string()),
    ])
}
// Bind creation approvals to the same hosts, transport and provisioning as standalone approvals.
// No address exists yet: the node allocates it while creating the stopped workspace.
// Intentionally bind the entire network implementation: unrelated edits also invalidate pending approvals.
pub(crate) fn creation_policy() -> String {
    json!({"hosts":HOSTS,"install":INSTALL,"edges":["198.41.192.0/24","198.41.200.0/24"],"tcp":7844,"transport":"host-dnat-tcp-relay-v1","dns":"argotunnel-only:5354","install_seconds":3600,"network_sha256":veg_common::identity::digest_hex(include_bytes!("net.rs")),"script_sha256":veg_common::identity::digest_hex(include_bytes!("../../../templates/ubuntu-26.04/t3-connect.sh")),"env":include_str!("../../../templates/ubuntu-26.04/t3-service.env")}).to_string()
}
pub(crate) fn require_fresh(workspace: &str) -> Result<(), String> {
    crate::workspace::validate_name(workspace)?;
    for path in [
        path(workspace),
        directory().join(format!("{workspace}.provisioned")),
    ] {
        safe_path(&path)?;
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
            Ok(_) => return Err("workspace name has stale T3 Connect state; finish deletion cleanup before recreating it".into()),
        }
    }
    Ok(())
}
// Called only after consuming the workspace-create assertion and creating a stopped VM.
pub(crate) fn configure_created(workspace: &str, enabled: bool) -> Result<(), String> {
    require_fresh(workspace)?;
    if !enabled {
        return Ok(());
    }
    let (address, previous) = binding(&Request {
        workspace: workspace.into(),
        enabled: true,
    })?;
    if previous != "null" {
        return Err("new workspace has a stale T3 Connect grant".into());
    }
    let instance = crate::workspace::get_instance(workspace)?.ok_or("workspace missing")?;
    write_created(workspace, address, instance["status_code"] == 102)
}
fn write_created(workspace: &str, address: String, stopped: bool) -> Result<(), String> {
    write_created_with(workspace, address, stopped, |path, content| {
        crate::init::write_changed(path, content, 0o644, false).map(|_| ())
    })
}
fn write_created_with(
    workspace: &str,
    address: String,
    stopped: bool,
    write: impl FnOnce(&Path, &str) -> Result<(), String>,
) -> Result<(), String> {
    require_fresh(workspace)?;
    if !stopped {
        return Err("new workspace must be stopped before enabling T3 Connect".into());
    }
    let until = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs()
        + 3600;
    fs::create_dir_all(directory()).map_err(|e| e.to_string())?;
    let path = path(workspace);
    safe_path(&path)?;
    write(
        &path,
        &serde_json::to_string(&Grant {
            address,
            install_until: until,
        })
        .map_err(|e| e.to_string())?,
    )?;
    // No running guest exists here. Its first start installs the rules and guest configuration.
    Ok(())
}
fn binding(request: &Request) -> Result<(String, String), String> {
    crate::workspace::validate_name(&request.workspace)?;
    let instance =
        crate::workspace::get_instance(&request.workspace)?.ok_or("workspace missing")?;
    crate::workspace::validate_instance(&instance, &request.workspace)?;
    let address = crate::workspace::allocations()?
        .into_iter()
        .find(|(w, _)| w == &request.workspace)
        .ok_or("workspace has no address reservation")?
        .1;
    let previous = serde_json::to_string(&read(&request.workspace)?).map_err(|e| e.to_string())?;
    Ok((address, previous))
}
pub(crate) fn prepare(body: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(body).map_err(|e| e.to_string())?;
    gate(request.enabled)?;
    let (address, previous) = binding(&request)?;
    let until = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs()
        + 3600;
    let op = crate::approve::enrolled_store()?
        .issue(
            "t3-connect",
            &request.workspace,
            parameters(&request, &address, &previous, until),
            veg_common::authz::DEFAULT_TTL,
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({"digest":veg_common::identity::hex(&op.digest()),"operation":op}))
}
pub(crate) fn apply(op: &Operation, assertion: Value) -> Result<Value, String> {
    let request = Request {
        workspace: op.target.clone(),
        enabled: op
            .parameters
            .get("enabled")
            .ok_or("missing enable flag")?
            .parse()
            .map_err(|_| "invalid enable flag")?,
    };
    gate(request.enabled)?;
    let (address, previous) = binding(&request)?;
    let until = op
        .parameters
        .get("install_until")
        .ok_or("missing install expiry")?
        .parse()
        .map_err(|_| "invalid expiry")?;
    if !matches_operation(op, &request, &address, &previous, until) {
        return Err("T3 Connect operation drift".into());
    }
    crate::approve::enrolled_store()?
        .consume(
            op,
            &serde_json::from_value(assertion).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    enact(&request, address, until)
}
/// Signed-in owner-session toggle (decision 79): no passkey, same stop-and-apply effect.
pub(crate) fn set(body: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(body).map_err(|e| e.to_string())?;
    gate(request.enabled)?;
    let (address, _) = binding(&request)?;
    enact(&request, address, 0)
}
fn enact(request: &Request, address: String, until: u64) -> Result<Value, String> {
    let path = path(&request.workspace);
    safe_path(&path)?;
    let stop_error = apply_policy(
        request.enabled,
        || {
            let instance =
                crate::workspace::get_instance(&request.workspace)?.ok_or("workspace missing")?;
            if instance["status_code"] == 102 {
                Ok(())
            } else {
                crate::workspace::stop_bounded(&request.workspace, &mut crate::workspace::command)
            }
        },
        || {
            if request.enabled {
                fs::create_dir_all(directory()).map_err(|e| e.to_string())?;
                crate::init::write_changed(
                    &path,
                    &serde_json::to_string(&Grant {
                        address,
                        install_until: until,
                    })
                    .map_err(|e| e.to_string())?,
                    0o644,
                    false,
                )?;
            } else {
                forget_at(&path)?;
            }
            crate::net::ensure()
        },
    )?;
    if let Some(error) = stop_error {
        return Ok(
            json!({"status":"applied","restart_required":true,"message":format!("T3 Connect network exceptions removed; workspace stop failed: {error}")}),
        );
    }
    Ok(
        json!({"status":"applied","restart_required":true,"message":"T3 Connect policy applied. The workspace is stopped; start it again to continue."}),
    )
}
// Revocation is safe even during a persisted panic: it only removes grants and
// replaces veg_workspace tables, never the independent veg_panic containment.
fn gate(enabled: bool) -> Result<(), String> {
    if enabled {
        crate::panic::allow_operations()
    } else {
        Ok(())
    }
}
fn apply_policy(
    enabled: bool,
    stop: impl FnOnce() -> Result<(), String>,
    update: impl FnOnce() -> Result<(), String>,
) -> Result<Option<String>, String> {
    if enabled {
        stop()?;
        update()?;
        Ok(None)
    } else {
        let updated = update();
        let stopped = stop();
        match (updated, stopped) {
            (Ok(()), stopped) => Ok(stopped.err()),
            // Report both: the VM may still be running with the old exceptions.
            (Err(update), Err(stop)) => Err(format!(
                "{update}; the workspace could not be stopped either ({stop}), so it may still be running with its previous network access"
            )),
            (Err(update), Ok(())) => Err(update),
        }
    }
}
pub(crate) fn provision(workspace: &str) -> Result<(), String> {
    let enabled = read(workspace)?.is_some();
    let marker = directory().join(format!("{workspace}.provisioned"));
    safe_path(&marker)?;
    provision_tracked(workspace, enabled, &marker, &mut crate::workspace::command)
}
fn provision_tracked(
    workspace: &str,
    enabled: bool,
    marker: &Path,
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<(), String> {
    if !enabled && !marker.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    // Mark before exec so partially successful provisioning is cleaned on revoke.
    if enabled {
        fs::write(marker, "provisioned").map_err(|e| e.to_string())?;
    }
    provision_with(workspace, enabled, run)?;
    if !enabled {
        forget_at(marker)?;
    }
    Ok(())
}
fn provision_with(
    workspace: &str,
    enabled: bool,
    run: &mut impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<(), String> {
    run(
        "/usr/bin/incus",
        &[
            "exec",
            &format!("ws-{workspace}"),
            "--",
            "/bin/bash",
            "-ec",
            include_str!("../../../templates/ubuntu-26.04/t3-connect.sh"),
            "--",
            if enabled { "enable" } else { "disable" },
        ],
        Some(include_str!(
            "../../../templates/ubuntu-26.04/t3-service.env"
        )),
    )?;
    Ok(())
}

fn matches_operation(
    op: &Operation,
    request: &Request,
    address: &str,
    previous: &str,
    until: u64,
) -> bool {
    op.kind == "t3-connect"
        && op.target == request.workspace
        && op.parameters == parameters(request, address, previous, until)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reservations_must_match_grants() {
        assert_eq!(
            addresses_with(vec![("demo".into(), "10.231.2.3".into())], |_| Ok(Some(
                Grant {
                    address: "10.231.2.4".into(),
                    install_until: 0
                }
            )))
            .unwrap_err(),
            "T3 Connect reservation drift"
        );
    }
    #[test]
    fn revoke_removes_grant_and_fence_even_when_stop_fails() {
        let root = tempfile::tempdir().unwrap();
        let grant = root.path().join("grant");
        fs::write(&grant, "grant").unwrap();
        let fenced = std::cell::Cell::new(false);
        let error = apply_policy(
            false,
            || {
                assert!(!grant.exists());
                assert!(fenced.get());
                Err("hostile guest".into())
            },
            || {
                forget_at(&grant)?;
                fenced.set(true);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(error.as_deref(), Some("hostile guest"));
    }
    #[test]
    fn disable_reports_both_failures_and_a_lone_fence_failure() {
        let both = apply_policy(
            false,
            || Err("stop refused".into()),
            || Err("fence busy".into()),
        )
        .unwrap_err();
        assert!(
            both.contains("fence busy") && both.contains("stop refused"),
            "{both}"
        );
        assert!(both.contains("may still be running"), "{both}");
        let stopped = std::cell::Cell::new(false);
        let fence = apply_policy(
            false,
            || {
                stopped.set(true);
                Ok(())
            },
            || Err("fence busy".into()),
        )
        .unwrap_err();
        assert_eq!(fence, "fence busy");
        // The stop is still attempted even when the fence update fails.
        assert!(stopped.get());
    }
    #[test]
    fn enable_stop_failure_never_writes_grant() {
        apply_policy(
            true,
            || Err("stop failed".into()),
            || panic!("grant written"),
        )
        .unwrap_err();
        let mut calls = Vec::new();
        assert!(
            crate::workspace::stop_bounded("demo", &mut |_, args, _| {
                calls.push(args.iter().map(ToString::to_string).collect::<Vec<_>>());
                Err("failed".into())
            })
            .is_err()
        );
        assert_eq!(calls[0], ["stop", "ws-demo", "--timeout=10"]);
        assert_eq!(calls[1], ["stop", "ws-demo", "--force"]);
    }
    #[test]
    fn revoke_is_allowed_during_persisted_panic() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        fs::write(root.path().join("panic.json"), "{}").unwrap();
        assert!(gate(false).is_ok());
        assert!(gate(true).is_err());
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn only_granted_or_previously_provisioned_workspaces_exec() {
        let root = tempfile::tempdir().unwrap();
        let marker = root.path().join("demo.provisioned");
        provision_tracked("demo", false, &marker, &mut |_, _, _| panic!("legacy exec")).unwrap();
        assert!(
            provision_tracked("demo", true, &marker, &mut |_, _, _| Err(
                "partial exec".into()
            ))
            .is_err()
        );
        assert!(marker.exists());
        assert!(
            provision_tracked("demo", false, &marker, &mut |_, _, _| Err(
                "cleanup failed".into()
            ))
            .is_err()
        );
        assert!(marker.exists());
        provision_tracked("demo", false, &marker, &mut |_, args, _| {
            assert_eq!(args[7], "disable");
            Ok(String::new())
        })
        .unwrap();
        assert!(!marker.exists());
        provision_tracked("demo", false, &marker, &mut |_, _, _| {
            panic!("repeat legacy exec")
        })
        .unwrap();
    }
    #[test]
    fn start_and_restart_deliver_environment_without_consuming_grant() {
        for enabled in [true, false] {
            let mut calls = 0;
            for _ in 0..2 {
                provision_with("demo", enabled, &mut |program, args, input| {
                    calls += 1;
                    assert_eq!(program, "/usr/bin/incus");
                    assert_eq!(
                        &args[..6],
                        &[
                            "exec",
                            "ws-demo",
                            "--",
                            "/bin/bash",
                            "-ec",
                            include_str!("../../../templates/ubuntu-26.04/t3-connect.sh")
                        ]
                    );
                    assert_eq!(args[7], if enabled { "enable" } else { "disable" });
                    assert_eq!(
                        input,
                        Some(include_str!(
                            "../../../templates/ubuntu-26.04/t3-service.env"
                        ))
                    );
                    Ok(String::new())
                })
                .unwrap();
            }
            assert_eq!(calls, 2);
        }
    }
    #[test]
    fn deletion_forgets_grant_idempotently() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("demo.json");
        fs::write(&path, r#"{"address":"10.231.1.2","install_until":100}"#).unwrap();
        forget_at(&path).unwrap();
        assert!(!path.exists());
        forget_at(&path).unwrap();
    }
    #[test]
    fn operation_binds_policy_address_state_and_removal() {
        let mut request = Request {
            workspace: "demo".into(),
            enabled: true,
        };
        let op = Operation {
            kind: "t3-connect".into(),
            node: "node".into(),
            target: "demo".into(),
            parameters: parameters(&request, "10.231.1.2", "null", 123),
            id: [1; 32],
            expires: 100,
        };
        assert!(matches_operation(&op, &request, "10.231.1.2", "null", 123));
        assert!(!matches_operation(&op, &request, "10.231.1.3", "null", 123));
        assert!(!matches_operation(
            &op,
            &request,
            "10.231.1.2",
            "changed",
            123
        ));
        assert!(!matches_operation(&op, &request, "10.231.1.2", "null", 124));
        request.enabled = false;
        assert!(!matches_operation(&op, &request, "10.231.1.2", "null", 123));
        let mut removal = op.clone();
        removal.parameters = parameters(&request, "10.231.1.2", "null", 123);
        assert_ne!(op.digest(), removal.digest());
        request.workspace = "other".into();
        assert!(!matches_operation(
            &removal,
            &request,
            "10.231.1.2",
            "null",
            123
        ));
    }
}

#[test]
fn created_grants_are_scoped_stopped_only_and_opt_out_writes_nothing() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let write = |path: &Path, content: &str| fs::write(path, content).map_err(|e| e.to_string());
    configure_created("off", false).unwrap();
    assert!(!directory().exists());
    assert!(write_created_with("running", "10.231.2.3".into(), false, write).is_err());
    assert!(!directory().exists());
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    write_created_with("on", "10.231.2.3".into(), true, write).unwrap();
    let grant = read("on").unwrap().unwrap();
    assert_eq!(grant.address, "10.231.2.3");
    assert!((before + 3600..=before + 3605).contains(&grant.install_until));
    assert!(read("off").unwrap().is_none());
    assert!(write_created_with("on", "10.231.2.4".into(), true, write).is_err());
    assert_eq!(read("on").unwrap().unwrap().address, "10.231.2.3");
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn permanent_and_install_hosts_match_guard_policy() {
    let guard = include_str!("../../../deploy/smokescreen/guard.py");
    // Decision 79: install hosts no longer expire; the guard allows both lists.
    let permanent = format!(
        "allowed = allowed + [{}]",
        HOSTS
            .iter()
            .chain(INSTALL.iter())
            .map(|h| format!("'{h}'"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    assert!(guard.contains(&permanent));
    assert!(!guard.contains("install_until'] > time.time()"));
    assert_eq!(
        HOSTS,
        [
            "clerk.t3.codes",
            "relay.t3.codes",
            "github.com",
            "release-assets.githubusercontent.com",
            "objects.githubusercontent.com"
        ]
    );
    assert_eq!(
        INSTALL,
        ["api.github.com", "registry.npmjs.org", "t3.codes"]
    );
}
