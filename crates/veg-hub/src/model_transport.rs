//! Host-only fleet transport. Provider keys never enter the hub owner process or spokes.
use axum::{
    Router,
    body::{Body, Bytes},
    http::{Request, Response, StatusCode},
};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use hyper_util::rt::TokioIo;
use std::{os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Duration};
use tokio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use veg_common::model_transport::{HEADERS, allowed};
const INGRESS: &str = "/run/vegetableos/model-ingress.sock";
const RELAY: &str = "127.0.0.1:8318";
type Error = Box<dyn std::error::Error + Send + Sync>;

struct Driver(tokio::task::JoinHandle<()>);
impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Rebuild only transport headers. Guest keys, cookies, hop headers and URLs cannot pass.
fn request(
    original: Request<Body>,
    path: &str,
    host: &str,
    key: Option<&str>,
) -> Result<Request<Body>, Error> {
    let mut out = Request::builder()
        .method(original.method())
        .uri(path)
        .header("host", host)
        .header("connection", "close");
    for &name in HEADERS.iter().chain(["content-type"].iter()) {
        if let Some(value) = original.headers().get(name) {
            out = out.header(name, value);
        }
    }
    if let Some(key) = key {
        out = out.header("authorization", format!("Bearer {key}"));
    }
    Ok(out.body(original.into_body())?)
}

/// Dropping a downstream stream aborts its upstream HTTP driver, including on cancel.
async fn forward<T>(io: T, request: Request<Body>) -> Result<Response<Body>, Error>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(io)).await?;
    let driver = Driver(tokio::spawn(async move {
        let _ = connection.await;
    }));
    let response = sender.send_request(request).await?;
    let mut out = Response::builder().status(response.status());
    for name in ["content-type", "retry-after", "request-id", "x-request-id"] {
        if let Some(value) = response.headers().get(name) {
            out = out.header(name, value);
        }
    }
    let data = response.into_body().into_data_stream();
    let stream = futures_util::stream::unfold((data, driver), |(mut data, driver)| async move {
        data.next().await.map(|chunk| (chunk, (data, driver)))
    });
    Ok(out.body(Body::from_stream(stream))?)
}
fn not_found() -> Response<Body> {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}
fn unavailable() -> Response<Body> {
    let mut response = Response::new(Body::from("hub models unavailable"));
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response
}

/// Called only after the node listener binds a certificate to an enrolled node ID.
pub(crate) async fn from_node(id: &str, original: Request<Body>) -> Response<Body> {
    let prefix = format!("/nodes/{id}/models");
    let Some(path) = original
        .uri()
        .path_and_query()
        .and_then(|p| p.as_str().strip_prefix(&prefix))
        .map(str::to_owned)
    else {
        return unavailable();
    };
    if !allowed(original.method().as_str(), &path) {
        return not_found();
    }
    let result = async {
        let socket = UnixStream::connect(INGRESS).await?;
        forward(socket, request(original, &path, "localhost", None)?).await
    }
    .await;
    result.unwrap_or_else(|_: Error| unavailable())
}

fn private_bytes(path: &Path) -> Result<Vec<u8>, Error> {
    use std::os::unix::fs::MetadataExt;
    for parent in path.ancestors().skip(1) {
        let meta = std::fs::symlink_metadata(parent)?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err("unsafe model transport path".into());
        }
    }
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o777 != 0o600 {
        return Err("unsafe model transport credential".into());
    }
    Ok(std::fs::read(path)?)
}

async fn ingress(original: Request<Body>) -> Response<Body> {
    let path = original
        .uri()
        .path_and_query()
        .map_or("", |p| p.as_str())
        .to_owned();
    if !allowed(original.method().as_str(), &path) {
        return not_found();
    }
    let result = async {
        if !Path::new("/var/lib/vegetableos/cliproxyapi/ready").is_file() {
            return Err("hub not connected".into());
        }
        let config: serde_json::Value = serde_json::from_slice(&private_bytes(Path::new(
            "/etc/vegetableos/broker/config.json",
        ))?)?;
        if config["route"] != "subscription" || config["upstream"] != "http://127.0.0.1:8317" {
            return Err("hub route not connected".into());
        }
        let key = zeroize::Zeroizing::new(private_bytes(Path::new(
            "/var/lib/vegetableos/cliproxyapi/broker-key",
        ))?);
        let secret = std::str::from_utf8(&key)?.trim();
        if secret.len() != 64 || !secret.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid host key".into());
        }
        let socket = TcpStream::connect("127.0.0.1:8317").await?;
        let response =
            forward(socket, request(original, &path, "localhost", Some(secret))?).await?;
        Ok::<_, Error>(redact(response, secret.as_bytes().to_vec()))
    }
    .await;
    result.unwrap_or_else(|_: Error| unavailable())
}

// Redact even when a key crosses HTTP frames. Retain only the possible matching tail.
fn redact(response: Response<Body>, secret: Vec<u8>) -> Response<Body> {
    let (mut parts, body) = response.into_parts();
    let key = String::from_utf8_lossy(&secret);
    for value in parts.headers.values_mut() {
        if !value
            .as_bytes()
            .windows(secret.len())
            .any(|w| w == secret.as_slice())
        {
            continue;
        }
        let text = String::from_utf8_lossy(value.as_bytes()).replace(key.as_ref(), "[redacted]");
        *value = axum::http::HeaderValue::from_bytes(text.as_bytes())
            .unwrap_or_else(|_| axum::http::HeaderValue::from_static("[redacted]"));
    }
    let data = body.into_data_stream();
    let stream = futures_util::stream::unfold(
        (data, Vec::new(), zeroize::Zeroizing::new(secret), false),
        |(mut data, mut pending, secret, done)| async move {
            if done {
                return None;
            }
            let ended = match data.next().await {
                Some(Ok(bytes)) => {
                    pending.extend_from_slice(&bytes);
                    false
                }
                Some(Err(_)) => {
                    return Some((
                        Err(std::io::Error::other("model stream unavailable")),
                        (data, Vec::new(), secret, true),
                    ));
                }
                None => true,
            };
            let mut output = Vec::new();
            while let Some(at) = pending
                .windows(secret.len())
                .position(|w| w == secret.as_slice())
            {
                output.extend_from_slice(&pending[..at]);
                output.extend_from_slice(b"[redacted]");
                pending.drain(..at + secret.len());
            }
            let end = if ended {
                pending.len()
            } else {
                pending.len().saturating_sub(secret.len() - 1)
            };
            output.extend(pending.drain(..end));
            Some((Ok(Bytes::from(output)), (data, pending, secret, ended)))
        },
    );
    Response::from_parts(parts, Body::from_stream(stream))
}

async fn relay(original: Request<Body>) -> Response<Body> {
    let path = original
        .uri()
        .path_and_query()
        .map_or("", |p| p.as_str())
        .to_owned();
    if !allowed(original.method().as_str(), &path) {
        return not_found();
    }
    let result = async {
        let tls: veg_common::tls::FleetTls = serde_json::from_slice(&private_bytes(Path::new(
            "/var/lib/vegetableos/tls/local.json",
        ))?)?;
        let socket = connect_hub(&tls, hub_addresses().await?).await?;
        let path = format!("/nodes/{}/models{path}", tls.node_id);
        forward(socket, request(original, &path, "veg-hub.local", None)?).await
    }
    .await;
    if result.is_err()
        && let Ok(mut cached) = ADDRESS.lock()
    {
        *cached = None;
    }
    result.unwrap_or_else(|_: Error| unavailable())
}
async fn connect_hub(
    tls: &veg_common::tls::FleetTls,
    addresses: Vec<std::net::SocketAddr>,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, Error> {
    let mut roots = tokio_rustls::rustls::RootCertStore::empty();
    roots.add(tls.ca.clone().into())?;
    let config = tokio_rustls::rustls::ClientConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&tokio_rustls::rustls::version::TLS13])?
    .with_root_certificates(roots)
    .with_client_auth_cert(
        vec![tls.client.clone().into()],
        tokio_rustls::rustls::pki_types::PrivatePkcs8KeyDer::from(tls.client_key.clone()).into(),
    )?;
    let mut socket = None;
    for address in addresses {
        if let Ok(Ok(s)) =
            tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(address)).await
        {
            let connector = tokio_rustls::TlsConnector::from(Arc::new(config.clone()));
            if let Ok(Ok(stream)) = tokio::time::timeout(
                Duration::from_secs(10),
                connector.connect(
                    tokio_rustls::rustls::pki_types::ServerName::try_from("veg-hub.local")?,
                    s,
                ),
            )
            .await
            {
                *ADDRESS.lock().map_err(|_| "address lock")? = Some(address);
                socket = Some(stream);
                break;
            }
        }
    }
    socket.ok_or_else(|| "hub TLS unavailable".into())
}

static ADDRESS: std::sync::Mutex<Option<std::net::SocketAddr>> = std::sync::Mutex::new(None);
async fn hub_addresses() -> Result<Vec<std::net::SocketAddr>, Error> {
    if let Some(address) = *ADDRESS.lock().map_err(|_| "address lock")? {
        return Ok(vec![address]);
    }
    Ok(tokio::task::spawn_blocking(|| {
        let output = std::process::Command::new("/usr/bin/veg-node")
            .arg("model-hub-addresses")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .output()
            .map_err(|_| "hub discovery unavailable".to_owned())?;
        if !output.status.success() {
            return Err("hub discovery unavailable".to_owned());
        }
        serde_json::from_slice::<Vec<std::net::SocketAddr>>(&output.stdout)
            .map_err(|_| "invalid hub discovery".to_owned())
    })
    .await??)
}

pub(crate) async fn serve(mode: &str) -> Result<(), Error> {
    if !rustix::process::geteuid().is_root() {
        return Err("model transport requires root".into());
    }
    let role = std::fs::read_to_string("/etc/vegetableos/role")?;
    if mode == "model-relay" && role.trim() == "node" {
        private_bytes(Path::new("/var/lib/vegetableos/tls/local.json"))?;
        // Resolve and authenticate before exposing the local relay. Native harness
        // catalog probes have short timeouts and must not pay mDNS discovery cost.
        let _ = relay(Request::builder().uri("/v1/models").body(Body::empty())?).await;
        tokio::spawn(async {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let missing = ADDRESS.lock().is_ok_and(|v| v.is_none());
                if missing {
                    let _ = relay(
                        Request::builder()
                            .uri("/v1/models")
                            .body(Body::empty())
                            .unwrap_or_default(),
                    )
                    .await;
                }
            }
        });
        let listener = TcpListener::bind(RELAY).await?;
        loop {
            let (stream, _) = listener.accept().await?;
            tokio::spawn(serve_connection(stream, false));
        }
    } else if mode == "model-ingress" && role.trim() == "hub" {
        // /run/vegetableos is root-owned; socket mode and peer UID gate access.
        if Path::new(INGRESS).exists() {
            std::fs::remove_file(INGRESS)?;
        }
        let listener = UnixListener::bind(INGRESS)?;
        std::fs::set_permissions(INGRESS, std::fs::Permissions::from_mode(0o660))?;
        let gid = std::process::Command::new("/usr/bin/id")
            .args(["-g", "veg-hub"])
            .output()?;
        let gid = std::str::from_utf8(&gid.stdout)?.trim().parse()?;
        std::os::unix::fs::chown(INGRESS, Some(0), Some(gid))?;
        let uid = std::process::Command::new("/usr/bin/id")
            .args(["-u", "veg-hub"])
            .output()?;
        let uid: u32 = std::str::from_utf8(&uid.stdout)?.trim().parse()?;
        loop {
            let (stream, _) = listener.accept().await?;
            if stream.peer_cred()?.uid() == uid {
                tokio::spawn(serve_connection(stream, true));
            }
        }
    } else {
        Err("model transport role refused".into())
    }
}
async fn serve_connection<T>(stream: T, hub: bool)
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let app = Router::new().fallback(move |request: Request<Body>| async move {
        if hub {
            ingress(request).await
        } else {
            relay(request).await
        }
    });
    let _ = hyper::server::conn::http1::Builder::new()
        .keep_alive(false)
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10))
        .serve_connection(
            TokioIo::new(stream),
            hyper_util::service::TowerToHyperService::new(app),
        )
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    #[tokio::test]
    async fn real_http_stream_preserves_native_requests_replaces_auth_and_redacts_split_keys() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let secret = "0123456789abcdef".repeat(4);
        let server_secret = secret.clone();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut headers = Vec::new();
            while !headers.ends_with(b"\r\n\r\n") {
                headers.push(socket.read_u8().await.unwrap());
            }
            let text = String::from_utf8(headers).unwrap().to_lowercase();
            assert!(text.starts_with("post /v1/messages?beta=true http/1.1"));
            assert!(text.contains(&format!("authorization: bearer {server_secret}")));
            assert!(!text.contains("guest-secret") && !text.contains("cookie:"));
            assert!(text.contains("x-claude-code-session-id: parent"));
            let length: usize = text
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut input = vec![0; length];
            socket.read_exact(&mut input).await.unwrap();
            assert_eq!(input, br#"{"model":"claude-future","new_option":true,"messages":[{"role":"user","content":"hi"}]}"#);
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nX-Request-Id: {server_secret}\r\nTransfer-Encoding: chunked\r\n\r\n").as_bytes()).await.unwrap();
            for bytes in [
                b"data: ".as_slice(),
                &server_secret.as_bytes()[..17],
                &server_secret.as_bytes()[17..],
                b"\n\ndata: done\n\n",
            ] {
                socket
                    .write_all(format!("{:x}\r\n", bytes.len()).as_bytes())
                    .await
                    .unwrap();
                socket.write_all(bytes).await.unwrap();
                socket.write_all(b"\r\n").await.unwrap();
            }
            socket.write_all(b"0\r\n\r\n").await.unwrap();
        });
        let input = Request::builder().method("POST").uri("/v1/messages?beta=true")
            .header("authorization","Bearer guest-secret").header("cookie","guest-secret")
            .header("x-claude-code-session-id","parent").body(Body::from(r#"{"model":"claude-future","new_option":true,"messages":[{"role":"user","content":"hi"}]}"#)).unwrap();
        let response = forward(
            TcpStream::connect(address).await.unwrap(),
            request(input, "/v1/messages?beta=true", "localhost", Some(&secret)).unwrap(),
        )
        .await
        .unwrap();
        let response = redact(response, secret.into_bytes());
        assert_eq!(response.headers()["x-request-id"], "[redacted]");
        let output = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&output[..], b"data: [redacted]\n\ndata: done\n\n");
        server.await.unwrap();
    }
    #[tokio::test]
    async fn dropping_response_closes_the_upstream_socket() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(socket.read_u8().await.unwrap());
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\n")
                .await
                .unwrap();
            let mut byte = [0];
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(2), socket.read(&mut byte))
                    .await
                    .unwrap()
                    .unwrap(),
                0
            );
        });
        let response = forward(
            TcpStream::connect(address).await.unwrap(),
            Request::builder()
                .uri("/v1/models")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
        drop(response);
        server.await.unwrap();
    }
    #[tokio::test]
    async fn foreign_node_identity_never_reaches_model_ingress() {
        use tower::ServiceExt;
        let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox::default()));
        let router = crate::nodeapi::router(
            crate::authz::Listener::Node,
            crate::authz::Principal::Node("a".into()),
            inbox,
        );
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/nodes/b/models/v1/messages")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

#[cfg(test)]
#[tokio::test]
async fn actual_tls_client_binds_fleet_ca_and_streams_without_replaying_requests() {
    use http_body_util::BodyExt;
    let fleet = veg_common::tls::FleetTls::generate("node-a").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(fleet.server_config().unwrap()));
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let stream = acceptor.accept(socket).await.unwrap();
        let app = Router::new().fallback(|request: Request<Body>| async move {
            assert_eq!(request.uri().path(), "/nodes/node-a/models/v1/responses");
            assert!(!request.headers().contains_key("authorization"));
            assert_eq!(request.headers()["session_id"], "root-session");
            let bytes = request.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(&bytes[..], br#"{"model":"gpt-future","stream":true}"#);
            Response::builder()
                .header("content-type", "text/event-stream")
                .body(Body::from("data: {\"type\":\"response.completed\"}\n\n"))
                .unwrap()
        });
        hyper::server::conn::http1::Builder::new()
            .serve_connection(
                TokioIo::new(stream),
                hyper_util::service::TowerToHyperService::new(app),
            )
            .await
            .unwrap();
    });
    let socket = connect_hub(&fleet, vec![address]).await.unwrap();
    let input = Request::builder()
        .method("POST")
        .uri("/v1/responses")
        .header("authorization", "Bearer guest")
        .header("session_id", "root-session")
        .body(Body::from(r#"{"model":"gpt-future","stream":true}"#))
        .unwrap();
    let response = forward(
        socket,
        request(
            input,
            "/nodes/node-a/models/v1/responses",
            "veg-hub.local",
            None,
        )
        .unwrap(),
    )
    .await
    .unwrap();
    assert!(
        String::from_utf8(
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec()
        )
        .unwrap()
        .contains("response.completed")
    );
    server.await.unwrap();
    let foreign = veg_common::tls::FleetTls::generate("other-fleet").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(foreign.server_config().unwrap()));
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let _ = acceptor.accept(socket).await;
    });
    assert!(connect_hub(&fleet, vec![address]).await.is_err());
    server.await.unwrap();
}
