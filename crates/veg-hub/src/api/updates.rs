//! Owner-only update orchestration. The MCP router exposes none of these mutations.
use super::{Approval, Result, Shared, error, node, nodes};
use axum::{Json, extract::State};
use serde_json::{Value, json};
fn local() -> std::result::Result<String, (axum::http::StatusCode, String)> {
    let bytes = std::fs::read("/var/lib/vegetableos-hub-public/identity.json").map_err(error)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(error)?;
    value["node_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| error("hub identity unavailable"))
}
pub(super) async fn plan(State(s): State<Shared>) -> Result<Value> {
    let machines = nodes(State(s.clone())).await?.0;
    let mut rows = Vec::new();
    for machine in machines
        .as_array()
        .ok_or_else(|| error("invalid node inventory"))?
    {
        let id = machine["node"]
            .as_str()
            .ok_or_else(|| error("missing node"))?;
        match node(s.clone(), id.into(), vec!["update-check".into()]).await {
            Ok(mut v) => {
                v.0["rollout"] = s.lock().await.update_rollout.clone();
                rows.push(json!({"node":id,"name":machine["name"],"result":v.0}));
            }
            Err((_, message)) => {
                rows.push(json!({"node":id,"name":machine["name"],"error":message,"rollout":s.lock().await.update_rollout.clone()}));
            }
        }
    }
    Ok(Json(json!(rows)))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    nodes: Vec<String>,
}
fn same_release(a: &Value, b: &Value) -> bool {
    ["version", "manifest_digest", "image_digest"]
        .iter()
        .all(|key| {
            a[key]
                .as_str()
                .is_some_and(|s| !s.is_empty() && b[key].as_str() == Some(s))
        })
}
#[test]
fn release_identity_supports_nodes_without_created() {
    let old = json!({"version":"v1.0.0", "manifest_digest":"a", "image_digest":"b"});
    let mut new = old.clone();
    new["created"] = json!("2026-11-05T00:00:00Z");
    assert!(same_release(&old, &new));
    for key in ["version", "manifest_digest", "image_digest"] {
        let mut changed = new.clone();
        changed[key] = json!("different");
        assert!(!same_release(&old, &changed));
        changed[key] = Value::Null;
        assert!(!same_release(&old, &changed));
    }
    assert!(!same_release(&Value::Null, &Value::Null));
}
pub(super) async fn prepare(
    State(s): State<Shared>,
    Json(mut selection): Json<Selection>,
) -> Result<Value> {
    selection.nodes.sort();
    if selection.nodes.is_empty()
        || selection.nodes.len() > 64
        || selection.nodes.windows(2).any(|w| w[0] == w[1])
    {
        return Err(error("select distinct nodes"));
    }
    // Every chosen node must independently resolve the same authenticated manifest.
    let mut target = None;
    for id in &selection.nodes {
        let v = node(s.clone(), id.clone(), vec!["update-check".into()])
            .await?
            .0;
        if v["available"] != true
            || v["target"].is_null()
            || target
                .as_ref()
                .is_some_and(|t| !same_release(t, &v["target"]))
        {
            return Err(error("selected nodes do not agree on the signed release"));
        }
        target = Some(v["target"].clone());
    }
    let pending = node(
        s.clone(),
        local()?,
        vec!["update-prepare".into(), json!(selection.nodes).to_string()],
    )
    .await?;
    let mut inbox = s.lock().await;
    prune(&mut inbox);
    if inbox.requests.len() >= 128 {
        return Err(error("approval queue full"));
    }
    if inbox
        .requests
        .iter()
        .any(|(_, v)| is_batch(&v["operation"]))
    {
        return Err(error("an update approval is already pending"));
    }
    inbox.requests.push(("batch".into(), pending.0.clone()));
    Ok(pending)
}
pub(super) async fn approve(s: Shared, a: Approval) -> Result<Value> {
    static ROLLOUT: std::sync::LazyLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::LazyLock::new(|| std::sync::Arc::new(tokio::sync::Mutex::new(())));
    let guard = ROLLOUT
        .clone()
        .try_lock_owned()
        .map_err(|_| error("rollout already running"))?;
    let hub = local()?;
    approve_batch(s, a, hub, guard).await
}
async fn approve_batch(
    s: Shared,
    a: Approval,
    hub: String,
    guard: tokio::sync::OwnedMutexGuard<()>,
) -> Result<Value> {
    // A spent or failed assertion must not pin the inbox forever.
    s.lock()
        .await
        .requests
        .retain(|(_, v)| v["operation"] != json!(a.operation));
    let selected: Vec<String> = serde_json::from_str(
        a.operation
            .parameters
            .get("nodes")
            .ok_or_else(|| error("missing selection"))?,
    )
    .map_err(error)?;
    let order = rolling_order(selected, &hub);
    let body = json!({"operation":a.operation,"assertion":a.assertion}).to_string();
    // Verification is parallel and never waits for an image pull. Expiry is checked
    // independently by every node before the staging phase can begin.
    let mut consumers = tokio::task::JoinSet::new();
    for id in &order {
        let (shared, id, body) = (s.clone(), id.clone(), body.clone());
        consumers.spawn(async move {
            let result = node(shared, id.clone(), vec!["update-consume".into(), body]).await;
            (id, result)
        });
    }
    let mut refused = Vec::new();
    let mut consumed = Vec::new();
    while let Some(result) = consumers.join_next().await {
        match result {
            Ok((id, Err((_, e)))) => refused.push(format!("{id}: {e}")),
            Err(e) => refused.push(e.to_string()),
            Ok((id, Ok(_))) => consumed.push(id),
        }
    }
    if !refused.is_empty() {
        s.lock().await.update_rollout =
            json!({"state":"consume_refused","error":refused.join("; ")});
        consumed.sort_by_key(|id| order.iter().position(|n| n == id));
        let failures = undo_nodes(&s, &consumed).await;
        return Err(error(format!(
            "update-consume failed: {}; {}",
            refused.join("; "),
            failures.join("; ")
        )));
    }
    s.lock().await.update_rollout = json!({"state":"staging"});
    tokio::spawn(async move {
        let _guard = guard;
        let result = rollout(&s, &order, &hub).await;
        s.lock().await.update_rollout = match result {
            Ok(()) => json!({"state":"applied"}),
            Err(e) => {
                eprintln!("UPDATE ROLLOUT STOPPED: {e}");
                json!({"state":"failed","error":e})
            }
        };
    });
    Ok(Json(json!({"state":"staging","approval":"consumed"})))
}
async fn undo_nodes(s: &Shared, nodes: &[String]) -> Vec<String> {
    let mut failures = Vec::new();
    for id in nodes.iter().rev() {
        if let Err((_, e)) = node(s.clone(), id.clone(), vec!["update-undo".into()]).await {
            eprintln!("UPDATE UNDO FAILED on {id}: {e}; health tracking retained");
            failures.push(format!("UNDO FAILED on {id}: {e}"));
            s.lock().await.update_rollout["undo_failures"] = json!(failures);
        }
    }
    failures
}
async fn rollout(s: &Shared, order: &[String], hub: &str) -> std::result::Result<(), String> {
    for (index, id) in order.iter().enumerate() {
        s.lock().await.update_rollout = json!({"state":"staging","node":id});
        if let Err((_, message)) = node(s.clone(), id.clone(), vec!["update-stage".into()]).await {
            // Include the failing node: a transport failure can hide successful staging.
            s.lock().await.update_rollout = json!({"state":"undoing","error":format!("update-stage failed on {id}: {message}")});
            let failures = undo_nodes(s, &order[..=index]).await;
            return Err(format!(
                "update-stage failed on {id}: {message}; {}",
                failures.join("; ")
            ));
        }
    }
    for (index, id) in order.iter().enumerate() {
        s.lock().await.update_rollout = json!({"state":"applying","node":id});
        let result = match node(s.clone(), id.clone(), vec!["update-apply".into()]).await {
            Err((_, e)) => Err(format!("update-apply failed on {id}: {e}")),
            Ok(_) if id == hub => return Ok(()), // Hub is last; local health records its outcome.
            Ok(_) => wait_healthy(s, id).await,
        };
        if let Err(message) = result {
            // Never undo the node whose apply was attempted: its reboot may be in flight.
            s.lock().await.update_rollout = json!({"state":"undoing","error":message});
            let failures = undo_nodes(s, &order[index + 1..]).await;
            return Err(format!("{message}; {}", failures.join("; ")));
        }
    }
    Ok(())
}
async fn wait_healthy(s: &Shared, id: &str) -> std::result::Result<(), String> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        // A reboot can lose a status response after delivery. Give each read
        // its own deadline so it cannot consume the entire rollout window.
        let attempt =
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(15));
        if let Ok(Ok(v)) = tokio::time::timeout_at(
            attempt,
            node(s.clone(), id.into(), vec!["update-status".into()]),
        )
        .await
        {
            match continue_rollout(&v.0) {
                Ok(true) => return Ok(()),
                Err(e) => return Err(format!("{id}: {e}: {}", v.0["state"])),
                Ok(false) => {}
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!("health wait timed out on {id}"));
        }
    }
}
pub(super) fn is_batch(op: &Value) -> bool {
    op["kind"] == "os-update" && op["node"] == "batch" && op["target"] == "fleet"
}
pub(super) fn prune(inbox: &mut crate::nodeapi::Inbox) {
    let now = crate::rollup::now();
    inbox.requests.retain(|(_, v)| {
        v["operation"]["kind"] != "os-update"
            || v["operation"]["expires"].as_i64().is_some_and(|e| e > now)
    });
}
fn continue_rollout(status: &Value) -> std::result::Result<bool, String> {
    match status["state"].as_str() {
        Some("healthy") => Ok(true),
        Some("failed" | "rolled_back" | "rollback_requested") => Err("rollout stopped".into()),
        _ => Ok(false),
    }
}
fn rolling_order(mut nodes: Vec<String>, hub: &str) -> Vec<String> {
    nodes.sort_by_key(|n| (n == hub, n.clone()));
    nodes
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackageSelection {
    node: String,
    #[serde(default)]
    workspace: Option<String>,
    #[serde(default)]
    force: bool,
}
pub(super) async fn packages(
    State(s): State<Shared>,
    Json(v): Json<PackageSelection>,
) -> Result<Value> {
    let args = match v.workspace {
        Some(workspace) => vec!["update-packages".into(), workspace, v.force.to_string()],
        None => vec!["update-packages-all".into(), v.force.to_string()],
    };
    node(s, v.node, args).await
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn lost_health_reply_during_reboot_does_not_hold_the_rollout() {
        let inbox: Shared = std::sync::Arc::default();
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert("a".into(), crate::rollup::now());
        let state = inbox.clone();
        let task = tokio::spawn(async move { wait_healthy(&state, "a").await });
        let mut attempts = 0;
        for _ in 0..40 {
            tokio::time::advance(std::time::Duration::from_secs(1)).await;
            let mut state = inbox.lock().await;
            let cmd = crate::aggregate::exchange(&mut state, "a", &Value::Null);
            if cmd.is_null() {
                continue;
            }
            assert_eq!(cmd["args"], json!(["update-status"]));
            attempts += 1;
            if attempts == 2 {
                crate::aggregate::exchange(
                    &mut state,
                    "a",
                    &json!({
                        "id":cmd["id"], "result":{"state":"healthy"}
                    }),
                );
                break;
            }
            // The node reboots after receiving the first poll, before replying.
        }
        assert_eq!(attempts, 2);
        assert!(task.await.unwrap().is_ok());
    }

    async fn orchestration(
        failure: Option<(&str, &str)>,
        undo_fails: bool,
    ) -> (
        Vec<(String, String)>,
        std::result::Result<Value, String>,
        Value,
    ) {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        let op: veg_common::authz::Operation = serde_json::from_value(json!({
            "kind":"os-update", "node":"batch", "target":"fleet", "id":vec![0;32],
            "expires":crate::rollup::now()+900, "parameters":{"nodes":"[\"a\",\"b\",\"hub\"]"}
        }))
        .unwrap();
        {
            let mut i = inbox.lock().await;
            i.update_rollout = json!({"state":"applied","error":"previous rollout","undo_failures":["old failure"]});
            i.requests.push(("batch".into(), json!({"operation":op})));
            for id in ["a", "b", "hub"] {
                i.relay.seen.insert(id.into(), crate::rollup::now());
            }
        }
        let mutex = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let guard = mutex.clone().lock_owned().await;
        let shared = inbox.clone();
        let request = tokio::spawn(async move {
            approve_batch(
                shared,
                Approval {
                    operation: op,
                    assertion: Value::Null,
                },
                "hub".into(),
                guard,
            )
            .await
        });
        let mut calls = Vec::new();
        for _ in 0..10000 {
            for id in ["a", "b", "hub"] {
                let cmd = crate::aggregate::exchange(&mut *inbox.lock().await, id, &Value::Null);
                if cmd.is_null() {
                    continue;
                }
                let action = cmd["args"][0].as_str().unwrap();
                calls.push((id.to_owned(), action.to_owned()));
                if action == "update-stage" {
                    tokio::task::yield_now().await;
                    assert!(
                        request.is_finished(),
                        "HTTP approval must return before staging finishes"
                    );
                }
                let result = if action == "update-status" && failure.is_some_and(|(n, _)| n == id) {
                    json!({"state":failure.unwrap().1})
                } else if failure == Some((id, action)) || (undo_fails && action == "update-undo") {
                    json!({"error":"refused (approval expired or command failed)"})
                } else {
                    json!({"state":"healthy"})
                };
                crate::aggregate::exchange(
                    &mut *inbox.lock().await,
                    id,
                    &json!({"id":cmd["id"],"result":result}),
                );
            }
            tokio::task::yield_now().await;
            if request.is_finished() && mutex.try_lock().is_ok() {
                break;
            }
            tokio::time::advance(std::time::Duration::from_millis(100)).await;
        }
        assert!(mutex.try_lock().is_ok(), "rollout did not finish");
        assert!(inbox.lock().await.requests.is_empty());
        let result = request.await.unwrap().map(|v| v.0).map_err(|(_, e)| e);
        let progress = inbox.lock().await.update_rollout.clone();
        (calls, result, progress)
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_consume_then_stage_and_apply_failure_stops() {
        let (calls, result, progress) = orchestration(Some(("a", "update-apply")), false).await;
        assert_eq!(result.unwrap()["state"], "staging");
        assert!(
            progress["error"]
                .as_str()
                .unwrap()
                .contains("update-apply failed")
        );
        let mut calls = calls;
        calls[..3].sort();
        assert_eq!(
            calls,
            [
                ("a", "update-consume"),
                ("b", "update-consume"),
                ("hub", "update-consume"),
                ("a", "update-stage"),
                ("b", "update-stage"),
                ("hub", "update-stage"),
                ("a", "update-apply"),
                ("hub", "update-undo"),
                ("b", "update-undo")
            ]
            .map(|(n, a)| (n.into(), a.into()))
        );
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_expiry_mid_batch_and_node_refusal_never_stage() {
        for id in ["b", "hub"] {
            let (calls, result, progress) =
                orchestration(Some((id, "update-consume")), false).await;
            assert_eq!(progress["state"], "consume_refused");
            assert!(progress["error"].as_str().unwrap().contains(id));
            assert!(progress.get("undo_failures").is_none());
            assert!(result.is_err());
            assert!(
                calls
                    .iter()
                    .all(|(_, a)| a == "update-consume" || a == "update-undo")
            );
            assert_eq!(calls.iter().filter(|(_, a)| a == "update-undo").count(), 2);
            assert!(!calls.iter().any(|(n, a)| n == id && a == "update-undo"));
        }
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_consume_refusal_records_fresh_undo_failures() {
        let (_, result, progress) = orchestration(Some(("b", "update-consume")), true).await;
        assert!(result.is_err());
        assert_eq!(progress["state"], "consume_refused");
        let failures = progress["undo_failures"].as_array().unwrap();
        assert_eq!(failures.len(), 2);
        assert!(
            failures
                .iter()
                .all(|f| f.as_str().unwrap().starts_with("UNDO FAILED"))
        );
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_partial_stage_failure_undoes_and_records_undo_failure() {
        for undo_fails in [false, true] {
            let (calls, result, progress) =
                orchestration(Some(("b", "update-stage")), undo_fails).await;
            result.unwrap();
            let e = progress["error"].as_str().unwrap();
            assert_eq!(e.contains("UNDO FAILED"), undo_fails);
            assert_eq!(
                &calls[calls.len() - 2..],
                [
                    ("b".into(), "update-undo".into()),
                    ("a".into(), "update-undo".into())
                ]
            );
            assert!(
                !calls
                    .iter()
                    .any(|(n, a)| a == "update-apply" || (n == "hub" && a == "update-stage"))
            );
        }
    }
    #[tokio::test(start_paused = true)]
    async fn fleet_update_status_failure_and_timeout_undo_remaining_nodes() {
        for state in ["failed", "rolled_back", "rollback_requested", "restarting"] {
            for undo_fails in [false, true] {
                let (calls, result, progress) = orchestration(Some(("a", state)), undo_fails).await;
                result.unwrap();
                assert_eq!(progress["state"], "failed");
                let message = progress["error"].as_str().unwrap();
                assert_eq!(message.contains("timed out"), state == "restarting");
                assert_eq!(message.contains("UNDO FAILED"), undo_fails);
                assert_eq!(
                    &calls[calls.len() - 2..],
                    [
                        ("hub".into(), "update-undo".into()),
                        ("b".into(), "update-undo".into())
                    ]
                );
                assert!(!calls.iter().any(|(n, a)| n != "a" && a == "update-apply"));
            }
        }
    }
    #[tokio::test]
    async fn fleet_update_prepare_refuses_unavailable_node() {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert("a".into(), crate::rollup::now());
        let shared = inbox.clone();
        let request = tokio::spawn(async move {
            prepare(
                State(shared),
                Json(Selection {
                    nodes: vec!["a".into()],
                }),
            )
            .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let command = crate::aggregate::exchange(&mut *inbox.lock().await, "a", &Value::Null);
                if !command.is_null() {
                    assert_eq!(command["args"], json!(["update-check"]));
                    crate::aggregate::exchange(&mut *inbox.lock().await, "a",
                        &json!({"id":command["id"],"result":{"available":false,"target":{"version":"v1"}}}));
                    break;
                }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert!(request.await.unwrap().is_err());
        assert!(inbox.lock().await.requests.is_empty());
    }
    #[test]
    fn fleet_update_inbox_expiry_and_node_requests_are_not_batches() {
        let mut inbox = crate::nodeapi::Inbox::default();
        for (node, target, expires) in [
            ("batch", "fleet", 0),
            ("a", "fleet", i64::MAX),
            ("batch", "a", i64::MAX),
        ] {
            inbox.requests.push((node.into(), json!({"operation":{"kind":"os-update","node":node,"target":target,"expires":expires}})));
        }
        prune(&mut inbox);
        assert_eq!(inbox.requests.len(), 2);
        assert!(
            inbox
                .requests
                .iter()
                .all(|(_, v)| !is_batch(&v["operation"]))
        );
        assert!(is_batch(
            &json!({"kind":"os-update","node":"batch","target":"fleet"})
        ));
        assert!(!is_batch(
            &json!({"kind":"thaw","node":"batch","target":"fleet"})
        ));
    }
    #[tokio::test]
    async fn fleet_update_inprocess_plan_uses_verified_fake_release_and_node_bound_transport() {
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        inbox.lock().await.update_rollout =
            json!({"state":"failed","error":"UNDO FAILED on node-b"});
        for id in ["node-a", "node-b"] {
            inbox
                .lock()
                .await
                .relay
                .seen
                .insert(id.into(), crate::rollup::now());
        }
        let keys: Vec<veg_common::release::ReleaseKey> =
            serde_json::from_str(include_str!("../../../../fixtures/releases/keys.json")).unwrap();
        let target = veg_common::updates::Target::verified(
            &keys,
            include_bytes!("../../../../fixtures/releases/good.json"),
            include_str!("../../../../fixtures/releases/good.sig"),
        )
        .unwrap();
        let shared = inbox.clone();
        let request = tokio::spawn(async move { plan(State(shared)).await.unwrap().0 });
        for id in ["node-a", "node-b"] {
            let command = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    let command =
                        crate::aggregate::exchange(&mut *inbox.lock().await, id, &Value::Null);
                    if !command.is_null() {
                        break command;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert_eq!(command["args"], json!(["update-check"]));
            let response = json!({"id":command["id"],"result":{"available":true,"target":target,"progress":{"state":"available"}}});
            crate::aggregate::exchange(&mut *inbox.lock().await, id, &response);
        }
        let result = request.await.unwrap();
        assert_eq!(result.as_array().unwrap().len(), 2);
        assert_eq!(result[0]["result"]["target"]["image"], target.image);
        assert_eq!(
            result[0]["result"]["rollout"]["error"],
            "UNDO FAILED on node-b"
        );
    }
    #[test]
    fn fleet_update_rollback_stops_rollout() {
        assert!(continue_rollout(&json!({"state":"rolled_back"})).is_err());
        assert!(continue_rollout(&json!({"state":"failed"})).is_err());
        assert!(!continue_rollout(&json!({"state":"restarting"})).unwrap());
        assert!(continue_rollout(&json!({"state":"healthy"})).unwrap());
    }
    #[test]
    fn fleet_update_hub_is_last() {
        assert_eq!(
            rolling_order(vec!["hub".into(), "b".into(), "a".into()], "hub"),
            ["a", "b", "hub"]
        );
        assert!(matches!(
            super::super::classify("POST", "/owner/updates"),
            crate::authz::Route::PrepareOperation
        ));
    }
}
