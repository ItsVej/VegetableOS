//! Guest requests are observations, never authority or allowlist mutations.
use veg_common::ledger::{
    ApprovalState, DecisionOutcome, Ledger, OperationKind, Payload, RuleCode,
};

/// The caller supplies authenticated workspace/task identities, never guest claims.
/// The operation digest binds the canonical destination and expiry to that task.
/// # Errors
/// Rejects invalid DNS names, ports, expiry or ledger failures.
pub fn request_egress(
    ledger: &mut Ledger,
    node: &str,
    workspace: &str,
    task: &str,
    host: &str,
    port: u16,
    expires_utc: u64,
) -> Result<i64, String> {
    validate_request(host, port, expires_utc)?;
    let digest = veg_common::identity::digest_hex(
        format!("vegetableos/egress/v1\0{workspace}\0{task}\0{host}\0{port}\0{expires_utc}")
            .as_bytes(),
    );
    // Preserve the preimage without changing the closed ledger schema. Host
    // chunks fit the existing 128-byte safe detail grammar. The approval stores
    // task/expiry, actor stores workspace, and request labels bind ordered chunks.
    let mut records = Vec::new();
    for (index, chunk) in host.as_bytes().chunks(128).enumerate() {
        records.push(Payload::Decision {
            task: task.into(),
            outcome: DecisionOutcome::Deny,
            rule: RuleCode::ApprovalRequired,
            detail: Some(
                std::str::from_utf8(chunk)
                    .map_err(|e| e.to_string())?
                    .into(),
            ),
            reservation: None,
            request: format!("egress-host-{index}-port-{port}"),
            operation_digest: Some(digest.clone()),
        });
    }
    records.push(Payload::Approval {
        task: task.into(),
        operation: OperationKind::Egress,
        expires_utc,
        operation_digest: digest,
        state: ApprovalState::Pending,
    });
    ledger.append_egress(node, workspace, &records)
}

pub(crate) fn validate_request(host: &str, port: u16, expires_utc: u64) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    if port != 443
        || expires_utc <= now
        || expires_utc > now.saturating_add(3600)
        || host.len() > 253
        || !host.contains('.')
        || host.parse::<std::net::IpAddr>().is_ok()
        || host.rsplit('.').next().is_some_and(|label| {
            label.bytes().all(|b| b.is_ascii_digit())
                || label
                    .strip_prefix("0x")
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err("invalid HTTPS destination or expiry (maximum one hour)".into());
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    #[allow(clippy::too_many_lines)] // One transaction/provenance/rate-limit scenario.
    fn requests_only_append_pending_approvals() {
        use std::os::unix::fs::MetadataExt;
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = tempfile::tempdir_in(base).unwrap();
        let meta = std::fs::metadata(dir.path()).unwrap();
        let mut ledger = Ledger::open_owned(
            &dir.path().join("private/ledger.sqlite"),
            (meta.uid(), meta.gid()),
        )
        .unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(
            request_egress(
                &mut ledger,
                "node",
                "workspace",
                "task",
                "example.com",
                443,
                now + 600
            )
            .is_ok()
        );
        for host in [
            "127.0.0.1",
            "example.com/path",
            "EXAMPLE.COM",
            "x..com",
            "1.2.3",
            "0x7f.1",
            "test.0xff",
        ] {
            assert!(
                request_egress(
                    &mut ledger,
                    "node",
                    "workspace",
                    "task",
                    host,
                    443,
                    now + 600
                )
                .is_err()
            );
        }
        assert!(
            request_egress(
                &mut ledger,
                "node",
                "workspace",
                "task",
                "example.com",
                80,
                now + 600
            )
            .is_err()
        );
        assert!(
            request_egress(
                &mut ledger,
                "node",
                "workspace",
                "task",
                "example.com",
                443,
                now
            )
            .is_err()
        );
        let records = ledger.records_for_day(now / 86400).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[1].trust, veg_common::ledger::Trust::Untrusted);
        assert_eq!(records[1].actor, "workspace");
        assert!(
            matches!(&records[0].data, Payload::Decision { detail: Some(host), .. } if host == "example.com")
        );
        let long_host = format!(
            "{}.{}.{}.com",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63)
        );
        request_egress(
            &mut ledger,
            "node",
            "second",
            "task",
            &long_host,
            443,
            now + 600,
        )
        .unwrap();
        let all = ledger.records_for_day(now / 86400).unwrap();
        let recovered: String = all
            .iter()
            .filter(|r| r.actor == "second")
            .filter_map(|r| match &r.data {
                Payload::Decision { detail, .. } => detail.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(recovered, long_host);
        let digest = veg_common::identity::digest_hex(
            format!(
                "vegetableos/egress/v1\0second\0task\0{long_host}\0443\0{}",
                now + 600
            )
            .as_bytes(),
        );
        assert!(all.iter().any(|r| matches!(&r.data, Payload::Approval { operation_digest, .. } if *operation_digest == digest)));
        assert!(
            request_egress(
                &mut ledger,
                "node",
                "../bad",
                "task",
                "example.com",
                443,
                now + 600
            )
            .is_err()
        );
        for _ in 0..7 {
            assert!(
                request_egress(
                    &mut ledger,
                    "node",
                    "workspace",
                    "task",
                    "example.com",
                    443,
                    now + 600
                )
                .is_ok()
            );
        }
        assert!(
            request_egress(
                &mut ledger,
                "node",
                "workspace",
                "other-task",
                "example.com",
                443,
                now + 600
            )
            .is_err()
        );
        assert!(
            matches!(records[1].data, Payload::Approval { operation: OperationKind::Egress, state: ApprovalState::Pending, expires_utc, .. } if expires_utc == now+600)
        );
    }
}
