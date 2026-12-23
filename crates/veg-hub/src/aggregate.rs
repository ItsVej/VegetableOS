//! Bounded, node-bound command transport. Replies are data, never authorization.
use crate::nodeapi::Inbox;
use axum::{Json, http::StatusCode};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{Mutex, oneshot};

#[derive(Debug, Default)]
pub struct Relay {
    pub seen: BTreeMap<String, i64>,
    pub sequence: u64,
    pub pending: BTreeMap<u64, (String, Vec<String>, oneshot::Sender<Value>)>,
}
impl Relay {
    /// Numbers continue above those of an earlier run. A member can still bring that run's last answer,
    /// and it must not pass for the answer to a new command.
    pub fn starting(now: i64) -> Self {
        Self {
            sequence: u64::try_from(now).unwrap_or(0) * 1000,
            ..Self::default()
        }
    }
}
pub async fn dispatch(
    inbox: Arc<Mutex<Inbox>>,
    node: String,
    args: Vec<String>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let (send, receive) = oneshot::channel();
    let id;
    let panic = args.first().is_some_and(|a| a == "panic");
    let approval_kind = if args.first().is_some_and(|a| a == "apply") {
        args.get(1)
            .and_then(|body| serde_json::from_str::<Value>(body).ok())
            .and_then(|v| v["operation"]["kind"].as_str().map(str::to_owned))
    } else {
        None
    };
    let workspace = args
        .first()
        .is_some_and(|a| matches!(a.as_str(), "prepare-workspace" | "workspace-create"));
    let connect = args.first().is_some_and(|a| a == "t3-connect-set");
    let system_refresh = args
        .first()
        .is_some_and(|a| matches!(a.as_str(), "update-packages" | "update-packages-all"));
    let os_update = args.first().is_some_and(|a| {
        matches!(
            a.as_str(),
            "update-check" | "update-consume" | "update-stage" | "update-apply" | "update-undo"
        )
    });
    {
        let mut i = inbox.lock().await;
        let known = i
            .adoption
            .as_ref()
            .and_then(|h| h.lock().ok().and_then(|h| h.enrolled().ok()))
            .is_some_and(|nodes| nodes.contains(&node));
        let seen = match i.relay.seen.get(&node) {
            Some(seen) if known || i.adoption.is_none() => *seen,
            None if known => {
                return Err((StatusCode::SERVICE_UNAVAILABLE, "node is offline".into()));
            }
            _ => return Err((StatusCode::NOT_FOUND, "unknown node".into())),
        };
        if crate::rollup::now().saturating_sub(seen) >= 120 {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "node is offline".into()));
        }
        i.relay.pending.retain(|_, (_, _, s)| !s.is_closed());
        if i.relay.pending.len() >= 128 {
            return Err((
                StatusCode::TOO_MANY_REQUESTS,
                "node command queue full".into(),
            ));
        }
        i.relay.sequence += 1;
        id = i.relay.sequence;
        i.relay.pending.insert(id, (node, args, send));
    }
    let result = tokio::time::timeout(
        if panic {
            Duration::from_secs(8)
        } else {
            Duration::from_mins(15)
        },
        receive,
    )
    .await;
    inbox.lock().await.relay.pending.remove(&id);
    match result {
        Ok(Ok(v)) if v.get("error").is_none() => Ok(Json(v)),
        Ok(Ok(v)) if v["error"] == "outcome unknown; do not automatically retry" => Err((
            StatusCode::GATEWAY_TIMEOUT,
            "outcome unknown; do not automatically retry".into(),
        )),
        Ok(Ok(v)) => Err((
            StatusCode::CONFLICT,
            if workspace {
                let message = v["error"].as_str().unwrap_or("");
                let safe = veg_common::validation::workspace_prepare_message(message);
                if safe.starts_with("This machine could not prepare") {
                    veg_common::validation::approval_message("workspace-create", message)
                } else {
                    safe.into()
                }
            } else if connect {
                veg_common::validation::approval_message(
                    "t3-connect",
                    v["error"].as_str().unwrap_or(""),
                )
            } else if let Some(kind) = approval_kind {
                veg_common::validation::approval_message(&kind, v["error"].as_str().unwrap_or(""))
            } else if system_refresh {
                refresh_message(v["error"].as_str().unwrap_or("")).into()
            } else if os_update {
                update_reason(v["error"].as_str().unwrap_or("")).into()
            } else {
                "node refused operation".into()
            },
        )),
        _ => Err((
            StatusCode::GATEWAY_TIMEOUT,
            "outcome unknown; do not automatically retry".into(),
        )),
    }
}
// Fixed node diagnostics survive the relay; arbitrary stderr and URLs do not.
fn refresh_message(message: &str) -> &str {
    match message {
        "signed release has no workspace template"
        | "release template is unsupported by this node; update the OS first"
        | "signed workspace template must be imported locally first"
        | "signed template identity mismatch"
        | "workspace has active task bindings; stop tasks or force template refresh"
        | "checkpoint unavailable"
        | "no release key pinned yet"
        | "release download failed"
        | "workspace is frozen; thaw it first" => message,
        _ => {
            "Workspace system replacement failed. Inspect the machine's update status before retrying."
        }
    }
}
/// Fixed OS-update refusals the owner can act on. Anything else, such as
/// command stderr, collapses to one generic line.
pub(crate) fn update_reason(message: &str) -> &str {
    match message {
        "no release key pinned yet"
        | "release download failed"
        | "release input too large"
        | "already installed"
        | "older than the installed release"
        | "same version as the installed release"
        | "cannot parse release version"
        | "cannot read this machine's image time"
        | "not newer than this machine's image"
        | "previous update health is still pending"
        | "approved release does not match verified manifest"
        | "node panic active; passkey thaw required"
        | "node panic containment active; passkey thaw required"
        | "workspace operation already running: locked"
        | "no approved staged update"
        | "release changed after approval"
        | "update worker state refused"
        | "workspace is frozen; thaw it first"
        | "workspace is neither stopped nor running; inspect it"
        | "Windows workspace must exit its current operation before updating the machine"
        | "The download was interrupted. Try again."
        | "This machine stopped answering during the download."
        | "The download took longer than five hours." => message,
        "cannot discard staged composefs deployment with bootc 1.17.1; pending health retained; operator inspection required" => {
            "The new version stays downloaded. Approve the update again to finish it."
        }
        _ => "Update stopped on this machine; check it before retrying.",
    }
}
#[test]
fn update_reasons_keep_fixed_messages_only() {
    assert_eq!(
        update_reason("workspace is frozen; thaw it first"),
        "workspace is frozen; thaw it first"
    );
    assert_eq!(
        update_reason("update command failed: /usr/bin/systemctl https://x"),
        "Update stopped on this machine; check it before retrying."
    );
}
pub fn exchange(i: &mut Inbox, node: &str, reply: &Value) -> Value {
    if let Some(id) = reply["id"].as_u64()
        && i.relay.pending.get(&id).is_some_and(|(n, _, _)| n == node)
        && let Some((_, _, send)) = i.relay.pending.remove(&id)
    {
        let _ = send.send(reply["result"].clone());
    }
    // Remove before delivery: a lost response is never automatically replayed.
    // The sender remains until reply/timeout so a duplicate poll cannot re-execute.
    let idle = !i
        .relay
        .pending
        .values()
        .any(|(n, a, s)| n == node && !a.is_empty() && !s.is_closed());
    let instructions = crate::instructions::exchange(i, node, reply, idle);
    let command = i
        .relay
        .pending
        .iter_mut()
        .filter(|(_, (n, a, s))| n == node && !a.is_empty() && !s.is_closed())
        .min_by_key(|(id, (_, a, _))| (a.first().is_none_or(|a| a != "panic"), **id));
    command.map_or(
        instructions,
        |(id, (_, args, _))| json!({"id":id,"args":std::mem::take(args)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        authz::{Listener, Principal},
        nodeapi,
    };
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;
    async fn post(app: axum::Router, path: &str, body: Value) -> axum::response::Response {
        app.oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
    }
    #[tokio::test]
    #[allow(clippy::too_many_lines)] // Keep the complete cross-node security scenario together.
    async fn multinode_routes_commands_and_refuses_stolen_cross_node_access() {
        let inbox = Arc::new(Mutex::new(Inbox {
            monitoring: Some(Arc::new(std::sync::Mutex::new(
                crate::rollup::Store::open(std::path::Path::new(":memory:")).unwrap(),
            ))),
            ..Default::default()
        }));
        let nodes = ["veg-hub-01", "veg-node-02"];
        let mut tasks = Vec::new();
        for n in nodes {
            let app = nodeapi::router(Listener::Node, Principal::Node(n.into()), inbox.clone());
            assert_eq!(
                post(
                    app.clone(),
                    &format!("/nodes/{n}/telemetry"),
                    json!({"tasks":[{"id":n}],"completions":[]})
                )
                .await
                .status(),
                StatusCode::NO_CONTENT
            );
            assert_eq!(
                post(
                    app.clone(),
                    &format!("/nodes/{n}/metrics"),
                    json!({"host":{"cpu_percent":10},"workspaces":{}})
                )
                .await
                .status(),
                StatusCode::NO_CONTENT
            );
            let day = crate::rollup::now() / 86400 - 1;
            assert_eq!(
                post(
                    app.clone(),
                    &format!("/nodes/{n}/ledger"),
                    json!({"day":day,"jsonl":"{\"event\":\"test\"}\n"})
                )
                .await
                .status(),
                StatusCode::NO_CONTENT
            );
            let i = inbox.clone();
            tasks.push(tokio::spawn(async move {
                dispatch(i, n.into(), vec!["templates".into()])
                    .await
                    .unwrap()
                    .0
            }));
        }
        tokio::task::yield_now().await;
        let stolen = nodeapi::router(
            Listener::Node,
            Principal::Node(nodes[1].into()),
            inbox.clone(),
        );
        for path in [
            "/owner/status",
            "/owner/nodes",
            "/owner/approvals",
            "/owner/nodes/veg-hub-01/templates",
            "/nodes/veg-hub-01/control",
            "/nodes/veg-hub-01/telemetry",
            "/nodes/veg-hub-01/ledger",
        ] {
            let response = post(stolen.clone(), path, json!({})).await;
            assert!(!response.status().is_success(), "{path}");
        }
        let mut stolen_poll = None;
        for n in nodes {
            let app = nodeapi::router(Listener::Node, Principal::Node(n.into()), inbox.clone());
            let response = if let Some(response) = stolen_poll.take() {
                response
            } else {
                post(app.clone(), &format!("/nodes/{n}/control"), Value::Null).await
            };
            let cmd: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 16384).await.unwrap())
                    .unwrap();
            assert_eq!(cmd["args"], json!(["templates"]));
            // A stolen peer cannot acknowledge the other node's outstanding command.
            if n == nodes[0] {
                stolen_poll = Some(
                    post(
                        stolen.clone(),
                        "/nodes/veg-node-02/control",
                        json!({"id":cmd["id"],"result":{"stolen":true}}),
                    )
                    .await,
                );
            }
            assert_eq!(
                post(
                    app,
                    &format!("/nodes/{n}/control"),
                    json!({"id":cmd["id"],"result":{"node":n}})
                )
                .await
                .status(),
                StatusCode::OK
            );
        }
        for (task, n) in tasks.into_iter().zip(nodes) {
            assert_eq!(task.await.unwrap()["node"], n);
        }
        assert_eq!(inbox.lock().await.telemetry.len(), 2);
        let exports = crate::rollup::run(&inbox, |s| s.ledgers()).await.unwrap();
        assert_eq!(exports.as_array().unwrap().len(), 2);
        assert_eq!(exports[0]["trust"], "untrusted");
        assert_eq!(
            dispatch(inbox.clone(), "unknown".into(), vec![])
                .await
                .unwrap_err()
                .0,
            StatusCode::NOT_FOUND
        );
        inbox
            .lock()
            .await
            .relay
            .seen
            .insert(nodes[1].into(), crate::rollup::now() - 120);
        assert_eq!(
            dispatch(inbox, nodes[1].into(), vec![])
                .await
                .unwrap_err()
                .0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}

#[cfg(test)]
#[tokio::test]
async fn multinode_commands_are_fifo_with_panic_priority_and_no_replay() {
    let mut inbox = Inbox::default();
    let mut receivers = Vec::new();
    for (id, arg) in [(1, "first"), (2, "second"), (3, "panic")] {
        let (tx, rx) = oneshot::channel();
        receivers.push(rx);
        inbox
            .relay
            .pending
            .insert(id, ("node".into(), vec![arg.into()], tx));
    }
    for expected in ["panic", "first", "second"] {
        assert_eq!(
            exchange(&mut inbox, "node", &Value::Null)["args"],
            json!([expected])
        );
    }
    assert!(exchange(&mut inbox, "node", &Value::Null).is_null());
    assert_eq!(receivers.len(), 3);
}

#[cfg(test)]
#[tokio::test]
async fn an_answer_to_an_earlier_hub_is_not_taken_for_a_new_one() {
    let before = Relay::starting(1_800_000_000).sequence + 1;
    let mut inbox = Inbox {
        relay: Relay::starting(1_800_000_001),
        ..Inbox::default()
    };
    let (tx, mut rx) = oneshot::channel();
    let id = inbox.relay.sequence + 1;
    let command = ("node".into(), vec!["workspace-start".into()], tx);
    inbox.relay.pending.insert(id, command);
    exchange(&mut inbox, "node", &json!({"id":before,"result":"old"}));
    assert!(rx.try_recv().is_err());
    exchange(&mut inbox, "node", &json!({"id":id,"result":"new"}));
    assert_eq!(rx.try_recv().unwrap(), "new");
}
