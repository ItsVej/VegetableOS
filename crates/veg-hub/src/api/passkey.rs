//! Owner-session transport only. The root node verifies every replacement.
use super::{Result, Shared, error, node, nodes};
use axum::{Json, extract::State};
use serde_json::{Value, json};

#[allow(clippy::too_many_lines)] // Keep the closed owner transport grammar in one match.
pub(super) async fn action(State(s): State<Shared>, Json(v): Json<Value>) -> Result<Value> {
    let _owner_change = crate::adopt::OWNER_CHANGES.lock().await;
    let machines = nodes(State(s.clone())).await?.0;
    let inventory: Vec<&Value> = machines
        .as_array()
        .ok_or_else(|| error("invalid inventory"))?
        .iter()
        .filter(|m| matches!(m["state"].as_str(), Some("Ready" | "Offline")) || m["role"] == "hub")
        .collect();
    let hub = inventory
        .iter()
        .find(|m| m["role"] == "hub")
        .and_then(|m| m["node"].as_str())
        .ok_or_else(|| error("hub unavailable"))?;
    match v["action"].as_str() {
        Some("inventory") => Ok(Json(json!(inventory))),
        Some("start" | "candidate" | "resume") => {
            let verb = if v["action"] == "start" {
                "owner-start"
            } else if v["action"] == "resume" {
                "owner-recovery"
            } else {
                "owner-candidate"
            };
            node(
                s,
                hub.into(),
                if verb == "owner-recovery" {
                    vec![verb.into()]
                } else {
                    vec![verb.into(), v.to_string()]
                },
            )
            .await
        }
        Some("archives" | "cancel-prepare") => {
            node(
                s,
                hub.into(),
                vec![if v["action"] == "archives" {
                    "owner-archives".into()
                } else {
                    "owner-cancel-prepare".into()
                }],
            )
            .await
        }
        Some("restore" | "cancel") => {
            node(
                s,
                hub.into(),
                vec![
                    if v["action"] == "restore" {
                        "owner-resume".into()
                    } else {
                        "owner-cancel".into()
                    },
                    v.to_string(),
                ],
            )
            .await
        }
        Some("complete") => {
            let record = node(s.clone(), hub.into(), vec!["owner-recovery".into()])
                .await?
                .0;
            let mut selected: std::collections::BTreeSet<String> =
                serde_json::from_value(record["nodes"].clone()).map_err(error)?;
            selected.extend(
                inventory
                    .iter()
                    .filter_map(|m| m["node"].as_str().map(str::to_owned)),
            );
            if selected.is_empty() {
                return Err(error("no replacement to complete"));
            }
            for id in selected {
                let pin = node(s.clone(), id, vec!["owner-status".into()]).await?.0;
                if pin["credential"]["cred_id"] != record["candidate"]["credential"]["cred_id"]
                    || pin["credential"]["cred"] != record["candidate"]["credential"]["cred"]
                    || pin["rp"] != record["candidate"]["rp"]
                    || pin["origin"] != record["candidate"]["origin"]
                {
                    return Err(error("a machine has not confirmed replacement"));
                }
            }
            node(s, hub.into(), vec!["owner-complete".into()]).await
        }
        Some("prepare") => {
            let selected: Vec<String> =
                serde_json::from_value(v["nodes"].clone()).map_err(error)?;
            if selected.is_empty()
                || selected
                    .iter()
                    .any(|id| !inventory.iter().any(|m| m["node"] == *id))
            {
                return Err(error("unknown machine selection"));
            }
            node(s, hub.into(), vec!["owner-prepare".into(), v.to_string()]).await
        }
        Some("status" | "finish") => {
            let id = v["node"].as_str().ok_or_else(|| error("missing node"))?;
            if !inventory.iter().any(|m| m["node"] == id) {
                return Err(error("unknown machine"));
            }
            let args = if v["action"] == "status" {
                vec!["owner-status".into()]
            } else {
                vec!["owner-finish".into(), v.to_string()]
            };
            node(s, id.into(), args).await
        }
        _ => Err(error("unknown passkey action")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_owner_plane_can_transport_rotation() {
        use crate::authz::{Listener, Principal, Route, permitted};
        let route = super::super::classify("POST", "/owner/passkey");
        assert_eq!(route, Route::RelayAssertion);
        assert!(!permitted(Listener::Owner, &Principal::Anonymous, route));
        assert!(!permitted(
            Listener::Node,
            &Principal::Node("node-a".into()),
            route
        ));
        assert!(permitted(Listener::Owner, &Principal::Owner, route));
    }
}

#[cfg(test)]
mod handler_tests {
    use super::*;
    #[tokio::test]
    async fn actions_are_hub_local_and_unknown_targets_refuse() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let identity = dir.path().join("identity.json");
        let socket = dir.path().join("control.sock");
        std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let server = async {
            for verb in [
                "owner-start",
                "owner-candidate",
                "owner-prepare",
                "owner-recovery",
                "owner-status",
                "owner-finish",
            ] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).await.unwrap();
                let args: Vec<String> = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(args[0], verb);
                stream
                    .write_all(br#"{"result":{"transport":"root"}}"#)
                    .await
                    .unwrap();
            }
        };
        let client = super::super::LOCAL_PATHS.scope((identity, socket), async {
            let state: Shared = std::sync::Arc::default();
            let list = action(State(state.clone()), Json(json!({"action":"inventory"})))
                .await
                .unwrap()
                .0;
            assert_eq!(list[0]["node"], "hub");
            for value in [
                json!({"action":"start"}),
                json!({"action":"candidate","response":{}}),
                json!({"action":"prepare","nodes":["hub"],"candidate":{}}),
                json!({"action":"resume"}),
                json!({"action":"status","node":"hub"}),
                json!({"action":"finish","node":"hub"}),
            ] {
                assert_eq!(
                    action(State(state.clone()), Json(value)).await.unwrap().0["transport"],
                    "root"
                );
            }
            for value in [
                json!({"action":"prepare","nodes":["unknown"]}),
                json!({"action":"finish","node":"unknown"}),
                json!({"action":"status","node":"unknown"}),
                json!({"action":"unrecognised"}),
            ] {
                assert!(action(State(state.clone()), Json(value)).await.is_err());
            }
        });
        tokio::join!(server, client);
    }
}
