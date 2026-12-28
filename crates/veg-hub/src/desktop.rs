//! Owner-only connection to a running workspace's graphical console.
//!
//! The browser holds one WebSocket. The machine asks for work, then sends the screen in one
//! long request and reads the owner's input from one long answer, both over its own outbound
//! connections. The hub only passes messages on; nothing is stored.
use axum::{
    Extension, Json,
    body::{Body, Bytes},
    extract::{
        Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc, watch};
use veg_common::{
    desktop::{Closed, Input, MAX_INPUT, MAX_MESSAGE, Start, closed},
    identity,
};

type Error = (StatusCode, &'static str);

const LIFETIME: Duration = Duration::from_hours(1);
/// For the browser to connect, and for the machine to pick the session up.
const START: Duration = Duration::from_secs(15);
/// How long a machine waits for work before it asks again.
const ASK: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 25 });
/// Longer than the console helper is ever silent.
const SILENCE: Duration = Duration::from_secs(20);
/// How soon an open desktop notices that its owner was signed out.
const CHECK: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

#[derive(Default)]
pub(crate) struct Desktops {
    sessions: BTreeMap<String, Session>,
    waiting: BTreeMap<String, Arc<Notify>>,
}

impl std::fmt::Debug for Desktops {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Desktops")
            .field("count", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

struct Session {
    start: Start,
    owner: String,
    page: String,
    opened: Instant,
    /// The machine has it.
    taken: bool,
    /// Tells the browser's connection why the session ended. Dropping it ends the session too.
    ended: watch::Sender<Option<Closed>>,
    screen: Option<mpsc::Sender<Bytes>>,
    input: Option<mpsc::Receiver<String>>,
    browser: Option<(mpsc::Receiver<Bytes>, mpsc::Sender<String>)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenRequest {
    windows: bool,
    /// Names the page that asks, so that a dropped connection can be told from a new viewer.
    page: String,
    /// The page lost its connection and wants it back, but not from another page.
    again: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ticket {
    session: String,
}

fn owner_of(headers: &HeaderMap) -> Option<String> {
    crate::owner::session_token(headers).map(|token| identity::digest_hex(token.as_bytes()))
}

/// Opens a session and answers with its unguessable name. The custom header needs a preflight
/// from another origin, so only Canopy can learn the name the WebSocket then asks for.
pub(crate) async fn open(
    State(inbox): State<crate::api::Shared>,
    Path((node, name)): Path<(String, String)>,
    headers: HeaderMap,
    Json(request): Json<OpenRequest>,
) -> Result<Json<Value>, Error> {
    let owner = owner_of(&headers)
        .filter(|_| {
            headers
                .get("x-vegetableos-desktop")
                .is_some_and(|v| v == "1")
        })
        .ok_or((StatusCode::FORBIDDEN, "Owner session required"))?;
    if !crate::shell::valid_name(&name) {
        return Err((StatusCode::BAD_REQUEST, "Invalid workspace name"));
    }
    let shared = Arc::clone(&inbox);
    let mut inbox = inbox.lock().await;
    if inbox
        .relay
        .seen
        .get(&node)
        .is_none_or(|seen| crate::rollup::now().saturating_sub(*seen) >= 120)
    {
        return Err((StatusCode::SERVICE_UNAVAILABLE, "Machine is offline"));
    }
    if request.page.len() > 64 {
        return Err((StatusCode::BAD_REQUEST, "Invalid page"));
    }
    let session = inbox.desktops.open(&node, name, owner, request)?;
    drop(inbox);
    let unused = session.clone();
    // The machine must not hold the console for a browser that never connects.
    tokio::spawn(async move {
        tokio::time::sleep(START).await;
        let mut inbox = shared.lock().await;
        if inbox
            .desktops
            .of(&node, &unused)
            .is_some_and(|s| s.browser.is_some())
        {
            inbox.desktops.end(&node, &unused, Closed::Unavailable);
        }
    });
    Ok(Json(json!({ "session": session })))
}

pub(crate) async fn connect(
    State(inbox): State<crate::api::Shared>,
    Path((node, name)): Path<(String, String)>,
    Query(ticket): Query<Ticket>,
    Extension(signed_in): Extension<crate::owner::SignedIn>,
    headers: HeaderMap,
    socket: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, Error> {
    let owner = owner_of(&headers).ok_or((StatusCode::FORBIDDEN, "Owner session required"))?;
    let socket = socket.map_err(|_| (StatusCode::BAD_REQUEST, "Expected a WebSocket"))?;
    let (screen, input, ended) = inbox
        .lock()
        .await
        .desktops
        .browser(&node, &name, &owner, &ticket.session)
        .ok_or((StatusCode::NOT_FOUND, "This desktop session ended"))?;
    Ok(socket
        .max_message_size(MAX_INPUT)
        .on_upgrade(move |socket| async move {
            relay(socket, screen, input, ended, &signed_in).await;
            inbox
                .lock()
                .await
                .desktops
                .end(&node, &ticket.session, Closed::Unavailable);
        }))
}

async fn relay(
    socket: WebSocket,
    mut screen: mpsc::Receiver<Bytes>,
    input: mpsc::Sender<String>,
    mut ended: watch::Receiver<Option<Closed>>,
    signed_in: &crate::owner::SignedIn,
) {
    let (mut to_browser, mut from_browser) = socket.split();
    // Why the hub ends it. Nothing when the machine said so itself or the browser left.
    let outward = async {
        let mut patience = START;
        loop {
            let Ok(Some(message)) = tokio::time::timeout(patience, screen.recv()).await else {
                return Some(Closed::Unavailable);
            };
            let last = message.first() == Some(&veg_common::desktop::CLOSED);
            if to_browser.send(Message::Binary(message)).await.is_err() || last {
                return None;
            }
            patience = SILENCE;
        }
    };
    let inward = async {
        while let Some(Ok(message)) = from_browser.next().await {
            match message {
                Message::Text(text) => {
                    let Some(line) = Input::line(&text) else {
                        return;
                    };
                    if input.send(line).await.is_err() {
                        // The machine left; its last message is still on the way out.
                        std::future::pending::<()>().await;
                    }
                }
                Message::Close(_) => return,
                _ => {}
            }
        }
    };
    let signed_out = async {
        while (signed_in.0)().await {
            tokio::time::sleep(CHECK).await;
        }
    };
    let reason = tokio::select! {
        reason = outward => reason,
        () = inward => None,
        // Also frees a connection that hangs on a browser that is gone.
        ended = ended.wait_for(Option::is_some) => {
            Some(ended.ok().and_then(|reason| *reason).unwrap_or(Closed::Unavailable))
        }
        () = signed_out => Some(Closed::Unavailable),
        () = tokio::time::sleep(LIFETIME) => Some(Closed::Unavailable),
    };
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        if let Some(reason) = reason {
            // Ending a session also ends its screen, and either can be noticed first.
            let reason = ended.borrow().unwrap_or(reason);
            let _ = to_browser
                .send(Message::Binary(closed(Some(reason)).into()))
                .await;
        }
        let _ = to_browser.close().await;
    })
    .await;
}

impl Desktops {
    fn open(
        &mut self,
        node: &str,
        name: String,
        owner: String,
        request: OpenRequest,
    ) -> Result<String, Error> {
        self.expire();
        if request.again
            && self
                .sessions
                .get(node)
                .is_some_and(|s| s.page != request.page)
        {
            return Err((
                StatusCode::CONFLICT,
                "This desktop was opened somewhere else",
            ));
        }
        if self.sessions.len() >= 16 && !self.sessions.contains_key(node) {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "Too many desktops are open",
            ));
        }
        let session = identity::random_hex(24)
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "Desktop unavailable"))?
            .to_string();
        // A connection that dropped on the road must not keep its owner out.
        if let Some(old) = self.sessions.get(node) {
            let old = old.start.session.clone();
            self.end(node, &old, Closed::Replaced);
        }
        let (screen, screen_out) = mpsc::channel(4);
        let (input_in, input) = mpsc::channel(256);
        self.sessions.insert(
            node.into(),
            Session {
                start: Start {
                    session: session.clone(),
                    name,
                    windows: request.windows,
                },
                owner,
                page: request.page,
                opened: Instant::now(),
                taken: false,
                ended: watch::Sender::new(None),
                screen: Some(screen),
                input: Some(input),
                browser: Some((screen_out, input_in)),
            },
        );
        if let Some(waiting) = self.waiting.get(node) {
            waiting.notify_one();
        }
        Ok(session)
    }

    /// Opened, but never connected to.
    fn expire(&mut self) {
        self.sessions
            .retain(|_, s| s.browser.is_none() || s.opened.elapsed() < START);
    }

    fn end(&mut self, node: &str, session: &str, reason: Closed) {
        if self
            .sessions
            .get(node)
            .is_some_and(|s| s.start.session == session)
            && let Some(old) = self.sessions.remove(node)
        {
            old.ended.send_replace(Some(reason));
        }
    }

    #[allow(clippy::type_complexity)] // Both ends of one connection and why it ended.
    fn browser(
        &mut self,
        node: &str,
        name: &str,
        owner: &str,
        session: &str,
    ) -> Option<(
        mpsc::Receiver<Bytes>,
        mpsc::Sender<String>,
        watch::Receiver<Option<Closed>>,
    )> {
        self.expire();
        let s = self
            .sessions
            .get_mut(node)
            .filter(|s| s.start.session == session && s.start.name == name && s.owner == owner)?;
        let (screen, input) = s.browser.take()?;
        Some((screen, input, s.ended.subscribe()))
    }

    /// Work for this machine. It asks only when it has none, so a session it took earlier is lost.
    fn next(&mut self, node: &str) -> Result<Start, Arc<Notify>> {
        self.expire();
        if let Some(lost) = self.sessions.get(node).filter(|s| s.taken) {
            let lost = lost.start.session.clone();
            self.end(node, &lost, Closed::Unavailable);
        }
        if let Some(s) = self.sessions.get_mut(node) {
            s.taken = true;
            return Ok(s.start.clone());
        }
        Err(Arc::clone(self.waiting.entry(node.into()).or_default()))
    }

    fn of(&mut self, node: &str, session: &str) -> Option<&mut Session> {
        self.sessions
            .get_mut(node)
            .filter(|s| s.taken && s.start.session == session)
    }

    /// A machine the owner removed.
    pub(crate) fn forget(&mut self, node: &str) {
        self.sessions.remove(node);
        self.waiting.remove(node);
    }
}

type Shared = crate::api::Shared;

/// Answers as soon as the owner opens a desktop on this machine.
pub(crate) async fn next(inbox: Shared, node: &str) -> Json<Option<Start>> {
    let deadline = tokio::time::Instant::now() + ASK;
    loop {
        // Not held while waiting: every request needs the inbox.
        let waiting = match inbox.lock().await.desktops.next(node) {
            Ok(start) => return Json(Some(start)),
            Err(waiting) => waiting,
        };
        if tokio::time::timeout_at(deadline, waiting.notified())
            .await
            .is_err()
        {
            return Json(None);
        }
    }
}

/// The machine's messages, each a `u32` length and that many bytes.
pub(crate) async fn screen(inbox: Shared, node: &str, session: &str, body: Body) -> StatusCode {
    let Some(browser) = inbox
        .lock()
        .await
        .desktops
        .of(node, session)
        .and_then(|s| s.screen.take())
    else {
        return StatusCode::NOT_FOUND;
    };
    let mut stream = body.into_data_stream();
    let mut buffer = Vec::new();
    let mut status = StatusCode::NO_CONTENT;
    'body: loop {
        // A machine that lost power never ends its request.
        let chunk = tokio::select! {
            chunk = tokio::time::timeout(SILENCE, stream.next()) => chunk,
            () = browser.closed() => break,
        };
        let Ok(Some(Ok(chunk))) = chunk else {
            break;
        };
        buffer.extend_from_slice(&chunk);
        let mut start = 0;
        while let Some(head) = buffer[start..].first_chunk::<4>() {
            let length = u32::from_be_bytes(*head) as usize;
            if length == 0 || length > MAX_MESSAGE {
                status = StatusCode::BAD_REQUEST;
                break 'body;
            }
            let Some(message) = buffer.get(start + 4..start + 4 + length) else {
                break;
            };
            if browser.send(Bytes::copy_from_slice(message)).await.is_err() {
                break 'body;
            }
            start += 4 + length;
        }
        buffer.drain(..start);
    }
    drop(browser); // What it still holds reaches the browser before the end does.
    status
}

/// The owner's input, a line at a time. Empty lines show that the hub is still there.
pub(crate) async fn input(inbox: Shared, node: &str, session: &str) -> Response {
    let Some(input) = inbox
        .lock()
        .await
        .desktops
        .of(node, session)
        .and_then(|s| s.input.take())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let lines = futures_util::stream::unfold(input, |mut input| async move {
        let line = match tokio::time::timeout(Duration::from_secs(5), input.recv()).await {
            Ok(line) => line?,
            Err(_) => "\n".into(),
        };
        Some((Ok::<_, std::convert::Infallible>(line), input))
    });
    Body::from_stream(lines).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{authz::Listener, authz::Principal, nodeapi};
    use axum::{Router, http::Request, routing::get};
    use tokio_tungstenite::tungstenite::{Message as Sent, client::IntoClientRequest};
    use tower::ServiceExt;

    type Browser = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

    struct Hub {
        inbox: Shared,
        signed_in: Arc<std::sync::atomic::AtomicBool>,
        address: std::net::SocketAddr,
        node: Router,
    }
    impl Hub {
        async fn start() -> Self {
            let inbox: Shared = Arc::default();
            let seen = crate::rollup::now();
            inbox.lock().await.relay.seen.insert("a".into(), seen);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let signed_in = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let current = signed_in.clone();
            let session = crate::owner::SignedIn(Arc::new(move || {
                let still = current.load(std::sync::atomic::Ordering::Relaxed);
                Box::pin(std::future::ready(still))
            }));
            let owner = Router::new()
                .route("/{node}/{name}", get(connect).post(open))
                .layer(Extension(session))
                .with_state(inbox.clone());
            tokio::spawn(async move { axum::serve(listener, owner).await });
            let node = nodeapi::router(Listener::Node, Principal::Node("a".into()), inbox.clone())
                .layer(Extension(nodeapi::Presented(Arc::from(&b"peer"[..]))));
            Self {
                inbox,
                signed_in,
                address,
                node,
            }
        }
        async fn open(&self) -> String {
            self.ask("one", false).await.unwrap()
        }
        async fn ask(&self, page: &str, again: bool) -> Result<String, Error> {
            let mut headers = HeaderMap::new();
            headers.insert("cookie", cookie('a').parse().unwrap());
            headers.insert("x-vegetableos-desktop", "1".parse().unwrap());
            let path = Path(("a".to_owned(), "demo".to_owned()));
            let request = Json(OpenRequest {
                windows: true,
                page: page.into(),
                again,
            });
            let answer = open(State(self.inbox.clone()), path, headers, request).await;
            answer.map(|answer| answer.0["session"].as_str().unwrap().to_owned())
        }
        async fn connect(&self, name: &str, session: &str, owner: char) -> Option<Browser> {
            let mut request = format!("ws://{}/a/{name}?session={session}", self.address)
                .into_client_request()
                .unwrap();
            let owner = cookie(owner).parse().unwrap();
            request.headers_mut().insert("cookie", owner);
            let socket = tokio::net::TcpStream::connect(self.address).await.unwrap();
            let connected = tokio_tungstenite::client_async(request, socket).await;
            connected.ok().map(|(browser, _)| browser)
        }
        async fn node(&self, method: &str, route: &str, body: Body) -> Response {
            let request = Request::builder()
                .method(method)
                .uri(format!("/nodes/a/desktop{route}"))
                .body(body)
                .unwrap();
            self.node.clone().oneshot(request).await.unwrap()
        }
        async fn next(&self) -> Start {
            let answer = self.node("GET", "", Body::empty()).await;
            let body = axum::body::to_bytes(answer.into_body(), 4096)
                .await
                .unwrap();
            serde_json::from_slice(&body).unwrap()
        }
        /// The machine's side of a session it took.
        async fn machine(
            &self,
            session: &str,
        ) -> (mpsc::Sender<Vec<u8>>, axum::body::BodyDataStream) {
            let (screen, sent) = mpsc::channel::<Vec<u8>>(1);
            let body = Body::from_stream(futures_util::stream::unfold(sent, |mut sent| async {
                let chunk = sent.recv().await?;
                Some((Ok::<_, std::convert::Infallible>(chunk), sent))
            }));
            let request = Request::post(format!("/nodes/a/desktop/{session}/screen"))
                .body(body)
                .unwrap();
            tokio::spawn(self.node.clone().oneshot(request));
            let input = self
                .node("GET", &format!("/{session}/input"), Body::empty())
                .await;
            assert_eq!(input.status(), StatusCode::OK);
            (screen, input.into_body().into_data_stream())
        }
    }
    fn cookie(owner: char) -> String {
        format!("__Host-veg-owner={}", owner.to_string().repeat(64))
    }
    async fn received(browser: &mut Browser) -> Vec<u8> {
        let message = tokio::time::timeout(Duration::from_secs(5), browser.next()).await;
        message.unwrap().unwrap().unwrap().into_data().to_vec()
    }

    #[tokio::test]
    async fn a_session_carries_the_screen_out_and_input_in() {
        let hub = Hub::start().await;
        // The machine is already waiting when the owner opens the desktop.
        let (start, session) = tokio::join!(hub.next(), async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            hub.open().await
        });
        assert_eq!(
            (start.session.as_str(), start.name.as_str()),
            (&*session, "demo")
        );
        assert!(start.windows);
        assert!(hub.connect("demo", &session, 'b').await.is_none());
        assert!(hub.connect("other", &session, 'a').await.is_none());
        let mut browser = hub.connect("demo", &session, 'a').await.unwrap();
        assert!(hub.connect("demo", &session, 'a').await.is_none());

        let (screen, mut input) = hub.machine(&session).await;
        // Message borders do not follow the chunks they arrive in.
        screen.send(b"\0\0\0\x03\x02a".to_vec()).await.unwrap();
        screen.send(b"b\0\0\0\x01\x04".to_vec()).await.unwrap();
        assert_eq!(received(&mut browser).await, b"\x02ab");
        assert_eq!(received(&mut browser).await, b"\x04");

        let key = r#"{"t":"key","code":30,"down":true}"#;
        browser.send(Sent::text(key)).await.unwrap();
        assert_eq!(input.next().await.unwrap().unwrap(), format!("{key}\n"));
        // What the hub does not know ends the session, and the machine hears of it.
        browser.send(Sent::text(r#"{"t":"run"}"#)).await.unwrap();
        assert!(input.next().await.is_none());
        assert!(hub.inbox.lock().await.desktops.sessions.is_empty());
    }

    /// The machine's own requests, not ones made for these tests.
    #[tokio::test]
    async fn a_machine_reaches_the_browser_over_its_own_connections() {
        use std::io::{BufRead, Write};
        use veg_node::long_request::{Chunks, Upload};
        let hub = Hub::start().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = hub.node.clone();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let session = hub.open().await;
        let mut browser = hub.connect("demo", &session, 'a').await.unwrap();
        hub.next().await;
        let machine = tokio::task::spawn_blocking(move || {
            let connect = || std::net::TcpStream::connect(address).unwrap();
            let route = |end: &str| format!("desktop/{session}/{end}");
            let mut upload = Upload::start(connect(), "a", &route("screen")).unwrap();
            let mut stream = connect();
            let path = route("input");
            write!(stream, "GET /nodes/a/{path} HTTP/1.1\r\nHost: h\r\n\r\n").unwrap();
            let mut input = std::io::BufReader::new(Chunks::start(stream).unwrap());
            let frame = vec![2; 300_000];
            upload.send(&300_000_u32.to_be_bytes()).unwrap();
            upload.send(&frame).unwrap();
            let mut line = String::new();
            input.read_line(&mut line).unwrap();
            let last = closed(Some(Closed::Stopped));
            upload
                .send(&u32::try_from(last.len()).unwrap().to_be_bytes())
                .unwrap();
            upload.send(&last).unwrap();
            upload.finish();
            line
        });
        assert_eq!(received(&mut browser).await, vec![2; 300_000]);
        let release = r#"{"t":"release"}"#;
        browser.send(Sent::text(release)).await.unwrap();
        assert_eq!(received(&mut browser).await, closed(Some(Closed::Stopped)));
        assert_eq!(machine.await.unwrap(), format!("{release}\n"));
    }

    #[tokio::test]
    async fn opening_again_ends_the_old_session_at_once() {
        let hub = Hub::start().await;
        let first = hub.open().await;
        let mut old = hub.connect("demo", &first, 'a').await.unwrap();
        hub.next().await;
        let (_screen, mut input) = hub.machine(&first).await;

        let second = hub.open().await;
        assert_eq!(received(&mut old).await, closed(Some(Closed::Replaced)));
        assert!(input.next().await.is_none());
        assert_eq!(hub.next().await.session, second);
        let mut browser = hub.connect("demo", &second, 'a').await.unwrap();

        // A machine that asks for work while it should be busy has lost its session.
        let again = tokio::time::timeout(Duration::from_millis(50), hub.next()).await;
        assert!(again.is_err());
        assert_eq!(
            received(&mut browser).await,
            closed(Some(Closed::Unavailable))
        );
    }

    #[tokio::test]
    async fn a_page_takes_back_only_its_own_desktop() {
        let hub = Hub::start().await;
        let phone = hub.ask("phone", false).await.unwrap();
        // Its answer was lost on the road.
        assert_ne!(hub.ask("phone", true).await.unwrap(), phone);
        hub.ask("laptop", false).await.unwrap();
        let refused = hub.ask("phone", true).await.unwrap_err();
        assert_eq!(refused.0, StatusCode::CONFLICT);
        hub.ask("phone", false).await.unwrap();
    }

    #[tokio::test]
    async fn signing_out_ends_an_open_desktop() {
        let hub = Hub::start().await;
        let session = hub.open().await;
        let mut browser = hub.connect("demo", &session, 'a').await.unwrap();
        hub.next().await;
        let (_screen, mut input) = hub.machine(&session).await;
        hub.signed_in
            .store(false, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            received(&mut browser).await,
            closed(Some(Closed::Unavailable))
        );
        assert!(input.next().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_machine_does_not_wait_for_a_browser_that_never_comes() {
        let hub = Hub::start().await;
        let session = hub.open().await;
        hub.next().await;
        let (_screen, mut input) = hub.machine(&session).await;
        while let Some(line) = input.next().await {
            assert_eq!(line.unwrap(), "\n");
        }
        assert!(hub.inbox.lock().await.desktops.sessions.is_empty());
    }

    #[tokio::test]
    async fn the_machines_own_reason_is_the_last_word() {
        let hub = Hub::start().await;
        let session = hub.open().await;
        let mut browser = hub.connect("demo", &session, 'a').await.unwrap();
        hub.next().await;
        let (screen, _input) = hub.machine(&session).await;
        let last = closed(Some(Closed::ConsoleBusy));
        let mut framed = u32::try_from(last.len()).unwrap().to_be_bytes().to_vec();
        framed.extend_from_slice(&last);
        screen.send(framed).await.unwrap();
        assert_eq!(received(&mut browser).await, last);
        assert!(matches!(
            browser.next().await,
            Some(Ok(Sent::Close(_))) | None
        ));
    }

    #[tokio::test]
    async fn oversized_messages_and_other_machines_are_refused() {
        let hub = Hub::start().await;
        let session = hub.open().await;
        let _browser = hub.connect("demo", &session, 'a').await.unwrap();
        hub.next().await;
        let route = format!("/{session}/screen");
        let huge = Body::from(&b"\xff\xff\xff\xff"[..]);
        let answer = hub.node("POST", &route, huge).await;
        assert_eq!(answer.status(), StatusCode::BAD_REQUEST);
        let other = nodeapi::router(
            Listener::Node,
            Principal::Node("b".into()),
            hub.inbox.clone(),
        )
        .layer(Extension(nodeapi::Presented(Arc::from(&b"b"[..]))));
        for (method, route) in [
            ("GET", String::new()),
            ("GET", format!("/{session}/input")),
            ("POST", route),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(format!("/nodes/a/desktop{route}"))
                .body(Body::empty())
                .unwrap();
            let answer = other.clone().oneshot(request).await.unwrap();
            assert_eq!(answer.status(), StatusCode::FORBIDDEN);
        }
    }
}
