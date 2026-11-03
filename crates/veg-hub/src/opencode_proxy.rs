//! Owner-only chat relay. Never forward caller headers, URLs, or provider configuration.
use axum::{
    Router,
    body::{Body, Bytes},
    extract::{Request, State},
    http::{Method, StatusCode},
    response::Response,
    routing::any,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    io::Read,
    os::unix::fs::MetadataExt,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

const PREFIX: &str = "/owner/assistant";
const LIMIT: usize = 32 * 1024;

pub fn allowed(method: &Method, path: &str) -> bool {
    match (method.as_str(), path) {
        ("GET" | "POST", "/session") | ("GET", "/event") => true,
        _ => {
            let parts: Vec<_> = path.split('/').collect();
            parts.len() == 4
                && parts[1] == "session"
                && parts[2].starts_with("ses_")
                && (5..=128).contains(&parts[2].len())
                && parts[2]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && matches!(
                    (method.as_str(), parts[3]),
                    ("GET", "message") | ("POST", "prompt_async" | "abort")
                )
        }
    }
}

// Only text prompts are accepted, not OpenCode's model/agent/tools/provider overrides.
fn valid_body(method: &Method, path: &str, bytes: &[u8]) -> bool {
    if method == Method::GET {
        return bytes.is_empty();
    }
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    let Some(object) = value.as_object() else {
        return false;
    };
    if !path.ends_with("/prompt_async") {
        return object.is_empty();
    }
    object.len() == 1
        && object
            .get("parts")
            .and_then(Value::as_array)
            .is_some_and(|parts| {
                !parts.is_empty()
                    && parts.len() <= 16
                    && parts.iter().all(|part| {
                        part.as_object().is_some_and(|p| {
                            p.len() == 2
                                && p.get("type").and_then(Value::as_str) == Some("text")
                                && p.get("text")
                                    .and_then(Value::as_str)
                                    .is_some_and(|s| !s.is_empty())
                        })
                    })
            })
}

struct OwnerSlots {
    all: Arc<tokio::sync::Semaphore>,
    events: Arc<tokio::sync::Semaphore>,
}
struct RelayState {
    address: String,
    secret_path: std::path::PathBuf,
    slots: Arc<tokio::sync::Semaphore>,
    owners: Mutex<Vec<(crate::owner::Identity, Weak<OwnerSlots>)>>,
    secret_owner: u32,
    upload_timeout: Duration,
    backpressure_timeout: Duration,
}
impl RelayState {
    fn new(address: String, secret_path: std::path::PathBuf) -> Self {
        Self {
            address,
            secret_path,
            slots: Arc::new(tokio::sync::Semaphore::new(8)),
            owners: Mutex::new(Vec::new()),
            secret_owner: rustix::process::geteuid().as_raw(),
            upload_timeout: Duration::from_secs(5),
            backpressure_timeout: Duration::from_secs(5),
        }
    }
    fn owner_slots(&self, identity: &crate::owner::Identity) -> Arc<OwnerSlots> {
        let mut owners = self
            .owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        owners.retain(|(_, slots)| slots.strong_count() > 0);
        if let Some(slots) = owners
            .iter()
            .find(|(owner, _)| owner == identity)
            .and_then(|(_, slots)| slots.upgrade())
        {
            return slots;
        }
        let slots = Arc::new(OwnerSlots {
            all: Arc::new(tokio::sync::Semaphore::new(4)),
            events: Arc::new(tokio::sync::Semaphore::new(2)),
        });
        owners.push((identity.clone(), Arc::downgrade(&slots)));
        slots
    }
}
fn credential_path(directory: Option<std::ffi::OsString>) -> std::path::PathBuf {
    // Missing systemd credentials fail closed; never fall back to the root source.
    std::path::PathBuf::from(directory.unwrap_or_else(|| "/run/credentials/absent".into()))
        .join("operator-chat-password")
}
#[test]
fn chat_uses_service_credential() {
    let path = credential_path(Some("/run/credentials/vegetableos-hub.service".into()));
    assert_eq!(
        path,
        std::path::Path::new("/run/credentials/vegetableos-hub.service/operator-chat-password")
    );
    let state = RelayState::new(String::new(), path);
    assert_eq!(state.secret_owner, rustix::process::geteuid().as_raw());
    assert_ne!(
        credential_path(None),
        std::path::Path::new("/etc/vegetableos/assistant/password")
    );
}
/// systemd 259 provides `LoadCredential` files as root-owned with an ACL for the service user
/// (`user::r--`, `user:veg-hub:r--`, `group::---`, `mask::r--`, `other::---`), which reads as
/// mode 0440 because the ACL mask sits in the group bits. Accept that, or a self-owned file;
/// refuse other access, any group or mask write bit, symlinks and non-files.
fn private_credential(meta: &std::fs::Metadata, uid: u32) -> bool {
    credential_shape(meta.is_file(), meta.uid(), meta.mode(), uid)
}
fn credential_shape(is_file: bool, owner: u32, mode: u32, uid: u32) -> bool {
    is_file && (owner == uid || owner == 0) && mode & 0o027 == 0
}
#[test]
fn credential_shape_accepts_systemd_root_acl_file_only() {
    // systemd 259 on the live hub: root-owned, ACL user:veg-hub:r--, mask r-- (reads as 0440).
    assert!(credential_shape(true, 0, 0o100_440, 971));
    assert!(credential_shape(true, 971, 0o100_600, 971));
    for (is_file, owner, mode) in [
        (true, 1000, 0o100_440),
        (true, 0, 0o100_460),
        (true, 0, 0o100_444),
        (true, 0, 0o100_442),
        (false, 0, 0o040_550),
    ] {
        assert!(
            !credential_shape(is_file, owner, mode, 971),
            "{owner} {mode:o}"
        );
    }
}
pub(crate) fn credential_ready() -> bool {
    password_ready(
        &credential_path(std::env::var_os("CREDENTIALS_DIRECTORY")),
        rustix::process::geteuid().as_raw(),
    )
}
fn password_ready(path: &std::path::Path, uid: u32) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !private_credential(&meta, uid) {
        return false;
    }
    std::fs::read_to_string(path)
        .is_ok_and(|p| (32..=256).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_graphic()))
}
#[test]
fn credential_status_rereads_the_hub_mount_and_refuses_placeholder_or_unsafe_file() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("credential");
    let uid = std::fs::metadata(d.path()).unwrap().uid();
    std::fs::write(&p, b"unset").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(!password_ready(&p, uid));
    std::fs::write(&p, "a".repeat(64)).unwrap();
    assert!(password_ready(&p, uid));
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!password_ready(&p, uid));
    // systemd's shape: ACL mask r-- in the group bits (0440) is accepted.
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o440)).unwrap();
    assert!(password_ready(&p, uid));
    for unsafe_mode in [0o460, 0o404, 0o442] {
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(unsafe_mode)).unwrap();
        assert!(!password_ready(&p, uid), "{unsafe_mode:o}");
    }
    // A symlink is refused even when its target is a valid credential.
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
    let link = d.path().join("link");
    std::os::unix::fs::symlink(&p, &link).unwrap();
    assert!(!password_ready(&link, uid));
}
pub fn router() -> Router {
    configured_router(RelayState::new(
        "http://127.0.0.1:4097".into(),
        credential_path(std::env::var_os("CREDENTIALS_DIRECTORY")),
    ))
}
fn configured_router(state: RelayState) -> Router {
    Router::new()
        .route(PREFIX, any(relay))
        .route("/owner/assistant/{*path}", any(relay))
        .with_state(Arc::new(state))
}
// Drop shuts down this request's socket, including blocked upstream reads.
struct Shutdown(Option<ureq::Agent>);
impl Drop for Shutdown {
    fn drop(&mut self) {
        if let Some(agent) = self.0.take() {
            agent.shutdown();
        }
    }
}
struct Chunks {
    receiver: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    _shutdown: Shutdown,
}
impl hyper::body::Body for Chunks {
    type Data = Bytes;
    type Error = std::io::Error;
    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Bytes>, Self::Error>>> {
        self.receiver
            .poll_recv(cx)
            .map(|v| v.map(|r| r.map(hyper::body::Frame::data)))
    }
}

fn upstream(
    state: &RelayState,
    agent: &ureq::Agent,
    method: &Method,
    path: &str,
    bytes: &[u8],
) -> std::io::Result<ureq::http::Response<ureq::Body>> {
    // Same host-only password as the loopback Incus channel. Never enters the guest.
    let secret_path = &state.secret_path;
    let meta = std::fs::symlink_metadata(secret_path)?;
    if !private_credential(&meta, state.secret_owner) {
        return Err(std::io::Error::other("unsafe chat password"));
    }
    let password = std::fs::read_to_string(secret_path)?;
    if password.trim().len() < 32 || password.len() > 256 {
        return Err(std::io::Error::other("invalid chat password"));
    }
    let url = format!("{}{path}", state.address);
    let auth = format!(
        "Basic {}",
        STANDARD.encode(format!("opencode:{}", password.trim()))
    );
    let response = if method == Method::GET {
        agent.get(&url).header("authorization", &auth).call()
    } else {
        agent
            .post(&url)
            .header("authorization", &auth)
            .header("content-type", "application/json")
            .send(bytes)
    }
    .map_err(std::io::Error::other)?;
    Ok(response)
}

async fn accepted_request(
    request: Request,
    upload_timeout: Duration,
) -> Result<(Method, String, Bytes, crate::owner::Identity), StatusCode> {
    let denied = StatusCode::FORBIDDEN;
    // Defence in depth; the mounted router also requires Access and a live passkey session.
    if request
        .extensions()
        .get::<crate::owner::Identity>()
        .is_none()
        || request.headers().contains_key("authorization")
        || request.uri().query().is_some()
    {
        return Err(denied);
    }
    let path = request
        .uri()
        .path()
        .strip_prefix(PREFIX)
        .ok_or(denied)?
        .to_owned();
    let method = request.method().clone();
    if !allowed(&method, &path) {
        return Err(denied);
    }
    let identity = request
        .extensions()
        .get::<crate::owner::Identity>()
        .ok_or(denied)?
        .clone();
    let bytes = tokio::time::timeout(
        upload_timeout,
        axum::body::to_bytes(request.into_body(), LIMIT),
    )
    .await
    .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
    .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
    if !valid_body(&method, &path, &bytes) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok((method, path, bytes, identity))
}

async fn relay(
    State(state): State<Arc<RelayState>>,
    request: Request,
) -> Result<Response, StatusCode> {
    let (method, path, bytes, identity) = accepted_request(request, state.upload_timeout).await?;
    let owner_slots = state.owner_slots(&identity);
    let event_permit = if path == "/event" {
        Some(
            owner_slots
                .events
                .clone()
                .try_acquire_owned()
                .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?,
        )
    } else {
        None
    };
    let owner_permit = owner_slots
        .all
        .clone()
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let permit = state
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let event = path == "/event";
    let (sender, receiver) = tokio::sync::mpsc::channel(4);
    let (ready, status) = tokio::sync::oneshot::channel();
    let agent = relay_agent();
    let shutdown = Shutdown(Some(agent.clone()));
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        // Keep the weak owner-budget entry alive until all this request's work ends.
        #[allow(clippy::no_effect_underscore_binding)]
        let _owner_slots = owner_slots;
        let _owner_permit = owner_permit;
        let _event_permit = event_permit;
        let result = upstream(&state, &agent, &method, &path, &bytes);
        let Ok(mut response) = result else {
            let _ = ready.send(Err(StatusCode::SERVICE_UNAVAILABLE));
            return;
        };
        if response.status() != 200 && response.status() != 204 {
            let code = match response.status().as_u16() {
                400 => StatusCode::BAD_REQUEST,
                408 => StatusCode::REQUEST_TIMEOUT,
                413 => StatusCode::PAYLOAD_TOO_LARGE,
                429 => StatusCode::TOO_MANY_REQUESTS,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            };
            let _ = ready.send(Err(code));
            return;
        }
        if ready.send(Ok(())).is_err() {
            return;
        }
        forward_body(
            response.body_mut().as_reader(),
            &sender,
            state.backpressure_timeout,
        );
    });
    status
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)??;
    Response::builder()
        .header(
            "content-type",
            if event {
                "text/event-stream"
            } else {
                "application/json"
            },
        )
        .header("cache-control", "no-store")
        .body(Body::new(Chunks {
            receiver,
            _shutdown: shutdown,
        }))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn relay_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .proxy(None)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(240)))
        .timeout_connect(Some(Duration::from_secs(2)))
        .timeout_recv_response(Some(Duration::from_secs(10)))
        .build()
        .into()
}

fn forward_body(
    mut reader: impl Read,
    sender: &tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    backpressure_timeout: Duration,
) {
    let mut remaining = 4 * 1024 * 1024;
    let mut buffer = [0; 8192];
    while remaining > 0 {
        match reader.read(&mut buffer[..remaining.min(8192)]) {
            Ok(0) => return,
            Ok(n) => {
                remaining -= n;
                if !matches!(
                    tokio::runtime::Handle::current().block_on(async {
                        tokio::time::timeout(
                            backpressure_timeout,
                            sender.send(Ok(Bytes::copy_from_slice(&buffer[..n]))),
                        )
                        .await
                    }),
                    Ok(Ok(()))
                ) {
                    return;
                }
            }
            Err(e) => {
                let _ = sender.try_send(Err(e));
                return;
            }
        }
    }
    let _ = sender.try_send(Err(std::io::Error::other("chat response limit")));
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use tower::ServiceExt;

    fn fake_upstream(
        status: u16,
        size: usize,
        hold: bool,
    ) -> (RelayState, tempfile::TempDir, std::thread::JoinHandle<()>) {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("password");
        std::fs::write(&secret, "a".repeat(32)).unwrap();
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut state = RelayState::new(
            format!("http://{}", listener.local_addr().unwrap()),
            secret.clone(),
        );
        state.backpressure_timeout = Duration::from_millis(30);
        let worker = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut headers = Vec::new();
            let mut byte = [0];
            while !headers.ends_with(b"\r\n\r\n") {
                if socket.read(&mut byte).unwrap_or(0) == 0 {
                    return;
                }
                headers.push(byte[0]);
            }
            let headers = String::from_utf8(headers).unwrap();
            assert!(headers.starts_with("GET /event HTTP/1.1"));
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("authorization: basic ")
            );
            if write!(
                socket,
                "HTTP/1.1 {status} Test\r\nContent-Length: {size}\r\n\r\n"
            )
            .is_err()
            {
                return;
            }
            if hold {
                // Socket shutdown must interrupt the stalled upstream, not wait 240s.
                assert_eq!(socket.read(&mut byte).unwrap(), 0);
            } else {
                let _ = socket.write_all(&vec![b'x'; size]);
            }
        });
        (state, dir, worker)
    }
    fn request(body: Body) -> Request {
        let mut request = Request::builder()
            .uri("/owner/assistant/event")
            .body(body)
            .unwrap();
        request
            .extensions_mut()
            .insert(crate::owner::test_identity());
        request
    }
    async fn released(slots: &tokio::sync::Semaphore) {
        tokio::time::timeout(Duration::from_secs(1), async {
            while slots.available_permits() != 8 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn request_size_timeout_and_slot_limits() {
        let mut state = RelayState::new("http://127.0.0.1:1".into(), "/nonexistent".into());
        state.upload_timeout = Duration::from_millis(20);
        let slots = state.slots.clone();
        let app = configured_router(state);
        assert_eq!(
            app.clone()
                .oneshot(request(Body::from(vec![0; LIMIT + 1])))
                .await
                .unwrap()
                .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        let (_sender, receiver) = tokio::sync::mpsc::channel(1);
        let slow = Body::new(Chunks {
            receiver,
            _shutdown: Shutdown(None),
        });
        assert_eq!(
            app.clone().oneshot(request(slow)).await.unwrap().status(),
            StatusCode::REQUEST_TIMEOUT
        );
        let _permit = slots.acquire_many(8).await.unwrap();
        assert_eq!(
            app.oneshot(request(Body::empty())).await.unwrap().status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }
    #[test]
    fn empty_credential_fallback_refuses_without_contacting_upstream() {
        // The hub unit's SetCredential= fallback is "unset" until the owner creates the password.
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("password");
        std::fs::write(&secret, "unset").unwrap();
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o400)).unwrap();
        let state = RelayState::new("http://127.0.0.1:1".into(), secret);
        let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
        let error = upstream(&state, &agent, &Method::GET, "/session", b"").unwrap_err();
        assert_eq!(error.to_string(), "invalid chat password");
    }
    #[tokio::test]
    async fn missing_or_unset_password_reports_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("password");
        for unset in [false, true] {
            if unset {
                std::fs::write(&path, "unset").unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            let state = RelayState::new("http://127.0.0.1:1".into(), path.clone());
            let response = configured_router(state)
                .oneshot(request(Body::empty()))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        }
    }
    #[tokio::test]
    async fn owner_fairness_reserves_capacity_for_other_owners_and_prompts() {
        let state = RelayState::new("http://127.0.0.1:1".into(), "/nonexistent".into());
        let owner = state.owner_slots(&crate::owner::test_identity());
        assert!(Arc::ptr_eq(
            &owner,
            &state.owner_slots(&crate::owner::test_identity())
        ));
        let _events = owner.events.acquire_many(2).await.unwrap();
        assert!(owner.events.try_acquire().is_err());
        assert!(owner.all.try_acquire().is_ok());
        // Distinct validated Access identities receive independent owner budgets.
        let other = crate::owner::test_other_identity();
        assert!(!Arc::ptr_eq(&owner, &state.owner_slots(&other)));
    }
    #[tokio::test]
    async fn upstream_non_success_and_safe_status_mapping() {
        for status in [400, 401, 403, 408, 413, 429, 500, 302] {
            let (state, _dir, worker) = fake_upstream(status, 0, false);
            let response = configured_router(state)
                .oneshot(request(Body::empty()))
                .await
                .unwrap();
            assert_eq!(
                response.status().as_u16(),
                if matches!(status, 401 | 403 | 500 | 302) {
                    503
                } else {
                    status
                }
            );
            worker.join().unwrap();
        }
    }
    #[tokio::test]
    async fn response_cap_and_backpressure_abort() {
        for consume in [true, false] {
            let (state, _dir, worker) = fake_upstream(200, 4 * 1024 * 1024 + 8192, false);
            let slots = state.slots.clone();
            let response = configured_router(state)
                .oneshot(request(Body::empty()))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            if consume {
                if let Ok(bytes) = axum::body::to_bytes(response.into_body(), 8 * 1024 * 1024).await
                {
                    assert!(bytes.len() <= 4 * 1024 * 1024);
                }
            } else {
                // Hold the downstream body unread: the bounded queue must expire.
                released(&slots).await;
                drop(response);
            }
            released(&slots).await;
            worker.join().unwrap();
        }
    }
    #[tokio::test]
    async fn downstream_drop_interrupts_stalled_upstream() {
        let (state, _dir, worker) = fake_upstream(200, 100, true);
        let slots = state.slots.clone();
        let response = configured_router(state)
            .oneshot(request(Body::empty()))
            .await
            .unwrap();
        assert_eq!(slots.available_permits(), 7);
        drop(response);
        released(&slots).await;
        worker.join().unwrap();
    }
    #[test]
    fn exact_allowlist_and_text_only_prompts() {
        for (method, path) in [
            ("GET", "/session"),
            ("POST", "/session"),
            ("GET", "/event"),
            ("POST", "/session/ses_123/prompt_async"),
            ("POST", "/session/ses_123/abort"),
            ("GET", "/session/ses_123/message"),
        ] {
            assert!(allowed(
                &Method::from_bytes(method.as_bytes()).unwrap(),
                path
            ));
        }
        for path in [
            "/config",
            "/mcp",
            "/auth",
            "/session/ses_1/permissions",
            "/session/../abort",
            "/session/ses_1%2fconfig/abort",
            "/session/",
            "/event/",
            "/owner/approvals",
        ] {
            for method in [Method::GET, Method::POST, Method::PATCH] {
                assert!(!allowed(&method, path));
            }
        }
        assert!(!allowed(&Method::DELETE, "/session"));
        assert!(!allowed(&Method::HEAD, "/event"));
        assert!(!allowed(&Method::GET, "/session/ses_1/abort"));
        assert!(valid_body(
            &Method::POST,
            "/session/ses_1/prompt_async",
            br#"{"parts":[{"type":"text","text":"hello"}]}"#
        ));
        for body in [
            br#"{"model":{},"parts":[]}"#.as_slice(),
            br#"{"parts":[{"type":"file","url":"file:///etc/passwd"}]}"#,
        ] {
            assert!(!valid_body(
                &Method::POST,
                "/session/ses_1/prompt_async",
                body
            ));
        }
        assert!(!valid_body(
            &Method::POST,
            "/session",
            br#"{"directory":"/"}"#
        ));
    }
    #[tokio::test]
    async fn mounted_chat_requires_access_even_with_session_cookie() {
        let dir = tempfile::tempdir().unwrap();
        let app = crate::authenticated_owner_router(
            Arc::default(),
            dir.path().into(),
            crate::owner::test_session(),
        );
        for bearer in [false, true] {
            let mut req = axum::http::Request::builder()
                .uri("/owner/assistant/session")
                .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)));
            if bearer {
                req = req.header("authorization", "Bearer fleet-token");
            }
            assert_eq!(
                app.clone()
                    .oneshot(req.body(Body::empty()).unwrap())
                    .await
                    .unwrap()
                    .status(),
                StatusCode::FORBIDDEN
            );
        }
    }
    #[tokio::test]
    async fn requires_owner_session_and_no_approval_endpoint() {
        let app = router().layer(axum::middleware::from_fn_with_state(
            crate::owner::test_session(),
            crate::owner::session,
        ));
        for path in [
            "/owner/assistant/session",
            "/owner/assistant/config",
            "/owner/assistant/owner/approvals",
        ] {
            for bearer in [false, true] {
                let mut req = axum::http::Request::builder().uri(path);
                if bearer {
                    req = req.header("authorization", "Bearer fleet-token");
                }
                assert_eq!(
                    app.clone()
                        .oneshot(req.body(Body::empty()).unwrap())
                        .await
                        .unwrap()
                        .status(),
                    StatusCode::FORBIDDEN
                );
            }
        }
        let app = app.layer(axum::Extension(crate::owner::test_identity()));
        for path in [
            "/owner/assistant/config",
            "/owner/assistant/approvals",
            "/owner/assistant/event?directory=/",
        ] {
            let req = axum::http::Request::builder()
                .uri(path)
                .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                app.clone().oneshot(req).await.unwrap().status(),
                StatusCode::FORBIDDEN
            );
        }
    }
}
