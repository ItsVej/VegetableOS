//! Owner-session transport only. The root node verifies every replacement.
use super::{Result, Shared, error, node, nodes};
use axum::{Json, extract::State};
use serde_json::{Value, json};

#[allow(clippy::too_many_lines)] // Keep the closed owner transport grammar in one match.
pub(super) async fn action(State(s): State<Shared>, Json(v): Json<Value>) -> Result<Value> {
    let _owner_change = crate::adopt::OWNER_CHANGES.lock().await;
    let machines = nodes(State(s.clone())).await?.0;
    // One that wants to come back still belongs here unless it was removed. It has the old passkey.
    let adoption = s.lock().await.adoption.clone();
    let enrolled = match adoption {
        Some(hub) => hub.lock().map_err(error)?.enrolled().map_err(error)?,
        None => Vec::new(),
    };
    let inventory: Vec<&Value> = machines
        .as_array()
        .ok_or_else(|| error("invalid inventory"))?
        .iter()
        .filter(|m| {
            matches!(m["state"].as_str(), Some("Ready" | "Offline"))
                || m["role"] == "hub"
                || enrolled.iter().any(|member| m["node"] == *member)
        })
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
            if record.is_null() {
                return Err(error("no replacement in progress"));
            }
            let recorded: std::collections::BTreeSet<String> =
                serde_json::from_value(record["nodes"].clone()).map_err(error)?;
            if recorded.is_empty() {
                return Err(error("no replacement to complete"));
            }
            // Every machine that belongs here now. One that was removed meanwhile never answers.
            let mut selected: std::collections::BTreeSet<String> = inventory
                .iter()
                .filter_map(|m| m["node"].as_str().map(str::to_owned))
                .collect();
            if s.lock().await.adoption.is_none() {
                selected.extend(recorded); // The list is not available, so nothing proves a removal.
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
    #[tokio::test]
    async fn machine_removed_during_a_replacement_does_not_hold_it_up() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let identity = dir.path().join("identity.json");
        let socket = dir.path().join("control.sock");
        std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).await.unwrap();
                let args: Vec<String> = serde_json::from_slice(&bytes).unwrap();
                let answer = match args[0].as_str() {
                    "owner-recovery" => json!({"candidate":{"rp":"a"},"nodes":["gone","hub"]}),
                    "owner-status" => json!({"rp":"a"}),
                    _ => json!({"state":"complete"}),
                };
                let answer = json!({"result":answer}).to_string();
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        let complete = |state| {
            let paths = (identity.clone(), socket.clone());
            let request = Json(json!({"action":"complete"}));
            super::super::LOCAL_PATHS.scope(paths, action(State(state), request))
        };
        // Without its list of machines the hub cannot tell that one is gone.
        assert!(complete(Shared::default()).await.is_err());
        let state = Shared::default();
        state.lock().await.adoption =
            Some(crate::adopt::tests::hub(std::path::Path::new(":memory:")));
        assert_eq!(complete(state).await.unwrap().0["state"], "complete");
    }
    /// Canopy asks on arrival whether a replacement was left unfinished. With none saved the
    /// answer is null, and completing nothing still refuses.
    #[tokio::test]
    async fn nothing_in_progress_is_an_answer_and_cannot_be_completed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let identity = dir.path().join("identity.json");
        let socket = dir.path().join("control.sock");
        std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let server = async {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).await.unwrap();
                let args: Vec<String> = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(args, ["owner-recovery"]);
                stream.write_all(br#"{"result":null}"#).await.unwrap();
            }
        };
        let client = super::super::LOCAL_PATHS.scope((identity, socket), async {
            let state: Shared = std::sync::Arc::default();
            let resume = action(State(state.clone()), Json(json!({"action":"resume"}))).await;
            assert_eq!(resume.unwrap().0, Value::Null);
            let complete = action(State(state), Json(json!({"action":"complete"}))).await;
            assert_eq!(complete.unwrap_err().1, "no replacement in progress");
        });
        tokio::join!(server, client);
    }
}
