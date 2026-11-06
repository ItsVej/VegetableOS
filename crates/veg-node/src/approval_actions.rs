//! Root-local adapters. Reconstruct operations from host state, never assertion fields.
use super::{Approval, Operation, Store};
use std::{collections::BTreeMap, os::unix::fs::PermissionsExt, path::Path};
use veg_common::ledger::{ApprovalState, Ledger, OperationKind, Payload, RuleCode, Trust};

fn now() -> Result<u64, String> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|t| t.as_secs())
        .map_err(|e| e.to_string())
}
fn finish(
    store: &mut Store,
    kind: &str,
    target: &str,
    parameters: BTreeMap<String, String>,
    args: &[String],
) -> Result<Option<Operation>, String> {
    match args {
        [flag] if flag == "--prepare" => {
            let op = store
                .issue(kind, target, parameters, veg_common::authz::DEFAULT_TTL)
                .map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::json!({"operation":op,"digest":veg_common::identity::hex(&op.digest())})
            );
            Ok(None)
        }
        [flag, file] if flag == "--approval" => {
            let a: Approval =
                serde_json::from_slice(&std::fs::read(file).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            // Store checks the node against its own enrolled identity.
            let node = super::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?;
            let op = Operation {
                kind: kind.into(),
                node,
                target: target.into(),
                parameters,
                id: a.id,
                expires: a.expires,
            };
            store
                .consume(
                    &op,
                    &serde_json::from_value(a.assertion).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            Ok(Some(op))
        }
        _ => Err("expected --prepare or --approval FILE".into()),
    }
}

pub(super) fn egress(workspace: &str, id: &str, args: &[String]) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(
        "relay-egress",
        serde_json::json!({"workspace":workspace,"request":id,"args":args}),
    ) {
        return result.map(|_| ());
    }
    crate::workspace::validate_name(workspace)?;
    let node = super::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?;
    let mut ledger = Ledger::open(Path::new(veg_common::ledger::DEFAULT_PATH))?;
    let (task, host, expiry) = egress_request(
        &ledger,
        &node,
        workspace,
        id.parse().map_err(|_| "invalid request id")?,
    )?;
    let parameters = BTreeMap::from([
        ("workspace".into(), workspace.into()),
        ("host".into(), host.clone()),
        ("port".into(), "443".into()),
        ("expiry".into(), expiry.to_string()),
        ("task".into(), task.clone()),
        ("request".into(), id.into()),
    ]);
    let mut store = super::store(&node)?;
    if args == ["--prepare"] {
        finish(&mut store, "egress", workspace, parameters, args)?;
        return Ok(());
    }
    apply_grant(
        Path::new("/etc/vegetableos/egress/workspaces"),
        workspace,
        &host,
        expiry,
        || {
            if expiry <= now()? {
                return Err("egress expired".into());
            }
            let op = finish(&mut store, "egress", workspace, parameters, args)?
                .ok_or("approval required")?;
            record_approval(&mut ledger, &op, &task, OperationKind::Egress)
        },
    )?;
    Ok(())
}

fn egress_request(
    l: &Ledger,
    node: &str,
    workspace: &str,
    id: i64,
) -> Result<(String, String, u64), String> {
    let rows = l.records_for_actor(workspace)?;
    let row = rows
        .iter()
        .find(|r| r.id == id && r.node == node && r.trust == Trust::Untrusted)
        .ok_or("missing untrusted egress request")?;
    let Payload::Approval {
        task,
        operation: OperationKind::Egress,
        expires_utc,
        operation_digest,
        state: ApprovalState::Pending,
    } = &row.data
    else {
        return Err("not pending egress".into());
    };
    if *expires_utc <= now()? || *expires_utc > now()?.saturating_add(3600) {
        return Err("egress expired or invalid expiry".into());
    }
    let mut chunks = BTreeMap::new();
    // A broker batch is contiguous; only the chunks directly preceding its approval count.
    for r in rows.iter().rev().filter(|r| r.id < id) {
        let Payload::Decision {
            task: t,
            detail: Some(chunk),
            request,
            operation_digest: Some(d),
            rule: RuleCode::ApprovalRequired,
            ..
        } = &r.data
        else {
            break;
        };
        if r.node != node || r.trust != Trust::Untrusted || t != task || d != operation_digest {
            break;
        }
        let index = request
            .strip_prefix("egress-host-")
            .and_then(|s| s.strip_suffix("-port-443"))
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or("invalid host chunk")?;
        if chunks.insert(index, chunk.as_str()).is_some() {
            return Err("duplicate host chunk".into());
        }
        if index == 0 {
            break;
        }
    }
    if chunks.is_empty() || chunks.keys().copied().ne(0..chunks.len()) {
        return Err("missing host chunks".into());
    }
    let host = chunks.values().copied().collect::<String>();
    if !valid_host(&host) {
        return Err("invalid host".into());
    }
    let digest = veg_common::identity::digest_hex(
        format!("vegetableos/egress/v1\0{workspace}\0{task}\0{host}\0443\0{expires_utc}")
            .as_bytes(),
    );
    if digest != *operation_digest {
        return Err("egress digest mismatch".into());
    }
    Ok((task.clone(), host, *expires_utc))
}
fn valid_host(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.parse::<std::net::IpAddr>().is_err()
        && host
            .rsplit('.')
            .next()
            .is_some_and(|s| !s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with("0x"))
        && host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}
fn record_approval(
    l: &mut Ledger,
    op: &Operation,
    task: &str,
    kind: OperationKind,
) -> Result<(), String> {
    l.append(
        &op.node,
        "owner",
        Trust::Trusted,
        Payload::Approval {
            task: task.into(),
            operation: kind,
            expires_utc: op.expires,
            operation_digest: veg_common::identity::hex(&op.digest()),
            state: ApprovalState::Consumed,
        },
        None,
    )?;
    Ok(())
}
// Prepare and fsync the complete replacement before consuming the passkey.
// Atomic rename still can fail (e.g. device loss); preparation errors never consume.
fn apply_grant(
    dir: &Path,
    workspace: &str,
    host: &str,
    expiry: u64,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    crate::init::safe_path(dir)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    let lock_path = dir.join("policy.lock");
    crate::init::safe_path(&lock_path)?;
    let lock = std::fs::File::create(lock_path).map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    crate::init::safe_path(&dir.join(format!("{workspace}.json")))?;
    stage_grant(dir, workspace, host, expiry, consume)
}
fn stage_grant(
    dir: &Path,
    workspace: &str,
    host: &str,
    expiry: u64,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    use std::io::Write;
    let path = dir.join(format!("{workspace}.json"));
    let mut grants: BTreeMap<String, u64> = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => return Err(e.to_string()),
    };
    grants.insert(host.into(), expiry);
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    temp.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o644))
        .map_err(|e| e.to_string())?;
    temp.write_all(&serde_json::to_vec(&grants).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    std::fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    consume()?;
    temp.persist(path).map_err(|e| e.to_string())?;
    std::fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

pub(super) fn publish(config: &str, binding: &str, args: &[String]) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(
        "relay-publish",
        serde_json::json!({"config":config,"binding":binding,"args":args}),
    ) {
        return result.map(|_| ());
    }

    let path = Path::new(config);
    veg_publisher::private_file(path)?;
    let c: veg_publisher::Config =
        serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let b: veg_publisher::Binding =
        serde_json::from_slice(&std::fs::read(binding).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let node = super::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?;
    if c.node != node || c.ledger != Path::new(veg_common::ledger::DEFAULT_PATH) {
        return Err("publisher node/ledger mismatch".into());
    }
    veg_publisher::private_file(&c.key)?;
    veg_publisher::publication_repository(&c.publish_repo)?;
    veg_publisher::production_destination(&c)?;
    let mut l = Ledger::open(&c.ledger)?;
    veg_publisher::require_pending(&c, &l, &b)?;
    let parameters = BTreeMap::from([
        ("operation_digest".into(), b.digest(&c)),
        ("request".into(), b.id.clone()),
        ("repo".into(), b.repo.clone()),
        ("branch".into(), b.branch.clone()),
        ("new_head".into(), b.new_head.clone()),
        ("expected_head".into(), b.expected_head.clone()),
        ("task".into(), c.task.clone()),
        ("workspace".into(), c.workspace.clone()),
    ]);
    if args == ["--prepare"] {
        finish(
            &mut super::store(&node)?,
            "publish",
            &c.workspace,
            parameters,
            args,
        )?;
        return Ok(());
    }
    veg_publisher::publish_authorized(&c, &mut l, &b, || {
        finish(
            &mut super::store(&node)?,
            "publish",
            &c.workspace,
            parameters,
            args,
        )?
        .ok_or("approval required".into())
        .map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn egress_environment_failure_does_not_consume() {
        let dir = tempfile::tempdir().unwrap();
        let mut consumed = false;
        assert!(
            apply_grant(
                &dir.path().join("missing"),
                "project",
                "example.com",
                123,
                || {
                    consumed = true;
                    Ok(())
                }
            )
            .is_err()
        );
        assert!(!consumed);
        let blocked = dir.path().join("not-a-directory");
        std::fs::write(&blocked, "file").unwrap();
        assert!(
            stage_grant(&blocked, "project", "example.com", 123, || {
                consumed = true;
                Ok(())
            })
            .is_err()
        );
        assert!(!consumed);
        std::fs::write(dir.path().join("project.json"), "broken").unwrap();
        assert!(
            stage_grant(dir.path(), "project", "example.com", 123, || {
                consumed = true;
                Ok(())
            })
            .is_err()
        );
        assert!(!consumed);
        std::fs::remove_file(dir.path().join("project.json")).unwrap();
        assert!(
            stage_grant(dir.path(), "project", "example.com", 123, || Err(
                "consume failed".into()
            ))
            .is_err()
        );
        assert!(!dir.path().join("project.json").exists());
    }
    #[test]
    fn egress_preimage_is_untrusted_and_exact_and_grants_are_scoped() {
        let dir = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"))
            .unwrap();
        let m = dir.path().metadata().unwrap();
        let mut l =
            Ledger::open_owned(&dir.path().join("ledger/events.sqlite"), (m.uid(), m.gid()))
                .unwrap();
        let expiry = now().unwrap() + 600;
        let digest = veg_common::identity::digest_hex(
            format!("vegetableos/egress/v1\0project\0task\0example.com\0443\0{expiry}").as_bytes(),
        );
        let records = [
            Payload::Decision {
                task: "task".into(),
                outcome: veg_common::ledger::DecisionOutcome::Deny,
                rule: RuleCode::ApprovalRequired,
                detail: Some("example.com".into()),
                reservation: None,
                request: "egress-host-0-port-443".into(),
                operation_digest: Some(digest.clone()),
            },
            Payload::Approval {
                task: "task".into(),
                operation: OperationKind::Egress,
                expires_utc: expiry,
                operation_digest: digest,
                state: ApprovalState::Pending,
            },
        ];
        let id = l.append_egress("node", "project", &records).unwrap();
        assert_eq!(
            egress_request(&l, "node", "project", id).unwrap(),
            ("task".into(), "example.com".into(), expiry)
        );
        assert!(egress_request(&l, "other", "project", id).is_err());
        assert!(egress_request(&l, "node", "other", id).is_err());
        let mut bad = records[1].clone();
        if let Payload::Approval {
            operation_digest, ..
        } = &mut bad
        {
            *operation_digest = "b".repeat(64);
        }
        let id = l
            .append("node", "project", Trust::Untrusted, bad, None)
            .unwrap();
        assert!(egress_request(&l, "node", "project", id).is_err());
        stage_grant(dir.path(), "project", "example.com", expiry, || Ok(())).unwrap();
        let grants: BTreeMap<String, u64> =
            serde_json::from_slice(&std::fs::read(dir.path().join("project.json")).unwrap())
                .unwrap();
        assert_eq!(grants["example.com"], expiry);
        assert!(!dir.path().join("other.json").exists());
        assert!(valid_host("example.com"));
        assert!(!valid_host("127.0.0.1"));
    }
}
