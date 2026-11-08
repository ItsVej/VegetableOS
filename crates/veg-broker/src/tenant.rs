//! Tenant requests are untrusted observations. Identities come only from tokens.
use crate::{Broker, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use veg_common::ledger::{Payload, Trust};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    tool: String,
    arguments: Value,
}
impl Broker {
    /// Resolve the enrolled identity once, before placing the broker behind a mutex.
    /// # Errors
    /// Refuses unavailable or invalid node identities.
    pub fn initialize_tenant_node(&mut self) -> Result<()> {
        self.initialize_tenant_node_with(node_identity)
    }
    fn initialize_tenant_node_with(
        &mut self,
        resolve: impl FnOnce() -> Result<String>,
    ) -> Result<()> {
        if self.tenant_node.is_none() {
            self.tenant_node = Some(resolve()?);
        }
        Ok(())
    }

    pub(crate) fn tenant_scope(&self, token: &str) -> Result<(String, String)> {
        let binding = self.tokens.get(&crate::hash(token)).ok_or("unauthorized")?;
        // Status may inspect a paused task, but a restored token must not reach
        // even that exception while the node is rotating credentials.
        if self
            .config
            .workspace_dir
            .join(&binding.workspace)
            .join("broker-refresh-required")
            .try_exists()
            .map_err(|_| "restore barrier unavailable")?
        {
            return Err("restore pending".into());
        }
        if binding.expires <= crate::now() {
            return Err("revoked".into());
        }
        Ok((binding.workspace.clone(), binding.task.clone()))
    }
    /// Dispatch a bounded tenant request after authenticating its task handle.
    /// # Errors
    /// Refuses revoked tokens, cross-workspace claims and unsupported operations.
    pub fn tenant(&mut self, token: &str, bytes: &[u8]) -> Result<Value> {
        self.tenant_with_network(
            token,
            bytes,
            std::path::Path::new("/etc/vegetableos/egress/workspaces/network"),
        )
    }
    fn tenant_with_network(
        &mut self,
        token: &str,
        bytes: &[u8],
        network: &std::path::Path,
    ) -> Result<Value> {
        let (workspace, task) = self.tenant_scope(token)?;
        let minute = crate::now() / 60;
        self.tenant_rates.retain(|_, (window, _)| *window == minute);
        let rate = self
            .tenant_rates
            .entry(workspace.clone())
            .or_insert((minute, 0));
        if rate.1 >= 30 {
            return Err("tenant rate limit".into());
        }
        rate.1 += 1;
        let node = self
            .tenant_node
            .as_ref()
            .ok_or("node identity not initialized")?;
        // Preserve even rejected input as bounded hex, never as trusted display text.
        let digest = veg_common::identity::digest_hex(bytes);
        self.ledger.append(
            node,
            &workspace,
            Trust::Untrusted,
            Payload::TenantRequest {
                task: task.clone(),
                request_digest: digest.clone(),
                body_hex: crate::hex(&bytes[..bytes.len().min(1024)]),
                truncated: bytes.len() > 1024,
            },
            None,
        )?;
        if bytes.len() > 8192 {
            return Err("tenant input too large".into());
        }
        // A retained prefix is evidence only, never a usable pending operation.
        if bytes.len() > 1024 {
            return Err("tenant request not retained in full".into());
        }
        let r: Request = serde_json::from_slice(bytes).map_err(|_| "invalid tenant request")?;
        let args = r
            .arguments
            .as_object()
            .ok_or("arguments must be an object")?;
        if args
            .get("workspace")
            .is_some_and(|v| v.as_str() != Some(&workspace))
            || args.get("task").is_some_and(|v| v.as_str() != Some(&task))
        {
            return Err("cross-workspace or cross-task request refused".into());
        }
        let allowed: &[&str] = match r.tool.as_str() {
            "metrics" => &["workspace"],
            "status" | "checkpoint" | "usage" | "list_workspace_peers" => &[],
            "run_in_workspace" => &["target", "command", "cwd", "timeout_seconds"],
            "request_egress" => &["host", "expires_utc"],
            "request_publish" => &["repo", "branch", "expected_head", "new_head"],
            "ask_owner" => &["message"],
            _ => return Err("unknown tenant tool".into()),
        };
        if args.keys().any(|k| !allowed.contains(&k.as_str())) {
            return Err("unexpected argument".into());
        }
        let text = |key: &str| {
            r.arguments[key]
                .as_str()
                .ok_or_else(|| format!("missing {key}"))
        };
        if r.tool != "status" {
            self.authenticate(token)?;
        }
        match r.tool.as_str() {
            "status" => Ok(
                json!({"workspace":workspace,"task":task,"active":self.binding(token, &workspace, &task).is_ok(),"state":self.binding(token, &workspace, &task).err().unwrap_or_else(|| "active".into())}),
            ),
            "usage" => Ok(
                json!({"used":self.workspace_usage.get(&workspace).copied().unwrap_or(crate::Usage { dollars_micros:0, tokens:0, requests:0 })}),
            ),
            "list_workspace_peers" => {
                Ok(json!({"node_action":"workspace-peers","workspace":workspace}))
            }
            "run_in_workspace" => {
                let request: veg_common::workspace_access::Run =
                    serde_json::from_value(r.arguments).map_err(|_| "invalid workspace command")?;
                request.validate()?;
                Ok(
                    json!({"node_action":format!("workspace-run {}",serde_json::to_string(&request).map_err(|_| "invalid command")?),"workspace":workspace}),
                )
            }
            "metrics" => Ok(json!({"node_action":"metrics","workspace":workspace})),
            "checkpoint" => Ok(json!({"node_action":"checkpoint","workspace":workspace})),
            "ask_owner" => {
                if text("message")?.is_empty() {
                    return Err("empty message".into());
                }
                Ok(json!({"state":"pending","request_digest":digest,"trust":"untrusted"}))
            }
            "request_egress" => {
                crate::egress::validate_request(
                    text("host")?,
                    443,
                    r.arguments["expires_utc"]
                        .as_u64()
                        .ok_or("expiry required")?,
                )?;
                // Authenticated workspace identity selects root-owned, non-secret settings.
                // This is a status hint, never a grant or an approval mutation.
                if !workspace.is_empty()
                    && workspace
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && std::fs::read(network.join(format!("{workspace}.json")))
                        .ok()
                        .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
                        .is_some_and(|v| {
                            v.pointer("/policy/internet").and_then(Value::as_bool) == Some(true)
                        })
                {
                    return Ok(
                        json!({"state":"already_allowed","network":"public_internet","request_digest":digest,"trust":"untrusted","message":"The owner enabled public internet. No per-domain approval is needed. Private and appliance controls still apply."}),
                    );
                }
                Ok(json!({"state":"pending","request_digest":digest,"trust":"untrusted"}))
            }
            "request_publish" => {
                let repo = text("repo")?;
                let branch = text("branch")?;
                let expected = text("expected_head")?;
                let new = text("new_head")?;
                // Same canonical tuple as the publisher. Approval alone never publishes:
                // publisher still validates its host-owned repo, staging and exact binding.
                let op = veg_common::identity::digest_hex(
                    &serde_json::to_vec(&(&node, &task, &workspace, repo, branch, expected, new))
                        .map_err(|_| "binding")?,
                );
                let binding = Payload::PublishBinding {
                    task: task.clone(),
                    repo: repo.into(),
                    branch: branch.into(),
                    expected_head_sha: expected.into(),
                    new_head: Some(new.into()),
                    request: Some(digest.clone()),
                    payload_digest: op.clone(),
                };
                binding.validate(Trust::Untrusted)?;

                Ok(
                    json!({"state":"pending","operation_digest":op,"scope":"host_managed_publisher","blocks_direct_git":false,"message":"This proposal is only for the separate host-managed publisher. For owner-requested work with an authorized workspace GitHub account, run git push and gh pr create directly. This pending proposal does not block those commands."}),
                )
            }
            _ => Err("unknown tool".into()),
        }
    }
}
#[cfg_attr(test, allow(clippy::unnecessary_wraps))]
fn node_identity() -> Result<String> {
    #[cfg(test)]
    {
        Ok("test-node".into())
    }
    #[cfg(not(test))]
    {
        let value = node("identity", "")?;
        let id = value["node_id"]
            .as_str()
            .ok_or("node identity unavailable")?;
        if !veg_common::validation::valid_team(id) {
            return Err("invalid node identity".into());
        }
        Ok(id.into())
    }
}
pub(crate) fn node(action: &str, workspace: &str) -> Result<Value> {
    use std::io::{Read, Write};
    let request = match action {
        "identity" if workspace.is_empty() => "identity\n".into(),
        "workspace-peers" if veg_common::validation::valid_team(workspace) => {
            format!("workspace-peers ws-{workspace}\n")
        }
        action
            if action.starts_with("workspace-run ")
                && veg_common::validation::valid_team(workspace) =>
        {
            let body = action
                .strip_prefix("workspace-run ")
                .ok_or("invalid exec")?;
            let r: veg_common::workspace_access::Run =
                serde_json::from_str(body).map_err(|_| "invalid exec")?;
            r.validate()?;
            format!(
                "workspace-run ws-{workspace} {}\n",
                serde_json::to_string(&r).map_err(|_| "invalid exec")?
            )
        }
        "metrics" | "checkpoint" if veg_common::validation::valid_team(workspace) => {
            format!("{action} {workspace}\n")
        }
        _ => return Err("invalid node operation".into()),
    };
    let mut stream = std::os::unix::net::UnixStream::connect("/run/vegetableos/node-tenant.sock")
        .map_err(|_| "node unavailable")?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(920)))
        .map_err(|_| "node timeout")?;
    stream
        .set_write_timeout(Some(std::time::Duration::from_secs(5)))
        .map_err(|_| "node timeout")?;
    stream
        .write_all(request.as_bytes())
        .map_err(|_| "node write")?;
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|_| "node write")?;
    let mut bytes = Vec::new();
    stream
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| "node response")?;
    if bytes.len() > 65536 {
        return Err("invalid node response".into());
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid node response")?;
    if v.get("error").is_some() {
        return Err("node request refused".into());
    }
    Ok(v)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn egress_request_reports_existing_owner_permission_for_its_authenticated_workspace() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let meta = dir.path().metadata().unwrap();
        let mut broker =
            Broker::open_owned(crate::Config::test(dir.path()), (meta.uid(), meta.gid())).unwrap();
        broker.initialize_tenant_node().unwrap();
        let token = broker.issue("alpha", "task", 600).unwrap();
        let network = dir.path().join("network");
        std::fs::create_dir(&network).unwrap();
        let request = json!({"tool":"request_egress","arguments":{"host":"registry.npmjs.org","expires_utc":crate::now()+600}}).to_string();
        for policy in [
            r#"{"policy":{"internet":false}}"#,
            r#"{"policy":{"internet":"true"}}"#,
            r#"{"broken":true}"#,
        ] {
            std::fs::write(network.join("alpha.json"), policy).unwrap();
            assert_eq!(
                broker
                    .tenant_with_network(&token, request.as_bytes(), &network)
                    .unwrap()["state"],
                "pending"
            );
        }
        std::fs::write(
            network.join("alpha.json"),
            r#"{"policy":{"internet":true}}"#,
        )
        .unwrap();
        assert_eq!(
            broker
                .tenant_with_network(&token, request.as_bytes(), &network)
                .unwrap()["state"],
            "already_allowed"
        );
        let forged = json!({"tool":"request_egress","arguments":{"workspace":"beta","host":"registry.npmjs.org","expires_utc":crate::now()+600}}).to_string();
        assert!(
            broker
                .tenant_with_network(&token, forged.as_bytes(), &network)
                .is_err()
        );
    }
    #[test]
    #[allow(clippy::too_many_lines)] // One end-to-end tenant provenance and revocation scenario.
    fn bounds_rates_rollover_requests_and_status() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let mut b =
            Broker::open_owned(crate::Config::test(dir.path()), (m.uid(), m.gid())).unwrap();
        b.initialize_tenant_node().unwrap();
        let token = b.issue("alpha", "task", 600).unwrap();
        let call = |tool, args| {
            json!({"tool":tool,"arguments":args})
                .to_string()
                .into_bytes()
        };
        assert!(b.tenant(&token, &vec![b'x'; 8193]).is_err());
        assert!(
            b.tenant(&token, &vec![b'x'; 8192])
                .unwrap_err()
                .contains("not retained in full")
        );
        assert!(
            b.tenant(&token, &call("status", json!({"surprise":1})))
                .unwrap_err()
                .contains("unexpected")
        );
        assert_eq!(
            b.tenant(&token, &call("ask_owner", json!({"message":"hello"})))
                .unwrap()["trust"],
            "untrusted"
        );
        assert!(
            b.tenant(&token, &call("ask_owner", json!({"message":""})))
                .is_err()
        );
        assert!(
            b.tenant(
                &token,
                &call(
                    "request_egress",
                    json!({"host":"127.0.0.1","expires_utc":crate::now()+600})
                )
            )
            .is_err()
        );
        assert_eq!(
            b.tenant(
                &token,
                &call(
                    "request_egress",
                    json!({"host":"example.com","expires_utc":crate::now()+600})
                )
            )
            .unwrap()["state"],
            "pending"
        );
        b.paused.insert("task".into());
        assert_eq!(
            b.tenant(&token, &call("status", json!({}))).unwrap()["active"],
            false
        );
        assert!(b.tenant(&token, &call("checkpoint", json!({}))).is_err());
        b.paused.clear();
        b.tenant_rates
            .insert("alpha".into(), (crate::now() / 60, 30));
        assert!(
            b.tenant(&token, &call("status", json!({})))
                .unwrap_err()
                .contains("rate limit")
        );
        b.tenant_rates
            .insert("alpha".into(), (crate::now() / 60 - 1, 30));
        assert!(b.tenant(&token, &call("status", json!({}))).is_ok());
        let rows = b.ledger.records_for_day(crate::now() / 86400).unwrap();
        let requests: Vec<_> = rows
            .iter()
            .filter(|r| matches!(r.data, Payload::TenantRequest { .. }))
            .collect();
        assert_eq!(requests.len(), 10);
        assert!(requests.iter().all(|r| r.trust == Trust::Untrusted));
        assert!(matches!(
            requests[0].data,
            Payload::TenantRequest {
                truncated: true,
                ..
            }
        ));
        assert!(!rows.iter().any(|r| r.trust == Trust::Untrusted
            && matches!(
                r.data,
                Payload::Approval { .. }
                    | Payload::Decision {
                        outcome: veg_common::ledger::DecisionOutcome::Deny,
                        ..
                    }
            )));
        let shared = std::sync::Arc::new(std::sync::Mutex::new(b));
        let value =
            super::super::proxy::tenant_node(&shared, &token, "metrics", "alpha", |action, ws| {
                assert_eq!((action, ws), ("metrics", "alpha"));
                Ok(json!({"cpu_nanoseconds":1}))
            })
            .unwrap();
        assert_eq!(value["cpu_nanoseconds"], 1);
        assert!(
            super::super::proxy::tenant_node(&shared, &token, "checkpoint", "alpha", |_, _| {
                shared.lock().unwrap().revoke(&token).unwrap();
                Ok(json!({}))
            })
            .is_err()
        );
        assert!(
            super::super::proxy::tenant_node(
                &shared,
                &token,
                "checkpoint",
                "alpha",
                |_, _| panic!("revoked token dispatched")
            )
            .is_err()
        );
    }
    #[test]
    fn identity_is_fetched_once_and_rate_limit_never_dispatches_node_io() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let mut b =
            Broker::open_owned(crate::Config::test(dir.path()), (m.uid(), m.gid())).unwrap();
        let calls = std::cell::Cell::new(0);
        for _ in 0..2 {
            b.initialize_tenant_node_with(|| {
                calls.set(calls.get() + 1);
                Ok("test-node".into())
            })
            .unwrap();
        }
        assert_eq!(calls.get(), 1);
        let token = b.issue("alpha", "task", 600).unwrap();
        let shared = std::sync::Arc::new(std::sync::Mutex::new(b));
        for tool in ["status", "metrics", "checkpoint"] {
            shared
                .lock()
                .unwrap()
                .tenant_rates
                .insert("alpha".into(), (crate::now() / 60, 30));
            let result = crate::proxy::tenant_request(
                &shared,
                &token,
                &json!({"tool":tool,"arguments":{}}).to_string().into_bytes(),
                |_, _| panic!("rate-limited request performed node I/O"),
            );
            assert!(result.unwrap_err().contains("rate limit"));
        }
        let mut b = shared.lock().unwrap();
        assert_eq!(calls.get(), 1);
        assert!(
            !b.ledger
                .records_for_day(crate::now() / 86400)
                .unwrap()
                .iter()
                .any(|r| matches!(r.data, Payload::TenantRequest { .. }))
        );
        b.tenant_rates.clear();
        drop(b);
        crate::proxy::tenant_request(
            &shared,
            &token,
            &json!({"tool":"metrics","arguments":{}})
                .to_string()
                .into_bytes(),
            |_, _| {
                assert!(shared.try_lock().is_ok(), "node I/O held the broker mutex");
                Ok(json!({"cpu_nanoseconds":1}))
            },
        )
        .unwrap();
        assert_eq!(calls.get(), 1);
    }
    #[test]
    fn retained_body_boundary_and_truncated_requests_are_unusable() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let mut b =
            Broker::open_owned(crate::Config::test(dir.path()), (m.uid(), m.gid())).unwrap();
        b.initialize_tenant_node().unwrap();
        let token = b.issue("alpha", "task", 600).unwrap();
        for size in [1024, 1025, 8192, 8193] {
            let mut body = json!({"tool":"ask_owner","arguments":{"message":"hello"}})
                .to_string()
                .into_bytes();
            body.resize(size, b' ');
            assert_eq!(b.tenant(&token, &body).is_ok(), size == 1024);
            let rows = b.ledger.records_for_day(crate::now() / 86400).unwrap();
            let row = rows
                .iter()
                .rev()
                .find(|r| matches!(r.data, Payload::TenantRequest { .. }))
                .unwrap();
            let Payload::TenantRequest {
                request_digest,
                body_hex,
                truncated,
                ..
            } = &row.data
            else {
                unreachable!()
            };
            assert_eq!(request_digest, &veg_common::identity::digest_hex(&body));
            assert_eq!(body_hex.len(), 2048);
            assert_eq!(*truncated, size > 1024);
        }
    }
    #[test]
    fn token_scope_and_publish_are_untrusted_and_pending() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let mut b =
            Broker::open_owned(crate::Config::test(dir.path()), (m.uid(), m.gid())).unwrap();
        b.initialize_tenant_node().unwrap();
        let token = b.issue("alpha", "task", 60).unwrap();
        let call = |tool, arguments| {
            json!({"tool":tool,"arguments":arguments})
                .to_string()
                .into_bytes()
        };
        assert!(b.tenant("invalid", &call("status", json!({}))).is_err());
        let command = json!({"target":"beta","command":"pwd"});
        let result = b
            .tenant(&token, &call("run_in_workspace", command.clone()))
            .unwrap();
        assert_eq!(result["workspace"], "alpha");
        assert!(
            result["node_action"]
                .as_str()
                .unwrap()
                .starts_with("workspace-run ")
        );
        for key in ["source", "workspace", "task"] {
            let mut spoof = command.clone();
            spoof[key] = json!("beta");
            assert!(b.tenant(&token, &call("run_in_workspace", spoof)).is_err());
        }
        assert!(
            b.tenant(&token, &call("list_workspace_peers", json!({})))
                .is_ok()
        );

        assert!(
            b.tenant(&token, &call("metrics", json!({"workspace":"beta"})))
                .is_err()
        );
        assert!(
            b.tenant(&token, &call("status", json!({"task":"other"})))
                .is_err()
        );
        assert_eq!(
            b.tenant(&token, &call("status", json!({}))).unwrap()["workspace"],
            "alpha"
        );
        for forbidden in [
            "workspace-network-set",
            "workspace_network",
            "allow_internet",
        ] {
            assert!(b.tenant(&token, &call(forbidden, json!({}))).is_err());
        }
        let result = b.tenant(&token, &call("request_publish", json!({"repo":"owner/repo","branch":"agent/task","expected_head":"0".repeat(40),"new_head":"a".repeat(40)}))).unwrap();
        assert_eq!(result["state"], "pending");
        assert_eq!(result["scope"], "host_managed_publisher");
        assert_eq!(result["blocks_direct_git"], false);
        assert!(
            result["message"]
                .as_str()
                .unwrap()
                .contains("git push and gh pr create directly")
        );
        let rows = b.ledger.records_for_day(crate::now() / 86400).unwrap();
        assert!(
            !rows
                .iter()
                .any(|r| matches!(r.data, Payload::Approval { .. }))
        );
        assert!(rows.iter().any(
            |r| matches!(r.data, Payload::TenantRequest { .. }) && r.trust == Trust::Untrusted
        ));
        b.revoke(&token).unwrap();
        assert!(b.tenant(&token, &call("usage", json!({}))).is_err());
    }
}
