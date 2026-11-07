//! Root-only host control socket and direct guest-bridge model listener.
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::Path,
    sync::{Arc, Mutex},
};
use veg_broker::{Broker, Config, Result, proxy};
fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let config = Config::load(Path::new(
        args.get(1)
            .map_or("/etc/vegetableos/broker/config.json", String::as_str),
    ))?;
    let listen = config.listen;
    let socket = config.state_dir.join("control.sock");
    let mut broker = Broker::open(config)?;
    // Resolve once before sharing the broker; guest traffic never triggers identity I/O.
    broker.initialize_tenant_node()?;
    let broker = Arc::new(Mutex::new(broker));
    // The process lock is held before removing a stale socket after a crash.
    if socket.exists() {
        std::fs::remove_file(&socket).map_err(|_| "control socket")?;
    }
    let admin = UnixListener::bind(&socket).map_err(|_| "control bind")?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
        .map_err(|_| "control mode")?;
    let control = broker.clone();
    std::thread::spawn(move || control_loop(&admin, &control, usize::MAX));
    let listener = std::net::TcpListener::bind(listen).map_err(|_| "listener failed")?;
    serve(&listener, &broker, usize::MAX);
    Ok(())
}
fn control_loop(admin: &UnixListener, control: &proxy::Shared, count: usize) {
    for mut stream in admin.incoming().take(count).flatten() {
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
        let mut line = String::new();
        let result = (|| -> Result<String> {
            use std::io::Read;
            BufReader::new(&stream)
                .take(4096)
                .read_line(&mut line)
                .map_err(|_| "control read")?;
            let v: serde_json::Value =
                serde_json::from_str(&line).map_err(|_| "invalid command")?;
            let mut b = control.lock().map_err(|_| "lock")?;
            match v["command"].as_str() {
                Some("panic_status") => {
                    Ok(if b.panic_status()? { "active" } else { "clear" }.into())
                }
                Some("panic_revoke") => {
                    b.set_panic(true)?;
                    Ok("ok".into())
                }
                Some("panic_clear") => {
                    b.set_panic(false)?;
                    Ok("ok".into())
                }
                Some("issue_runner") => b.issue_runner(
                    v["job"].as_str().ok_or("job")?,
                    v["ttl"].as_u64().ok_or("ttl")?,
                ),
                Some("issue") => b.issue(
                    v["workspace"].as_str().ok_or("workspace")?,
                    v["task"].as_str().ok_or("task")?,
                    v["ttl"].as_u64().ok_or("ttl")?,
                ),
                Some("binding_live") => {
                    let workspace = v["workspace"].as_str().ok_or("workspace")?;
                    let task = v["task"].as_str().ok_or("task")?;
                    let token = v["token"].as_str().ok_or("token")?;
                    Ok(b.authenticate(token)
                        .is_ok_and(|scope| scope == (workspace.into(), task.into()))
                        .to_string())
                }
                Some("binding_hash_live") => Ok(b
                    .binding_hash(
                        v["hash"].as_str().ok_or("hash")?,
                        v["workspace"].as_str().ok_or("workspace")?,
                        v["task"].as_str().ok_or("task")?,
                    )
                    .is_ok()
                    .to_string()),
                Some("revoke") => {
                    if let Some(token) = v["token"].as_str() {
                        b.revoke(token)?;
                    } else if let Some(hash) = v["hash"].as_str() {
                        b.revoke_hash(hash)?;
                    } else {
                        b.revoke_task(
                            v["workspace"].as_str().ok_or("workspace")?,
                            v["task"].as_str().ok_or("task")?,
                        )?;
                    }
                    Ok("ok".into())
                }
                Some("paused_tasks") => {
                    serde_json::to_string(&b.paused_tasks()).map_err(|e| e.to_string())
                }
                Some("pause_epoch") => b.pause_epoch(v["task"].as_str().ok_or("task")?),
                Some("clear_pause") => {
                    let operation = serde_json::from_value(v["operation"].clone())
                        .map_err(|_| "verified operation required")?;
                    b.clear_pause(&operation, v["node_relayed"].as_bool().unwrap_or(false))?;
                    Ok("ok".into())
                }
                Some("reissue_workspace") => Ok(serde_json::to_string(
                    &b.reissue_workspace(v["workspace"].as_str().ok_or("workspace")?)?,
                )
                .map_err(|e| e.to_string())?),
                Some("pause_workspace") => {
                    b.pause_workspace(v["workspace"].as_str().ok_or("workspace")?)?;
                    Ok("ok".into())
                }
                Some("invalidate_workspace") => {
                    b.invalidate_workspace(v["workspace"].as_str().ok_or("workspace")?)?;
                    Ok("ok".into())
                }
                _ => Err("invalid command".into()),
            }
        })();
        let response = match result {
            Ok(value) => serde_json::json!({"result":value}),
            Err(_) => serde_json::json!({"error":"control failed"}),
        };
        let _ = writeln!(stream, "{response}");
    }
}

fn serve(listener: &std::net::TcpListener, broker: &proxy::Shared, count: usize) {
    let config = broker
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .config
        .clone();
    let reading = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let mut handles = Vec::new();
    for mut stream in listener.incoming().take(count).flatten() {
        let Ok(peer) = stream.peer_addr().map(|a| a.ip()) else {
            continue;
        };
        let mut readers = reading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !admit_header(
            &mut readers,
            peer,
            config.header_readers_per_peer,
            config.header_capacity(),
        ) {
            drop(readers);
            unavailable(&mut stream);
            continue;
        }
        drop(readers);
        let header_slot = HeaderSlot {
            reading: reading.clone(),
            peer,
        };
        let Ok(fallback) = stream.try_clone() else {
            unavailable(&mut stream);
            continue;
        };
        let broker = broker.clone();
        let spawned = spawn_header(move || {
            let request =
                veg_broker::frontend::Request::read(stream, std::time::Duration::from_secs(10));
            // Only unauthenticated header readers have a host transport bound.
            // Authenticated requests have no broker concurrency or duration cap.
            drop(header_slot);
            if let Ok(request) = request {
                run_handler(|| {
                    let _ = proxy::handle(request, &broker);
                });
            }
        });
        if let Ok(handle) = spawned {
            if count != usize::MAX {
                handles.push(handle);
            }
        } else {
            unavailable(&mut { fallback });
        }
    }
    // Bounded integration servers join their own requests; the daemon detaches.
    for handle in handles {
        let _ = handle.join();
    }
}
fn run_handler(handler: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(handler));
}

struct HeaderSlot {
    reading: Arc<Mutex<std::collections::BTreeMap<std::net::IpAddr, usize>>>,
    peer: std::net::IpAddr,
}
impl Drop for HeaderSlot {
    fn drop(&mut self) {
        let mut readers = self
            .reading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(n) = readers.get_mut(&self.peer) {
            *n -= 1;
            if *n == 0 {
                readers.remove(&self.peer);
            }
        }
    }
}
fn unavailable(stream: &mut std::net::TcpStream) {
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(100)));
    let _ = stream.write_all(
        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
}
#[cfg(test)]
thread_local! {
    static FAIL_SPAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn spawn_header(f: impl FnOnce() + Send + 'static) -> std::io::Result<std::thread::JoinHandle<()>> {
    #[cfg(test)]
    if FAIL_SPAWN.replace(false) {
        return Err(std::io::Error::other("injected spawn failure"));
    }
    std::thread::Builder::new().spawn(f)
}
fn admit_header(
    readers: &mut std::collections::BTreeMap<std::net::IpAddr, usize>,
    peer: std::net::IpAddr,
    per_peer: usize,
    total: usize,
) -> bool {
    if readers.values().sum::<usize>() >= total
        || readers.get(&peer).copied().unwrap_or(0) >= per_peer
    {
        return false;
    }
    *readers.entry(peer).or_default() += 1;
    true
}

fn main() {
    if run().is_err() {
        eprintln!("veg-broker: startup or policy failure");
        std::process::exit(1);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::{
        io::Read,
        net::{TcpListener, TcpStream},
        os::unix::{fs::MetadataExt, net::UnixStream},
        time::Duration,
    };
    use veg_common::DEFAULT_MODEL;
    fn broker(dir: &Path) -> proxy::Shared {
        let m = dir.metadata().unwrap();
        let c = Config::test(dir);
        Arc::new(Mutex::new(
            Broker::open_owned(c, (m.uid(), m.gid())).unwrap(),
        ))
    }
    #[test]
    fn failed_header_spawn_replies_503_and_releases_capacity() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let b = broker(dir.path());
        b.lock().unwrap().config.header_readers_per_peer = 1;
        let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::scope(|s| {
            s.spawn(|| {
                FAIL_SPAWN.set(true);
                serve(&listener, &b, 2);
            });
            // The failed reader never consumes the headers.
            let mut failed = TcpStream::connect(addr).unwrap();
            failed
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut line = String::new();
            BufReader::new(&mut failed).read_line(&mut line).unwrap();
            assert!(line.starts_with("HTTP/1.1 503"));
            let mut good = TcpStream::connect(addr).unwrap();
            good.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            write!(
                good,
                "GET /v1/models HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n"
            )
            .unwrap();
            line.clear();
            BufReader::new(good).read_line(&mut line).unwrap();
            assert!(line.starts_with("HTTP/1.1 503"));
        });
    }
    #[test]
    fn panicking_handler_is_isolated_and_next_request_can_continue() {
        run_handler(|| panic!("injected handler panic"));
        let mut handled = false;
        run_handler(|| handled = true);
        assert!(handled);
    }
    #[test]
    fn control_socket_issues_and_revokes_by_scope_and_hash() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let b = broker(dir.path());
        b.lock().unwrap().config.models.push(DEFAULT_MODEL.into());
        let path = dir.path().join("control.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::thread::scope(|s| {
            s.spawn(|| control_loop(&listener, &b, 17));
            let command = |v: serde_json::Value| {
                let mut socket = UnixStream::connect(&path).unwrap();
                writeln!(socket, "{v}").unwrap();
                let mut line = String::new();
                BufReader::new(socket).read_line(&mut line).unwrap();
                serde_json::from_str::<serde_json::Value>(&line).unwrap()
            };
            let runner = command(
                serde_json::json!({"command":"issue_runner","job":"ci-control","ttl":1200}),
            )["result"]
                .as_str()
                .unwrap()
                .to_owned();
            assert_eq!(
                b.lock().unwrap().authenticate(&runner).unwrap(),
                ("ci-control".into(), "ci-control".into())
            );
            assert!(b.lock().unwrap().model_allowed(&runner, "gpt-other"));
            assert!(
                command(
                    serde_json::json!({"command":"issue_runner","job":"ci-control","ttl":1201})
                )["error"]
                    .is_string()
            );
            let t = command(
                serde_json::json!({"command":"issue","workspace":"ws","task":"task","ttl":60}),
            )["result"]
                .as_str()
                .unwrap()
                .to_owned();
            assert!(b.lock().unwrap().authenticate(&t).is_ok());
            let digest = veg_common::identity::digest_hex(t.as_bytes());
            for (workspace, expected) in [("ws", "true"), ("other", "false")] {
                assert_eq!(
                    command(
                        serde_json::json!({"command":"binding_hash_live","workspace":workspace,"task":"task","hash":digest})
                    )["result"],
                    expected
                );
            }
            assert_eq!(
                command(
                    serde_json::json!({"command":"binding_live","workspace":"ws","task":"task","token":t})
                )["result"],
                "true"
            );
            assert_eq!(
                command(
                    serde_json::json!({"command":"binding_live","workspace":"other","task":"task","token":t})
                )["result"],
                "false"
            );
            assert_eq!(
                command(serde_json::json!({"command":"panic_revoke"}))["result"],
                "ok"
            );
            assert_eq!(
                command(serde_json::json!({"command":"panic_status"}))["result"],
                "active"
            );
            assert_eq!(
                command(serde_json::json!({"command":"panic_clear"}))["result"],
                "ok"
            );
            assert_eq!(
                command(serde_json::json!({"command":"panic_status"}))["result"],
                "clear"
            );
            assert_eq!(
                command(
                    serde_json::json!({"command":"binding_live","workspace":"ws","task":"task","token":t})
                )["result"],
                "false"
            );
            assert_eq!(
                command(
                    serde_json::json!({"command":"binding_hash_live","workspace":"ws","task":"task","hash":digest})
                )["result"],
                "false"
            );
            command(serde_json::json!({"command":"revoke","workspace":"ws","task":"task"}));
            assert!(b.lock().unwrap().authenticate(&t).is_err());
            assert!(command(serde_json::json!({"command":"invalid"}))["error"].is_string());
            command(serde_json::json!({"command":"revoke","hash":"missing"}));
            assert_eq!(
                command(serde_json::json!({"command":"clear_pause","task":"task"}))["error"],
                "control failed"
            );
        });
    }
    #[test]
    fn peer_header_flood_isolated_and_limits_reply_503() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let b = broker(dir.path());
        let token = b.lock().unwrap().issue("other", "task", 60).unwrap();
        let listener = TcpListener::bind("[::]:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::scope(|s| {
            s.spawn(|| serve(&listener, &b, 37));
            let mut slow = Vec::new();
            for i in 0..36 {
                let mut stream = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                stream.write_all(b"GET / HTTP/1.1\r\nHost:").unwrap();
                if i >= 4 {
                    let mut line = String::new();
                    BufReader::new(&stream).read_line(&mut line).unwrap();
                    assert!(line.starts_with("HTTP/1.1 503"));
                }
                slow.push(stream);
            }
            let mut good = TcpStream::connect((std::net::Ipv6Addr::LOCALHOST, port)).unwrap();
            good.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            write!(
                good,
                "GET /v1/models HTTP/1.1\r\nHost: local\r\nAuthorization: Bearer {token}\r\n\r\n"
            )
            .unwrap();
            let mut line = String::new();
            BufReader::new(&good).read_line(&mut line).unwrap();
            assert!(line.starts_with("HTTP/1.1 503"));
            drop(slow);
        });
        let mut readers = std::collections::BTreeMap::new();
        for n in 1..=64 {
            assert!(admit_header(
                &mut readers,
                std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, n)),
                4,
                64
            ));
        }
        assert!(!admit_header(
            &mut readers,
            "10.0.1.1".parse().unwrap(),
            4,
            64
        ));
    }
    #[test]
    fn slow_headers_do_not_occupy_worker_pool_and_incomplete_bodies_fail() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let b = broker(dir.path());
        let token = b.lock().unwrap().issue("other", "other-task", 60).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::scope(|s| {
            s.spawn(|| serve(&listener, &b, 4));
            let mut slow = Vec::new();
            for _ in 0..3 {
                let mut stream = TcpStream::connect(addr).unwrap();
                stream
                    .write_all(b"POST /v1/responses HTTP/1.1\r\nHost:")
                    .unwrap();
                slow.push(stream);
            }
            let mut good = TcpStream::connect(addr).unwrap();
            good.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            write!(
                good,
                "GET /v1/models HTTP/1.1\r\nHost: local\r\nAuthorization: Bearer {token}\r\n\r\n"
            )
            .unwrap();
            let mut reply = String::new();
            good.read_to_string(&mut reply).unwrap();
            assert!(reply.starts_with("HTTP/1.1 503"));
            drop(slow);
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        client
            .write_all(b"POST /v1/responses HTTP/1.1\r\nContent-Length: 10\r\n\r\na")
            .unwrap();
        let mut r =
            veg_broker::frontend::Request::read(server, Duration::from_millis(100)).unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(r.body().is_err());
    }
}
