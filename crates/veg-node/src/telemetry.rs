//! Host-only TLS 1.3 client for P4's node ingress. No bearer or guest credentials.
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    pki_types::{PrivatePkcs8KeyDer, ServerName},
};
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::Arc,
    time::Duration,
};
/// Where the hub last answered. Finding it again takes seconds and multicast,
/// which Wi-Fi loses, so every process on this machine shares one answer.
const HUB: &str = "/run/vegetableos/hub-address";
pub(crate) fn push(sample: &veg_common::monitoring::Sample) -> Result<(), String> {
    send(
        "metrics",
        &serde_json::to_value(sample).map_err(|e| e.to_string())?,
    )
    .map(|_| ())
}
pub(crate) fn submit_approval(value: &serde_json::Value) -> Result<(), String> {
    send("requests", value).map(|_| ())
}
pub(crate) fn workspace_ssh_key() -> Result<serde_json::Value, String> {
    send("workspace-ssh-key", &serde_json::json!({}))
}
fn last_address(cache: &Path) -> Option<std::net::SocketAddr> {
    fs::read_to_string(cache).ok()?.parse().ok()
}
pub(crate) fn hub_address() -> Option<std::net::SocketAddr> {
    known_hub_addresses().ok()?.into_iter().next()
}
/// Where the hub last answered, also for the separate credential-isolated model relay.
pub(crate) fn known_hub_addresses() -> Result<Vec<std::net::SocketAddr>, String> {
    last_address(Path::new(HUB)).map_or_else(hub_addresses, |address| Ok(vec![address]))
}
fn hub_addresses() -> Result<Vec<std::net::SocketAddr>, String> {
    let media: serde_json::Value = match fs::read("/var/lib/vegetableos/fleet.json") {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Value::Null,
        Err(_) => return Err("fleet discovery state unavailable".into()),
    };
    veg_node::fleet::hub_addresses(media["fleet_id"].as_str().unwrap_or_default())
}

pub(crate) fn send(route: &str, value: &serde_json::Value) -> Result<serde_json::Value, String> {
    let body = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if body.len() > 8 * 1024 * 1024 {
        return Err("telemetry exceeds ingress bound".into());
    }
    let (mut stream, node_id) = connect(Duration::from_secs(3))?;
    write!(stream,"POST /nodes/{node_id}/{route} HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).map_err(|e|e.to_string())?;
    stream.write_all(&body).map_err(|e| e.to_string())?;
    receive(&mut stream)
}
const TLS: &str = "/var/lib/vegetableos/tls";
fn installed() -> Result<veg_common::tls::FleetTls, String> {
    let path = Path::new(TLS).join("local.json");
    crate::init::safe_path(&path)?;
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|_| "installed certificate is unreadable".into())
}
fn is_hub() -> bool {
    fs::read_to_string("/etc/vegetableos/role").is_ok_and(|role| role.trim() == "hub")
}
pub(crate) type Stream = StreamOwned<ClientConnection, TcpStream>;
pub(crate) fn connect(read_timeout: Duration) -> Result<(Stream, String), String> {
    let tls = installed()?;
    Ok((connect_as(&tls, 9443, read_timeout)?, tls.node_id.clone()))
}
fn connect_as(
    tls: &veg_common::tls::FleetTls,
    port: u16,
    read_timeout: Duration,
) -> Result<Stream, String> {
    let mut roots = RootCertStore::empty();
    roots
        .add(tls.ca.clone().into())
        .map_err(|e| e.to_string())?;
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_client_auth_cert(
                vec![tls.client.clone().into()],
                PrivatePkcs8KeyDer::from(tls.client_key.clone()).into(),
            )
            .map_err(|e| e.to_string())?;
    let config = Arc::new(config);
    cached_connection(
        Path::new(HUB),
        || {
            if is_hub() {
                Ok(vec!["127.0.0.1:9443".parse().map_err(|_| "address")?])
            } else {
                hub_addresses()
            }
        },
        |mut address| {
            address.set_port(port);
            let socket = TcpStream::connect_timeout(&address, Duration::from_secs(3))
                .map_err(|_| "hub unavailable")?;
            socket
                .set_read_timeout(Some(read_timeout))
                .map_err(|e| e.to_string())?;
            socket
                .set_write_timeout(Some(Duration::from_secs(3)))
                .map_err(|e| e.to_string())?;
            // Waiting to fill a packet would hold back a small screen change.
            let _ = socket.set_nodelay(true);
            let connection = ClientConnection::new(
                config.clone(),
                ServerName::try_from("veg-hub.local").map_err(|_| "server name")?,
            )
            .map_err(|e| e.to_string())?;
            let mut stream = StreamOwned::new(connection, socket);
            while stream.conn.is_handshaking() {
                stream
                    .conn
                    .complete_io(&mut stream.sock)
                    .map_err(|_| "hub TLS authentication failed")?;
            }
            Ok(stream)
        },
    )
}
/// The hub answers nothing on its ordinary port, neither when it is down nor when it no longer
/// accepts this machine. Ask on the port where machines join whether it is the second, and pick
/// up a new certificate once the owner approved. True when the hub is up and heard this machine.
pub(crate) fn come_back() -> Result<bool, String> {
    if is_hub() {
        return Ok(false);
    }
    let current = installed()?;
    let mut stream = connect_as(&current, 443, Duration::from_secs(10))?;
    let name = fs::read_to_string("/etc/hostname").map_err(|e| e.to_string())?;
    let facts = fs::read("/var/lib/vegetableos/fleet.json").unwrap_or_default();
    let mut answer = veg_node::adopt::fleet::ask_to_return(
        &mut stream,
        &veg_node::activation::adoption_key()?,
        name.trim(),
        &serde_json::from_slice(&facts).unwrap_or_default(),
    )?;
    if answer["status"] == "approved" {
        let next = veg_node::activation::accept_renewal(&current, answer["credential"].take())?;
        veg_node::activation::install_renewal(Path::new(TLS), &next)?;
        eprintln!("the owner let this machine back into the fleet");
        // It could not start with the expired certificate.
        let _ = std::process::Command::new("/usr/bin/systemctl")
            .args(["--no-block", "restart", "vegetableos-peer-ssh.service"])
            .status();
        return Ok(true);
    }
    Ok(answer["status"] == "waiting")
}
/// Template index only. This is a separate GET: `receive` stays capped at 1 MiB.
pub(crate) fn get(route: &str, limit: usize) -> Result<Vec<u8>, String> {
    if route != "workspace-template" {
        return Err("unknown template route".into());
    }
    let (mut stream, node_id) = connect(Duration::from_secs(120))?;
    write_get(&mut stream, &node_id, route)?;
    let length = content_length(&read_head(&mut stream)?)?;
    let limit = u64::try_from(limit).map_err(|_| "template index too large")?;
    if length > limit {
        return Err("template index too large".into());
    }
    let mut bytes = vec![0; usize::try_from(length).map_err(|_| "template index too large")?];
    stream
        .read_exact(&mut bytes)
        .map_err(|_| "incomplete hub response")?;
    Ok(bytes)
}
/// Stream one template part to `path` and keep it only when the size and hash match.
pub(crate) fn get_file(route: &str, path: &Path, size: u64, sha256: &str) -> Result<(), String> {
    if !matches!(
        route,
        "workspace-template/metadata" | "workspace-template/disk"
    ) || size == 0
        || size > veg_common::template_store::MAX_DISK
        || sha256.len() != 64
    {
        return Err("template artifact size or hash is invalid".into());
    }
    let (mut stream, node_id) = connect(Duration::from_secs(120))?;
    write_get(&mut stream, &node_id, route)?;
    if content_length(&read_head(&mut stream)?)? != size {
        return Err("template artifact size mismatch".into());
    }
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|_| "cannot stage template artifact")?;
    let saved = (|| {
        write_hashed(&mut stream, &mut output, size, sha256)?;
        output
            .sync_all()
            .map_err(|_| "cannot stage template artifact".to_owned())
    })();
    if saved.is_err() {
        let _ = fs::remove_file(path);
    }
    saved
}
/// Ask the hub for work and wait up to `patience` for the answer.
pub(crate) fn ask(route: &str, patience: Duration) -> Result<serde_json::Value, String> {
    let (mut stream, node_id) = connect(patience)?;
    write_get(&mut stream, &node_id, route)?;
    receive(&mut stream)
}
use veg_node::long_request::{Chunks, Upload};
/// An answer that goes on for as long as the hub has something to say.
pub(crate) fn listen(route: &str, silence: Duration) -> Result<impl Read + Send + use<>, String> {
    let (mut stream, node_id) = connect(silence)?;
    write_get(&mut stream, &node_id, route)?;
    Chunks::start(stream)
}
/// A request that goes on for as long as this machine has something to say.
pub(crate) fn upload(route: &str) -> Result<Upload<Stream>, String> {
    let (stream, node_id) = connect(Duration::from_secs(3))?;
    // A slow connection to the hub holds the sender back; it is not a failure yet.
    stream
        .sock
        .set_write_timeout(Some(Duration::from_secs(20)))
        .map_err(|e| e.to_string())?;
    Upload::start(stream, &node_id, route)
}
fn write_get(stream: &mut impl Write, node_id: &str, route: &str) -> Result<(), String> {
    write!(
        stream,
        "GET /nodes/{node_id}/{route} HTTP/1.1\r\nHost: veg-hub.local\r\nConnection: close\r\n\r\n"
    )
    .map_err(|_| "hub unavailable".to_owned())
}
fn read_head(stream: &mut impl Read) -> Result<Vec<u8>, String> {
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream
            .read_exact(&mut byte)
            .map_err(|_| "incomplete hub response")?;
        header.push(byte[0]);
        if header.len() > 8192 {
            return Err("hub response header too large".into());
        }
    }
    Ok(header)
}
fn content_length(header: &[u8]) -> Result<u64, String> {
    if !header.starts_with(b"HTTP/1.1 200 ") {
        return Err("workspace template is not available from the hub".into());
    }
    let text = String::from_utf8(header.to_vec()).map_err(|_| "invalid HTTP header")?;
    let mut length = None;
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err("workspace template is not available from the hub".into());
        }
        if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() {
                return Err("workspace template is not available from the hub".into());
            }
            length = Some(
                value
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| "workspace template is not available from the hub")?,
            );
        }
    }
    length.ok_or_else(|| "workspace template is not available from the hub".into())
}
fn write_hashed(
    stream: &mut impl Read,
    output: &mut impl Write,
    size: u64,
    sha256: &str,
) -> Result<(), String> {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut got = 0u64;
    let mut buffer = [0; 8192];
    while got < size {
        let want = usize::try_from(size - got)
            .unwrap_or(buffer.len())
            .min(buffer.len());
        let n = stream
            .read(&mut buffer[..want])
            .map_err(|_| "incomplete hub response")?;
        if n == 0 {
            return Err("incomplete hub response".into());
        }
        output
            .write_all(&buffer[..n])
            .map_err(|_| "cannot stage template artifact")?;
        digest.update(&buffer[..n]);
        got += u64::try_from(n).map_err(|_| "incomplete hub response")?;
    }
    output
        .flush()
        .map_err(|_| "cannot stage template artifact")?;
    if veg_common::identity::hex(digest.finish().as_ref()) == sha256 {
        Ok(())
    } else {
        Err("template artifact sha256 mismatch".into())
    }
}
/// The connection ended or stalled before the whole answer arrived.
pub(crate) const INCOMPLETE: &str = "incomplete hub response";
/// The hub accepted this machine but is older than what it was asked.
pub(crate) const UNKNOWN: &str = "the hub does not know this request";
pub(crate) fn receive(stream: &mut impl Read) -> Result<serde_json::Value, String> {
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).map_err(|_| INCOMPLETE)?;
        header.push(byte[0]);
        if header.len() > 8192 {
            return Err("hub response header too large".into());
        }
    }
    if header.starts_with(b"HTTP/1.1 204 ") {
        return Ok(serde_json::Value::Null);
    }
    // Only deterministic body rejections drop a reply; retrying them loops forever.
    // Anything else (403 during re-adoption, 408, 429, 5xx) keeps it for retry.
    if [400, 413, 415, 422]
        .iter()
        .any(|code| header.starts_with(format!("HTTP/1.1 {code} ").as_bytes()))
    {
        return Err("hub rejected control reply (4xx)".into());
    }
    if header.starts_with(b"HTTP/1.1 404 ") {
        return Err(UNKNOWN.into());
    }
    if !header.starts_with(b"HTTP/1.1 200 ") {
        return Err("hub refused node request".into());
    }
    let header = String::from_utf8(header).map_err(|_| "invalid HTTP header")?;
    let size = header
        .lines()
        .find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        })
        .filter(|n| *n <= 1024 * 1024)
        .ok_or("unbounded hub response")?;
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).map_err(|_| INCOMPLETE)?;
    serde_json::from_slice(&bytes).map_err(|_| "invalid hub response".into())
}

/// Ask the hub for the next certificate once this one nears its end.
fn renew_certificate() -> Result<(), String> {
    // The hub renews its own certificate when it starts.
    if is_hub() {
        return Ok(());
    }
    let current = installed()?;
    if !current.needs_renewal()? {
        return Ok(());
    }
    let issued = send("renew", &serde_json::json!({}))?;
    let next = veg_node::activation::accept_renewal(&current, issued)?;
    veg_node::activation::install_renewal(Path::new(TLS), &next)
}
pub(crate) fn serve() -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("fleet agent requires root".into());
    }
    crate::panic::remove_task_templates()?;
    let mut agent = Agent::new();
    std::thread::spawn(crate::browser_shell::serve);
    std::thread::spawn(crate::browser_desktop::serve);
    std::thread::spawn(crate::hub_watch::serve);
    std::thread::spawn(|| {
        loop {
            let tasks =
                crate::fleet_mcp::run(&["list_workspaces".into()]).unwrap_or(serde_json::json!({}));
            let _ = send(
                "telemetry",
                &serde_json::json!({"tasks":tasks["workspaces"], "completions":completions()}),
            );
            std::thread::sleep(Duration::from_secs(30));
        }
    });
    std::thread::spawn(|| {
        let mut acknowledged = std::collections::BTreeSet::new();
        loop {
            let day = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() / 86400);
            let _ = upload_exports(
                Path::new("/var/lib/vegetableos/exports"),
                day,
                &mut acknowledged,
                |v| send("ledger", v).map(|_| ()),
            );
            std::thread::sleep(Duration::from_secs(60));
        }
    });
    std::thread::spawn(|| {
        // An update that turns out bad is rolled back sooner than this.
        std::thread::sleep(Duration::from_mins(15));
        loop {
            // Certificates last 90 days and are replaced in the last 30, so a month of
            // failures is survivable. Say so each time rather than fail silently at the end.
            let wait = match renew_certificate() {
                Ok(()) => 3600,
                Err(error) => {
                    eprintln!("certificate renewal: {error}");
                    600
                }
            };
            std::thread::sleep(Duration::from_secs(wait));
        }
    });
    loop {
        if !agent.poll(|reply| send("control", reply)) {
            agent.rest(Duration::from_secs(2));
        }
    }
}

fn cached_connection<T>(
    cache: &Path,
    discover: impl FnOnce() -> Result<Vec<std::net::SocketAddr>, String>,
    mut connect: impl FnMut(std::net::SocketAddr) -> Result<T, String>,
) -> Result<T, String> {
    if let Some(address) = last_address(cache)
        && let Ok(connection) = connect(address)
    {
        return Ok(connection);
    }
    for address in discover()? {
        if let Ok(connection) = connect(address) {
            // Best effort: a sandboxed caller looks again next time.
            let _ = fs::write(cache, address.to_string());
            return Ok(connection);
        }
    }
    Err("hub unavailable".into())
}

type Command = (serde_json::Value, Vec<String>);
struct Agent {
    /// Changes, one after the other.
    normal: std::sync::mpsc::Sender<Command>,
    questions: std::sync::mpsc::Sender<Command>,
    completed: std::sync::mpsc::Receiver<serde_json::Value>,
    results: std::sync::mpsc::Sender<serde_json::Value>,
    reply: serde_json::Value,
    run: fn(Vec<String>) -> serde_json::Value,
}
fn workers(
    count: usize,
    run: fn(Vec<String>) -> serde_json::Value,
    results: &std::sync::mpsc::Sender<serde_json::Value>,
) -> std::sync::mpsc::Sender<Command> {
    let (sender, commands) = std::sync::mpsc::channel::<Command>();
    let commands = Arc::new(std::sync::Mutex::new(commands));
    for _ in 0..count {
        let (commands, results) = (commands.clone(), results.clone());
        std::thread::spawn(move || {
            loop {
                let next = commands.lock().ok().and_then(|queue| queue.recv().ok());
                let Some((id, args)) = next else { return };
                let _ = results.send(serde_json::json!({"id":id,"result":run(args)}));
            }
        });
    }
    sender
}
/// What Canopy asks to show its screens. These change nothing for the owner and wait for no lock, so
/// they need not wait behind a workspace that takes minutes to start. `update-status` must: the hub
/// asks for it after `update-apply`, and an early answer would say that the update never began.
fn is_question(args: &[String]) -> bool {
    let verb = |index: usize| args.get(index).map(String::as_str);
    match verb(0) {
        Some("fleet") => matches!(verb(1), Some("nodes" | "status" | "list_workspaces")),
        Some(verb) => matches!(
            verb,
            "start-work-status"
                | "paused-tasks"
                | "update-check"
                | "workspace-snapshots"
                | "workspace-network-show"
                | "windows-network-show"
                | "workspace-skills-list"
                | "network-control-addresses"
        ),
        None => false,
    }
}
impl Agent {
    fn new() -> Self {
        Self::with_runner(execute)
    }
    fn with_runner(run: fn(Vec<String>) -> serde_json::Value) -> Self {
        let (results, completed) = std::sync::mpsc::channel();
        let normal = workers(1, run, &results);
        let questions = workers(3, run, &results);
        Self {
            run,
            normal,
            questions,
            completed,
            results,
            reply: serde_json::Value::Null,
        }
    }
    /// Wait for the next visit to the hub, but not when there is an answer to bring.
    fn rest(&mut self, pause: Duration) {
        if !self.reply.is_null() {
            std::thread::sleep(pause); // It could not be delivered.
        } else if let Ok(reply) = self.completed.recv_timeout(pause) {
            self.reply = reply;
        }
    }
    /// Visit the hub once. Returns whether it had a command, because then it may have more.
    fn poll(
        &mut self,
        send: impl FnOnce(&serde_json::Value) -> Result<serde_json::Value, String>,
    ) -> bool {
        if self.reply.is_null() {
            self.reply = self.completed.try_recv().unwrap_or(serde_json::Value::Null);
        }
        expire_device_reply(&mut self.reply);
        let delivery = send(&self.reply);
        if delivery
            .as_ref()
            .is_err_and(|e| e == "hub rejected control reply (4xx)")
        {
            eprintln!(
                "warning: dropping control reply {} rejected by hub (4xx)",
                self.reply["id"].as_str().unwrap_or("unknown")
            );
            self.reply = serde_json::Value::Null;
        }
        // A device code is never retained for retry after a failed delivery.
        if self.reply["result"].get("code").is_some() || self.reply["result"].get("url").is_some() {
            self.reply["result"] = serde_json::json!({"state":"expired"});
        }
        if let Ok(command) = delivery {
            self.reply = serde_json::Value::Null;
            if let (Some(id), Ok(args)) = (
                command.get("id"),
                serde_json::from_value::<Vec<String>>(command["args"].clone()),
            ) {
                if args
                    .first()
                    .is_some_and(|a| a == "model-login" || a == "t3-login")
                {
                    // Device replies bypass the ordinary completion/retry queue.
                    self.reply = serde_json::json!({"id":id,"result":(self.run)(args)});
                } else if args
                    .first()
                    .is_some_and(|a| a == "panic" || a == "update-stage")
                {
                    // Neither waits for the owner's other requests, and a download holds up none.
                    let results = self.results.clone();
                    let id = id.clone();
                    let run = self.run;
                    std::thread::spawn(move || {
                        let _ = results.send(serde_json::json!({"id":id,"result":run(args)}));
                    });
                } else {
                    let queue = if is_question(&args) {
                        &self.questions
                    } else {
                        &self.normal
                    };
                    let _ = queue.send((id.clone(), args));
                }
                return true;
            }
        }
        false
    }
}
fn expire_device_reply(reply: &mut serde_json::Value) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(u64::MAX, |d| d.as_secs());
    if reply["result"].get("code").is_some()
        && reply["result"]["expires_at"]
            .as_u64()
            .is_none_or(|expiry| expiry <= now)
    {
        reply["result"] = serde_json::json!({"state":"expired"});
    }
}
#[test]
fn device_replies_expire_without_replaying_codes() {
    let mut reply = serde_json::json!({"id":1,"result":{"state":"waiting","code":"SYNTHETIC-CODE","expires_at":0}});
    expire_device_reply(&mut reply);
    assert_eq!(reply["result"], serde_json::json!({"state":"expired"}));
    let mut agent = Agent::with_runner(|_| serde_json::Value::Null);
    agent.reply = serde_json::json!({"id":1,"result":{"state":"waiting","code":"SYNTHETIC-CODE","expires_at":u64::MAX}});
    agent.poll(|_| Err("offline".into()));
    assert!(!agent.reply.to_string().contains("SYNTHETIC-CODE"));
}
fn execute(args: Vec<String>) -> serde_json::Value {
    // `control socket` and `control generate` are host setup entry points, never relay verbs.
    if relay_refused(&args) {
        return serde_json::json!({"error":"control verb is local only"});
    }
    if let Some((entrypoint, body)) = stdin_command(&args) {
        // Keep prompts out of /proc argv; large instructions also travel on stdin.
        use std::io::Write;
        use std::process::{Command, Stdio};
        let output = (|| {
            let mut child = Command::new("/usr/bin/timeout")
                .args(["--signal=KILL", "880s", "/usr/bin/veg-node", entrypoint])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            child
                .stdin
                .take()
                .ok_or_else(|| std::io::Error::other("stdin missing"))?
                .write_all(body.as_bytes())?;
            child.wait_with_output()
        })();
        return command_result(output);
    }
    // Fixed executable and argv.
    command_result(
        std::process::Command::new("/usr/bin/timeout")
            .args(["--signal=KILL", "880s", "/usr/bin/veg-node", "control"])
            .args(args)
            .output(),
    )
}
fn stdin_command(args: &[String]) -> Option<(&'static str, String)> {
    match args {
        [verb, body] if verb == "instructions-sync" => Some(("instructions-stdin", body.clone())),
        [fleet, verb, _, _] if fleet == "fleet" && verb == "start_work" => {
            Some(("fleet-start-stdin", serde_json::to_string(args).ok()?))
        }
        _ => None,
    }
}
#[test]
fn prompts_use_stdin_and_invalid_controls_never_dispatch() {
    let args = vec![
        "fleet".into(),
        "start_work".into(),
        "demo".into(),
        "private prompt\nsecond line".into(),
    ];
    let (entrypoint, body) = stdin_command(&args).unwrap();
    assert_eq!(entrypoint, "fleet-start-stdin");
    assert_eq!(serde_json::from_str::<Vec<String>>(&body).unwrap(), args);
    for prompt in ["", "nul\0byte", "bad\u{1b}"] {
        let args = vec![
            "fleet".into(),
            "start_work".into(),
            "demo".into(),
            prompt.into(),
        ];
        assert!(relay_refused(&args));
    }
}
fn relay_refused(args: &[String]) -> bool {
    crate::control::validate(args).is_err()
        || matches!(
            args.first().map(String::as_str),
            Some("socket" | "generate") | None
        )
}
fn command_result(output: std::io::Result<std::process::Output>) -> serde_json::Value {
    let Ok(output) = output else {
        return serde_json::json!({"error":"outcome unknown; do not automatically retry"});
    };
    if matches!(output.status.code(), Some(124 | 137)) || output.status.code().is_none() {
        return serde_json::json!({"error":"outcome unknown; do not automatically retry"});
    }
    if output.status.success()
        && let Some(value) = String::from_utf8(output.stdout)
            .ok()
            .and_then(|s| s.lines().last().and_then(|l| serde_json::from_str(l).ok()))
    {
        return value;
    }
    // The reason, as the hub gets it from its own machine; the hub shows the owner only the ones it
    // knows. What else the command printed stays here, in the journal.
    let printed = String::from_utf8_lossy(&output.stderr);
    eprint!("veg-node: refused: {printed}");
    let reason = printed
        .lines()
        .last()
        .and_then(|line| line.strip_prefix("veg-node: "))
        .unwrap_or("node operation failed");
    serde_json::json!({"error":reason})
}
fn upload_exports(
    directory: &Path,
    day: u64,
    acknowledged: &mut std::collections::BTreeSet<u64>,
    mut send: impl FnMut(&serde_json::Value) -> Result<(), String>,
) -> Result<(), String> {
    acknowledged.retain(|d| *d >= day.saturating_sub(7));
    for export_day in day.saturating_sub(7)..day {
        if acknowledged.contains(&export_day) {
            continue;
        }
        let text = match fs::read_to_string(directory.join(format!("{export_day}.jsonl"))) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("nightly export unavailable".into()),
        };
        send(&serde_json::json!({"day":export_day,"jsonl":text}))?;
        acknowledged.insert(export_day);
    }
    Ok(())
}

fn completions() -> Vec<serde_json::Value> {
    completions_from(
        Path::new(veg_common::ledger::DEFAULT_PATH),
        (0, 0),
        |reason| eprintln!("telemetry completions unavailable: {reason}"),
    )
}

fn completions_from(
    path: &Path,
    owner: (u32, u32),
    mut report: impl FnMut(&str),
) -> Vec<serde_json::Value> {
    use veg_common::ledger::{Ledger, Payload, TaskState};
    let day = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86400);
    let rows = match Ledger::open_read_only_owned(path, owner).and_then(|l| l.records_for_day(day))
    {
        Ok(rows) => rows,
        Err(reason) => {
            report(&reason);
            return Vec::new();
        }
    };
    rows.into_iter().rev().filter_map(|r| match r.data {
        Payload::Task { task, workspace, state: TaskState::Completed, .. } => Some(serde_json::json!({"task":task,"workspace":workspace,"completed_at":r.timestamp_utc})),
        _ => None,
    }).take(25).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    #[test]
    fn old_ledger_completions_are_closed_and_reported() {
        let (_dir, path, owner) = crate::ledger::old_ledger();
        let mut messages = Vec::new();
        assert!(completions_from(&path, owner, |s| messages.push(s.to_owned())).is_empty());
        assert_eq!(messages, [veg_common::ledger::MIGRATION_REQUIRED]);
        let conn = rusqlite::Connection::open(path).unwrap();
        assert_eq!(
            conn.pragma_query_value::<u32, _>(None, "user_version", |r| r.get(0))
                .unwrap(),
            6
        );
    }
    #[test]
    fn rejected_reply_is_dropped_but_transient_failure_is_retained() {
        assert_eq!(
            receive(&mut &b"HTTP/1.1 413 Payload Too Large\r\n\r\n"[..]).unwrap_err(),
            "hub rejected control reply (4xx)"
        );
        for transient in [
            "403 Forbidden",
            "408 Request Timeout",
            "429 Too Many Requests",
        ] {
            let response = format!("HTTP/1.1 {transient}\r\n\r\n");
            assert_eq!(
                receive(&mut response.as_bytes()).unwrap_err(),
                "hub refused node request"
            );
        }
        let mut agent = Agent::with_runner(|_| serde_json::Value::Null);
        agent.reply = serde_json::json!({"id":"large","result":{"error":"x".repeat(20000)}});
        agent.poll(|_| Err("hub unavailable".into()));
        assert_eq!(agent.reply["id"], "large");
        agent.poll(|_| Err("hub rejected control reply (4xx)".into()));
        assert!(agent.reply.is_null());
        agent.poll(|reply| {
            assert!(reply.is_null());
            Ok(serde_json::Value::Null)
        });
    }
    #[test]
    fn cache_reuses_authenticated_hub_and_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("hub-address");
        let bad = "127.0.0.1:1".parse().unwrap();
        let good = "127.0.0.1:2".parse().unwrap();
        assert_eq!(
            cached_connection(
                &cache,
                || Ok(vec![bad, good]),
                |a| if a == good { Ok(a) } else { Err("TLS".into()) }
            )
            .unwrap(),
            good
        );
        assert_eq!(
            cached_connection(&cache, || panic!("cached"), Ok).unwrap(),
            good
        );
        let next = "127.0.0.1:3".parse().unwrap();
        assert_eq!(
            cached_connection(
                &cache,
                || Ok(vec![bad, next]),
                |a| if a == next {
                    Ok(a)
                } else {
                    Err("disconnected".into())
                }
            )
            .unwrap(),
            next
        );
    }
    #[test]
    fn exports_skip_missing_and_acknowledged_days() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("9.jsonl"), "{}\n").unwrap();
        let mut ack = std::collections::BTreeSet::default();
        let mut sent = Vec::new();
        upload_exports(dir.path(), 10, &mut ack, |v| {
            sent.push(v["day"].clone());
            Ok(())
        })
        .unwrap();
        assert_eq!(sent, vec![json!(9)]);
        upload_exports(dir.path(), 10, &mut ack, |_| panic!("replayed")).unwrap();
        fs::write(dir.path().join("8.jsonl"), "{}\n").unwrap();
        upload_exports(dir.path(), 10, &mut ack, |v| {
            assert_eq!(v["day"], 8);
            Ok(())
        })
        .unwrap();
    }
    #[test]
    fn serve_polls_and_panics_while_worker_is_busy() {
        static BUSY: Mutex<bool> = Mutex::new(false);
        static WAKE: std::sync::Condvar = std::sync::Condvar::new();
        static PANIC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        #[allow(clippy::needless_pass_by_value)] // Matches the worker runner signature.
        fn run(args: Vec<String>) -> serde_json::Value {
            if args[0] == "panic" {
                PANIC.store(true, std::sync::atomic::Ordering::SeqCst);
            } else if args[0] == "paused-tasks" {
                return json!("answered");
            } else {
                let mut busy = BUSY.lock().unwrap();
                *busy = true;
                WAKE.notify_all();
                while *busy {
                    busy = WAKE.wait(busy).unwrap();
                }
            }
            json!({})
        }
        let mut agent = Agent::with_runner(run);
        agent.poll(|_| Ok(json!({"id":1,"args":["start"]})));
        let busy = BUSY.lock().unwrap();
        let (busy, timeout) = WAKE
            .wait_timeout_while(busy, Duration::from_secs(2), |b| !*b)
            .unwrap();
        assert!(!timeout.timed_out());
        drop(busy);
        // Another start waits its turn. A question does not, and its answer ends the rest at once.
        assert!(agent.poll(|_| Ok(json!({"id":3,"args":["workspace-start","b"]}))));
        assert!(agent.poll(|_| Ok(json!({"id":4,"args":["paused-tasks"]}))));
        agent.rest(Duration::from_secs(60));
        assert_eq!(agent.reply, json!({"id":4,"result":"answered"}));
        assert!(!agent.poll(|reply| {
            assert_eq!(reply["id"], 4);
            Ok(serde_json::Value::Null)
        }));
        agent.poll(|_| Ok(json!({"id":2,"args":["panic"]})));
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !PANIC.load(std::sync::atomic::Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            std::thread::yield_now();
        }
        let panicked = PANIC.load(std::sync::atomic::Ordering::SeqCst);
        *BUSY.lock().unwrap() = false;
        WAKE.notify_all();
        assert!(panicked);
        agent.rest(Duration::from_secs(60));
        let first = agent.reply["id"].clone();
        assert!(first == 1 || first == 2, "{first}");
    }
    /// A start can take minutes. Canopy follows it by asking for the machine's workspaces, so what
    /// it reads without the workspace lock must be answered while the start still runs.
    #[test]
    fn answers_what_canopy_asks_while_a_start_runs() {
        static BUSY: Mutex<bool> = Mutex::new(false);
        static WAKE: std::sync::Condvar = std::sync::Condvar::new();
        #[allow(clippy::needless_pass_by_value)] // Matches the worker runner signature.
        fn run(args: Vec<String>) -> serde_json::Value {
            if args[0] == "workspace-start" {
                let mut busy = BUSY.lock().unwrap();
                *busy = true;
                WAKE.notify_all();
                while *busy {
                    busy = WAKE.wait(busy).unwrap();
                }
            }
            json!({"answered":args[0]})
        }
        let mut agent = Agent::with_runner(run);
        agent.poll(|_| Ok(json!({"id":1,"args":["workspace-start","atlas"]})));
        let busy = BUSY.lock().unwrap();
        let (busy, timeout) = WAKE
            .wait_timeout_while(busy, Duration::from_secs(2), |b| !*b)
            .unwrap();
        assert!(!timeout.timed_out());
        drop(busy);
        let mut answered = Vec::new();
        let asked = [
            "start-work-status",
            "paused-tasks",
            "workspace-network-show",
            "workspace-skills-list",
        ];
        for verb in asked {
            agent.poll(|_| Ok(json!({"id":verb,"args":[verb,"atlas"]})));
            let reply = agent.completed.recv_timeout(Duration::from_secs(2));
            answered.push(reply.map(|r| r["result"]["answered"].clone()).ok());
        }
        // A change to the machine still waits its turn.
        agent.poll(|_| Ok(json!({"id":9,"args":["workspace-stop","atlas"]})));
        let queued = agent.completed.recv_timeout(Duration::from_millis(200));
        *BUSY.lock().unwrap() = false;
        WAKE.notify_all();
        assert_eq!(answered, asked.map(|verb| Some(json!(verb))));
        assert!(queued.is_err());
    }
    #[test]
    fn relay_refuses_host_setup_entry_points() {
        for args in [
            vec![],
            vec!["socket".into()],
            vec!["generate".into(), "/tmp/x".into()],
        ] {
            assert!(relay_refused(&args));
            assert_eq!(execute(args)["error"], "control verb is local only");
        }
        assert!(!relay_refused(&["update-status".into()]));
        assert!(!is_question(&["update-status".into()])); // Stays behind update-apply.
        assert!(relay_refused(&["unknown-command".into()]));
        assert!(relay_refused(&["update-status".into(), "extra".into()]));
    }
    #[test]
    fn timeout_is_unknown() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            command_result(Ok(std::process::Output {
                status: std::process::ExitStatus::from_raw(124 << 8),
                stdout: vec![],
                stderr: b"secret".to_vec()
            }))["error"],
            "outcome unknown; do not automatically retry"
        );
    }
    #[test]
    fn a_refusal_keeps_its_reason_and_nothing_else() {
        use std::os::unix::process::ExitStatusExt;
        let refused = |stderr: &str| {
            command_result(Ok(std::process::Output {
                status: std::process::ExitStatus::from_raw(1 << 8),
                stdout: vec![],
                stderr: stderr.into(),
            }))["error"]
                .clone()
        };
        assert_eq!(refused("lvm: /dev/x\nveg-node: no room\n"), "no room");
        assert_eq!(refused("lvm: /dev/x\n"), "node operation failed");
        assert_eq!(refused(""), "node operation failed");
    }
    #[test]
    fn template_download_requires_one_content_length_and_refuses_chunked() {
        assert_eq!(
            content_length(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n").unwrap(),
            4
        );
        for header in [
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 4\r\n\r\n"[..],
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 302 Found\r\nLocation: https://example\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nContent-Length: 5\r\n\r\n",
            b"HTTP/1.1 200 OK\r\n\r\n",
        ] {
            assert!(content_length(header).is_err());
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("part");
        let mut input = &b"disk"[..];
        let mut output = fs::File::create(&path).unwrap();
        write_hashed(
            &mut input,
            &mut output,
            4,
            &veg_common::identity::digest_hex(b"disk"),
        )
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"disk");
        assert!(write_hashed(&mut &b"disk"[..], &mut output, 4, &"a".repeat(64)).is_err());
    }
}
