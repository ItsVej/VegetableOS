//! Node-local authority; the hub may only transport these assertion bytes.
#[path = "approval_actions.rs"]
mod actions;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};
use veg_common::authz::{Operation, Store};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    id: [u8; 32],
    expires: u64,
    assertion: serde_json::Value,
}
fn store(node: &str) -> Result<Store, String> {
    let dir = Path::new("/var/lib/vegetableos/authorization");
    crate::init::safe_path(dir)?;
    crate::init::safe_path(&dir.join("owner.sqlite3"))?;
    crate::init::safe_path(&dir.join("break-glass.jsonl"))?;
    Store::open(dir, node).map_err(|e| e.to_string())
}
pub(crate) fn enrolled_store() -> Result<Store, String> {
    store(&node_identity(Path::new(
        "/var/lib/vegetableos/tls/local.json",
    ))?)
}
pub(crate) fn node_identity(path: &Path) -> Result<String, String> {
    // Read the enrolled identity once; never fall back to the mutable hostname.
    #[derive(Deserialize)]
    struct Identity {
        node_id: String,
    }
    crate::init::safe_path(path)?;
    let identity: Identity =
        serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if !veg_common::validation::valid_team(&identity.node_id) {
        return Err("invalid enrolled node identity".into());
    }
    Ok(identity.node_id)
}
fn expected(node: &str, project: &str, snapshot: &str, approval: &Approval) -> Operation {
    Operation {
        kind: "restore".into(),
        node: node.into(),
        target: project.into(),
        parameters: BTreeMap::from([("snapshot".into(), snapshot.into())]),
        id: approval.id,
        expires: approval.expires,
    }
}
pub(crate) fn restore(project: &str, snapshot: &str, file: &str) -> Result<(), String> {
    let approval: Approval =
        serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let node = node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?;
    let mut store = store(&node)?;
    store
        .consume(
            &expected(&node, project, snapshot, &approval),
            &serde_json::from_value(approval.assertion.clone()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
}
pub(crate) fn prepare_restore(project: &str, snapshot: &str) -> Result<(), String> {
    println!("{}", pending_restore(project, snapshot)?);
    Ok(())
}
/// Canopy and the root CLI issue the same single-use restore approval.
pub(crate) fn pending_restore(project: &str, snapshot: &str) -> Result<serde_json::Value, String> {
    let op = enrolled_store()?
        .issue(
            "restore",
            project,
            BTreeMap::from([("snapshot".into(), snapshot.into())]),
            veg_common::authz::DEFAULT_TTL,
        )
        .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({"operation":op,"digest":veg_common::identity::hex(&op.digest())}))
}
pub(crate) fn break_glass(project: &str, snapshot: &str) -> Result<(), String> {
    let dir = Path::new("/var/lib/vegetableos/authorization");
    // Store::open creates/checks the private directory even on an unenrolled recovery node.
    let _store = store("local-root-recovery")?;
    let node = if Path::new("/var/lib/vegetableos/tls/local.json").exists() {
        node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?
    } else {
        "local-root-recovery".into()
    };
    audit_ledger(
        &mut veg_common::ledger::Ledger::open(Path::new(veg_common::ledger::DEFAULT_PATH))?,
        &node,
        project,
        snapshot,
    )?;
    audit(
        dir,
        &serde_json::json!({"event":"break-glass-restore","project":project,"snapshot":snapshot}),
    )
    .map_err(|e| e.to_string())?;
    let status = std::process::Command::new("/usr/bin/logger")
        .args([
            "-t",
            "veg-node",
            "--",
            &format!(
                "BREAK-GLASS: restore {project} {snapshot}; local root recovery (decision 49)"
            ),
        ])
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("break-glass journal write failed".into());
    }
    Ok(())
}
fn audit_ledger(
    l: &mut veg_common::ledger::Ledger,
    node: &str,
    project: &str,
    snapshot: &str,
) -> Result<(), String> {
    use veg_common::ledger::{DecisionOutcome, Payload, RuleCode, Trust};
    l.append(
        node,
        "local-root-recovery",
        Trust::Trusted,
        Payload::Decision {
            task: project.into(),
            outcome: DecisionOutcome::Allow,
            rule: RuleCode::BreakGlassRestore,
            detail: Some(snapshot.into()),
            reservation: None,
            request: "break-glass-restore".into(),
            operation_digest: None,
        },
        None,
    )?;
    Ok(())
}
pub(crate) fn audit(dir: &Path, event: &serde_json::Value) -> std::io::Result<()> {
    use std::{
        io::Write,
        os::unix::fs::{MetadataExt, OpenOptionsExt},
    };
    let path = dir.join("break-glass.jsonl");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.mode() & 0o777 != 0o600
        || meta.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(std::io::Error::other("unsafe audit file"));
    }
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(std::io::Error::other)?
        .as_secs();
    let mut line = event.clone();
    line["uid"] = 0.into();
    line["time"] = time.into();
    writeln!(file, "{line}")?;
    file.sync_all()?;
    std::fs::File::open(dir)?.sync_all()
}
/// Relay to the existing adapters; they reconstruct and consume from host state.
pub(crate) fn relay(op: &Operation, assertion: &serde_json::Value) -> Result<(), String> {
    crate::workspace::validate_name(&op.target)?;
    let dir = crate::workspace::runtime_directory()?;
    let path = dir.join(format!("relay-{}.json", veg_common::identity::hex(&op.id)));
    let binding = path.with_extension("binding.json");
    let write = |path: &Path, value: &serde_json::Value| -> Result<(), String> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| e.to_string())?;
        f.write_all(value.to_string().as_bytes())
            .map_err(|e| e.to_string())
    };
    write(
        &path,
        &serde_json::json!({"id":op.id,"expires":op.expires,"assertion":assertion}),
    )?;
    let args = vec!["--approval".into(), path.to_string_lossy().into_owned()];
    let result = (|| {
        let param = |key: &str| {
            op.parameters
                .get(key)
                .cloned()
                .ok_or_else(|| format!("missing {key}"))
        };
        match op.kind.as_str() {
            "egress" => actions::egress(&op.target, &param("request")?, &args),
            "publish" => {
                write(
                    &binding,
                    &serde_json::json!({"id":param("request")?,"repo":param("repo")?,"branch":param("branch")?,"expected_head":param("expected_head")?,"new_head":param("new_head")?,"payload_digest":param("operation_digest")?}),
                )?;
                actions::publish(
                    &format!("/etc/vegetableos/publisher/{}.json", op.target),
                    &binding.to_string_lossy(),
                    &args,
                )
            }
            _ => Err("unsupported relay operation".into()),
        }
    })();
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(binding);
    result
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("approval bootstrap requires local root".into());
    }
    match args {
        [action] if action == "sync-owner" => sync_owner(),
        [action, ..] if action.starts_with("recover-") => {
            println!("{}", crate::owner_recovery::run(args)?);
            Ok(())
        }
        [action, workspace, id, rest @ ..] if action == "egress" => actions::egress(workspace, id, rest),
        [action, config, binding, rest @ ..] if action == "publish" => actions::publish(config, binding, rest),
        [action] if action == "export-owner" => {
            println!("{}", serde_json::to_string(&enrolled_store()?.export_owner().map_err(|e|e.to_string())?).map_err(|e|e.to_string())?);
            Ok(())
        }
        [action,file] if action == "pin-owner" => {
            let pin = serde_json::from_slice(&std::fs::read(file).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            let mut store = enrolled_store()?;
            // A setup that lost power pins the same owner once more.
            if !store.export_owner().is_ok_and(|old| serde_json::json!(old) == serde_json::json!(pin)) {
                store.pin_owner(&pin).map_err(|e|e.to_string())?;
            }
            sync_owner()
        }
        [action,rp,origin] if action == "register-start" => {
            let options = register_start(&mut enrolled_store()?, rp, origin, false)?;
            println!("{}", serde_json::to_string(&options).map_err(|e|e.to_string())?);
            Ok(())
        }
        [action,rp,origin,flag] if action == "register-start" && flag == "--first-node" => {
            let options = register_start(&mut enrolled_store()?, rp, origin, true)?;
            println!("{}", serde_json::to_string(&options).map_err(|e|e.to_string())?);
            Ok(())
        }
        [action,file] if action == "register-finish" => {
            let response = serde_json::from_slice(&std::fs::read(file).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            enrolled_store()?.registration_finish(&response,None).map_err(|e|e.to_string())?;
            sync_owner()
        }
        _ => Err("usage: veg-node approve egress WORKSPACE REQUEST_ID --prepare|--approval FILE; publish CONFIG BINDING --prepare|--approval FILE; register-start <exact-pwa-hostname> <https-origin> [--first-node] | register-finish <registration.json> | export-owner | pin-owner <owner-public.json>".into())
    }
}

fn register_start(
    store: &mut Store,
    rp: &str,
    origin: &str,
    first_node: bool,
) -> Result<serde_json::Value, String> {
    if !store.has_owner().map_err(|e| e.to_string())? && !first_node {
        return Err(
            "first registration requires --first-node; additional nodes must use pin-owner".into(),
        );
    }
    serde_json::to_value(
        store
            .registration_start(rp, origin)
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

/// Publish public owner metadata atomically; the hub cannot write this directory.
pub(crate) fn sync_owner() -> Result<(), String> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = Path::new("/var/lib/vegetableos-hub-public");
    crate::init::safe_path(dir)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    sync_owner_in(dir, &enrolled_store()?)
}

fn sync_owner_in(dir: &Path, store: &Store) -> Result<(), String> {
    use std::{fs, io::Write, os::unix::fs::PermissionsExt};
    if !store.has_owner().map_err(|e| e.to_string())? {
        match fs::remove_file(dir.join("owner.json")) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        return fs::File::open(dir)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string());
    }
    let pin = store.export_owner().map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(&pin).map_err(|e| e.to_string())?;
    if fs::read(dir.join("owner.json")).ok().as_deref() == Some(bytes.as_slice()) {
        return Ok(());
    }
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))
        .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(dir.join("owner.json"))
        .map_err(|e| e.to_string())?;
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

/// Closed root-control transport: sessions can prepare, only the pinned key can finish.
pub(crate) fn rotation(verb: &str, body: Option<&str>) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    use veg_common::authz::{Operation, Owner};
    let mut store = enrolled_store()?;
    let value: Value = serde_json::from_str(body.unwrap_or("{}")).map_err(|e| e.to_string())?;
    let mut run = || -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        let pin = serde_json::to_value(store.export_owner()?)?;
        Ok(match verb {
            "owner-adoption-pin" => {
                if store.rotation_active()? {
                    return Err("finish or abandon passkey replacement before adoption".into());
                }
                sync_owner().map_err(std::io::Error::other)?;
                json!(pin)
            }
            "owner-status" => {
                sync_owner().map_err(std::io::Error::other)?;
                json!(pin)
            }
            "owner-complete" => {
                store.complete_rotation()?;
                json!({"state":"complete"})
            }
            "owner-archives" => store.rotation_archives()?,
            "owner-resume" => {
                store.resume_rotation(value["id"].as_str().ok_or("missing archive id")?)?
            }
            "owner-cancel-prepare" => {
                let operation = store.prepare_rotation_cancel()?;
                json!({"digest":veg_common::identity::hex(&operation.digest()),"operation":operation})
            }
            "owner-cancel" => {
                store.cancel_rotation(
                    &serde_json::from_value(value["operation"].clone())?,
                    &serde_json::from_value(value["assertion"].clone())?,
                )?;
                json!({"state":"archived"})
            }
            "owner-recovery" => store.rotation_recovery()?,
            "owner-start" => json!(store.registration_start(
                pin["rp"].as_str().ok_or("missing RP")?,
                pin["origin"].as_str().ok_or("missing origin")?
            )?),
            "owner-candidate" => {
                store.rotation_candidate(&serde_json::from_value(value["response"].clone())?)?;
                store.rotation_recovery()?
            }
            "owner-prepare" => {
                let candidate: Owner = serde_json::from_value(value["candidate"].clone())?;
                let nodes: Vec<String> = serde_json::from_value(value["nodes"].clone())?;
                let operation = store.issue_rotation(&candidate, &nodes)?;
                json!({"digest":veg_common::identity::hex(&operation.digest()),"operation":operation})
            }
            "owner-finish" => {
                let candidate: Owner = serde_json::from_value(value["candidate"].clone())?;
                let operation: Operation = serde_json::from_value(value["operation"].clone())?;
                let role = std::fs::read_to_string("/etc/vegetableos/role")?;
                if !matches!(role.trim(), "hub" | "node") {
                    return Err("machine role unavailable".into());
                }
                if role.trim() == "hub"
                    && store.rotation_recovery()?["candidate"] != serde_json::to_value(&candidate)?
                {
                    return Err("unrecorded hub candidate".into());
                }
                if role.trim() == "hub" && crate::owner_recovery::code_is_open()? {
                    return Err("a lost passkey is being replaced; try again later".into());
                }
                store.finish_rotation(
                    &candidate,
                    &operation,
                    &serde_json::from_value(value["assertion"].clone())?,
                    &serde_json::from_value(value["new_assertion"].clone())?,
                )?;
                sync_owner().map_err(std::io::Error::other)?;
                json!({"state":"replaced"})
            }
            _ => return Err("unknown rotation command".into()),
        })
    };
    run().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn pending_registration_removes_stale_public_pin() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("state"), "node-a").unwrap();
        register_start(
            &mut store,
            "vegos.example.com",
            "https://vegos.example.com",
            true,
        )
        .unwrap();
        std::fs::write(dir.path().join("owner.json"), "stale").unwrap();
        sync_owner_in(dir.path(), &store).unwrap();
        assert!(!dir.path().join("owner.json").exists());
        sync_owner_in(dir.path(), &store).unwrap();
    }
    #[test]
    fn first_registration_requires_explicit_first_node() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("state"), "node-a").unwrap();
        let error = register_start(
            &mut store,
            "vegos.example.com",
            "https://vegos.example.com",
            false,
        )
        .unwrap_err();
        assert!(error.contains("--first-node"));
        assert!(error.contains("pin-owner"));
        assert!(
            register_start(
                &mut store,
                "vegos.example.com",
                "https://vegos.example.com",
                true
            )
            .is_ok()
        );
    }
    #[test]
    fn break_glass_audit_is_private_and_appends() {
        let dir = tempfile::tempdir().unwrap();
        for snapshot in ["a", "b"] {
            audit(dir.path(), &serde_json::json!({"snapshot":snapshot})).unwrap();
        }
        let path = dir.path().join("break-glass.jsonl");
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        let data = std::fs::read_to_string(&path).unwrap();
        let rows: Vec<serde_json::Value> = data
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["snapshot"], "a");
        assert_eq!(rows[1]["snapshot"], "b");
        assert_eq!(rows[1]["uid"], 0);
        assert!(rows[1]["time"].as_u64().unwrap() > 0);
    }
    #[test]
    fn break_glass_ledger_is_trusted_and_failure_prevents_restore() {
        let dir = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"))
            .unwrap();
        let meta = std::fs::metadata(dir.path()).unwrap();
        let path = dir.path().join("ledger/events.sqlite");
        let mut l =
            veg_common::ledger::Ledger::open_owned(&path, (meta.uid(), meta.gid())).unwrap();
        let mut restored = false;
        audit_ledger(&mut l, "node", "project", "clean-1-0")
            .map(|()| restored = true)
            .unwrap();
        assert!(restored);
        let rows = l.records_for_actor("local-root-recovery").unwrap();
        assert_eq!(rows[0].trust, veg_common::ledger::Trust::Trusted);
        assert!(
            matches!(&rows[0].data,veg_common::ledger::Payload::Decision {rule:veg_common::ledger::RuleCode::BreakGlassRestore,detail:Some(s),..} if s=="clean-1-0")
        );
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TRIGGER fail_audit BEFORE INSERT ON records BEGIN SELECT RAISE(ABORT, 'injected ledger failure'); END;").unwrap();
        // A database write failure must stop the restore continuation.
        restored = false;
        assert!(
            audit_ledger(&mut l, "node", "project", "clean-1-0")
                .map(|()| restored = true)
                .is_err()
        );
        assert!(!restored);
    }
    #[test]
    fn snapshot_binding_changes_expected_digest() {
        let a = Approval {
            id: [3; 32],
            expires: 123,
            assertion: serde_json::Value::Null,
        };
        assert_ne!(
            expected("node", "p", "a", &a).digest(),
            expected("node", "p", "b", &a).digest()
        );
    }
}
