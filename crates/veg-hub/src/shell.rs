//! One bounded owner terminal per node, carried by that node's authenticated relay.
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use veg_common::{identity, validation};

const CHUNK: usize = 8192; // Hex-encoded bytes.
const OUTPUT_BUFFER: usize = 2 * 65536;
const INPUT_BUFFER: usize = 2 * 65536;
const BROWSER_IDLE: Duration = Duration::from_secs(20);
const START_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_LIFETIME: Duration = Duration::from_secs(3600);
type Error = (StatusCode, &'static str);

#[derive(Default)]
pub(crate) struct Shells(BTreeMap<String, Session>);

impl std::fmt::Debug for Shells {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shells")
            .field("count", &self.0.len())
            .finish()
    }
}

struct Session {
    id: String,
    owner: String,
    name: String,
    windows: bool,
    host_key: Option<String>,
    opened: Instant,
    seen: Instant,
    size: Option<(u16, u16)>,
    input: String,
    output: String,
    state: &'static str,
    message: Option<&'static str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrowserRequest {
    action: Action,
    windows: bool,
    session: Option<String>,
    host_key: Option<String>,
    input: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Open,
    Poll,
    Close,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NodeReport {
    session: Option<String>,
    state: Option<String>,
    output: Option<String>,
    reason: Option<String>,
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name.as_bytes()[0].is_ascii_lowercase()
        && name.as_bytes()[name.len() - 1].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn hex(value: &str) -> bool {
    value.len() <= CHUNK
        && value.len().is_multiple_of(2)
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn size(cols: Option<u16>, rows: Option<u16>) -> Result<Option<(u16, u16)>, Error> {
    match (cols, rows) {
        (None, None) => Ok(None),
        (Some(cols @ 1..=512), Some(rows @ 1..=256)) => Ok(Some((cols, rows))),
        _ => Err((StatusCode::BAD_REQUEST, "Invalid terminal size")),
    }
}

pub(crate) async fn owner(
    State(inbox): State<Arc<Mutex<crate::nodeapi::Inbox>>>,
    Path((node, name)): Path<(String, String)>,
    headers: HeaderMap,
    Json(request): Json<BrowserRequest>,
) -> Result<Json<Value>, Error> {
    // Custom headers require a preflight from another origin. The owner plane has no CORS grant.
    let authorized = headers
        .get("x-vegetableos-terminal")
        .is_some_and(|v| v == "1");
    let token = crate::owner::session_token(&headers)
        .filter(|_| authorized)
        .ok_or((StatusCode::FORBIDDEN, "Owner session required"))?;
    if !valid_name(&name) {
        return Err((StatusCode::BAD_REQUEST, "Invalid workspace name"));
    }
    let mut inbox = inbox.lock().await;
    if matches!(request.action, Action::Open)
        && inbox
            .relay
            .seen
            .get(&node)
            .is_none_or(|seen| crate::rollup::now().saturating_sub(*seen) >= 120)
    {
        return Err((StatusCode::SERVICE_UNAVAILABLE, "Machine is offline"));
    }
    inbox
        .shells
        .browser(
            &node,
            &name,
            &identity::digest_hex(token.as_bytes()),
            request,
        )
        .map(Json)
}

impl Shells {
    fn expire(&mut self) {
        self.0
            .retain(|_, s| s.seen.elapsed() < BROWSER_IDLE && s.opened.elapsed() < MAX_LIFETIME);
        for session in self.0.values_mut() {
            if session.state == "waiting" && session.opened.elapsed() >= START_TIMEOUT {
                session.state = "closed";
                session.message = Some(
                    "Machine did not open a terminal. Check its connection and software version.",
                );
            }
        }
    }

    fn browser(
        &mut self,
        node: &str,
        name: &str,
        owner: &str,
        request: BrowserRequest,
    ) -> Result<Value, Error> {
        self.expire();
        let size = size(request.cols, request.rows)?;
        if matches!(request.action, Action::Open) {
            if request.session.is_some() || request.input.is_some() {
                return Err((StatusCode::BAD_REQUEST, "Invalid terminal open request"));
            }
            if self.0.contains_key(node) || self.0.len() >= 16 {
                return Err((
                    StatusCode::CONFLICT,
                    "A terminal is already open on this machine",
                ));
            }
            let host_key = match (request.windows, request.host_key) {
                (true, Some(key)) if key.len() <= 512 => Some(
                    validation::public_key(&key)
                        .ok()
                        .filter(|key| key.starts_with("ssh-ed25519 "))
                        .ok_or((
                            StatusCode::BAD_REQUEST,
                            "Enter the Windows Ed25519 host public key",
                        ))?,
                ),
                (_, None) => None,
                _ => {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        "Enter the Windows Ed25519 host public key",
                    ));
                }
            };
            let id = identity::random_hex(24)
                .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "Terminal unavailable"))?
                .to_string();
            let now = Instant::now();
            self.0.insert(
                node.into(),
                Session {
                    id: id.clone(),
                    owner: owner.into(),
                    name: name.into(),
                    windows: request.windows,
                    host_key,
                    opened: now,
                    seen: now,
                    size,
                    input: String::new(),
                    output: String::new(),
                    state: "waiting",
                    message: None,
                },
            );
            return Ok(json!({"session":id,"state":"waiting"}));
        }

        let Some(s) = self.0.get_mut(node).filter(|s| {
            Some(s.id.as_str()) == request.session.as_deref()
                && s.owner == owner
                && s.name == name
                && s.windows == request.windows
        }) else {
            return Ok(json!({"state":"closed"}));
        };
        if request.host_key.is_some() || request.input.as_deref().is_some_and(|input| !hex(input)) {
            return Err((StatusCode::BAD_REQUEST, "Invalid terminal input"));
        }
        if s.state == "closed" || matches!(request.action, Action::Close) {
            let response = json!({"state":"closed","output":s.output,"message":s.message});
            self.0.remove(node);
            return Ok(response);
        }
        if let Some(input) = request.input.filter(|input| !input.is_empty()) {
            if s.state != "open" || s.input.len() + input.len() > INPUT_BUFFER {
                return Err((StatusCode::CONFLICT, "Terminal input buffer is busy"));
            }
            s.input.push_str(&input);
        }
        s.seen = Instant::now();
        if size.is_some() {
            s.size = size;
        }
        Ok(json!({"session":s.id,"state":s.state,"output":std::mem::take(&mut s.output)}))
    }

    pub(crate) fn node(&mut self, node: &str, report: NodeReport) -> Result<Value, Error> {
        self.expire();
        if report.output.as_deref().is_some_and(|output| !hex(output)) {
            return Err((StatusCode::BAD_REQUEST, "Invalid terminal output"));
        }
        let Some(s) = self.0.get_mut(node).filter(|s| s.state != "closed") else {
            return Ok(Value::Null);
        };
        if report.session.as_deref() == Some(&s.id) {
            let closing = match report.state.as_deref() {
                Some("open") => false,
                Some("closed") => true,
                _ => return Err((StatusCode::BAD_REQUEST, "Invalid terminal state")),
            };
            let output = report.output.unwrap_or_default();
            if s.output.len() + output.len() > OUTPUT_BUFFER {
                s.state = "closed";
                s.message = Some("Terminal output buffer exceeded");
                return Ok(Value::Null);
            }
            s.output.push_str(&output);
            if closing {
                s.state = "closed";
                s.message = match report.reason.as_deref() {
                    Some("frozen") => Some("Machine is frozen"),
                    Some("busy") => {
                        Some("Another workspace operation is running. Try again shortly.")
                    }
                    Some("windows_ssh_setup") => Some(
                        "Canopy has no saved host key for this workspace. Verify it once in Windows SSH recovery below.",
                    ),
                    Some("windows_ssh") => Some(
                        "Windows SSH is not ready. First sign-in sets it up within a few minutes; try again shortly.",
                    ),
                    Some("stopped") => Some("Start the workspace before opening its terminal."),
                    Some("unavailable") => Some("The workspace terminal became unavailable."),
                    _ => None,
                };
                return Ok(Value::Null);
            }
            s.state = "open";
        }
        let initial = s.state == "waiting";
        let (cols, rows) = s.size.unwrap_or((80, 24));
        let input = s
            .input
            .drain(..s.input.len().min(CHUNK))
            .collect::<String>();
        Ok(json!({
            "session": s.id, "name": s.name, "windows": s.windows,
            "start": initial,
            "host_key": initial.then_some(s.host_key.as_deref()).flatten(),
            "input": input,
            "cols":cols, "rows":rows,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(value: Value) -> BrowserRequest {
        serde_json::from_value(value).unwrap()
    }
    fn report(value: Value) -> NodeReport {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn opens_windows_terminal_using_a_saved_host_key() {
        let mut shells = Shells::default();
        let open = shells
            .browser(
                "node",
                "demo",
                "owner",
                request(json!({"action":"open","windows":true})),
            )
            .unwrap();
        let command = shells.node("node", report(json!({}))).unwrap();
        assert_eq!(command["session"], open["session"]);
        assert_eq!(command["windows"], true);
        assert!(command["host_key"].is_null());
    }

    #[test]
    fn connects_only_the_matching_node_workspace_and_owner_session() {
        let mut shells = Shells::default();
        let open = shells
            .browser(
                "spoke",
                "demo",
                "owner",
                request(json!({"action":"open","windows":false})),
            )
            .unwrap();
        let session = &open["session"];
        assert!(shells.node("other", report(json!({}))).unwrap().is_null());
        assert_eq!(
            shells.node("spoke", report(json!({}))).unwrap()["name"],
            "demo"
        );
        assert_eq!(
            shells
                .browser(
                    "spoke",
                    "demo",
                    "other",
                    request(json!({"action":"close","windows":false,"session":session}))
                )
                .unwrap()["state"],
            "closed"
        );
        assert_eq!(
            shells
                .browser(
                    "spoke",
                    "elsewhere",
                    "owner",
                    request(json!({"action":"poll","windows":false,"session":session}))
                )
                .unwrap()["state"],
            "closed"
        );
        shells
            .node(
                "spoke",
                report(json!({"state":"open","session":session,"output":"61"})),
            )
            .unwrap();
        assert_eq!(
            shells
                .browser(
                    "spoke",
                    "demo",
                    "owner",
                    request(
                        json!({"action":"poll","windows":false,"session":session,"input":"0d"})
                    )
                )
                .unwrap()["output"],
            "61"
        );
        assert_eq!(
            shells
                .node("spoke", report(json!({"state":"open","session":session})))
                .unwrap()["input"],
            "0d"
        );
        assert_eq!(
            shells
                .node("spoke", report(json!({"state":"open","session":session})))
                .unwrap()["input"],
            ""
        );
        shells
            .browser(
                "spoke",
                "demo",
                "owner",
                request(json!({"action":"close","windows":false,"session":session})),
            )
            .unwrap();
        assert!(shells.node("spoke", report(json!({}))).unwrap().is_null());
    }

    #[test]
    fn expired_owner_sessions_release_the_terminal_and_discard_output() {
        let mut shells = Shells::default();
        let request_open = || request(json!({"action":"open","windows":false}));
        let open = shells
            .browser("node", "demo", "owner", request_open())
            .unwrap();
        shells.0.get_mut("node").unwrap().seen -= BROWSER_IDLE;
        let stale = json!({"state":"open","session":open["session"],"output":"61"});
        assert!(
            shells
                .node("node", report(stale.clone()))
                .unwrap()
                .is_null()
        );
        let reopened = shells
            .browser("node", "demo", "owner", request_open())
            .unwrap();
        assert_ne!(reopened["session"], open["session"]);
        let current = shells.node("node", report(stale)).unwrap();
        assert_eq!(current["session"], reopened["session"]);
        let poll = request(json!({"action":"poll","windows":false,"session":reopened["session"]}));
        assert_eq!(
            shells.browser("node", "demo", "owner", poll).unwrap()["output"],
            ""
        );
    }
}
