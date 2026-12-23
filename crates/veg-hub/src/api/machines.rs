//! Changes to the hub's own list of machines. Each needs the owner's passkey.
use super::{Approval, Result, Shared, error, queue};
use crate::adopt::{self, OWNER_CHANGES};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use veg_common::{authz::Operation, identity};

pub(super) const REMOVE: &str = "remove-machine";
pub(super) const RETURN: &str = "return-machine";

async fn hub(s: &Shared) -> std::result::Result<adopt::Shared, (StatusCode, String)> {
    let adoption = s.lock().await.adoption.clone();
    adoption.ok_or_else(unknown)
}
fn unknown() -> (StatusCode, String) {
    let message = "That machine does not belong to this fleet.";
    (StatusCode::CONFLICT, message.into())
}
/// The hub decides which machines it accepts, so it issues and checks these itself. A machine
/// that is dead or sold could not.
fn operation(
    kind: &str,
    node: &str,
    parameters: BTreeMap<String, String>,
) -> std::result::Result<Operation, (StatusCode, String)> {
    let mut id = [0; 32];
    let random = identity::random_hex(32).map_err(error)?;
    id.copy_from_slice(&identity::unhex(&random).map_err(error)?);
    Ok(Operation {
        kind: kind.into(),
        node: node.into(),
        target: "fleet".into(),
        parameters,
        id,
        expires: u64::try_from(crate::rollup::now()).map_err(error)? + 300,
    })
}
pub(super) async fn prepare_remove(
    State(s): State<Shared>,
    Path(node): Path<String>,
) -> Result<Value> {
    if hub(&s)
        .await?
        .lock()
        .map_err(error)?
        .member(&node)
        .is_none()
    {
        return Err(unknown());
    }
    ask(&s, operation(REMOVE, &node, BTreeMap::new())?).await
}
/// For a machine that asks to come back: its certificate expired, or this hub does not know it.
pub(super) async fn prepare_return(
    State(s): State<Shared>,
    Path(node): Path<String>,
) -> Result<Value> {
    let parameters = {
        let hub = hub(&s).await?;
        let hub = hub.lock().map_err(error)?;
        let parameters = hub.returning_as(&node).ok_or_else(|| {
            let message = "This machine is not asking to come back. Turn it on and wait a minute.";
            (StatusCode::CONFLICT, message.to_owned())
        })?;
        if let Some(name) = hub.name_taken(&node).map_err(error)? {
            let message = format!("Another machine is already called {name}. Remove it first.");
            return Err((StatusCode::CONFLICT, message));
        }
        parameters
    };
    ask(&s, operation(RETURN, &node, parameters)?).await
}
async fn ask(s: &Shared, operation: Operation) -> Result<Value> {
    let pending = json!({"digest":identity::hex(&operation.digest()),"operation":operation});
    queue(s, operation.node, pending).await
}
/// The measurements of a removed machine would raise an alert that it is offline. The hub can stop
/// right after a removal, so this runs again when it starts and every minute.
pub(crate) async fn forget_removed(s: &Shared) {
    let Ok(hub) = hub(s).await else { return };
    let Ok(Ok(removed)) = hub.lock().map(|hub| hub.removed()) else {
        return;
    };
    let forget = move |store: &mut crate::rollup::Store| {
        removed.iter().try_for_each(|node| store.forget(node))
    };
    if let Err(error) = crate::rollup::run(s, forget).await {
        eprintln!("monitoring of removed machines: {error}");
    }
}
pub(super) async fn approve(s: Shared, approval: Approval) -> Result<Value> {
    let Approval {
        operation,
        assertion,
    } = approval;
    let _owner_change = OWNER_CHANGES.lock().await;
    let hub = hub(&s).await?;
    let owner = adopt::approving_owner(&hub).await.map_err(error)?;
    let now = u64::try_from(crate::rollup::now()).map_err(error)?;
    owner
        .check_machine_change(&operation, assertion, now)
        .map_err(|_| {
            let message = "The passkey approval was not accepted. Nothing changed.";
            (StatusCode::CONFLICT, message.to_owned())
        })?;
    // Both also record the approval as used.
    let node = &operation.node;
    if operation.kind == RETURN {
        adopt::let_back(&hub, &operation)
            .await
            .map_err(|message| (StatusCode::CONFLICT, message.to_owned()))?;
        eprintln!("the owner let {node} back into the fleet");
        return Ok(Json(json!({"status":"applied"})));
    }
    hub.lock()
        .map_err(error)?
        .remove(&operation)
        .map_err(error)?;
    eprintln!("the owner removed {node} from the fleet");
    s.lock().await.forget(node);
    forget_removed(&s).await;
    Ok(Json(json!({"status":"applied"})))
}
