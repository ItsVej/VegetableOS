//! Decision 65: fixed owner-control verbs only; never exposed through either MCP.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    pub other_workspaces: bool,
    pub local_network: bool,
    pub internet: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub workspace: String,
    pub policy: Policy,
    pub control_addresses: Vec<std::net::Ipv4Addr>,
    #[serde(default)]
    pub windows: bool,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Grant {
    pub policy: Policy,
    pub control_addresses: Vec<std::net::Ipv4Addr>,
}
fn valid_controls(addresses: &[std::net::Ipv4Addr]) -> bool {
    !addresses.is_empty()
        && addresses.len() <= 256
        && addresses.iter().all(|ip| {
            !ip.is_unspecified() && !ip.is_multicast() && !ip.is_loopback() && !ip.is_broadcast()
        })
}
/// Root derives these from its own node configuration, never from browser JSON,
/// DNS, mDNS, the Assistant or guest input. Include the pinned adoption bind even
/// if it is currently absent from the NIC (the socket uses `FreeBind`).
pub(crate) fn control_addresses() -> Result<Value, String> {
    let mut addresses = std::collections::BTreeSet::new();
    let interfaces: Value = serde_json::from_str(&crate::workspace::command(
        "/usr/sbin/ip",
        &["-json", "-4", "address", "show", "scope", "global"],
        None,
    )?)
    .map_err(|e| e.to_string())?;
    for interface in interfaces.as_array().ok_or("invalid host addresses")? {
        for info in interface["addr_info"]
            .as_array()
            .ok_or("invalid interface addresses")?
        {
            let ip: std::net::Ipv4Addr = info["local"]
                .as_str()
                .ok_or("missing host IP")?
                .parse()
                .map_err(|_| "invalid host IP")?;
            addresses.insert(ip);
        }
    }
    let config = std::path::Path::new("/var/lib/vegetableos/adoption.json");
    crate::init::safe_path(config)?;
    match fs::read(config) {
        Ok(bytes) => {
            let config: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let bind: std::net::SocketAddr = config["listen"]
                .as_str()
                .ok_or("missing adoption bind")?
                .parse()
                .map_err(|_| "invalid adoption bind")?;
            if let std::net::IpAddr::V4(ip) = bind.ip() {
                addresses.insert(ip);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    let addresses: Vec<_> = addresses.into_iter().collect();
    if !valid_controls(&addresses) {
        return Err("hub control addresses unavailable".into());
    }
    Ok(json!({"addresses":addresses}))
}
fn path(name: &str) -> PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join(format!("network/{name}.json"));
    }
    PathBuf::from("/etc/vegetableos/egress/workspaces/network").join(format!("{name}.json"))
}
fn protected_path() -> PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join("network-controls/addresses.json");
    }
    PathBuf::from("/etc/vegetableos/egress/workspaces/network-controls/addresses.json")
}

fn protected() -> Result<Vec<std::net::Ipv4Addr>, String> {
    let file = protected_path();
    safe(&file)?;
    match fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}
/// Dispatched under the shared workspace operation lock; never call concurrently with policy writes.
pub(crate) fn sync_controls(body: &str) -> Result<Value, String> {
    let supplied: Vec<std::net::Ipv4Addr> =
        serde_json::from_str(body).map_err(|e| e.to_string())?;
    if !valid_controls(&supplied) {
        return Err("invalid protected controls".into());
    }
    crate::panic::allow_operations()?;
    let mut addresses: std::collections::BTreeSet<_> =
        protected()?.into_iter().chain(supplied).collect();
    let local = control_addresses()?;
    for address in local["addresses"]
        .as_array()
        .ok_or("local controls unavailable")?
    {
        addresses.insert(
            address
                .as_str()
                .ok_or("invalid local control")?
                .parse::<std::net::Ipv4Addr>()
                .map_err(|_| "invalid local control")?,
        );
    }
    let addresses: Vec<_> = addresses.into_iter().collect();
    if !valid_controls(&addresses) {
        return Err("too many protected controls".into());
    }
    let file = protected_path();
    safe(&file)?;
    let parent = file.parent().ok_or("control directory missing")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    fs::set_permissions(parent, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    let changed = crate::init::write_changed(
        &protected_path(),
        &serde_json::to_string(&addresses).map_err(|e| e.to_string())?,
        0o644,
        false,
    )?;
    if changed || crate::net::check().is_err() {
        crate::net::ensure()?;
    }
    Ok(json!({"protected":addresses.len()}))
}

pub(crate) fn read(name: &str) -> Result<Policy, String> {
    Ok(read_grant(name)?.policy)
}
fn read_grant(name: &str) -> Result<Grant, String> {
    read_grant_for(name, false)
}
fn policy_path(name: &str, windows: bool) -> PathBuf {
    if windows {
        return path(name).with_file_name(format!("windows.{name}.json"));
    }
    path(name)
}
fn read_grant_for(name: &str, windows: bool) -> Result<Grant, String> {
    crate::workspace::validate_name(name)?;
    let file = policy_path(name, windows);
    safe(&file)?;
    match fs::read(file) {
        Ok(bytes) => {
            let mut grant: Grant = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            grant.control_addresses.extend(protected()?);
            grant.control_addresses.sort_unstable();
            grant.control_addresses.dedup();
            if grant.policy.local_network && !valid_controls(&grant.control_addresses) {
                return Err("invalid persisted hub controls".into());
            }
            Ok(grant)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && windows => Ok(Grant::default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(open(protected()?)),
        Err(e) => Err(e.to_string()),
    }
}
fn save_grant(file: &std::path::Path, grant: &Grant) -> Result<(), String> {
    safe(file)?;
    // The unprivileged proxy reads these non-secret, root-owned settings.
    let parent = file.parent().ok_or("network directory missing")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    fs::set_permissions(parent, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    crate::init::write_changed(
        file,
        &serde_json::to_string(grant).map_err(|e| e.to_string())?,
        0o644,
        false,
    )?;
    Ok(())
}
pub(crate) fn ensure_windows_grant(name: &str) -> Result<(), String> {
    crate::workspace::validate_name(name)?;
    let file = policy_path(name, true);
    safe(&file)?;
    if !file.try_exists().map_err(|e| e.to_string())? {
        save_grant(&file, &open(protected()?))?;
    }
    Ok(())
}
/// Decision 79: a workspace without saved settings is open. LAN waits for the
/// hub's protected control list, so host/control addresses always stay fenced.
fn open(control_addresses: Vec<std::net::Ipv4Addr>) -> Grant {
    Grant {
        policy: Policy {
            other_workspaces: true,
            local_network: valid_controls(&control_addresses),
            internet: true,
        },
        control_addresses,
    }
}
fn safe(file: &std::path::Path) -> Result<(), String> {
    #[cfg(test)]
    if crate::panic::test_root().is_some() {
        return Ok(());
    }
    crate::init::safe_path(file)
}
pub(crate) fn policies() -> Result<Vec<(String, Grant)>, String> {
    let ubuntu = crate::workspace::allocations()?;
    let windows = crate::workspace::windows_allocations()?;
    if windows
        .iter()
        .any(|(_, address)| ubuntu.iter().any(|(_, other)| other == address))
    {
        return Err("Windows IPv4 reservation conflicts with Ubuntu".into());
    }
    ubuntu
        .into_iter()
        .map(|(name, ip)| Ok((ip, read_grant(&name)?)))
        .chain(
            windows
                .into_iter()
                .map(|(name, ip)| Ok((ip, read_grant_for(&name, true)?))),
        )
        .collect()
}
pub(crate) fn forwarding() -> Result<(bool, bool), String> {
    let mut workspace = false;
    let mut uplink = false;
    for (_, grant) in policies()? {
        uplink |= grant.policy.local_network || grant.policy.internet;
        workspace |= grant.policy.other_workspaces || uplink;
    }
    Ok((workspace, uplink))
}
pub(crate) fn forget(name: &str) -> Result<(), String> {
    forget_for(name, false)
}
pub(crate) fn forget_for(name: &str, windows: bool) -> Result<(), String> {
    crate::workspace::validate_name(name)?;
    let file = policy_path(name, windows);
    safe(&file)?;
    match fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn show(name: &str) -> Result<Value, String> {
    let grant = read_grant(name)?;
    let address = crate::workspace::allocations()?
        .into_iter()
        .find(|(n, _)| n == name)
        .ok_or("workspace reservation missing")?
        .1;
    Ok(network_status(name, &address, &grant))
}
fn network_status(name: &str, address: &str, grant: &Grant) -> Value {
    json!({"workspace":name,"internal_ipv4":address,"policy":grant.policy,"rules":crate::net::network_policy(address, grant.policy, &grant.control_addresses)})
}
fn checked_windows_network(name: &str) -> Result<(Value, String), String> {
    crate::workspace::validate_name(name)?;
    let instance = crate::incus::api("GET", &format!("/instances/{name}"), None, true)?
        .ok_or("Windows workspace missing")?;
    let address = crate::windows_workspace::reserved_address(name)?
        .ok_or("Windows workspace reservation missing")?;
    crate::windows_workspace::validate(&instance, name, Some(&address))?;
    if instance["expanded_devices"]["eth0"]["ipv4.address"] != address {
        return Err("Windows network adapter is not attached".into());
    }
    Ok((instance, address))
}
pub(crate) fn show_windows(name: &str) -> Result<Value, String> {
    let (_, address) = checked_windows_network(name)?;
    Ok(network_status(name, &address, &read_grant_for(name, true)?))
}
pub(crate) fn apply(body: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(body).map_err(|e| e.to_string())?;
    crate::workspace::validate_name(&request.workspace)?;
    crate::panic::allow_operations()?;
    if !valid_controls(&request.control_addresses) {
        return Err("hub control addresses required".into());
    }
    let (instance, address) = if request.windows {
        checked_windows_network(&request.workspace)?
    } else {
        let instance =
            crate::workspace::get_instance(&request.workspace)?.ok_or("workspace missing")?;
        crate::workspace::validate_instance(&instance, &request.workspace)?;
        let address = crate::workspace::allocations()?
            .into_iter()
            .find(|(n, _)| n == &request.workspace)
            .ok_or("workspace reservation missing")?
            .1;
        (instance, address)
    };
    let previous = read_grant_for(&request.workspace, request.windows)?;
    crate::net::check_network_candidate(&address, request.policy, &request.control_addresses)?;
    // Stop before persistence: an interrupted update cannot leave a running guest
    // with a policy broader than the durable setting. Start reapplies the fence.
    if instance["status_code"] != 102 {
        if request.windows {
            crate::workspace::stop_bounded_instance(
                &request.workspace,
                &mut crate::workspace::command,
            )?;
        } else {
            crate::workspace::stop_bounded(&request.workspace, &mut crate::workspace::command)?;
        }
    }
    audit(&request, previous.policy)?;
    let file = policy_path(&request.workspace, request.windows);
    save_grant(
        &file,
        &Grant {
            policy: request.policy,
            control_addresses: request.control_addresses,
        },
    )?;
    install_or_restore(crate::net::ensure, || save_grant(&file, &previous))?;
    Ok(json!({"workspace":request.workspace,"policy":request.policy,"restart_required":true}))
}
fn install_or_restore(
    mut install: impl FnMut() -> Result<(), String>,
    restore: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if let Err(error) = install() {
        restore()?;
        install().map_err(|recovery| format!("network update failed: {error}; restored settings but fence recovery failed: {recovery}"))?;
        return Err(format!(
            "network update failed; previous settings restored: {error}"
        ));
    }
    Ok(())
}
fn audit(request: &Request, previous: Policy) -> Result<(), String> {
    use veg_common::ledger::Ledger;

    let node =
        crate::approve::node_identity(std::path::Path::new("/var/lib/vegetableos/tls/local.json"))?;
    audit_to(
        &mut Ledger::open(std::path::Path::new(veg_common::ledger::DEFAULT_PATH))?,
        &node,
        &request.workspace,
        previous,
        request.policy,
        request.windows,
    )
}
fn audit_to(
    ledger: &mut veg_common::ledger::Ledger,
    node: &str,
    name: &str,
    previous: Policy,
    next: Policy,
    windows: bool,
) -> Result<(), String> {
    use veg_common::ledger::{DecisionOutcome, Payload, RuleCode, Trust};
    let bits = |p: Policy| {
        format!(
            "{}{}{}",
            u8::from(p.other_workspaces),
            u8::from(p.local_network),
            u8::from(p.internet)
        )
    };
    let kind = if windows { "windows-" } else { "" };
    let detail = format!("{kind}network-{}-to-{}", bits(previous), bits(next));
    ledger.append(
        node,
        "owner-session",
        Trust::Trusted,
        Payload::Decision {
            task: name.into(),
            outcome: DecisionOutcome::Allow,
            rule: RuleCode::WithinPolicy,
            detail: Some(detail),
            reservation: None,
            request: "workspace-network".into(),
            operation_digest: None,
        },
        None,
    )?;
    Ok(())
}
#[test]
fn defaults_persistence_and_removal() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let unsynced = Policy {
        other_workspaces: true,
        local_network: false,
        internet: true,
    };
    assert_eq!(read("demo").unwrap(), unsynced);
    fs::create_dir_all(path("demo").parent().unwrap()).unwrap();
    let policy = Policy {
        other_workspaces: true,
        local_network: true,
        internet: true,
    };
    fs::write(
        path("demo"),
        serde_json::to_vec(&Grant {
            policy,
            control_addresses: vec!["192.168.1.2".parse().unwrap()],
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(read("demo").unwrap(), policy);
    assert!(read("../demo").is_err());
    forget("demo").unwrap();
    assert_eq!(read("demo").unwrap(), unsynced);
    fs::create_dir_all(protected_path().parent().unwrap()).unwrap();
    fs::write(protected_path(), r#"["192.168.1.2"]"#).unwrap();
    assert_eq!(
        read_grant("demo").unwrap(),
        Grant {
            policy,
            control_addresses: vec!["192.168.1.2".parse().unwrap()],
        }
    );
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn network_audit_retains_both_settings() {
    use std::os::unix::fs::MetadataExt;
    use veg_common::ledger::{Ledger, Payload};
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let meta = fs::metadata(dir.path()).unwrap();
    let mut ledger = Ledger::open_owned(
        &dir.path().join("private/events.sqlite"),
        (meta.uid(), meta.gid()),
    )
    .unwrap();
    let on = Policy {
        other_workspaces: false,
        local_network: false,
        internet: true,
    };
    audit_to(&mut ledger, "node", "demo", Policy::default(), on, false).unwrap();
    audit_to(&mut ledger, "node", "demo", on, Policy::default(), true).unwrap();
    let rows = ledger
        .records_for_day(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
                / 86400,
        )
        .unwrap();
    assert_eq!(rows.len(), 2);
    for (row, expected) in rows
        .into_iter()
        .zip(["network-000-to-001", "windows-network-001-to-000"])
    {
        let Payload::Decision {
            detail: Some(detail),
            request,
            ..
        } = row.data
        else {
            panic!("missing decision");
        };
        assert_eq!(request, "workspace-network");
        assert_eq!(detail, expected);
    }
}

#[test]
fn failed_install_restores_previous_grant_before_reapplying() {
    use std::cell::RefCell;
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("grant.json");
    fs::write(&file, "new").unwrap();
    let calls = RefCell::new(Vec::new());
    let error = install_or_restore(
        || {
            let state = fs::read_to_string(&file).unwrap();
            calls.borrow_mut().push(state.clone());
            if state == "new" {
                Err("nft refused".into())
            } else {
                Ok(())
            }
        },
        || fs::write(&file, "previous").map_err(|e| e.to_string()),
    )
    .unwrap_err();
    assert!(error.contains("previous settings restored"));
    assert_eq!(*calls.borrow(), ["new", "previous"]);
    assert_eq!(fs::read_to_string(file).unwrap(), "previous");
}
#[test]
fn show_does_not_wait_for_a_workspace_operation() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let _guard = crate::workspace::operation_lock().unwrap();
    let result = crate::panic::dispatch(&["workspace-network-show".into(), "demo".into()]);
    assert_eq!(result.unwrap_err(), "workspace reservation missing");
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn windows_does_not_inherit_network_settings_from_same_named_ubuntu_workspace() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    fs::create_dir(root.path().join("network")).unwrap();
    fs::write(
        path("demo"),
        serde_json::to_string(&Grant::default()).unwrap(),
    )
    .unwrap();
    assert!(!read_grant_for("demo", true).unwrap().policy.internet);
    let file = policy_path("demo", true);
    assert_eq!(file, root.path().join("network/windows.demo.json"));
    fs::write(&file, serde_json::to_string(&open(Vec::new())).unwrap()).unwrap();
    ensure_windows_grant("demo").unwrap();
    let ubuntu = read_grant("demo").unwrap();
    let windows = read_grant_for("demo", true).unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    assert!(!ubuntu.policy.internet);
    assert!(windows.policy.internet);
}

#[test]
fn controls_sync_contends_on_the_workspace_operation_lock() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let guard = crate::workspace::operation_lock().unwrap();
    let result =
        crate::panic::dispatch(&["network-controls-sync".into(), r#"["192.168.1.89"]"#.into()]);
    drop(guard);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    assert_eq!(result.unwrap_err(), crate::workspace::BUSY);
}

#[test]
fn fleet_exclusions_migrate_persisted_grants_without_changing_permission_flags() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    fs::create_dir(root.path().join("network")).unwrap();
    fs::create_dir(root.path().join("network-controls")).unwrap();
    fs::write(root.path().join("network/demo.json"), r#"{"policy":{"other_workspaces":false,"local_network":true,"internet":false},"control_addresses":["192.168.1.89"]}"#).unwrap();
    fs::write(
        root.path().join("network-controls/addresses.json"),
        r#"["192.168.1.90"]"#,
    )
    .unwrap();
    let grant = read_grant("demo").unwrap();
    assert!(grant.policy.local_network);
    assert!(!grant.policy.internet && !grant.policy.other_workspaces);
    assert_eq!(grant.control_addresses.len(), 2);
    assert!(
        grant
            .control_addresses
            .contains(&"192.168.1.90".parse().unwrap())
    );
    assert!(sync_controls(r#"["0.0.0.0"]"#).is_err());
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
