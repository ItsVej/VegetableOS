//! Owner-only connection to a running workspace's graphical console.
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use veg_common::{
    desktop::{Closed, Command, Input, MAX_FRAME, MAX_INPUT, Report, png_size},
    identity,
};

type Error = (StatusCode, &'static str);

#[derive(Default)]
pub(crate) struct Desktops(BTreeMap<String, Session>);

impl std::fmt::Debug for Desktops {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Desktops")
            .field("count", &self.0.len())
            .finish()
    }
}

struct Session {
    command: Command,
    owner: String,
    opened: Instant,
    seen: Instant,
    ready: bool,
    node_seen: Option<Instant>,
    frame_too_large: bool,
    closed: Option<Closed>,
    frame: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrowserRequest {
    action: Action,
    windows: bool,
    session: Option<String>,
    #[serde(default)]
    input: Vec<Input>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Open,
    Poll,
    Close,
}

pub(crate) async fn owner(
    State(inbox): State<crate::api::Shared>,
    Path((node, name)): Path<(String, String)>,
    headers: HeaderMap,
    Json(request): Json<BrowserRequest>,
) -> Result<Json<Value>, Error> {
    let token = crate::owner::session_token(&headers)
        .filter(|_| {
            headers
                .get("x-vegetableos-desktop")
                .is_some_and(|v| v == "1")
        })
        .ok_or((StatusCode::FORBIDDEN, "Owner session required"))?;
    if !crate::shell::valid_name(&name) {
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
        .desktops
        .browser(&node, name, identity::digest_hex(token.as_bytes()), request)
        .map(Json)
}

impl Desktops {
    fn expire(&mut self) {
        self.0.retain(|_, s| {
            s.seen.elapsed() < Duration::from_secs(20)
                && s.opened.elapsed() < Duration::from_hours(1)
        });
    }

    fn browser(
        &mut self,
        node: &str,
        name: String,
        owner: String,
        request: BrowserRequest,
    ) -> Result<Value, Error> {
        self.expire();
        if request.input.len() > MAX_INPUT || !request.input.iter().all(Input::valid) {
            return Err((StatusCode::BAD_REQUEST, "Invalid desktop input"));
        }
        if matches!(request.action, Action::Open) {
            if request.session.is_some() || !request.input.is_empty() {
                return Err((StatusCode::BAD_REQUEST, "Invalid desktop open request"));
            }
            if self.0.contains_key(node) || self.0.len() >= 16 {
                return Err((
                    StatusCode::CONFLICT,
                    "A desktop is already open on this machine",
                ));
            }
            let session = identity::random_hex(24)
                .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "Desktop unavailable"))?
                .to_string();
            let now = Instant::now();
            self.0.insert(
                node.into(),
                Session {
                    command: Command {
                        session: session.clone(),
                        name,
                        windows: request.windows,
                        input: Vec::new(),
                    },
                    owner,
                    opened: now,
                    seen: now,
                    ready: false,
                    node_seen: None,
                    frame_too_large: false,
                    closed: None,
                    frame: None,
                },
            );
            return Ok(json!({"session":session,"state":"waiting"}));
        }
        let Some(s) = self.0.get_mut(node).filter(|s| {
            s.owner == owner
                && s.command.name == name
                && s.command.windows == request.windows
                && Some(s.command.session.as_str()) == request.session.as_deref()
        }) else {
            return Ok(json!({"state":"closed"}));
        };
        let expired = if s.ready || s.frame_too_large {
            s.node_seen
                .is_none_or(|seen| seen.elapsed() >= Duration::from_secs(12))
        } else {
            s.opened.elapsed() >= Duration::from_secs(12)
        };
        if expired || s.closed.is_some() || matches!(request.action, Action::Close) {
            let reason = s.closed.or(expired.then_some(Closed::Unavailable));
            self.0.remove(node);
            return Ok(json!({"state":"closed","reason":reason}));
        }
        let input_busy = !request.input.is_empty()
            && (!s.ready || s.command.input.len() + request.input.len() > MAX_INPUT);
        if !input_busy {
            s.command.input.extend(request.input);
        }
        s.seen = Instant::now();
        Ok(json!({
            "state": if s.ready { "open" } else { "waiting" },
            "frame": s.frame.take(),
            "input_busy": input_busy,
            "frame_too_large": s.frame_too_large,
        }))
    }

    pub(crate) fn node(&mut self, node: &str, report: Report) -> Value {
        self.expire();
        let Some(s) = self.0.get_mut(node).filter(|s| s.closed.is_none()) else {
            return Value::Null;
        };
        if report.session.as_deref() == Some(s.command.session.as_str()) {
            s.node_seen = Some(Instant::now());
            if let Some(reason) = report.closed {
                s.closed = Some(reason);
                s.frame = None;
                s.command.input.clear();
                return Value::Null;
            }
            if report.frame_too_large {
                s.ready = false;
                s.frame_too_large = true;
                s.frame = None;
                s.command.input.clear();
            }
            if let Some(frame) = report.frame.filter(|frame| {
                frame.len() <= MAX_FRAME
                    && STANDARD
                        .decode(frame)
                        .is_ok_and(|png| png_size(&png).is_some())
            }) {
                s.ready = true;
                s.frame_too_large = false;
                s.frame = Some(frame);
            }
        }
        let reply = json!(s.command);
        s.command.input.clear();
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_and_frame_stay_in_their_session() {
        let mut desktops = Desktops::default();
        let request = |value| serde_json::from_value(value).unwrap();
        let open = desktops
            .browser(
                "node",
                "demo".into(),
                "owner".into(),
                request(json!({"action":"open","windows":true})),
            )
            .unwrap();
        let id = open["session"].as_str().unwrap().to_owned();
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01";
        let frame = STANDARD.encode(png);
        assert!(
            desktops
                .node(
                    "other",
                    Report {
                        session: Some(id.clone()),
                        frame: Some(frame.clone()),
                        ..Default::default()
                    }
                )
                .is_null()
        );
        desktops.node(
            "node",
            Report {
                session: Some(id.clone()),
                frame: Some(frame.clone()),
                ..Default::default()
            },
        );
        let poll = || {
            request(json!({"action":"poll","windows":true,"session":id,"input":[{"keys":[30]}]}))
        };
        assert_eq!(
            desktops
                .browser("node", "demo".into(), "other".into(), poll())
                .unwrap()["state"],
            "closed"
        );
        let response = desktops
            .browser("node", "demo".into(), "owner".into(), poll())
            .unwrap();
        assert_eq!(response["frame"], frame);
        assert_eq!(
            desktops.node("node", Report::default())["input"],
            json!([{"keys":[30]}])
        );
        assert_eq!(desktops.node("node", Report::default())["input"], json!([]));

        let batch = request(json!({
            "action": "poll", "windows": true, "session": id,
            "input": vec![json!({"keys":[30]}); MAX_INPUT],
        }));
        assert_eq!(
            desktops
                .browser("node", "demo".into(), "owner".into(), batch)
                .unwrap()["input_busy"],
            false
        );
        let busy = desktops
            .browser("node", "demo".into(), "owner".into(), poll())
            .unwrap();
        assert_eq!(busy["state"], "open");
        assert_eq!(busy["input_busy"], true);
        let delivered = desktops.node("node", Report::default());
        assert_eq!(delivered["input"].as_array().unwrap().len(), MAX_INPUT);

        desktops.node(
            "node",
            Report {
                session: Some(id.clone()),
                frame_too_large: true,
                ..Default::default()
            },
        );
        let waiting = desktops
            .browser("node", "demo".into(), "owner".into(), poll())
            .unwrap();
        assert_eq!(waiting["state"], "waiting");
        assert_eq!(waiting["frame_too_large"], true);
        assert_eq!(desktops.node("node", Report::default())["input"], json!([]));

        desktops.node(
            "node",
            Report {
                session: Some(id.clone()),
                frame: Some(frame),
                ..Default::default()
            },
        );
        let restored = desktops
            .browser("node", "demo".into(), "owner".into(), poll())
            .unwrap();
        assert_eq!(restored["state"], "open");
        assert_eq!(restored["frame_too_large"], false);
    }
}
